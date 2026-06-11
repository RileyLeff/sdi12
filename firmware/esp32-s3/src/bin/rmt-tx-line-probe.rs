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
        rmt::{PulseCode, Rmt, TxChannelCreator},
        time::{Duration, Instant, Rate},
    };
    use esp_println::println;
    use heapless::Vec;
    use sdi12_adapter_esp::{
        LevelMapping, RmtLineLevels, RmtSymbol, SemanticLine,
        esp_hal_gpio::{ReleaseMode, gpio_bitbang_bus},
        esp_hal_rmt::{self, encode_recorder_command_pulse_codes},
    };
    use sdi12_bus::LineState;

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const SAMPLE_US: u64 = 100;
    const SAMPLE_WINDOW_US: u64 = 100_000;
    const MAX_EDGES: usize = 128;
    const SYMBOLS: usize = 64;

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
        let prime = [
            PulseCode::new(Level::High, 1, Level::High, 1),
            PulseCode::end_marker(),
        ];
        let tx = tx.transmit(&prime).unwrap().wait().unwrap();
        let output_config = OutputConfig::default().with_drive_strength(DriveStrength::_5mA);
        let mut rx_tap = gpio_bitbang_bus(
            peripherals.GPIO5,
            LevelMapping::ACTIVE_HIGH_MARKING,
            Level::High,
            output_config,
            ReleaseMode::Input { pull: Pull::None },
        );
        let mut symbols = [RmtSymbol::END; SYMBOLS];
        let mut pulses = [PulseCode::end_marker(); SYMBOLS];
        let pulse_count = encode_recorder_command_pulse_codes(
            RmtLineLevels::ACTIVE_HIGH_MARKING,
            b"?!",
            &mut symbols,
            &mut pulses,
        )
        .unwrap();

        println!(
            "ESP32-S3 RMT line probe: tx={} rx_tap={} command=?! pulses={}",
            TX_PIN, RX_TAP_PIN, pulse_count
        );
        println!(
            "expected wiring: {} through 1k to shared node; {} as receive tap; shared 4.7k pull-up to 3V3",
            TX_PIN, RX_TAP_PIN
        );

        let mut tx = Some(tx);
        loop {
            wait_with_countdown("RMT probe transmit", 5);
            let channel = tx.take().unwrap();
            let transaction = channel.transmit(&pulses[..pulse_count]).unwrap();
            sample_line(&mut rx_tap);
            let channel = transaction.wait().unwrap();
            tx = Some(channel);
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

    fn sample_line(
        bus: &mut sdi12_adapter_esp::GpioBus<
            sdi12_adapter_esp::esp_hal_gpio::EspHalLine<'_>,
            sdi12_adapter_esp::esp_hal_gpio::EspHalDelayTimer,
        >,
    ) {
        let start = Instant::now();
        let mut last = bus.line_mut().sample().unwrap();
        let initial = last;
        let mut edges = Vec::<EdgeSample, MAX_EDGES>::new();
        let mut dropped = 0u32;

        while start.elapsed() < Duration::from_micros(SAMPLE_WINDOW_US) {
            let target = Instant::now() + Duration::from_micros(SAMPLE_US);
            while Instant::now() < target {}

            let state = bus.line_mut().sample().unwrap();
            if state != last {
                if edges
                    .push(EdgeSample {
                        elapsed_us: start.elapsed().as_micros() as u64,
                        state,
                    })
                    .is_err()
                {
                    dropped = dropped.wrapping_add(1);
                }
                last = state;
            }
        }

        println!("RMT transaction started; sampled GPIO5 command/response window");
        println!("t=0 us state={}", state_label(initial));
        for (index, edge) in edges.iter().enumerate() {
            println!(
                "edge {}: t={} us state={}",
                index + 1,
                edge.elapsed_us,
                state_label(edge.state)
            );
        }
        println!(
            "RMT probe sample done: changes={} dropped={} final_state={}",
            edges.len(),
            dropped,
            state_label(last)
        );
    }

    #[derive(Clone, Copy)]
    struct EdgeSample {
        elapsed_us: u64,
        state: LineState,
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
