#![cfg_attr(all(target_arch = "arm", feature = "h7s3l8"), no_std)]
#![cfg_attr(all(target_arch = "arm", feature = "h7s3l8"), no_main)]

#[cfg(all(target_arch = "arm", feature = "h7s3l8"))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info, warn};
    use embassy_executor::Spawner;
    use embassy_stm32::{
        gpio::{Level, Pull, Speed},
        usart::UartRx,
    };
    use heapless::{String, Vec};
    use sdi12_adapter_embassy_stm32::{
        LevelMapping, Stm32GpioTxUsartRxBus, Stm32Profile,
        embassy_gpio::{EmbassyTimeTimer, ReleaseMode, gpio_bitbang_bus},
        embassy_usart::{self, EmbassyStm32UsartRxBus},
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

    const GPIO_TX_PIN: &str = "PB14";
    const USART_RX_PIN: &str = "PA10";
    const DATA_PINS: &str = "PB14 line control / PA10 USART1_RX tap";
    const USART_LABEL: &str = "USART1";
    const TIMER_LABEL: &str = "Embassy time TIM2";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A, GPIO line control plus USART RX tap";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const COMMAND_BUFFER_BYTES: usize = 16;
    const ASCII_RESPONSE_BYTES: usize = 128;
    const BINARY_RESPONSE_BYTES: usize = 128;

    #[embassy_executor::main]
    async fn main(_spawner: Spawner) {
        let p = embassy_stm32::init(Default::default());
        let address = Address::zero();
        let profile = Stm32Profile::nucleo_h7s3l8_sensor(USART_LABEL, DATA_PINS, TIMER_LABEL);
        let sensor_case = profile.demo_sensor_hil_case(
            "nucleo h7s3l8 gpio-tx usart-rx demo sensor",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();
        let tx = gpio_bitbang_bus(
            p.PB14,
            LevelMapping::ACTIVE_HIGH_SPACING,
            Level::High,
            Speed::Low,
            ReleaseMode::Input { pull: Pull::None },
        );
        let uart_rx =
            UartRx::new_blocking(p.USART1, p.PA10, embassy_usart::ascii_7e1_config()).unwrap();
        let rx = EmbassyStm32UsartRxBus::new(uart_rx, EmbassyTimeTimer);
        let mut bus = Stm32GpioTxUsartRxBus::new(tx, rx);
        let sensor = BringupDemoSensor::new(address);
        let mut responder = Responder::new(sensor);

        if sensor_case
            .write_demo_command_sequence(address, &mut command_sequence)
            .is_ok()
        {
            info!(
                "STM32 GPIO-TX/USART-RX demo sensor command sequence: {=str}",
                command_sequence.as_str()
            );
        } else {
            warn!("STM32 GPIO-TX/USART-RX demo sensor command sequence did not fit log buffer");
        }

        log_evidence_report(&sensor_case, address, command_sequence.as_str());

        info!(
            "starting STM32 NUCLEO-H7S3L8 GPIO-TX/USART-RX demo sensor: tx={=str} rx={=str}",
            GPIO_TX_PIN, USART_RX_PIN
        );

        loop {
            match responder
                .serve_one_with_awake_window::<
                    _,
                    COMMAND_BUFFER_BYTES,
                    ASCII_RESPONSE_BYTES,
                    BINARY_RESPONSE_BYTES,
                >(&mut bus)
            {
                Ok(outcome) => log_outcome("break command", outcome),
                Err(_error) => {
                    error!("STM32 GPIO-TX/USART-RX sensor serve failed; correlate with window probe and scope capture");
                }
            }
        }
    }

    fn log_evidence_report(
        sensor_case: &SensorHilCase<'static>,
        address: Address,
        command_sequence: &str,
    ) {
        let evidence = BringupEvidence::new(sensor_case.profile)
            .with_firmware_binary("sensor-usart-rx")
            .with_hal_or_runtime("embassy-stm32 GPIO + USART RX + Embassy time")
            .with_pinout("PB14 line control, PA10 USART1_RX tap")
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
                "STM32 GPIO-TX/USART-RX demo sensor evidence report:\n{=str}",
                report_text.as_str()
            );
        } else {
            warn!("STM32 GPIO-TX/USART-RX demo sensor evidence report did not fit log buffer");
        }
    }

    fn log_outcome(prefix: &'static str, outcome: ServeOutcome) {
        match outcome {
            ServeOutcome::NoBreak => {
                info!("{=str}: no break detected", prefix);
            }
            ServeOutcome::IgnoredBreak { duration } => {
                info!(
                    "{=str}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                );
            }
            ServeOutcome::MissingMark { duration: Some(d) } => {
                info!("{=str}: missing mark, saw {} us", prefix, d.as_micros());
            }
            ServeOutcome::MissingMark { duration: None } => {
                info!("{=str}: missing mark", prefix);
            }
            ServeOutcome::NoCommand => {
                info!("{=str}: no command", prefix);
            }
            ServeOutcome::CommandTimeout => {
                info!("{=str}: command timeout", prefix);
            }
            ServeOutcome::InvalidCommand(_error) => {
                info!("{=str}: invalid command", prefix);
            }
            ServeOutcome::IgnoredCommand => {
                info!("{=str}: ignored command", prefix);
            }
            ServeOutcome::AddressChangeQuiet { until } => {
                info!(
                    "{=str}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                );
            }
            ServeOutcome::LowPowerIdle { duration } => {
                info!("{=str}: low-power idle {} us", prefix, duration.as_micros());
            }
            ServeOutcome::Responded { action } => {
                log_response_action(prefix, action);
            }
        }
    }

    fn log_response_action(prefix: &'static str, action: ResponseAction) {
        match action {
            ResponseAction::Ignored => info!("{=str}: no response for command", prefix),
            ResponseAction::Responded => info!("{=str}: responded", prefix),
            ResponseAction::MeasurementStarted {
                service_request_required,
            } => info!(
                "{=str}: measurement started, service_request_required={}",
                prefix, service_request_required
            ),
            ResponseAction::AddressChanged { quiet_period } => {
                if let Some(period) = quiet_period {
                    info!(
                        "{=str}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    );
                } else {
                    info!("{=str}: address changed", prefix);
                }
            }
        }
    }
}

#[cfg(not(all(target_arch = "arm", feature = "h7s3l8")))]
fn main() {
    println!(
        "Build this example for STM32 NUCLEO-H7S3L8 with \
         --target thumbv7em-none-eabihf --features h7s3l8"
    );
}
