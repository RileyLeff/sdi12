#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        gpio::{DriveStrength, Level, OutputConfig, Pull},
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
        NoopObserver, RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeOptions,
        RecorderSmokeSummary, evidence::Counterpart, recorder::Recorder, run_recorder_smoke,
    };
    use sdi12_core::Address;

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_TX_CHANNEL: &str = "RMT0";
    const TIMER_LABEL: &str = "esp-hal Delay";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A, split TX/RX tap";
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
        let mut observer = NoopObserver;

        let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(ESP_RMT_TICK_MHZ)).unwrap();
        let tx = rmt
            .channel0
            .configure_tx(&esp_hal_rmt::tx_channel_config())
            .unwrap()
            .with_pin(peripherals.GPIO4);
        let output_config = OutputConfig::default().with_drive_strength(DriveStrength::_5mA);
        let rx_tap = gpio_bitbang_bus(
            peripherals.GPIO5,
            LevelMapping::ACTIVE_HIGH_SPACING,
            Level::High,
            output_config,
            ReleaseMode::Input { pull: Pull::None },
        );
        let bus =
            EspRmtTxBus::<_, RMT_SYMBOLS>::new(tx, rx_tap, RmtLineLevels::ACTIVE_HIGH_SPACING);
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
        println!(
            "starting ESP32-S3 RMT-TX recorder: tx={} rx_tap={} channel={} timer={}",
            TX_PIN, RX_TAP_PIN, RMT_TX_CHANNEL, TIMER_LABEL
        );
        println!(
            "wire {} through 1k to the shared node; wire {} as a receive tap to the same node; common ground; {}",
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
                Err(_error) => println!("ESP32-S3 RMT-TX recorder smoke failed"),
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
}

#[cfg(not(all(target_arch = "xtensa", feature = "esp32s3")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features esp32s3"
    );
}
