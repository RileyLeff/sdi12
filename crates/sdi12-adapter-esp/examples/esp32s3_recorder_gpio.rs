#![cfg_attr(
    all(target_arch = "xtensa", feature = "firmware-esp32s3-recorder-gpio"),
    no_std
)]
#![cfg_attr(
    all(target_arch = "xtensa", feature = "firmware-esp32s3-recorder-gpio"),
    no_main
)]

#[cfg(all(target_arch = "xtensa", feature = "firmware-esp32s3-recorder-gpio"))]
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
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeOptions, RecorderSmokeStep,
        SmokeSkipReason, evidence::Counterpart, recorder::Recorder, run_recorder_smoke,
    };
    use sdi12_core::{
        Address, DataResponse, Identification, MeasurementKind, MeasurementStatus, MetadataResponse,
    };

    const DATA_PIN: &str = "GPIO4";
    const TIMER_LABEL: &str = "esp-hal Delay";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";
    const SMOKE_BUFFER_BYTES: usize = 256;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let profile = EspProfile::esp32_s3_wroom1_gpio_recorder(DATA_PIN, TIMER_LABEL);
        let options = RecorderSmokeOptions::full(Address::zero());
        let recorder_case = profile.recorder_hil_case(
            "esp32-s3 gpio recorder",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            options,
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
        let output_config = OutputConfig::default().with_drive_strength(DriveStrength::_5mA);
        let bus = gpio_bitbang_bus(
            peripherals.GPIO4,
            LevelMapping::ACTIVE_HIGH_SPACING,
            Level::High,
            output_config,
            ReleaseMode::Input { pull: Pull::None },
        );
        let mut recorder = Recorder::new(bus);
        let mut observer = PrintlnSmokeObserver;

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 GPIO recorder command sequence: {}",
                command_sequence.as_str()
            );
        } else {
            println!("ESP32-S3 GPIO recorder command sequence did not fit log buffer");
        }

        println!(
            "starting ESP32-S3 GPIO recorder on {}; active-high spacing, input release",
            DATA_PIN
        );

        match run_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer) {
            Ok(summary) => {
                println!(
                    "ESP32-S3 GPIO recorder smoke passed: attempted={} succeeded={} skipped={}",
                    summary.attempted, summary.succeeded, summary.skipped
                );
            }
            Err(_error) => {
                println!("ESP32-S3 GPIO recorder smoke failed; correlate with scope capture");
            }
        }

        loop {
            let delay_start = Instant::now();
            while delay_start.elapsed() < Duration::from_secs(5) {}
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

#[cfg(not(all(target_arch = "xtensa", feature = "firmware-esp32s3-recorder-gpio")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features firmware-esp32s3-recorder-gpio"
    );
}
