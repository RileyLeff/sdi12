#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        gpio::{DriveMode, DriveStrength, Level, Output, OutputConfig},
        main,
        rmt::{Rmt, TxChannelCreator},
        time::{Duration as EspDuration, Instant, Rate},
        uart::Uart,
    };
    use esp_println::println;
    use heapless::Vec;
    use sdi12_adapter_esp::{
        RmtLineLevels,
        esp_hal_gpio::EspHalDelayTimer,
        esp_hal_rmt::{self, EspRmtTxBus},
        esp_hal_uart::{self, EspUartRxBus},
    };
    use sdi12_bus::{BlockingBus, BusEvent, Duration as BusDuration, FrameMode, MonotonicClock};

    const TX_PIN: &str = "GPIO4";
    const UART_RX_PIN: &str = "GPIO5";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const RMT_SYMBOLS: usize = 512;
    const CAPTURE_EVENTS: usize = 64;
    const CAPTURE_WINDOW: BusDuration = BusDuration::from_micros(150_000);
    const EVENT_READ_TIMEOUT: BusDuration = BusDuration::from_micros(1_000);

    #[derive(Clone, Copy)]
    struct EventSample {
        at: BusDuration,
        event: BusEvent,
    }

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
        let uart_rx = Uart::new(peripherals.UART1, esp_hal_uart::ascii_7e1_config())
            .unwrap()
            .with_rx(peripherals.GPIO5);
        let rx_tap = EspUartRxBus::new(uart_rx, EspHalDelayTimer::default());
        let mut bus = EspRmtTxBus::<_, RMT_SYMBOLS>::try_new_released(
            tx,
            rx_tap,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        )
        .unwrap();
        let mut samples = Vec::<EventSample, CAPTURE_EVENTS>::new();

        println!(
            "ESP32-S3 recorder UART window probe: tx={} uart_rx={} command=?!",
            TX_PIN, UART_RX_PIN
        );
        println!(
            "uses real EspRmtTxBus<EspUartRxBus>: break + mark + ?! + release, then silent UART event capture"
        );

        let mut round: u32 = 0;
        loop {
            round = round.wrapping_add(1);
            wait_with_countdown("UART response-window probe", 5);
            samples.clear();
            match run_probe_round(&mut bus, &mut samples) {
                Ok((command_stop, timeouts)) => {
                    println!(
                        "probe round {}: command_stop={}us captured={} timeouts={}",
                        round,
                        command_stop.as_micros(),
                        samples.len(),
                        timeouts
                    );
                    for (index, sample) in samples.iter().enumerate() {
                        print_event(index, *sample);
                    }
                }
                Err(_error) => println!("probe round {} failed", round),
            }
        }
    }

    fn run_probe_round<B, const N: usize>(
        bus: &mut B,
        samples: &mut Vec<EventSample, N>,
    ) -> Result<(BusDuration, u32), B::Error>
    where
        B: BlockingBus + MonotonicClock,
    {
        bus.send_break()?;
        bus.mark_before_command()?;
        bus.write_all(FrameMode::Ascii7E1, b"?!")?;
        bus.release_line()?;

        let command_stop = bus.now()?;
        let capture_end = command_stop.saturating_add(CAPTURE_WINDOW);
        let mut timeouts = 0u32;
        loop {
            let now = bus.now()?;
            if now >= capture_end || samples.is_full() {
                break;
            }
            let timeout = min_duration(EVENT_READ_TIMEOUT, capture_end.saturating_sub(now));
            let event = bus.read_event(timeout)?;
            let event_time = bus.now()?.saturating_sub(command_stop);
            match event {
                BusEvent::Timeout => timeouts = timeouts.saturating_add(1),
                _ => {
                    let _ = samples.push(EventSample {
                        at: event_time,
                        event,
                    });
                }
            }
        }

        Ok((command_stop, timeouts))
    }

    fn wait_with_countdown(label: &str, seconds: u64) {
        let mut remaining = seconds;
        while remaining > 0 {
            println!("{} in {}s", label, remaining);
            let delay_start = Instant::now();
            while delay_start.elapsed() < EspDuration::from_secs(1) {}
            remaining -= 1;
        }
    }

    fn min_duration(left: BusDuration, right: BusDuration) -> BusDuration {
        if left <= right { left } else { right }
    }

    fn print_event(index: usize, sample: EventSample) {
        match sample.event {
            BusEvent::Byte(byte) => println!(
                "event {} at +{}us: byte 0x{:02x} '{}'",
                index,
                sample.at.as_micros(),
                byte,
                printable(byte)
            ),
            BusEvent::ParityError => {
                println!(
                    "event {} at +{}us: parity error",
                    index,
                    sample.at.as_micros()
                )
            }
            BusEvent::FramingError => println!(
                "event {} at +{}us: framing error",
                index,
                sample.at.as_micros()
            ),
            BusEvent::BusContention => println!(
                "event {} at +{}us: bus contention",
                index,
                sample.at.as_micros()
            ),
            BusEvent::Break(duration) => println!(
                "event {} at +{}us: break {}us",
                index,
                sample.at.as_micros(),
                duration.as_micros()
            ),
            BusEvent::Idle(duration) => println!(
                "event {} at +{}us: idle {}us",
                index,
                sample.at.as_micros(),
                duration.as_micros()
            ),
            BusEvent::Timeout => {}
        }
    }

    const fn printable(byte: u8) -> char {
        if byte >= 0x20 && byte <= 0x7e {
            byte as char
        } else {
            '.'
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
