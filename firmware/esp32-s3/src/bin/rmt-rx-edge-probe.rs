#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        gpio::Level,
        main,
        rmt::{PulseCode, Rmt, RxChannelConfig, RxChannelCreator},
        time::{Duration as EspDuration, Instant, Rate},
    };
    use esp_println::println;
    use sdi12_adapter_esp::{
        EdgeDecoder, RmtHalfPulse, RmtLevel, RmtLineLevels, edge_run_from_rmt_half, esp_hal_rmt,
        feed_rmt_half_to_edge_decoder, finish_rmt_rx_capture,
    };
    use sdi12_bus::{BusEvent, FrameMode, LineState};

    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_RX_CHANNEL: &str = "RMT4";
    const ESP_RMT_TICK_MHZ: u32 = 1;
    const RMT_TICK_US: u64 = 1;
    const RMT_RX_IDLE_TICKS: u16 = esp_hal_rmt::RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS;
    const RMT_RX_FILTER_TICKS: u8 = 4;
    const RMT_RX_MEM_BLOCKS: u8 = 4;
    const CAPTURE_CODES: usize = 256;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(ESP_RMT_TICK_MHZ)).unwrap();
        let rx_config = RxChannelConfig::default()
            .with_clk_divider(1)
            .with_filter_threshold(RMT_RX_FILTER_TICKS)
            .with_idle_threshold(RMT_RX_IDLE_TICKS)
            .with_memsize(RMT_RX_MEM_BLOCKS);
        let mut rx = rmt
            .channel4
            .configure_rx(&rx_config)
            .unwrap()
            .with_pin(peripherals.GPIO5);
        let mut capture = [PulseCode::end_marker(); CAPTURE_CODES];

        println!(
            "ESP32-S3 RMT-RX edge probe: rx_tap={} channel={} tick={}us idle_threshold={}us filter={}us",
            RX_TAP_PIN, RMT_RX_CHANNEL, RMT_TICK_US, RMT_RX_IDLE_TICKS, RMT_RX_FILTER_TICKS
        );
        println!("RMT RX memory blocks={}", RMT_RX_MEM_BLOCKS);
        println!(
            "expected wiring: {} as high-impedance receive tap on the shared node; shared node biased marking/high",
            RX_TAP_PIN
        );
        println!(
            "use a transmitting counterpart such as recorder-rmt-tx, sensor-rmt-tx, or rmt-response-probe"
        );

        loop {
            wait_with_countdown("RMT RX capture arm", 3);
            for code in capture.iter_mut() {
                code.reset();
            }

            let transaction = match rx.receive(&mut capture) {
                Ok(transaction) => transaction,
                Err((error, channel)) => {
                    rx = channel;
                    println!("RMT RX arm failed: {:?}", error);
                    continue;
                }
            };
            match transaction.wait() {
                Ok((count, channel)) => {
                    rx = channel;
                    println!("RMT RX capture complete: pulse_codes={}", count);
                    print_raw_capture(&capture, count);
                    print_slots_after_count(&capture, count);
                    decode_capture(FrameMode::Ascii7E1, "ascii-7e1", &capture, count);
                    decode_capture(FrameMode::Binary8N1, "binary-8n1", &capture, count);
                }
                Err((error, channel)) => {
                    rx = channel;
                    println!("RMT RX capture failed: {:?}", error);
                }
            }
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

    fn print_raw_capture(capture: &[PulseCode], count: usize) {
        let mut half_index = 0usize;
        for code in capture.iter().take(count) {
            if code.length1() == 0 {
                break;
            }
            print_half(half_index, code.level1(), code.length1());
            half_index += 1;

            if code.length2() == 0 {
                break;
            }
            print_half(half_index, code.level2(), code.length2());
            half_index += 1;
        }
        println!("RMT RX raw halves={}", half_index);
    }

    fn print_slots_after_count(capture: &[PulseCode], count: usize) {
        let start = count.saturating_sub(2);
        let end = capture.len().min(count.saturating_add(8));
        println!(
            "RMT RX slot window around returned count: start={} end={} count={}",
            start, end, count
        );
        for (index, code) in capture.iter().enumerate().take(end).skip(start) {
            println!(
                "slot {}{}: raw=0x{:08x} l1={} len1={} l2={} len2={}",
                index,
                if index == count { " <- count" } else { "" },
                u32::from(*code),
                level_label(code.level1()),
                code.length1(),
                level_label(code.level2()),
                code.length2()
            );
        }
    }

    fn print_half(index: usize, level: Level, ticks: u16) {
        let half = RmtHalfPulse::new(rmt_level(level), ticks);
        let run = edge_run_from_rmt_half(RmtLineLevels::ACTIVE_HIGH_MARKING, half, RMT_TICK_US);
        println!(
            "raw half {}: level={} state={} duration_us={}",
            index,
            level_label(level),
            state_label(run.state),
            run.duration.as_micros()
        );
    }

    fn decode_capture(mode: FrameMode, label: &str, capture: &[PulseCode], count: usize) {
        let mut decoder = EdgeDecoder::with_initial_state(mode, LineState::Marking);
        let mut event_index = 0usize;
        let mut half_count = 0usize;
        let mut emit = |event| {
            print_event(label, event_index, event);
            event_index += 1;
            Ok::<(), ()>(())
        };

        for code in capture.iter().take(count) {
            if code.length1() == 0 {
                break;
            }
            let half = RmtHalfPulse::new(rmt_level(code.level1()), code.length1());
            if let Err(error) = feed_rmt_half_to_edge_decoder(
                &mut decoder,
                RmtLineLevels::ACTIVE_HIGH_MARKING,
                half,
                RMT_TICK_US,
                &mut emit,
            ) {
                println!(
                    "{} decode error after half {}: {:?}",
                    label, half_count, error
                );
                return;
            }
            half_count += 1;

            if code.length2() == 0 {
                break;
            }
            let half = RmtHalfPulse::new(rmt_level(code.level2()), code.length2());
            if let Err(error) = feed_rmt_half_to_edge_decoder(
                &mut decoder,
                RmtLineLevels::ACTIVE_HIGH_MARKING,
                half,
                RMT_TICK_US,
                &mut emit,
            ) {
                println!(
                    "{} decode error after half {}: {:?}",
                    label, half_count, error
                );
                return;
            }
            half_count += 1;
        }

        if let Err(error) = finish_rmt_rx_capture(
            &mut decoder,
            sdi12_bus::Duration::from_micros(RMT_RX_IDLE_TICKS as u64 * RMT_TICK_US),
            &mut emit,
        ) {
            println!("{} decode poll error: {:?}", label, error);
        }
        println!(
            "{} decode done: halves={} events={}",
            label, half_count, event_index
        );
    }

    fn print_event(label: &str, index: usize, event: BusEvent) {
        match event {
            BusEvent::Break(duration) => {
                println!(
                    "{} event {}: break {} us",
                    label,
                    index,
                    duration.as_micros()
                )
            }
            BusEvent::Byte(byte) => println!(
                "{} event {}: byte 0x{:02x} '{}'",
                label,
                index,
                byte,
                printable(byte)
            ),
            BusEvent::Idle(duration) => {
                println!(
                    "{} event {}: idle {} us",
                    label,
                    index,
                    duration.as_micros()
                )
            }
            BusEvent::ParityError => println!("{} event {}: parity error", label, index),
            BusEvent::FramingError => println!("{} event {}: framing error", label, index),
            BusEvent::BusContention => println!("{} event {}: bus contention", label, index),
            BusEvent::Timeout => println!("{} event {}: timeout", label, index),
        }
    }

    const fn rmt_level(level: Level) -> RmtLevel {
        match level {
            Level::Low => RmtLevel::Low,
            Level::High => RmtLevel::High,
        }
    }

    const fn level_label(level: Level) -> &'static str {
        match level {
            Level::Low => "low",
            Level::High => "high",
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
