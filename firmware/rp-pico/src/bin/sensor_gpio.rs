#![cfg_attr(
    all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")),
    no_std
)]
#![cfg_attr(
    all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")),
    no_main
)]

#[cfg(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info, warn};
    use embassy_executor::Spawner;
    #[cfg(feature = "usb-supervision")]
    use embassy_rp::bind_interrupts;
    use embassy_rp::{
        gpio::{Level, Pull},
        peripherals,
    };
    use embassy_time::Timer;
    use heapless::{String, Vec};
    #[cfg(feature = "usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;
    use sdi12_adapter_embassy_rp::{
        LevelMapping, RpBoard, RpGpioProfile,
        embassy_gpio::{EmbassyRpGpioBus, ReleaseMode, gpio_bitbang_bus},
    };
    use sdi12_bringup::{
        BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, BringupDemoSensor,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, SensorHilCase,
            TimingLimitIssue, write_evidence_report,
        },
        sensor::{Responder, ResponseAction, ServeOutcome},
    };
    use sdi12_core::Address;

    #[cfg(feature = "usb-supervision")]
    bind_interrupts!(struct Irqs {
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DATA_PIN_NUMBER: u8 = 16;
    const TIMER_LABEL: &str = "Embassy time";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const COMMAND_BUFFER_BYTES: usize = 16;
    const ASCII_RESPONSE_BYTES: usize = 128;
    const BINARY_RESPONSE_BYTES: usize = 128;
    #[cfg(all(feature = "rp2040", not(feature = "rp235x")))]
    const RP_CHIP: &str = "RP2040";
    #[cfg(all(feature = "rp235x", not(feature = "rp2040")))]
    const RP_CHIP: &str = "RP235x";
    #[cfg(all(feature = "rp2040", feature = "rp235x"))]
    const RP_CHIP: &str = "RP";

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        #[cfg(not(feature = "usb-supervision"))]
        let _ = &spawner;
        let p = embassy_rp::init(Default::default());
        #[cfg(feature = "usb-supervision")]
        let usb_supervision_started = usb_supervision::spawn_text_supervision(
            &spawner,
            p.USB,
            "SDI-12 Pico GPIO sensor",
            "sdi12-pico-gpio-sensor",
            Irqs,
        );

        let address = Address::zero();
        let profile = RpGpioProfile::sensor(rp_board(), SDI12_DATA_PIN_NUMBER, TIMER_LABEL);
        let sensor_case = profile.demo_sensor_hil_case(
            "rp pico gpio demo sensor",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut bus = gpio_bitbang_bus(
            p.PIN_16,
            LevelMapping::ACTIVE_HIGH_SPACING,
            Level::High,
            ReleaseMode::Input { pull: Pull::None },
        );
        let sensor = BringupDemoSensor::new(address);
        let mut responder = Responder::new(sensor);

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting GPIO demo sensor");
            usb_supervision::wait_host().await;
            info!("USB CDC GPIO sensor supervision connected");
        }

        if sensor_case
            .write_demo_command_sequence(address, &mut command_sequence)
            .is_ok()
        {
            info!(
                "SDI-12 GPIO demo sensor command sequence: {=str}",
                command_sequence.as_str()
            );
            supervise(format_args!(
                "GPIO demo sensor command sequence: {}",
                command_sequence.as_str()
            ));
        } else {
            warn!("SDI-12 GPIO demo sensor command sequence did not fit log buffer");
        }

        log_evidence_report(&sensor_case, address, command_sequence.as_str());

        info!(
            "starting {=str} SDI-12 GPIO demo sensor on {=str}; active-high spacing, input release",
            RP_CHIP, SDI12_DATA_PIN
        );
        supervise(format_args!(
            "starting {RP_CHIP} GPIO demo sensor on {SDI12_DATA_PIN}; active-high spacing, input release"
        ));

        loop {
            match responder
                .serve_one::<_, COMMAND_BUFFER_BYTES, ASCII_RESPONSE_BYTES, BINARY_RESPONSE_BYTES>(
                    &mut bus,
                ) {
                Ok(outcome) => {
                    let no_break_followup = log_outcome("break command", outcome);
                    if no_break_followup {
                        log_no_break_followup(&mut responder, &mut bus);
                    }
                }
                Err(_error) => {
                    error!("GPIO sensor serve failed; correlate with scope capture");
                    supervise(format_args!("GPIO sensor serve failed"));
                }
            }

            Timer::after_millis(1).await;
        }
    }

    fn log_evidence_report(
        sensor_case: &SensorHilCase<'static>,
        address: Address,
        command_sequence: &str,
    ) {
        let evidence = BringupEvidence::new(sensor_case.profile)
            .with_firmware_binary("sensor-gpio")
            .with_hal_or_runtime("embassy-rp GPIO + Embassy time")
            .with_pinout("GP16 SDI-12 data")
            .with_command_sequence(command_sequence);

        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();
        let report = sensor_case.check_demo_sensor_evidence_report(
            address,
            &evidence,
            &mut missing,
            &mut timing,
            &mut electrical,
        );
        let mut report_text = String::<EVIDENCE_REPORT_BYTES>::new();

        if write_evidence_report(&mut report_text, &report).is_ok() {
            info!(
                "RP GPIO demo sensor evidence report:\n{=str}",
                report_text.as_str()
            );
        } else {
            warn!("RP GPIO demo sensor evidence report did not fit log buffer");
        }
    }

    fn log_no_break_followup(
        responder: &mut Responder<BringupDemoSensor>,
        bus: &mut EmbassyRpGpioBus<'_>,
    ) {
        match responder.serve_one_without_break::<
            _,
            COMMAND_BUFFER_BYTES,
            ASCII_RESPONSE_BYTES,
            BINARY_RESPONSE_BYTES,
        >(bus)
        {
            Ok(ServeOutcome::NoCommand) => {}
            Ok(outcome) => {
                log_outcome("no-break command", outcome);
            }
            Err(_error) => {
                error!("GPIO sensor no-break serve failed; correlate with scope capture");
                supervise(format_args!("GPIO sensor no-break serve failed"));
            }
        }
    }

    fn log_outcome(prefix: &'static str, outcome: ServeOutcome) -> bool {
        match outcome {
            ServeOutcome::NoBreak => false,
            ServeOutcome::IgnoredBreak { duration } => {
                supervise(format_args!(
                    "{}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                ));
                false
            }
            ServeOutcome::MissingMark { duration: Some(d) } => {
                supervise(format_args!(
                    "{}: missing mark saw {} us",
                    prefix,
                    d.as_micros()
                ));
                false
            }
            ServeOutcome::MissingMark { duration: None } => {
                supervise(format_args!("{}: missing mark", prefix));
                false
            }
            ServeOutcome::NoCommand => {
                supervise(format_args!("{}: no command", prefix));
                false
            }
            ServeOutcome::CommandTimeout => {
                supervise(format_args!("{}: command timeout", prefix));
                false
            }
            ServeOutcome::InvalidCommand(_error) => {
                supervise(format_args!("{}: invalid command", prefix));
                false
            }
            ServeOutcome::IgnoredCommand => {
                supervise(format_args!("{}: ignored command", prefix));
                false
            }
            ServeOutcome::AddressChangeQuiet { until } => {
                supervise(format_args!(
                    "{}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                ));
                false
            }
            ServeOutcome::LowPowerIdle { duration } => {
                supervise(format_args!(
                    "{}: low-power idle {} us",
                    prefix,
                    duration.as_micros()
                ));
                false
            }
            ServeOutcome::Responded { action } => {
                let no_break_followup = action.opens_no_break_data_window();
                log_response_action(prefix, action);
                no_break_followup
            }
        }
    }

    fn log_response_action(prefix: &'static str, action: ResponseAction) {
        match action {
            ResponseAction::Ignored => supervise(format_args!("{}: no response", prefix)),
            ResponseAction::Responded => supervise(format_args!("{}: responded", prefix)),
            ResponseAction::MeasurementStarted {
                service_request_required,
            } => supervise(format_args!(
                "{}: measurement started service_request_required={}",
                prefix, service_request_required
            )),
            ResponseAction::AddressChanged { quiet_period } => {
                if let Some(period) = quiet_period {
                    supervise(format_args!(
                        "{}: address changed quiet_period={} us",
                        prefix,
                        period.as_micros()
                    ));
                } else {
                    supervise(format_args!("{}: address changed", prefix));
                }
            }
        }
    }

    fn rp_board() -> RpBoard {
        #[cfg(feature = "rp235x")]
        {
            RpBoard::Pico2
        }
        #[cfg(not(feature = "rp235x"))]
        {
            RpBoard::Pico
        }
    }

    fn supervise(_args: core::fmt::Arguments<'_>) {
        #[cfg(feature = "usb-supervision")]
        {
            let _ = usb_supervision::try_log_line(_args);
        }
    }
}

#[cfg(not(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x"))))]
fn main() {
    println!(
        "Build this example for a Pico-family target, e.g. \
         --target thumbv6m-none-eabi --features rp2040"
    );
}
