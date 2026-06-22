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
        gpio::{DriveMode, DriveStrength, Level, Output, OutputConfig},
        interrupt::software::SoftwareInterruptControl,
        rmt::{Rmt, RxChannelCreator, TxChannelCreator},
        time::Rate,
        timer::timg::TimerGroup,
    };
    use esp_println::println;
    use heapless::{String, Vec};
    use sdi12_adapter_esp::{
        EspProfile, RmtLineLevels,
        esp_hal_rmt::{self, AsyncEspRmtRxBus, AsyncEspRmtTxBus},
    };
    use sdi12_bringup::{
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeOptions, RecorderSmokeStep,
        RecorderSmokeSummary, SmokeSkipReason, evidence::Counterpart, recorder::AsyncRecorder,
        run_async_recorder_smoke,
    };
    use sdi12_bus::{BusEvent, LineState};
    use sdi12_core::Address;

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_TX_CHANNEL: &str = "RMT0";
    const RMT_RX_CHANNEL: &str = "RMT4";
    const INTERFACE_CIRCUIT: &str =
        "bench interface rev B, async open-drain RMT TX plus async RMT RX tap";
    const BUILD_TAG: &str = "esp32-s3 async rmt-tx async rmt-rx recorder streaming smoke";
    const SMOKE_BUFFER_BYTES: usize = 256;
    const RMT_SYMBOLS: usize = 512;
    const RMT_RX_EVENTS: usize = 256;
    const RMT_RX_RUNS: usize = 64;
    const RMT_RX_IDLE_TICKS: u16 = esp_hal_rmt::RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS;
    const RMT_RX_THRESHOLD_CODES: u16 = 2;
    const ESP_RMT_TICK_MHZ: u32 = 1;

    #[esp_rtos::main]
    async fn main(_spawner: Spawner) {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);

        let timg0 = TimerGroup::new(peripherals.TIMG0);
        let software_interrupt = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
        esp_rtos::start(timg0.timer0, software_interrupt.software_interrupt0);

        let address = Address::zero();
        let options = RecorderSmokeOptions::full(address);
        let profile =
            EspProfile::esp32_s3_wroom1_recorder("GPIO4 TX / GPIO5 RX", "async RMT0 TX / RMT4 RX");
        let recorder_case = profile.recorder_hil_case(
            "esp32-s3 async rmt-tx async rmt-rx recorder",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            options,
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
        let mut observer = PrintlnSmokeObserver;

        let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(ESP_RMT_TICK_MHZ))
            .unwrap()
            .into_async();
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
        let rx_tap = AsyncEspRmtRxBus::<RMT_RX_EVENTS, RMT_RX_RUNS>::new(
            rx,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        );
        let bus = AsyncEspRmtTxBus::<_, RMT_SYMBOLS>::try_new_released(
            tx,
            rx_tap,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        )
        .await
        .unwrap();
        assert_async_recorder_bus(&bus);
        assert_async_responder_bus(&bus);
        let mut recorder = AsyncRecorder::new(bus);

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 async RMT/RMT recorder command sequence: {}",
                command_sequence.as_str()
            );
        }
        println!("{}", BUILD_TAG);
        println!(
            "starting ESP32-S3 async RMT/RMT recorder: tx={} rx_tap={} tx_channel={} rx_channel={} threshold_codes={} attempted_steps={}",
            TX_PIN,
            RX_TAP_PIN,
            RMT_TX_CHANNEL,
            RMT_RX_CHANNEL,
            RMT_RX_THRESHOLD_CODES,
            options.attempted_steps()
        );
        println!(
            "wire {} through 1k to the shared node; wire {} as a receive tap to the same node; bias shared node to 3V3 with 4.7k; common ground; {}",
            TX_PIN, RX_TAP_PIN, INTERFACE_CIRCUIT
        );

        let mut round: u32 = 0;
        loop {
            round = round.wrapping_add(1);
            buffer.clear();
            recorder.bus_mut().inner_mut().debug_reset_rx_stats();
            wait_with_countdown("next ESP32-S3 async RMT/RMT recorder smoke", 5).await;
            println!("ESP32-S3 async RMT/RMT recorder smoke round {}", round);
            match run_async_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer).await
            {
                Ok(summary) => log_summary("passed", summary),
                Err(error) => {
                    println!("ESP32-S3 async RMT/RMT recorder smoke failed: {:?}", error);
                    print_rmt_trace(recorder.bus_mut().inner_ref());
                }
            }
        }
    }

    async fn wait_with_countdown(label: &str, seconds: u64) {
        let mut remaining = seconds;
        while remaining > 0 {
            println!("{} in {}s", label, remaining);
            embassy_time::Timer::after_secs(1).await;
            remaining -= 1;
        }
    }

    fn log_summary(status: &str, summary: RecorderSmokeSummary) {
        println!(
            "ESP32-S3 async RMT/RMT recorder smoke {}: attempted={} succeeded={} skipped={}",
            status, summary.attempted, summary.succeeded, summary.skipped
        );
    }

    fn assert_async_recorder_bus<B: sdi12_bus::AsyncRecorderBus>(_bus: &B) {}

    fn assert_async_responder_bus<B>(_bus: &B)
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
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
        for (index, event) in rx.debug_trace_events().enumerate() {
            print_event("trace event", index, *event);
        }
    }

    const fn state_label(state: LineState) -> &'static str {
        match state {
            LineState::Marking => "marking",
            LineState::Spacing => "spacing",
        }
    }

    fn print_event(prefix: &'static str, index: usize, event: BusEvent) {
        match event {
            BusEvent::Byte(byte) => {
                println!(
                    "{} {}: byte 0x{:02x} '{}'",
                    prefix,
                    index,
                    byte,
                    printable(byte)
                );
            }
            BusEvent::Break(duration) => {
                println!("{} {}: break {} us", prefix, index, duration.as_micros());
            }
            BusEvent::Idle(duration) => {
                println!("{} {}: idle {} us", prefix, index, duration.as_micros());
            }
            BusEvent::ParityError => println!("{} {}: parity error", prefix, index),
            BusEvent::FramingError => println!("{} {}: framing error", prefix, index),
            BusEvent::BusContention => println!("{} {}: bus contention", prefix, index),
            BusEvent::Timeout => println!("{} {}: timeout", prefix, index),
        }
    }

    const fn printable(byte: u8) -> char {
        if byte >= 0x20 && byte <= 0x7e {
            byte as char
        } else {
            '.'
        }
    }

    struct PrintlnSmokeObserver;

    impl sdi12_bringup::RecorderSmokeObserver for PrintlnSmokeObserver {
        fn step_started(&mut self, step: RecorderSmokeStep) {
            println!("smoke step started: {}", step.label());
        }

        fn step_skipped(&mut self, step: RecorderSmokeStep, reason: SmokeSkipReason) {
            let _ = reason;
            println!("smoke step skipped: {}", step.label());
        }

        fn address_query(&mut self, actual: Address) {
            println!("address query response: {}", actual.as_byte());
        }

        fn acknowledged(&mut self, address: Address) {
            println!("acknowledged address: {}", address.as_byte());
        }

        fn measurement_status(
            &mut self,
            kind: sdi12_core::MeasurementKind,
            status: &sdi12_core::MeasurementStatus,
        ) {
            println!(
                "measurement status kind={:?} address={} seconds={} count={}",
                kind,
                status.address.as_byte(),
                status.seconds,
                status.count
            );
        }

        fn ascii_collection<const N: usize>(
            &mut self,
            kind: sdi12_core::MeasurementKind,
            data: &sdi12_bringup::recorder::CollectedData<N>,
        ) {
            println!(
                "ascii collection kind={:?} values={} fragments={}",
                kind,
                data.values.len(),
                data.fragments
            );
        }

        fn binary_collection<const N: usize>(
            &mut self,
            data: &sdi12_bringup::recorder::CollectedBinaryData<N>,
        ) {
            println!(
                "binary collection values={} packets={} data_type={:?}",
                data.values.len(),
                data.packets,
                data.data_type
            );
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
