#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use embassy_executor::Spawner;
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        interrupt::software::SoftwareInterruptControl,
        rmt::{Rmt, RxChannelCreator},
        time::Rate,
        timer::timg::TimerGroup,
    };
    use esp_println::println;
    use sdi12_adapter_esp::{
        RmtLineLevels,
        esp_hal_rmt::{self, AsyncEspRmtRxBus},
    };
    use sdi12_bus::{AsyncFlush, AsyncReadByte, AsyncSetFrameMode, BusEvent, FrameMode};

    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_RX_CHANNEL: &str = "RMT4";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const RMT_RX_IDLE_TICKS: u16 = esp_hal_rmt::RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS;
    const RMT_RX_THRESHOLD_CODES: u16 = 2;
    const RMT_RX_EVENTS: usize = 256;
    const RMT_RX_RUNS: usize = 64;

    #[esp_rtos::main]
    async fn main(_spawner: Spawner) {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);

        let timg0 = TimerGroup::new(peripherals.TIMG0);
        let software_interrupt = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
        esp_rtos::start(timg0.timer0, software_interrupt.software_interrupt0);

        let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(ESP_RMT_TICK_MHZ))
            .unwrap()
            .into_async();
        let rx = rmt
            .channel4
            .configure_rx(&esp_hal_rmt::rx_streaming_channel_config(
                RMT_RX_IDLE_TICKS,
                RMT_RX_THRESHOLD_CODES,
            ))
            .unwrap()
            .with_pin(peripherals.GPIO5);
        let mut bus = AsyncEspRmtRxBus::<RMT_RX_EVENTS, RMT_RX_RUNS>::new(
            rx,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        );

        bus.set_frame_mode(FrameMode::Ascii7E1).await.unwrap();
        println!(
            "ESP32-S3 async RMT-RX ASCII response probe: rx_tap={} channel={} threshold_codes={} idle_ticks={}",
            RX_TAP_PIN, RMT_RX_CHANNEL, RMT_RX_THRESHOLD_CODES, RMT_RX_IDLE_TICKS
        );
        println!("listen for rmt-response-probe or rmt-ident-response-probe on the shared node");

        loop {
            match read_ascii_line(&mut bus).await {
                Ok(()) => {}
                Err(error) => {
                    println!("async ascii probe error: {:?}", error);
                    print_rmt_trace(&bus);
                    let _ = bus.flush().await;
                }
            }
        }
    }

    async fn read_ascii_line(
        bus: &mut AsyncEspRmtRxBus<'_, RMT_RX_EVENTS, RMT_RX_RUNS>,
    ) -> Result<(), esp_hal_rmt::EspRmtRxBusError> {
        let mut previous = 0u8;
        let mut bytes = 0usize;
        let mut printable = heapless::String::<96>::new();

        for index in 0..96 {
            let timeout = if index == 0 {
                sdi12_bus::Duration::from_millis(5_000)
            } else {
                sdi12_bus::INTER_CHARACTER_RECEIVE_MAX
            };
            match bus.read_event(timeout).await? {
                BusEvent::Byte(byte) => {
                    bytes += 1;
                    push_printable(&mut printable, byte);
                    println!(
                        "async ascii event {}: byte 0x{:02x} '{}'",
                        index,
                        byte,
                        char_for(byte)
                    );
                    if previous == b'\r' && byte == b'\n' {
                        println!(
                            "async ascii line complete: bytes={} crlf=true text={}",
                            bytes,
                            printable.as_str()
                        );
                        return Ok(());
                    }
                    previous = byte;
                }
                BusEvent::Timeout if bytes == 0 => {
                    println!("async ascii line idle timeout");
                    return Ok(());
                }
                BusEvent::Timeout => {
                    println!(
                        "async ascii line incomplete: bytes={} crlf=false text={}",
                        bytes,
                        printable.as_str()
                    );
                    print_rmt_trace(bus);
                    return Ok(());
                }
                event => println!("async ascii event {}: {:?}", index, event),
            }
        }

        println!(
            "async ascii line too long: bytes={} crlf=false text={}",
            bytes,
            printable.as_str()
        );
        print_rmt_trace(bus);
        Ok(())
    }

    fn push_printable(out: &mut heapless::String<96>, byte: u8) {
        let ch = match byte {
            b'\r' => 'R',
            b'\n' => 'N',
            0x20..=0x7e => byte as char,
            _ => '.',
        };
        let _ = out.push(ch);
    }

    const fn char_for(byte: u8) -> char {
        if byte >= 0x20 && byte <= 0x7e {
            byte as char
        } else {
            '.'
        }
    }

    fn print_rmt_trace(rx: &AsyncEspRmtRxBus<'_, RMT_RX_EVENTS, RMT_RX_RUNS>) {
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
}

#[cfg(not(all(target_arch = "xtensa", feature = "esp32s3")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features esp32s3"
    );
}
