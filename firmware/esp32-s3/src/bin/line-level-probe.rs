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
        time::{Duration, Instant},
    };
    use esp_println::println;
    use sdi12_adapter_esp::{
        LevelMapping, SemanticLine,
        esp_hal_gpio::{ReleaseMode, gpio_bitbang_bus},
    };
    use sdi12_bus::LineState;

    const RX_TAP_PIN: &str = "GPIO5";
    const SAMPLE_US: u64 = 200;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let output_config = OutputConfig::default().with_drive_strength(DriveStrength::_5mA);
        let mut bus = gpio_bitbang_bus(
            peripherals.GPIO5,
            LevelMapping::ACTIVE_HIGH_MARKING,
            Level::High,
            output_config,
            ReleaseMode::Input { pull: Pull::None },
        );

        println!(
            "ESP32-S3 line-level probe: rx_tap={} mapping=high/marking low/spacing",
            RX_TAP_PIN
        );
        println!("GPIO4 is unused by this firmware; expected idle with pull-up is marking");

        loop {
            let start = Instant::now();
            let mut last = bus.line_mut().sample().unwrap();
            let mut changes = 0u32;
            println!("sample window start: state={}", state_label(last));

            while start.elapsed() < Duration::from_secs(5) {
                let target = Instant::now() + Duration::from_micros(SAMPLE_US);
                while Instant::now() < target {}

                let state = bus.line_mut().sample().unwrap();
                if state != last {
                    changes = changes.wrapping_add(1);
                    println!(
                        "edge {}: t={} us state={}",
                        changes,
                        start.elapsed().as_micros(),
                        state_label(state)
                    );
                    last = state;
                }
            }

            println!(
                "sample window done: changes={} final_state={}",
                changes,
                state_label(last)
            );
        }
    }

    const fn state_label(state: LineState) -> &'static str {
        match state {
            LineState::Marking => "marking",
            LineState::Spacing => "spacing",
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
