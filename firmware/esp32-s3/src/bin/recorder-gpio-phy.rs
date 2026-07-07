#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        gpio::{DriveStrength, OutputConfig},
        main,
        time::{Duration, Instant},
    };
    use esp_println::println;
    use heapless::{String, Vec};
    use sdi12_adapter_esp::{EspProfile, esp_hal_gpio::phy_data_dir_bus};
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

    const DATA_PIN: &str = "GPIO4";
    const DIR_PIN: &str = "GPIO5";
    const TIMER_LABEL: &str = "esp-hal Delay";
    const INTERFACE_CIRCUIT: &str = "sdi12-phy Rev A DATA+DIR adapter";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const SMOKE_BUFFER_BYTES: usize = 256;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let profile = EspProfile::esp32_s3_wroom1_gpio_recorder(DATA_PIN, TIMER_LABEL);
        let options = RecorderSmokeOptions::full(Address::zero());
        let recorder_case = profile.recorder_hil_case(
            "esp32-s3 gpio phy recorder",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            options,
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
        let output_config = OutputConfig::default().with_drive_strength(DriveStrength::_5mA);
        let bus = phy_data_dir_bus(peripherals.GPIO4, peripherals.GPIO5, output_config)
            .expect("ESP DATA+DIR PHY line uses input-release DATA");
        let mut recorder = Recorder::new(bus);
        let mut observer = PrintlnSmokeObserver;

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 GPIO PHY recorder command sequence: {}",
                command_sequence.as_str()
            );
        } else {
            println!("ESP32-S3 GPIO PHY recorder command sequence did not fit log buffer");
        }

        println!(
            "starting ESP32-S3 GPIO PHY recorder on {} DATA, {} DIR; sdi12-phy DATA+DIR",
            DATA_PIN, DIR_PIN
        );

        let mut round: u32 = 0;
        loop {
            round = round.wrapping_add(1);
            buffer.clear();
            wait_with_countdown("next ESP32-S3 GPIO PHY recorder smoke", 5);
            println!("ESP32-S3 GPIO PHY recorder smoke round {}", round);
            match run_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer) {
                Ok(summary) => {
                    println!(
                        "ESP32-S3 GPIO PHY recorder smoke passed: attempted={} succeeded={} skipped={}",
                        summary.attempted, summary.succeeded, summary.skipped
                    );
                    log_evidence_report(&recorder_case, command_sequence.as_str(), Some(summary));
                }
                Err(_error) => {
                    println!(
                        "ESP32-S3 GPIO PHY recorder smoke failed; correlate with scope capture"
                    );
                    log_evidence_report(&recorder_case, command_sequence.as_str(), None);
                }
            }
        }
    }

    fn wait_with_countdown(label: &str, seconds: u64) {
        let mut remaining = seconds;
        while remaining > 0 {
            println!("{} in {}s", label, remaining);
            let delay_start = Instant::now();
            while delay_start.elapsed() < Duration::from_secs(1) {}
            remaining -= 1;
        }
    }

    struct PrintlnSmokeObserver;

    impl sdi12_bringup::RecorderSmokeObserver for PrintlnSmokeObserver {
        fn step_started(&mut self, step: RecorderSmokeStep) {
            println!("smoke step started: {}", step.label());
        }

        fn step_skipped(&mut self, step: RecorderSmokeStep, reason: SmokeSkipReason) {
            let _ = reason;
            println!("smoke step skipped: {}", step.label());
        }

        fn address_query(&mut self, actual: Address) {
            println!("address query response: {}", actual.as_byte());
        }

        fn acknowledged(&mut self, address: Address) {
            println!("acknowledged address: {}", address.as_byte());
        }

        fn identification(&mut self, identification: &Identification<'_>) {
            println!(
                "identification: address={} version={}.{}",
                identification.address.as_byte(),
                identification.compatibility.major,
                identification.compatibility.minor
            );
        }

        fn measurement_status(&mut self, kind: MeasurementKind, status: &MeasurementStatus) {
            log_kind("measurement status", kind);
            println!(
                "status: address={} seconds={} count={}",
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
            println!(
                "ASCII values={} fragments={}",
                data.values.len(),
                data.fragments
            );
        }

        fn continuous_data<const N: usize>(&mut self, crc: bool, response: &DataResponse<N>) {
            println!(
                "continuous data: crc={} address={} values={}",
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
            println!(
                "metadata: parameter={} address={} fields={}",
                parameter,
                response.address.as_byte(),
                response.fields.len()
            );
        }

        fn binary_collection<const N: usize>(
            &mut self,
            data: &sdi12_bringup::recorder::CollectedBinaryData<N>,
        ) {
            println!(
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
            .with_firmware_binary("recorder-gpio-phy")
            .with_hal_or_runtime("esp-hal GPIO + Delay")
            .with_pinout("GPIO4 DATA, GPIO5 DIR to sdi12-phy J2")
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
            println!(
                "ESP32-S3 GPIO PHY recorder evidence report:\n{}",
                report_text.as_str()
            );
        } else {
            println!("ESP32-S3 GPIO PHY recorder evidence report did not fit log buffer");
        }
    }

    fn log_kind(prefix: &'static str, kind: MeasurementKind) {
        match kind {
            MeasurementKind::Measurement { index, crc } => {
                println!("{}: measurement index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::Verification => println!("{}: verification", prefix),
            MeasurementKind::Concurrent { index, crc } => {
                println!("{}: concurrent index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::Continuous { index, crc } => {
                println!("{}: continuous index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::HighVolumeAscii => println!("{}: high-volume ASCII", prefix),
            MeasurementKind::HighVolumeBinary => println!("{}: high-volume binary", prefix),
        }
    }
}

#[cfg(not(all(target_arch = "xtensa", feature = "esp32s3")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features esp32s3"
    );
}
