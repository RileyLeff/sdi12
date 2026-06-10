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
        rmt::{PulseCode, Rmt, TxChannelCreator},
        time::{Duration as EspDuration, Instant, Rate},
        uart::Uart,
    };
    use esp_println::println;
    use sdi12_adapter_esp::{
        RmtLineLevels, RmtSymbol,
        esp_hal_gpio::EspHalDelayTimer,
        esp_hal_rmt::{self, encode_recorder_command_pulse_codes},
        esp_hal_uart::{self, EspUartRxBus},
    };
    use sdi12_bus::{BusEvent, Duration as BusDuration, Flush, ReadByte};

    const TX_PIN: &str = "GPIO4";
    const UART_RX_PIN: &str = "GPIO5";
    const ESP_RMT_TICK_MHZ: u32 = 1;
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

        let uart_rx = Uart::new(peripherals.UART1, esp_hal_uart::ascii_7e1_config())
            .unwrap()
            .with_rx(peripherals.GPIO5);
        let mut rx_tap = EspUartRxBus::new(uart_rx, EspHalDelayTimer::default());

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
            "ESP32-S3 UART RX probe: tx={} uart_rx={} command=?! pulses={}",
            TX_PIN, UART_RX_PIN, pulse_count
        );
        println!(
            "expected wiring: {} through 1k to shared node; {} as receive tap; shared 4.7k pull-up to 3V3",
            TX_PIN, UART_RX_PIN
        );

        let mut tx = Some(tx);
        loop {
            wait_with_countdown("UART RX probe transmit", 5);
            let channel = tx.take().unwrap();
            let transaction = channel.transmit(&pulses[..pulse_count]).unwrap();
            let channel = transaction.wait().unwrap();
            tx = Some(channel);
            println!("RMT command complete; clearing local echo and reading UART events");
            rx_tap.flush().unwrap();
            read_uart_events(&mut rx_tap);
        }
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

    fn read_uart_events(rx_tap: &mut EspUartRxBus<'_, EspHalDelayTimer>) {
        for index in 0..8 {
            match rx_tap.read_event(BusDuration::from_micros(25_000)).unwrap() {
                BusEvent::Byte(byte) => {
                    println!(
                        "uart event {}: byte 0x{:02x} '{}'",
                        index,
                        byte,
                        printable(byte)
                    )
                }
                BusEvent::ParityError => println!("uart event {}: parity error", index),
                BusEvent::FramingError => println!("uart event {}: framing error", index),
                BusEvent::Idle(duration) => {
                    println!("uart event {}: idle {} us", index, duration.as_micros())
                }
                BusEvent::BusContention => println!("uart event {}: bus contention", index),
                BusEvent::Timeout => {
                    println!("uart event {}: timeout", index);
                    break;
                }
                BusEvent::Break(_) => println!("uart event {}: break", index),
            }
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
