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
        time::{Duration as EspDuration, Instant, Rate},
    };
    use esp_println::println;
    use sdi12_adapter_esp::{
        RmtLineLevels,
        esp_hal_gpio::EspHalDelayTimer,
        esp_hal_rmt::{self, EspRmtRxBus},
    };
    use sdi12_bus::{BusEvent, DetectBreak, DetectIdle, Flush, ReadByte};

    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_RX_CHANNEL: &str = "RMT4";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const RMT_RX_EVENTS: usize = 256;
    const RMT_RX_RUNS: usize = 64;
    const RMT_RX_IDLE_TICKS: u16 = esp_hal_rmt::RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS;
    const RMT_RX_THRESHOLD_CODES: u16 = 2;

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

        println!(
            "ESP32-S3 RMT-RX command probe: rx_tap={} channel={} capture_idle={}us terminal_idle={}us threshold_codes={}",
            RX_TAP_PIN,
            RMT_RX_CHANNEL,
            RMT_RX_IDLE_TICKS,
            bus.terminal_idle().as_micros(),
            RMT_RX_THRESHOLD_CODES
        );
        println!(
            "wire recorder TX to the shared node and {} as receive tap; this probe does not respond",
            RX_TAP_PIN
        );

        loop {
            wait_with_countdown("arm RMT-RX command probe", 3);
            match bus.wait_for_break(sdi12_bus::Duration::from_millis(10_000)) {
                Ok(Some(duration)) => println!("break: {} us", duration.as_micros()),
                Ok(None) => {
                    println!("break: timeout");
                    continue;
                }
                Err(error) => {
                    println!("break error: {:?}", error);
                    let _ = bus.flush();
                    continue;
                }
            }

            match bus.wait_for_idle(sdi12_bus::MARK_BEFORE_COMMAND) {
                Ok(Some(duration)) => println!("mark: {} us", duration.as_micros()),
                Ok(None) => {
                    println!("mark: timeout");
                    let _ = bus.flush();
                    continue;
                }
                Err(error) => {
                    println!("mark error: {:?}", error);
                    let _ = bus.flush();
                    continue;
                }
            }

            for index in 0..6 {
                let timeout = if index == 0 {
                    sdi12_bus::SENSOR_WAKE_MAX
                } else {
                    sdi12_bus::INTER_CHARACTER_RECEIVE_MAX
                };
                match bus.read_event(timeout) {
                    Ok(event) => print_event(index, event),
                    Err(error) => println!("event {} error: {:?}", index, error),
                }
            }
            let _ = bus.flush();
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

    fn print_event(index: usize, event: BusEvent) {
        match event {
            BusEvent::Byte(byte) => {
                println!("event {}: byte 0x{:02x} '{}'", index, byte, printable(byte))
            }
            BusEvent::Break(duration) => {
                println!("event {}: break {} us", index, duration.as_micros())
            }
            BusEvent::Idle(duration) => {
                println!("event {}: idle {} us", index, duration.as_micros())
            }
            BusEvent::ParityError => println!("event {}: parity error", index),
            BusEvent::FramingError => println!("event {}: framing error", index),
            BusEvent::BusContention => println!("event {}: bus contention", index),
            BusEvent::Timeout => println!("event {}: timeout", index),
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
