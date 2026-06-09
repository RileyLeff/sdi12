#![cfg_attr(
    all(target_arch = "xtensa", feature = "firmware-esp32s3-sensor-gpio"),
    no_std
)]
#![cfg_attr(
    all(target_arch = "xtensa", feature = "firmware-esp32s3-sensor-gpio"),
    no_main
)]

#[cfg(all(target_arch = "xtensa", feature = "firmware-esp32s3-sensor-gpio"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        gpio::{DriveStrength, Level, OutputConfig, Pull},
        main,
        time::{Duration, Instant},
    };
    use esp_println::println;
    use heapless::{String, Vec};
    use sdi12_adapter_esp::{
        EspProfile, LevelMapping,
        esp_hal_gpio::{ReleaseMode, gpio_bitbang_bus},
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

    const DATA_PIN: &str = "GPIO4";
    const TIMER_LABEL: &str = "esp-hal Delay";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const COMMAND_BUFFER_BYTES: usize = 16;
    const ASCII_RESPONSE_BYTES: usize = 128;
    const BINARY_RESPONSE_BYTES: usize = 128;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let address = Address::zero();
        let profile = EspProfile::esp32_s3_wroom1_gpio_sensor(DATA_PIN, TIMER_LABEL);
        let sensor_case = profile.demo_sensor_hil_case(
            "esp32-s3 gpio demo sensor",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();
        let output_config = OutputConfig::default().with_drive_strength(DriveStrength::_5mA);
        let mut bus = gpio_bitbang_bus(
            peripherals.GPIO4,
            LevelMapping::ACTIVE_HIGH_SPACING,
            Level::High,
            output_config,
            ReleaseMode::Input { pull: Pull::None },
        );
        let sensor = BringupDemoSensor::new(address);
        let mut responder = Responder::new(sensor);

        if sensor_case
            .write_demo_command_sequence(address, &mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 GPIO demo sensor command sequence: {}",
                command_sequence.as_str()
            );
        } else {
            println!("ESP32-S3 GPIO demo sensor command sequence did not fit log buffer");
        }

        log_evidence_report(&sensor_case, address, command_sequence.as_str());

        println!(
            "starting ESP32-S3 GPIO demo sensor on {}; active-high spacing, input release",
            DATA_PIN
        );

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
                    println!("ESP32-S3 GPIO sensor serve failed; correlate with scope capture");
                }
            }

            let delay_start = Instant::now();
            while delay_start.elapsed() < Duration::from_millis(1) {}
        }
    }

    fn log_evidence_report(
        sensor_case: &SensorHilCase<'static>,
        address: Address,
        command_sequence: &str,
    ) {
        let evidence = BringupEvidence::new(sensor_case.profile)
            .with_firmware_binary("esp32s3_sensor_gpio")
            .with_hal_or_runtime("esp-hal GPIO + Delay")
            .with_pinout("GPIO4 SDI-12 data")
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
            println!(
                "ESP32-S3 GPIO demo sensor evidence report:\n{}",
                report_text.as_str()
            );
        } else {
            println!("ESP32-S3 GPIO demo sensor evidence report did not fit log buffer");
        }
    }

    fn log_no_break_followup(
        responder: &mut Responder<BringupDemoSensor>,
        bus: &mut sdi12_adapter_esp::esp_hal_gpio::EspHalGpioBus<'_>,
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
                println!("ESP32-S3 GPIO sensor no-break serve failed; correlate with scope capture");
            }
        }
    }

    fn log_outcome(prefix: &'static str, outcome: ServeOutcome) -> bool {
        match outcome {
            ServeOutcome::NoBreak => {
                println!("{}: no break detected", prefix);
                false
            }
            ServeOutcome::IgnoredBreak { duration } => {
                println!(
                    "{}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                );
                false
            }
            ServeOutcome::MissingMark { duration: Some(d) } => {
                println!("{}: missing mark, saw {} us", prefix, d.as_micros());
                false
            }
            ServeOutcome::MissingMark { duration: None } => {
                println!("{}: missing mark", prefix);
                false
            }
            ServeOutcome::NoCommand => {
                println!("{}: no command", prefix);
                false
            }
            ServeOutcome::CommandTimeout => {
                println!("{}: command timeout", prefix);
                false
            }
            ServeOutcome::InvalidCommand(_error) => {
                println!("{}: invalid command", prefix);
                false
            }
            ServeOutcome::IgnoredCommand => {
                println!("{}: ignored command", prefix);
                false
            }
            ServeOutcome::AddressChangeQuiet { until } => {
                println!(
                    "{}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                );
                false
            }
            ServeOutcome::LowPowerIdle { duration } => {
                println!("{}: low-power idle {} us", prefix, duration.as_micros());
                false
            }
            ServeOutcome::Responded { action } => {
                log_response_action(prefix, action);
                action.opens_no_break_data_window()
            }
        }
    }

    fn log_response_action(prefix: &'static str, action: ResponseAction) {
        match action {
            ResponseAction::Ignored => println!("{}: no response for command", prefix),
            ResponseAction::Responded => println!("{}: responded", prefix),
            ResponseAction::MeasurementStarted {
                service_request_required,
            } => println!(
                "{}: measurement started, service_request_required={}",
                prefix, service_request_required
            ),
            ResponseAction::AddressChanged { quiet_period } => {
                if let Some(period) = quiet_period {
                    println!(
                        "{}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    );
                } else {
                    println!("{}: address changed", prefix);
                }
            }
        }
    }
}

#[cfg(not(all(target_arch = "xtensa", feature = "firmware-esp32s3-sensor-gpio")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features firmware-esp32s3-sensor-gpio"
    );
}
