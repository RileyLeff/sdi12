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
        rmt::{Rmt, RxChannelCreator, TxChannelCreator},
        time::{Duration, Instant, Rate},
    };
    use esp_println::println;
    use sdi12_adapter_esp::{
        RmtLineLevels,
        esp_hal_gpio::EspHalDelayTimer,
        esp_hal_rmt::{self, EspRmtRxBus, EspRmtTxBus},
    };
    use sdi12_bus::{
        BlockingBus, BusEvent, FrameMode, LineState, ReadByte, ReleaseLine, SendBreak, SetFrameMode,
    };

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const RMT_SYMBOLS: usize = 512;
    const RMT_RX_EVENTS: usize = 256;
    const RMT_RX_RUNS: usize = 64;
    const RMT_RX_IDLE_TICKS: u16 = esp_hal_rmt::RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS;
    const RMT_RX_THRESHOLD_CODES: u16 = 2;
    type ProbeRx<'d> = EspRmtRxBus<'d, EspHalDelayTimer, RMT_RX_EVENTS, RMT_RX_RUNS>;
    type ProbeBus<'d> = EspRmtTxBus<'d, ProbeRx<'d>, RMT_SYMBOLS>;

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
        let rx = rmt
            .channel4
            .configure_rx(&esp_hal_rmt::rx_streaming_channel_config(
                RMT_RX_IDLE_TICKS,
                RMT_RX_THRESHOLD_CODES,
            ))
            .unwrap()
            .with_pin(peripherals.GPIO5);
        let rx_tap = EspRmtRxBus::<_, RMT_RX_EVENTS, RMT_RX_RUNS>::new(
            rx,
            EspHalDelayTimer::default(),
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        );
        let mut bus = EspRmtTxBus::<_, RMT_SYMBOLS>::try_new_released(
            tx,
            rx_tap,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        )
        .unwrap();

        println!(
            "ESP32-S3 RMT-RX recorder event probe: tx={} rx_tap={} threshold_codes={}",
            TX_PIN, RX_TAP_PIN, RMT_RX_THRESHOLD_CODES
        );

        loop {
            wait_millis("send high-volume binary status", 3_000);
            println!("command: 0HB! (fresh break, ASCII status)");
            if let Err(error) = send_command(&mut bus, b"0HB!", true) {
                println!("send failed: {:?}", error);
                continue;
            }
            if read_response_events(&mut bus) {
                wait_millis("send breakless binary data command", 20);
                println!("command: 0DB0! (breakless, binary response)");
                if let Err(error) = send_command(&mut bus, b"0DB0!", false) {
                    println!("binary send failed: {:?}", error);
                    continue;
                }
                read_binary_response_events(&mut bus);
            }
        }
    }

    fn send_command<B>(bus: &mut B, command: &[u8], initial_break: bool) -> Result<(), B::Error>
    where
        B: BlockingBus + SendBreak + ReleaseLine,
    {
        if initial_break {
            bus.send_break()?;
        }
        bus.mark_before_command()?;
        bus.write_all(FrameMode::Ascii7E1, command)?;
        bus.release_line()
    }

    fn read_response_events(bus: &mut ProbeBus<'_>) -> bool {
        let mut previous = 0u8;
        for index in 0..96 {
            let timeout = if index == 0 {
                sdi12_bus::RESPONSE_START_RECEIVE_MAX
            } else {
                sdi12_bus::INTER_CHARACTER_RECEIVE_MAX
            };
            match bus.read_event(timeout) {
                Ok(event) => {
                    print_event(index, event);
                    match event {
                        BusEvent::Byte(byte) if previous == b'\r' && byte == b'\n' => {
                            return true;
                        }
                        BusEvent::Byte(byte) => previous = byte,
                        BusEvent::Timeout => {
                            print_rmt_trace(bus.inner_ref());
                            return false;
                        }
                        _ => {}
                    }
                }
                Err(error) => {
                    println!("event {} error: {:?}", index, error);
                    print_rmt_trace(bus.inner_ref());
                    return false;
                }
            }
        }
        false
    }

    fn read_binary_response_events(bus: &mut ProbeBus<'_>) {
        if let Err(error) = bus.set_frame_mode(FrameMode::Binary8N1) {
            println!("binary frame-mode switch failed: {:?}", error);
            return;
        }
        for index in 0..32 {
            let timeout = if index == 0 {
                sdi12_bus::RESPONSE_START_RECEIVE_MAX
            } else {
                sdi12_bus::INTER_CHARACTER_RECEIVE_MAX
            };
            match bus.read_event(timeout) {
                Ok(event) => {
                    print_event(index, event);
                    if matches!(event, BusEvent::Timeout) {
                        print_rmt_trace(bus.inner_ref());
                        break;
                    }
                }
                Err(error) => {
                    println!("binary event {} error: {:?}", index, error);
                    print_rmt_trace(bus.inner_ref());
                    break;
                }
            }
        }
    }

    fn wait_millis(label: &str, millis: u64) {
        println!("{} in {}ms", label, millis);
        let delay_start = Instant::now();
        while delay_start.elapsed() < Duration::from_millis(millis) {}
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

    fn print_rmt_trace(rx: &ProbeRx<'_>) {
        match rx.debug_initial_mark_required() {
            Some(required) => println!(
                "trace initial mark: required={} us accumulated={} us",
                required.as_micros(),
                rx.debug_initial_mark_accumulated().as_micros()
            ),
            None => println!("trace initial mark: not required"),
        }
        for (index, run) in rx.debug_trace_runs().enumerate() {
            println!(
                "trace run {}: {} {} us",
                index,
                state_label(run.state),
                run.duration.as_micros()
            );
        }
    }

    const fn state_label(state: LineState) -> &'static str {
        match state {
            LineState::Marking => "marking",
            LineState::Spacing => "spacing",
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
