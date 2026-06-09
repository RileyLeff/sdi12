#![cfg_attr(
    all(
        target_arch = "arm",
        any(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor")
    ),
    no_std
)]
#![cfg_attr(
    all(
        target_arch = "arm",
        any(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor")
    ),
    no_main
)]

#[cfg(all(
    target_arch = "arm",
    any(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor")
))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info, warn};
    use embassy_executor::Spawner;
    use embassy_rp::{
        bind_interrupts, peripherals,
        pio::{InterruptHandler as PioInterruptHandler, Pio},
    };
    use embassy_time::Timer;
    use heapless::{String, Vec};
    #[cfg(feature = "firmware-usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;
    use sdi12_adapter_embassy_rp::{
        RpBoard, RpPioProfile,
        pio_programs::{
            PioTimingPlan,
            embassy::{AsyncRpPioResponderBus, load_compact_responder_programs},
        },
    };
    use sdi12_bringup::{
        BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, BringupDemoSensor,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, SensorHilCase,
            TimingLimitIssue, write_evidence_report,
        },
    };
    use sdi12_core::Address;
    use sdi12_sensor::{AsyncResponder, ResponseAction, ServeOutcome};

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => PioInterruptHandler<peripherals::PIO0>;
        #[cfg(feature = "firmware-usb-supervision")]
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SYSTEM_CLOCK_HZ: u32 = 125_000_000;
    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DATA_PIN_NUMBER: u8 = 16;
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const COMMAND_BUFFER_BYTES: usize = 16;
    const ASCII_RESPONSE_BYTES: usize = 128;
    const BINARY_RESPONSE_BYTES: usize = 128;
    #[cfg(all(
        feature = "firmware-rp2040-sensor",
        not(feature = "firmware-rp235x-sensor")
    ))]
    const RP_CHIP: &str = "RP2040";
    #[cfg(all(
        feature = "firmware-rp235x-sensor",
        not(feature = "firmware-rp2040-sensor")
    ))]
    const RP_CHIP: &str = "RP235x";
    #[cfg(all(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor"))]
    const RP_CHIP: &str = "RP";

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        #[cfg(not(feature = "firmware-usb-supervision"))]
        let _ = &spawner;
        let p = embassy_rp::init(Default::default());
        #[cfg(feature = "firmware-usb-supervision")]
        let usb_supervision_started = usb_supervision::spawn_text_supervision(
            &spawner,
            p.USB,
            "SDI-12 Pico sensor",
            "sdi12-pico-sensor",
            Irqs,
        );
        let mut pio = Pio::new(p.PIO0, Irqs);
        let timing = PioTimingPlan::new(SYSTEM_CLOCK_HZ);
        let programs = load_compact_responder_programs(&mut pio.common);
        let data_pin = pio.common.make_pio_pin(p.PIN_16);
        let mut bus = AsyncRpPioResponderBus::new(
            pio.sm0,
            pio.sm1,
            pio.sm2,
            pio.sm3,
            data_pin,
            pio.irq_flags,
            pio.irq0,
            programs,
            timing,
        );
        let address = Address::zero();
        let sensor = BringupDemoSensor::new(address);
        let mut responder = AsyncResponder::new(sensor);
        let rp_profile = RpPioProfile::sensor(rp_board(), SDI12_DATA_PIN_NUMBER);
        let sensor_case = rp_profile.demo_sensor_hil_case(
            "rp pico demo sensor smoke",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

        #[cfg(feature = "firmware-usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting demo sensor");
            usb_supervision::wait_host().await;
            info!("USB CDC sensor supervision connected");
        }

        if BringupDemoSensor::new(address)
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            info!(
                "SDI-12 demo sensor command sequence: {=str}",
                command_sequence.as_str()
            );
        } else {
            warn!("SDI-12 demo sensor command sequence did not fit log buffer");
        }

        log_evidence_report(&sensor_case, address, command_sequence.as_str());

        info!(
            "starting {=str} SDI-12 demo sensor on {=str} with PIO0 SM0/SM1/SM2/SM3",
            RP_CHIP, SDI12_DATA_PIN
        );

        loop {
            match responder
                .serve_one::<_, COMMAND_BUFFER_BYTES, ASCII_RESPONSE_BYTES, BINARY_RESPONSE_BYTES>(
                    &mut bus,
                )
                .await
            {
                Ok(outcome) => {
                    let no_break_followup = log_outcome("break command", outcome);
                    if no_break_followup {
                        log_no_break_followup(&mut responder, &mut bus).await;
                    }
                }
                Err(_error) => {
                    error!("sensor serve failed; correlate the last log with scope capture");
                    supervise_line(format_args!(
                        "break command: sensor serve failed; correlate with scope capture"
                    ));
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
            .with_firmware_binary("rp_pico_sensor")
            .with_hal_or_runtime("embassy-rp PIO")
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
                "RP demo sensor evidence report:\n{=str}",
                report_text.as_str()
            );
        } else {
            warn!("RP demo sensor evidence report did not fit log buffer");
        }
    }

    fn rp_board() -> RpBoard {
        #[cfg(feature = "firmware-rp235x-sensor")]
        {
            RpBoard::Pico2
        }
        #[cfg(not(feature = "firmware-rp235x-sensor"))]
        {
            RpBoard::Pico
        }
    }

    async fn log_no_break_followup<
        PIO,
        const TX_SM: usize,
        const RX_SM: usize,
        const LINE_SM: usize,
        const DETECT_SM: usize,
    >(
        responder: &mut AsyncResponder<BringupDemoSensor>,
        bus: &mut AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>,
    ) where
        PIO: embassy_rp::pio::Instance,
    {
        match responder
            .serve_one_without_break::<
                _,
                COMMAND_BUFFER_BYTES,
                ASCII_RESPONSE_BYTES,
                BINARY_RESPONSE_BYTES,
            >(bus)
            .await
        {
            Ok(ServeOutcome::NoCommand) => {}
            Ok(outcome) => {
                log_outcome("no-break command", outcome);
            }
            Err(_error) => {
                error!("sensor no-break serve failed; correlate with scope capture");
                supervise_line(format_args!(
                    "no-break command: sensor serve failed; correlate with scope capture"
                ));
            }
        }
    }

    fn log_outcome(prefix: &'static str, outcome: ServeOutcome) -> bool {
        match outcome {
            ServeOutcome::NoBreak => {
                info!("{=str}: no break detected", prefix);
                supervise_line(format_args!("{}: no break detected", prefix));
                false
            }
            ServeOutcome::IgnoredBreak { duration } => {
                info!(
                    "{=str}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                );
                supervise_line(format_args!(
                    "{}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                ));
                false
            }
            ServeOutcome::MissingMark {
                duration: Some(duration),
            } => {
                info!(
                    "{=str}: missing mark, saw {} us",
                    prefix,
                    duration.as_micros()
                );
                supervise_line(format_args!(
                    "{}: missing mark, saw {} us",
                    prefix,
                    duration.as_micros()
                ));
                false
            }
            ServeOutcome::MissingMark { duration: None } => {
                info!("{=str}: missing mark", prefix);
                supervise_line(format_args!("{}: missing mark", prefix));
                false
            }
            ServeOutcome::NoCommand => {
                info!("{=str}: no command", prefix);
                supervise_line(format_args!("{}: no command", prefix));
                false
            }
            ServeOutcome::CommandTimeout => {
                info!("{=str}: command timeout", prefix);
                supervise_line(format_args!("{}: command timeout", prefix));
                false
            }
            ServeOutcome::InvalidCommand(_error) => {
                info!("{=str}: invalid command", prefix);
                supervise_line(format_args!("{}: invalid command", prefix));
                false
            }
            ServeOutcome::IgnoredCommand => {
                info!("{=str}: ignored command", prefix);
                supervise_line(format_args!("{}: ignored command", prefix));
                false
            }
            ServeOutcome::AddressChangeQuiet { until } => {
                info!(
                    "{=str}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                );
                supervise_line(format_args!(
                    "{}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                ));
                false
            }
            ServeOutcome::LowPowerIdle { duration } => {
                info!("{=str}: low-power idle {} us", prefix, duration.as_micros());
                supervise_line(format_args!(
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
            ResponseAction::Ignored => {
                info!("{=str}: no response for command", prefix);
                supervise_line(format_args!("{}: no response for command", prefix));
            }
            ResponseAction::Responded => {
                info!("{=str}: responded", prefix);
                supervise_line(format_args!("{}: responded", prefix));
            }
            ResponseAction::MeasurementStarted {
                service_request_required,
            } => {
                info!(
                    "{=str}: measurement started, service_request_required={}",
                    prefix, service_request_required
                );
                supervise_line(format_args!(
                    "{}: measurement started, service_request_required={}",
                    prefix, service_request_required
                ));
            }
            ResponseAction::AddressChanged { quiet_period } => {
                if let Some(period) = quiet_period {
                    info!(
                        "{=str}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    );
                    supervise_line(format_args!(
                        "{}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    ));
                } else {
                    info!("{=str}: address changed", prefix);
                    supervise_line(format_args!("{}: address changed", prefix));
                }
            }
        }
    }

    fn supervise_line(_args: core::fmt::Arguments<'_>) {
        #[cfg(feature = "firmware-usb-supervision")]
        {
            let _ = usb_supervision::try_log_line(_args);
        }
    }
}

#[cfg(not(all(
    target_arch = "arm",
    any(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor")
)))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features firmware-rp2040-sensor or \
         --target thumbv8m.main-none-eabihf --features firmware-rp235x-sensor"
    );
}
