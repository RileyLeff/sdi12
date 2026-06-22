#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{clock::CpuClock, main, uart::Uart};
    use esp_println::println;
    use sdi12_adapter_esp::{
        esp_hal_gpio::EspHalDelayTimer,
        esp_hal_uart::{self, EspUartRxBus},
    };
    use sdi12_bus::{BusEvent, Duration as BusDuration, Flush, ReadByte};

    const UART_RX_PIN: &str = "GPIO5";
    const MAX_EVENTS: usize = 40;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let uart = Uart::new(peripherals.UART1, esp_hal_uart::ascii_7e1_config())
            .unwrap()
            .with_rx(peripherals.GPIO5);
        let mut rx_tap = EspUartRxBus::new(uart, EspHalDelayTimer::default());

        println!(
            "ESP32-S3 UART listen probe: uart_rx={} frame=1200 7E1",
            UART_RX_PIN
        );
        println!("pair with rmt-response-probe or rmt-ident-response-probe");

        loop {
            rx_tap.flush().unwrap();
            println!("UART listen window start");
            for index in 0..MAX_EVENTS {
                match rx_tap
                    .read_event(BusDuration::from_micros(250_000))
                    .unwrap()
                {
                    BusEvent::Byte(byte) => println!(
                        "uart listen event {}: byte 0x{:02x} '{}'",
                        index,
                        byte,
                        printable(byte)
                    ),
                    BusEvent::ParityError => println!("uart listen event {}: parity error", index),
                    BusEvent::FramingError => {
                        println!("uart listen event {}: framing error", index)
                    }
                    BusEvent::Idle(duration) => println!(
                        "uart listen event {}: idle {} us",
                        index,
                        duration.as_micros()
                    ),
                    BusEvent::BusContention => {
                        println!("uart listen event {}: bus contention", index)
                    }
                    BusEvent::Break(_) => println!("uart listen event {}: break", index),
                    BusEvent::Timeout => {
                        println!("uart listen event {}: timeout", index);
                        break;
                    }
                }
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
