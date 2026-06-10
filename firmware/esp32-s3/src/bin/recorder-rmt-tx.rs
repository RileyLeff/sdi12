#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        gpio::{DriveMode, DriveStrength, Level, Output, OutputConfig, Pull},
        main,
        rmt::{Rmt, TxChannelCreator},
        time::{Duration, Instant, Rate},
    };
    use esp_println::println;
    use heapless::{String, Vec};
    use sdi12_adapter_esp::{
        EspProfile, LevelMapping, RmtLineLevels,
        esp_hal_gpio::{ReleaseMode, gpio_bitbang_bus},
        esp_hal_rmt::{self, EspRmtTxBus},
    };
    use sdi12_bringup::{
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeOptions, RecorderSmokeStep,
        RecorderSmokeSummary, SmokeSkipReason, evidence::Counterpart, recorder::Recorder,
        run_recorder_smoke,
    };
    use sdi12_core::{
        Address, DataResponse, Identification, MeasurementKind, MeasurementStatus, MetadataResponse,
    };

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_TX_CHANNEL: &str = "RMT0";
    const TIMER_LABEL: &str = "esp-hal Delay";
    const INTERFACE_CIRCUIT: &str = "bench interface rev B, open-drain RMT TX plus split RX tap";
    const BUILD_TAG: &str = "esp32-s3 rmt-tx recorder revB full smoke 2026-06-10T15:55";
    const SMOKE_BUFFER_BYTES: usize = 256;
    const RMT_SYMBOLS: usize = 256;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let address = Address::zero();
        let options = RecorderSmokeOptions::full(address);
        let profile = EspProfile::esp32_s3_wroom1_recorder(TX_PIN, RMT_TX_CHANNEL);
        let recorder_case = profile.recorder_hil_case(
            "esp32-s3 rmt-tx recorder",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            options,
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
        let mut observer = PrintlnSmokeObserver;

        let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(ESP_RMT_TICK_MHZ)).unwrap();
        let tx_output_config = OutputConfig::default()
            .with_drive_mode(DriveMode::OpenDrain)
            .with_drive_strength(DriveStrength::_5mA);
        let tx_pin = Output::new(peripherals.GPIO4, Level::High, tx_output_config);
        let tx = rmt
            .channel0
            .configure_tx(&esp_hal_rmt::tx_open_drain_channel_config())
            .unwrap()
            .with_pin(tx_pin.into_peripheral_output());
        let output_config = OutputConfig::default().with_drive_strength(DriveStrength::_5mA);
        let mut rx_tap = gpio_bitbang_bus(
            peripherals.GPIO5,
            LevelMapping::ACTIVE_HIGH_MARKING,
            Level::High,
            output_config,
            ReleaseMode::Input { pull: Pull::None },
        );
        rx_tap.set_poll_interval(sdi12_bus::Duration::from_micros(
            sdi12_bus::BIT_TIME_US / 16,
        ));
        let bus =
            EspRmtTxBus::<_, RMT_SYMBOLS>::new(tx, rx_tap, RmtLineLevels::ACTIVE_HIGH_MARKING);
        let mut bus = bus;
        bus.prime_released().unwrap();
        let mut recorder = Recorder::new(bus);

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 RMT-TX recorder command sequence: {}",
                command_sequence.as_str()
            );
        }
        println!("{}", BUILD_TAG);
        println!(
            "starting ESP32-S3 RMT-TX recorder: tx={} rx_tap={} channel={} timer={} attempted_steps={}",
            TX_PIN,
            RX_TAP_PIN,
            RMT_TX_CHANNEL,
            TIMER_LABEL,
            options.attempted_steps()
        );
        println!(
            "wire {} through 1k to the shared node; wire {} as a receive tap to the same node; bias shared node to 3V3 with 4.7k; common ground; {}",
            TX_PIN, RX_TAP_PIN, INTERFACE_CIRCUIT
        );

        let mut round: u32 = 0;
        loop {
            round = round.wrapping_add(1);
            buffer.clear();
            wait_with_countdown("next ESP32-S3 RMT-TX recorder smoke", 5);
            println!("ESP32-S3 RMT-TX recorder smoke round {}", round);
            match run_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer) {
                Ok(summary) => log_summary("passed", summary),
                Err(error) => println!("ESP32-S3 RMT-TX recorder smoke failed: {:?}", error),
            }
        }
    }

    const ESP_RMT_TICK_MHZ: u32 = 1;

    fn wait_with_countdown(label: &str, seconds: u64) {
        let mut remaining = seconds;
        while remaining > 0 {
            println!("{} in {}s", label, remaining);
            let delay_start = Instant::now();
            while delay_start.elapsed() < Duration::from_secs(1) {}
            remaining -= 1;
        }
    }

    fn log_summary(status: &str, summary: RecorderSmokeSummary) {
        println!(
            "ESP32-S3 RMT-TX recorder smoke {}: attempted={} succeeded={} skipped={}",
            status, summary.attempted, summary.succeeded, summary.skipped
        );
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

#[cfg(not(all(target_arch = "xtensa", feature = "esp32s3")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features esp32s3"
    );
}
