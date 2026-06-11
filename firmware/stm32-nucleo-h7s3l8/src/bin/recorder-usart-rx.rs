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
    use embassy_time::Timer;
    use heapless::{String, Vec};
    use sdi12_adapter_embassy_stm32::{
        LevelMapping, Stm32GpioTxUsartRxBus, Stm32Profile,
        embassy_gpio::{EmbassyTimeTimer, ReleaseMode, gpio_bitbang_bus},
        embassy_usart::{self, EmbassyStm32UsartRxBus},
    };
    use sdi12_bringup::{
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeOptions, RecorderSmokeStep,
        RecorderSmokeSummary, SmokeSkipReason,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, RecorderHilCase,
            TimingLimitIssue, write_evidence_report,
        },
        recorder::Recorder,
        run_recorder_smoke,
    };
    use sdi12_core::{
        Address, DataResponse, Identification, MeasurementKind, MeasurementStatus, MetadataResponse,
    };

    const GPIO_TX_PIN: &str = "PB14";
    const USART_RX_PIN: &str = "PA10";
    const DATA_PINS: &str = "PB14 line control / PA10 USART1_RX tap";
    const USART_LABEL: &str = "USART1";
    const TIMER_LABEL: &str = "Embassy time TIM2";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A, GPIO line control plus USART RX tap";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const SMOKE_BUFFER_BYTES: usize = 256;

    #[embassy_executor::main]
    async fn main(_spawner: Spawner) {
        let p = embassy_stm32::init(Default::default());
        let profile = Stm32Profile::nucleo_h7s3l8_recorder(USART_LABEL, DATA_PINS, TIMER_LABEL);
        let options = RecorderSmokeOptions::full(Address::zero());
        let recorder_case = profile.recorder_hil_case(
            "nucleo h7s3l8 gpio-tx usart-rx recorder",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            options,
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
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
        let bus = Stm32GpioTxUsartRxBus::new(tx, rx);
        let mut recorder = Recorder::new(bus);
        let mut observer = DefmtSmokeObserver;

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            info!(
                "STM32 GPIO-TX/USART-RX recorder command sequence: {=str}",
                command_sequence.as_str()
            );
        } else {
            warn!("STM32 GPIO-TX/USART-RX recorder command sequence did not fit log buffer");
        }

        info!(
            "starting STM32 NUCLEO-H7S3L8 GPIO-TX/USART-RX recorder: tx={=str} rx={=str}",
            GPIO_TX_PIN, USART_RX_PIN
        );

        match run_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer) {
            Ok(summary) => {
                info!(
                    "STM32 GPIO-TX/USART-RX recorder smoke passed: attempted={} succeeded={} skipped={}",
                    summary.attempted, summary.succeeded, summary.skipped
                );
                log_evidence_report(&recorder_case, command_sequence.as_str(), Some(summary));
            }
            Err(_error) => {
                error!(
                    "STM32 GPIO-TX/USART-RX recorder smoke failed; correlate with window probe and scope capture"
                );
                log_evidence_report(&recorder_case, command_sequence.as_str(), None);
            }
        }

        loop {
            Timer::after_secs(5).await;
        }
    }

    struct DefmtSmokeObserver;

    impl sdi12_bringup::RecorderSmokeObserver for DefmtSmokeObserver {
        fn step_started(&mut self, step: RecorderSmokeStep) {
            info!("smoke step started: {=str}", step.label());
        }

        fn step_skipped(&mut self, step: RecorderSmokeStep, reason: SmokeSkipReason) {
            let _ = reason;
            info!("smoke step skipped: {=str}", step.label());
        }

        fn address_query(&mut self, actual: Address) {
            info!("address query response: {=u8}", actual.as_byte());
        }

        fn acknowledged(&mut self, address: Address) {
            info!("acknowledged address: {=u8}", address.as_byte());
        }

        fn identification(&mut self, identification: &Identification<'_>) {
            info!(
                "identification: address={=u8} version={}.{}",
                identification.address.as_byte(),
                identification.compatibility.major,
                identification.compatibility.minor
            );
        }

        fn measurement_status(&mut self, kind: MeasurementKind, status: &MeasurementStatus) {
            log_kind("measurement status", kind);
            info!(
                "status: address={=u8} seconds={} count={}",
                status.address.as_byte(),
                status.seconds,
                status.count
            );
        }

        fn ascii_collection<const N: usize>(
            &mut self,
            kind: MeasurementKind,
            data: &sdi12_bringup::recorder::CollectedData<N>,
        ) {
            log_kind("ASCII collection", kind);
            info!(
                "ASCII values={} fragments={}",
                data.values.len(),
                data.fragments
            );
        }

        fn continuous_data<const N: usize>(&mut self, crc: bool, response: &DataResponse<N>) {
            info!(
                "continuous data: crc={} address={=u8} values={}",
                crc,
                response.address.as_byte(),
                response.values.len()
            );
        }

        fn metadata<const N: usize>(
            &mut self,
            kind: MeasurementKind,
            parameter: u16,
            response: &MetadataResponse<'_, N>,
        ) {
            log_kind("metadata", kind);
            info!(
                "metadata: parameter={} address={=u8} fields={}",
                parameter,
                response.address.as_byte(),
                response.fields.len()
            );
        }

        fn binary_collection<const N: usize>(
            &mut self,
            data: &sdi12_bringup::recorder::CollectedBinaryData<N>,
        ) {
            info!(
                "binary values={} packets={} data_type_present={}",
                data.values.len(),
                data.packets,
                data.data_type.is_some()
            );
        }
    }

    fn log_evidence_report(
        recorder_case: &RecorderHilCase<'static>,
        command_sequence: &str,
        summary: Option<RecorderSmokeSummary>,
    ) {
        let mut evidence = BringupEvidence::new(recorder_case.profile)
            .with_firmware_binary("recorder-usart-rx")
            .with_hal_or_runtime("embassy-stm32 GPIO + USART RX + Embassy time")
            .with_pinout("PB14 line control, PA10 USART1_RX tap")
            .with_command_sequence(command_sequence);
        if let Some(summary) = summary {
            evidence = evidence.with_recorder_smoke_summary(summary);
        }

        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();
        let report = recorder_case.check_evidence_report(
            &evidence,
            &mut missing,
            &mut timing,
            &mut electrical,
        );
        let mut report_text = String::<EVIDENCE_REPORT_BYTES>::new();

        if write_evidence_report(&mut report_text, &report).is_ok() {
            info!(
                "STM32 GPIO-TX/USART-RX recorder evidence report:\n{=str}",
                report_text.as_str()
            );
        } else {
            warn!("STM32 GPIO-TX/USART-RX recorder evidence report did not fit log buffer");
        }
    }

    fn log_kind(prefix: &'static str, kind: MeasurementKind) {
        match kind {
            MeasurementKind::Measurement { index, crc } => {
                info!("{=str}: measurement index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::Verification => info!("{=str}: verification", prefix),
            MeasurementKind::Concurrent { index, crc } => {
                info!("{=str}: concurrent index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::Continuous { index, crc } => {
                info!("{=str}: continuous index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::HighVolumeAscii => info!("{=str}: high-volume ASCII", prefix),
            MeasurementKind::HighVolumeBinary => info!("{=str}: high-volume binary", prefix),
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
