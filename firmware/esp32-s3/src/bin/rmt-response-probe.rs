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
    use sdi12_adapter_esp::{
        LevelMapping, RmtLineLevels,
        esp_hal_gpio::{ReleaseMode, gpio_bitbang_bus},
        esp_hal_rmt::{self, EspRmtTxBus},
    };
    use sdi12_bus::{BlockingBus, FrameMode, ReleaseLine};

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const RESPONSE: &[u8] = b"0\r\n";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const RMT_SYMBOLS: usize = 64;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);

        let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(ESP_RMT_TICK_MHZ)).unwrap();
        let tx = rmt
            .channel0
            .configure_tx(&esp_hal_rmt::tx_open_drain_channel_config())
            .unwrap()
            .with_pin(
                Output::new(
                    peripherals.GPIO4,
                    Level::High,
                    OutputConfig::default()
                        .with_drive_mode(DriveMode::OpenDrain)
                        .with_drive_strength(DriveStrength::_5mA),
                )
                .into_peripheral_output(),
            );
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
        let mut bus = EspRmtTxBus::<_, RMT_SYMBOLS>::try_new_released(
            tx,
            rx_tap,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        )
        .unwrap();

        println!(
            "ESP32-S3 RMT response probe: tx={} rx_tap={} response=0CRLF",
            TX_PIN, RX_TAP_PIN
        );
        println!(
            "uses real EspRmtTxBus sensor response path: mark_before_response + write_all + release_line"
        );
        println!(
            "expected wiring: {} through 1k to shared node; {} taps same node; recorder-side GPIO5 taps same node; shared 4.7k pull-up to 3V3",
            TX_PIN, RX_TAP_PIN
        );

        loop {
            wait_with_countdown("RMT response probe transmit", 5);
            bus.mark_before_response().unwrap();
            bus.write_all(FrameMode::Ascii7E1, RESPONSE).unwrap();
            bus.release_line().unwrap();
            println!("RMT response probe sent 0CRLF");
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
}

#[cfg(not(all(target_arch = "xtensa", feature = "esp32s3")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features esp32s3"
    );
}
