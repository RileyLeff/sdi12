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
        time::Rate,
    };
    use esp_println::println;
    use heapless::Vec;
    use sdi12_adapter_esp::{
        LevelMapping, RmtLineLevels,
        esp_hal_gpio::{ReleaseMode, gpio_bitbang_bus},
        esp_hal_rmt::{self, EspRmtTxBus},
    };
    use sdi12_bus::{
        BlockingBus, BusEvent, DetectBreak, DetectIdle, Duration as BusDuration, FrameMode,
        MonotonicClock, SENSOR_WAKE_MAX,
    };

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_TX_CHANNEL: &str = "RMT0";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const RMT_SYMBOLS: usize = 512;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);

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
        rx_tap.set_poll_interval(BusDuration::from_micros(sdi12_bus::BIT_TIME_US / 16));
        let mut bus = EspRmtTxBus::<_, RMT_SYMBOLS>::try_new_released(
            tx,
            rx_tap,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        )
        .unwrap();

        println!(
            "ESP32-S3 manual RMT sensor probe: tx={} rx_tap={} channel={}",
            TX_PIN, RX_TAP_PIN, RMT_TX_CHANNEL
        );
        println!("responds to ?! with 0CRLF using the same EspRmtTxBus as sensor-rmt-tx");

        loop {
            if let Err(error) = serve_once(&mut bus) {
                let _ = error;
                println!("manual sensor probe serve failed");
            }
        }
    }

    fn serve_once<B>(bus: &mut B) -> Result<(), B::Error>
    where
        B: BlockingBus + DetectBreak + DetectIdle + MonotonicClock,
    {
        let Some(break_duration) = bus.wait_for_break(SENSOR_WAKE_MAX)? else {
            return Ok(());
        };
        let break_seen = bus.now()?;
        if break_duration < sdi12_bus::BREAK_RECOGNIZE_MIN {
            println!(
                "manual probe ignored short break {} us",
                break_duration.as_micros()
            );
            return Ok(());
        }

        let Some(mark_duration) = bus.wait_for_idle(sdi12_bus::MARK_BEFORE_COMMAND)? else {
            println!("manual probe missing mark after break");
            return Ok(());
        };
        let mark_seen = bus.now()?;

        bus.set_frame_mode(FrameMode::Ascii7E1)?;
        let mut command = Vec::<u8, 16>::new();
        let mut timeout = SENSOR_WAKE_MAX.saturating_sub(mark_duration);
        loop {
            match bus.read_event(timeout)? {
                BusEvent::Byte(byte) => {
                    let _ = command.push(byte);
                    if byte == b'!' {
                        break;
                    }
                    timeout = sdi12_bus::INTER_CHARACTER_MAX;
                }
                BusEvent::Timeout | BusEvent::Idle(_) => {
                    println!("manual probe command timeout after {} bytes", command.len());
                    return Ok(());
                }
                BusEvent::ParityError => {
                    println!("manual probe parity error");
                    return Ok(());
                }
                BusEvent::FramingError => {
                    println!("manual probe framing error");
                    return Ok(());
                }
                BusEvent::BusContention | BusEvent::Break(_) => {
                    println!("manual probe invalid command event");
                    return Ok(());
                }
            }
        }
        let command_done = bus.now()?;

        if command.as_slice() == b"?!" {
            bus.mark_before_response()?;
            let mark_done = bus.now()?;
            bus.write_all(FrameMode::Ascii7E1, b"0\r\n")?;
            let write_done = bus.now()?;
            bus.release_line()?;
            let release_done = bus.now()?;
            println!(
                "manual probe responded: break_us={} mark_us={} break_seen={} mark_seen={} command_done={} mark_done={} write_done={} release_done={}",
                break_duration.as_micros(),
                mark_duration.as_micros(),
                break_seen.as_micros(),
                mark_seen.as_micros(),
                command_done.as_micros(),
                mark_done.as_micros(),
                write_done.as_micros(),
                release_done.as_micros()
            );
        } else {
            println!("manual probe ignored command len={}", command.len());
        }

        Ok(())
    }
}

#[cfg(not(all(target_arch = "xtensa", feature = "esp32s3")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features esp32s3"
    );
}
