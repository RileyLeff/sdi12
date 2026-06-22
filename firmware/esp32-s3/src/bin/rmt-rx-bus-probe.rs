#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        main,
        rmt::{Rmt, RxChannelCreator},
        time::Rate,
    };
    use esp_println::println;
    use heapless::Vec;
    use sdi12_adapter_esp::{
        RmtLineLevels,
        esp_hal_gpio::EspHalDelayTimer,
        esp_hal_rmt::{self, EspRmtRxBus},
    };
    use sdi12_bus::{BusEvent, Flush, FrameMode, ReadByte, SetFrameMode};
    use sdi12_core::{Address, BinaryValue};

    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_RX_CHANNEL: &str = "RMT4";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const RMT_RX_IDLE_TICKS: u16 = esp_hal_rmt::RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS;
    const RMT_RX_THRESHOLD_CODES: u16 = 2;
    const RMT_RX_EVENTS: usize = 256;
    const RMT_RX_RUNS: usize = 64;
    const EXPECTED_BYTES: usize = 32;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(ESP_RMT_TICK_MHZ)).unwrap();
        let rx = rmt
            .channel4
            .configure_rx(&esp_hal_rmt::rx_streaming_channel_config(
                RMT_RX_IDLE_TICKS,
                RMT_RX_THRESHOLD_CODES,
            ))
            .unwrap()
            .with_pin(peripherals.GPIO5);
        let mut bus = EspRmtRxBus::<_, RMT_RX_EVENTS, RMT_RX_RUNS>::new(
            rx,
            EspHalDelayTimer::default(),
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        );

        bus.set_frame_mode(FrameMode::Binary8N1).unwrap();
        let mut expected = Vec::<u8, EXPECTED_BYTES>::new();
        sdi12_core::write_binary_values_packet(
            Address::zero(),
            &[BinaryValue::I16(-1), BinaryValue::I16(1)],
            &mut expected,
        )
        .unwrap();
        println!(
            "ESP32-S3 RMT-RX bus probe: rx_tap={} channel={} threshold_codes={} idle_ticks={}",
            RX_TAP_PIN, RMT_RX_CHANNEL, RMT_RX_THRESHOLD_CODES, RMT_RX_IDLE_TICKS
        );
        println!(
            "listen for rmt-binary-response-probe sending Binary8N1 packets; expected bytes={}",
            expected.len()
        );

        loop {
            match read_binary_packet(&mut bus, expected.as_slice()) {
                Ok(()) => {}
                Err(error) => {
                    println!("rmt-rx bus probe error: {:?}", error);
                    print_rmt_trace(&bus);
                    let _ = bus.flush();
                }
            }
        }
    }

    fn read_binary_packet(
        bus: &mut EspRmtRxBus<'_, EspHalDelayTimer, RMT_RX_EVENTS, RMT_RX_RUNS>,
        expected: &[u8],
    ) -> Result<(), esp_hal_rmt::EspRmtRxBusError> {
        let mut bytes = Vec::<u8, EXPECTED_BYTES>::new();

        for index in 0..EXPECTED_BYTES {
            let timeout = if index == 0 {
                sdi12_bus::Duration::from_millis(5_000)
            } else {
                sdi12_bus::INTER_CHARACTER_RECEIVE_MAX
            };
            match bus.read_event(timeout)? {
                BusEvent::Byte(byte) => {
                    let _ = bytes.push(byte);
                    println!(
                        "binary event {}: byte 0x{:02x} '{}'",
                        index,
                        byte,
                        printable(byte)
                    );
                    if bytes.len() == expected.len() {
                        let matches_expected = bytes.as_slice() == expected;
                        println!(
                            "binary packet complete: bytes={} expected={} matches={}",
                            bytes.len(),
                            expected.len(),
                            matches_expected
                        );
                        if !matches_expected {
                            print_rmt_trace(bus);
                        }
                        return Ok(());
                    }
                }
                BusEvent::Timeout if bytes.is_empty() => {
                    println!("binary packet idle timeout");
                    return Ok(());
                }
                BusEvent::Timeout => {
                    println!(
                        "binary packet incomplete: bytes={} expected={}",
                        bytes.len(),
                        expected.len()
                    );
                    print_rmt_trace(bus);
                    return Ok(());
                }
                event => print_event(event),
            }
        }

        println!(
            "binary packet too long or capacity exhausted: bytes={} expected={}",
            bytes.len(),
            expected.len()
        );
        print_rmt_trace(bus);
        Ok(())
    }

    fn print_event(event: BusEvent) {
        match event {
            BusEvent::Byte(byte) => println!("event: byte 0x{:02x} '{}'", byte, printable(byte)),
            BusEvent::Break(duration) => println!("event: break {} us", duration.as_micros()),
            BusEvent::Idle(duration) => println!("event: idle {} us", duration.as_micros()),
            BusEvent::ParityError => println!("event: parity error"),
            BusEvent::FramingError => println!("event: framing error"),
            BusEvent::BusContention => println!("event: bus contention"),
            BusEvent::Timeout => println!("event: timeout"),
        }
    }

    fn print_rmt_trace(rx: &EspRmtRxBus<'_, EspHalDelayTimer, RMT_RX_EVENTS, RMT_RX_RUNS>) {
        println!("trace rx stats: {:?}", rx.debug_rx_stats());
        println!(
            "trace current capture: {:?}",
            rx.debug_current_capture_stats()
        );
        println!(
            "trace last completed capture: {:?}",
            rx.debug_last_completed_capture_stats()
        );
        println!(
            "trace last timeout capture: {:?}",
            rx.debug_last_timeout_capture_stats()
        );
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
