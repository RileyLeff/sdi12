#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use core::convert::Infallible;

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
        BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, BringupDemoSensor,
        evidence::Counterpart,
        sensor::{
            BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts, MeasurementPlan,
            Responder, ResponseAction, SensorHandler, ServeOutcome,
        },
    };
    use sdi12_bus::{BusEvent, LineState};
    use sdi12_core::{Address, AsciiValue, MeasurementKind};

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_TX_CHANNEL: &str = "RMT0";
    const RMT_RX_CHANNEL: &str = "RMT4";
    const INTERFACE_CIRCUIT: &str =
        "bench interface rev B, async open-drain RMT TX plus async RMT RX tap";
    const COMMAND_BUFFER_BYTES: usize = 16;
    const ASCII_RESPONSE_BYTES: usize = 128;
    const BINARY_RESPONSE_BYTES: usize = 128;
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
        let profile =
            EspProfile::esp32_s3_wroom1_sensor("GPIO4 TX / GPIO5 RX", "async RMT0 TX / RMT4 RX");
        let sensor_case = profile.demo_sensor_hil_case(
            "esp32-s3 async rmt-tx async rmt-rx demo sensor",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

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
        let mut bus = AsyncEspRmtTxBus::<_, RMT_SYMBOLS>::try_new_released(
            tx,
            rx_tap,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        )
        .await
        .unwrap();
        assert_async_responder_bus(&bus);

        let sensor = CountingDemoSensor::new(address);
        let mut responder = Responder::new(sensor);

        if sensor_case
            .write_demo_command_sequence(address, &mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 async RMT/RMT demo sensor command sequence: {}",
                command_sequence.as_str()
            );
        }
        println!(
            "starting ESP32-S3 async RMT/RMT demo sensor: tx={} rx_tap={} tx_channel={} rx_channel={} threshold_codes={}",
            TX_PIN, RX_TAP_PIN, RMT_TX_CHANNEL, RMT_RX_CHANNEL, RMT_RX_THRESHOLD_CODES
        );
        println!(
            "wire {} through 1k to the shared node; wire {} as a receive tap to the same node; bias shared node to 3V3 with 4.7k; common ground; {}",
            TX_PIN, RX_TAP_PIN, INTERFACE_CIRCUIT
        );

        loop {
            match responder
                .serve_one_with_awake_window_async::<
                    _,
                    COMMAND_BUFFER_BYTES,
                    ASCII_RESPONSE_BYTES,
                    BINARY_RESPONSE_BYTES,
                >(&mut bus)
                .await
            {
                Ok(outcome) => {
                    let counters = responder.handler_mut().take_counters();
                    log_outcome("async rmt-rx sensor", outcome);
                    log_counters("async rmt-rx sensor", counters);
                    if should_print_trace(outcome, counters) {
                        print_rmt_trace(bus.inner_ref());
                    }
                }
                Err(error) => println!("ESP32-S3 async RMT/RMT sensor serve failed: {:?}", error),
            }
        }
    }

    #[derive(Clone, Copy, Default)]
    struct SensorCounters {
        identify_measurement: u16,
        start_measurement: u16,
        measurement_ready: u16,
        read_ascii_data: u16,
        read_all_ascii_data: u16,
        read_binary_data: u16,
        high_binary_starts: u16,
        high_binary_reads: u16,
        metadata: u16,
    }

    struct CountingDemoSensor {
        inner: BringupDemoSensor,
        counters: SensorCounters,
    }

    impl CountingDemoSensor {
        const fn new(address: Address) -> Self {
            Self {
                inner: BringupDemoSensor::new(address),
                counters: SensorCounters {
                    identify_measurement: 0,
                    start_measurement: 0,
                    measurement_ready: 0,
                    read_ascii_data: 0,
                    read_all_ascii_data: 0,
                    read_binary_data: 0,
                    high_binary_starts: 0,
                    high_binary_reads: 0,
                    metadata: 0,
                },
            }
        }

        fn take_counters(&mut self) -> SensorCounters {
            let counters = self.counters;
            self.counters = SensorCounters::default();
            counters
        }
    }

    impl SensorHandler for CountingDemoSensor {
        type Error = Infallible;

        fn address(&self) -> Address {
            self.inner.address()
        }

        fn set_address(&mut self, new_address: Address) -> Result<Address, Self::Error> {
            self.inner.set_address(new_address)
        }

        fn identification(&self) -> IdentificationParts<'_> {
            self.inner.identification()
        }

        fn identify_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> Result<MeasurementPlan, Self::Error> {
            self.counters.identify_measurement =
                self.counters.identify_measurement.saturating_add(1);
            self.inner.identify_measurement(kind)
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> Result<MeasurementPlan, Self::Error> {
            self.counters.start_measurement = self.counters.start_measurement.saturating_add(1);
            if matches!(kind, MeasurementKind::HighVolumeBinary) {
                self.counters.high_binary_starts =
                    self.counters.high_binary_starts.saturating_add(1);
            }
            self.inner.start_measurement(kind)
        }

        fn measurement_ready(&mut self, kind: MeasurementKind) -> Result<bool, Self::Error> {
            self.counters.measurement_ready = self.counters.measurement_ready.saturating_add(1);
            self.inner.measurement_ready(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> Result<(), Self::Error> {
            self.counters.read_ascii_data = self.counters.read_ascii_data.saturating_add(1);
            self.inner.read_ascii_data(request, out)
        }

        fn read_all_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> Result<bool, Self::Error> {
            self.counters.read_all_ascii_data = self.counters.read_all_ascii_data.saturating_add(1);
            self.inner.read_all_ascii_data(request, out)
        }

        fn read_binary_data<const N: usize>(
            &mut self,
            request: BinaryDataRequest,
            out: &mut Vec<u8, N>,
        ) -> Result<BinaryDataInfo, Self::Error> {
            self.counters.read_binary_data = self.counters.read_binary_data.saturating_add(1);
            if matches!(request.kind, Some(MeasurementKind::HighVolumeBinary)) {
                self.counters.high_binary_reads = self.counters.high_binary_reads.saturating_add(1);
            }
            self.inner.read_binary_data(request, out)
        }

        fn metadata_fields<'a, const N: usize>(
            &'a mut self,
            kind: MeasurementKind,
            parameter: u16,
            out: &mut Vec<&'a str, N>,
        ) -> Result<(), Self::Error> {
            self.counters.metadata = self.counters.metadata.saturating_add(1);
            self.inner.metadata_fields(kind, parameter, out)
        }
    }

    fn assert_async_responder_bus<B>(_bus: &B)
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
    }

    fn should_print_trace(outcome: ServeOutcome, counters: SensorCounters) -> bool {
        if counters.high_binary_starts > 0 && counters.high_binary_reads == 0 {
            return true;
        }
        !matches!(
            outcome,
            ServeOutcome::NoBreak
                | ServeOutcome::LowPowerIdle { .. }
                | ServeOutcome::Responded { .. }
        )
    }

    fn log_counters(prefix: &'static str, counters: SensorCounters) {
        if counters.identify_measurement
            | counters.start_measurement
            | counters.measurement_ready
            | counters.read_ascii_data
            | counters.read_all_ascii_data
            | counters.read_binary_data
            | counters.high_binary_starts
            | counters.high_binary_reads
            | counters.metadata
            == 0
        {
            return;
        }
        println!(
            "{}: counters identify={} start={} ready={} ascii={} all_ascii={} binary={} hb_start={} hb_read={} metadata={}",
            prefix,
            counters.identify_measurement,
            counters.start_measurement,
            counters.measurement_ready,
            counters.read_ascii_data,
            counters.read_all_ascii_data,
            counters.read_binary_data,
            counters.high_binary_starts,
            counters.high_binary_reads,
            counters.metadata
        );
    }

    fn log_outcome(prefix: &'static str, outcome: ServeOutcome) {
        match outcome {
            ServeOutcome::NoBreak => {}
            ServeOutcome::IgnoredBreak { duration } => {
                println!(
                    "{}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                );
            }
            ServeOutcome::MissingMark { duration: Some(d) } => {
                println!("{}: missing mark, saw {} us", prefix, d.as_micros());
            }
            ServeOutcome::MissingMark { duration: None } => println!("{}: missing mark", prefix),
            ServeOutcome::NoCommand => println!("{}: no command", prefix),
            ServeOutcome::CommandTimeout => println!("{}: command timeout", prefix),
            ServeOutcome::InvalidCommand(error) => {
                println!("{}: invalid command {:?}", prefix, error)
            }
            ServeOutcome::IgnoredCommand => println!("{}: ignored command", prefix),
            ServeOutcome::AddressChangeQuiet { until } => {
                println!(
                    "{}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                );
            }
            ServeOutcome::LowPowerIdle { duration } => {
                println!("{}: low-power idle {} us", prefix, duration.as_micros());
            }
            ServeOutcome::Responded { action } => log_response_action(prefix, action),
        }
    }

    fn log_response_action(prefix: &'static str, action: ResponseAction) {
        match action {
            ResponseAction::Ignored => println!("{}: no response for command", prefix),
            ResponseAction::Responded => println!("{}: responded", prefix),
            ResponseAction::MeasurementStarted {
                service_request_required,
            } => println!(
                "{}: measurement started, service_request_required={}",
                prefix, service_request_required
            ),
            ResponseAction::AddressChanged { quiet_period } => {
                if let Some(period) = quiet_period {
                    println!(
                        "{}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    );
                } else {
                    println!("{}: address changed", prefix);
                }
            }
        }
    }

    fn print_rmt_trace(rx: &AsyncEspRmtRxBus<'_, RMT_RX_EVENTS, RMT_RX_RUNS>) {
        println!("async sensor trace rx stats: {:?}", rx.debug_rx_stats());
        println!(
            "async sensor trace current capture: {:?}",
            rx.debug_current_capture_stats()
        );
        println!(
            "async sensor trace last completed capture: {:?}",
            rx.debug_last_completed_capture_stats()
        );
        println!(
            "async sensor trace last timeout capture: {:?}",
            rx.debug_last_timeout_capture_stats()
        );
        match rx.debug_initial_mark_required() {
            Some(required) => println!(
                "async sensor trace initial mark: required={} us accumulated={} us",
                required.as_micros(),
                rx.debug_initial_mark_accumulated().as_micros()
            ),
            None => println!("async sensor trace initial mark: not required"),
        }
        for (index, run) in rx.debug_trace_runs().enumerate() {
            println!(
                "async sensor trace run {}: {} {} us",
                index,
                state_label(run.state),
                run.duration.as_micros()
            );
        }
        for (index, event) in rx.debug_trace_events().enumerate() {
            print_event("async sensor trace event", index, *event);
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
}

#[cfg(not(all(target_arch = "xtensa", feature = "esp32s3")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features esp32s3"
    );
}
