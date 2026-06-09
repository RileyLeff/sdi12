#![cfg_attr(
    all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")),
    no_std
)]
#![cfg_attr(
    all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")),
    no_main
)]

#[cfg(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info, warn};
    use embassy_executor::Spawner;
    use embassy_rp::{
        bind_interrupts, peripherals,
        pio::{InterruptHandler as PioInterruptHandler, Pio},
    };
    use embassy_time::Timer;
    use heapless::{String, Vec};
    #[cfg(feature = "usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;
    use sdi12_adapter_embassy_rp::{
        RpBoard, RpPioProfile,
        pio_programs::{
            PioTimingPlan,
            embassy::{AsyncRpPioResponderBus, load_compact_responder_programs},
        },
    };
    use sdi12_bringup::{
        BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, BringupDemoSensor,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, SensorHilCase,
            TimingLimitIssue, write_evidence_report,
        },
    };
    use sdi12_core::Address;
    use sdi12_sensor::{AsyncResponder, ResponseAction, ServeOutcome};

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => PioInterruptHandler<peripherals::PIO0>;
        #[cfg(feature = "usb-supervision")]
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DATA_PIN_NUMBER: u8 = 16;
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const COMMAND_BUFFER_BYTES: usize = 16;
    const ASCII_RESPONSE_BYTES: usize = 128;
    const BINARY_RESPONSE_BYTES: usize = 128;
    #[cfg(all(feature = "rp2040", not(feature = "rp235x")))]
    const RP_CHIP: &str = "RP2040";
    #[cfg(all(feature = "rp235x", not(feature = "rp2040")))]
    const RP_CHIP: &str = "RP235x";
    #[cfg(all(feature = "rp2040", feature = "rp235x"))]
    const RP_CHIP: &str = "RP";

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        #[cfg(not(feature = "usb-supervision"))]
        let _ = &spawner;
        let p = embassy_rp::init(Default::default());
        #[cfg(feature = "usb-supervision")]
        let usb_supervision_started = usb_supervision::spawn_text_supervision(
            &spawner,
            p.USB,
            "SDI-12 Pico sensor",
            "sdi12-pico-sensor",
            Irqs,
        );
        let system_clock_hz = embassy_rp::clocks::clk_sys_freq();
        let mut pio = Pio::new(p.PIO0, Irqs);
        let timing = PioTimingPlan::new(system_clock_hz);
        let programs = load_compact_responder_programs(&mut pio.common);
        let data_pin = pio.common.make_pio_pin(p.PIN_16);
        let bus = AsyncRpPioResponderBus::new(
            pio.sm0,
            pio.sm1,
            pio.sm2,
            pio.sm3,
            data_pin,
            pio.irq_flags,
            pio.irq0,
            programs,
            timing,
        );
        let mut bus = SupervisedResponderBus::new(bus);
        let address = Address::zero();
        let sensor = BringupDemoSensor::new(address);
        let mut responder = AsyncResponder::new(sensor);
        let rp_profile = RpPioProfile::sensor(rp_board(), SDI12_DATA_PIN_NUMBER);
        let sensor_case = rp_profile.demo_sensor_hil_case(
            "rp pico demo sensor smoke",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting demo sensor");
            usb_supervision::wait_host().await;
            info!("USB CDC sensor supervision connected");
        }
        info!("RP PIO timing clk_sys_hz={}", system_clock_hz);
        #[cfg(feature = "usb-supervision")]
        let _ = usb_supervision::try_log_line(format_args!(
            "RP PIO timing clk_sys_hz={system_clock_hz}"
        ));

        if BringupDemoSensor::new(address)
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            info!(
                "SDI-12 demo sensor command sequence: {=str}",
                command_sequence.as_str()
            );
        } else {
            warn!("SDI-12 demo sensor command sequence did not fit log buffer");
        }

        log_evidence_report(&sensor_case, address, command_sequence.as_str());

        info!(
            "starting {=str} SDI-12 demo sensor on {=str} with PIO0 SM0/SM1/SM2/SM3",
            RP_CHIP, SDI12_DATA_PIN
        );

        loop {
            match responder
                .serve_one::<_, COMMAND_BUFFER_BYTES, ASCII_RESPONSE_BYTES, BINARY_RESPONSE_BYTES>(
                    &mut bus,
                )
                .await
            {
                Ok(outcome) => {
                    let no_break_followup = log_outcome("break command", outcome);
                    if no_break_followup {
                        log_no_break_followup(&mut responder, &mut bus).await;
                    }
                }
                Err(_error) => {
                    error!("sensor serve failed; correlate the last log with scope capture");
                    supervise_line(format_args!(
                        "break command: sensor serve failed; correlate with scope capture"
                    ));
                }
            }
            Timer::after_millis(1).await;
        }
    }

    fn log_evidence_report(
        sensor_case: &SensorHilCase<'static>,
        address: Address,
        command_sequence: &str,
    ) {
        let evidence = BringupEvidence::new(sensor_case.profile)
            .with_firmware_binary("sensor")
            .with_hal_or_runtime("embassy-rp PIO")
            .with_pinout("GP16 SDI-12 data")
            .with_command_sequence(command_sequence);

        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();
        let report = sensor_case.check_demo_sensor_evidence_report(
            address,
            &evidence,
            &mut missing,
            &mut timing,
            &mut electrical,
        );
        let mut report_text = String::<EVIDENCE_REPORT_BYTES>::new();

        if write_evidence_report(&mut report_text, &report).is_ok() {
            info!(
                "RP demo sensor evidence report:\n{=str}",
                report_text.as_str()
            );
        } else {
            warn!("RP demo sensor evidence report did not fit log buffer");
        }
    }

    fn rp_board() -> RpBoard {
        #[cfg(feature = "rp235x")]
        {
            RpBoard::Pico2
        }
        #[cfg(not(feature = "rp235x"))]
        {
            RpBoard::Pico
        }
    }

    async fn log_no_break_followup<B>(
        responder: &mut AsyncResponder<BringupDemoSensor>,
        bus: &mut B,
    ) where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        match responder
            .serve_one_without_break::<
                _,
                COMMAND_BUFFER_BYTES,
                ASCII_RESPONSE_BYTES,
                BINARY_RESPONSE_BYTES,
            >(bus)
            .await
        {
            Ok(ServeOutcome::NoCommand) => {}
            Ok(outcome) => {
                log_outcome("no-break command", outcome);
            }
            Err(_error) => {
                error!("sensor no-break serve failed; correlate with scope capture");
                supervise_line(format_args!(
                    "no-break command: sensor serve failed; correlate with scope capture"
                ));
            }
        }
    }

    struct SupervisedResponderBus<B> {
        inner: B,
    }

    impl<B> SupervisedResponderBus<B> {
        const fn new(inner: B) -> Self {
            Self { inner }
        }
    }

    impl<B: sdi12_bus::ErrorType> sdi12_bus::ErrorType for SupervisedResponderBus<B> {
        type Error = B::Error;
    }

    impl<B: sdi12_bus::AsyncSetFrameMode> sdi12_bus::AsyncSetFrameMode for SupervisedResponderBus<B> {
        async fn set_frame_mode(&mut self, mode: sdi12_bus::FrameMode) -> Result<(), Self::Error> {
            supervise_line(format_args!(
                "bus set_frame_mode {}",
                frame_mode_label(mode)
            ));
            self.inner.set_frame_mode(mode).await
        }
    }

    impl<B: sdi12_bus::AsyncDriveLine> sdi12_bus::AsyncDriveLine for SupervisedResponderBus<B> {
        async fn drive_line(&mut self, state: sdi12_bus::LineState) -> Result<(), Self::Error> {
            supervise_line(format_args!(
                "bus drive_line {} start",
                line_state_label(state)
            ));
            let result = self.inner.drive_line(state).await;
            supervise_line(format_args!(
                "bus drive_line {} {}",
                line_state_label(state),
                result_label(result.is_ok())
            ));
            result
        }
    }

    impl<B: sdi12_bus::AsyncReleaseLine> sdi12_bus::AsyncReleaseLine for SupervisedResponderBus<B> {
        async fn release_line(&mut self) -> Result<(), Self::Error> {
            supervise_line(format_args!("bus release_line start"));
            let result = self.inner.release_line().await;
            supervise_line(format_args!(
                "bus release_line {}",
                result_label(result.is_ok())
            ));
            result
        }
    }

    impl<B: sdi12_bus::AsyncDelay> sdi12_bus::AsyncDelay for SupervisedResponderBus<B> {
        async fn delay(&mut self, duration: sdi12_bus::Duration) -> Result<(), Self::Error> {
            supervise_line(format_args!("bus delay {} us start", duration.as_micros()));
            let result = self.inner.delay(duration).await;
            supervise_line(format_args!(
                "bus delay {} us {}",
                duration.as_micros(),
                result_label(result.is_ok())
            ));
            result
        }
    }

    impl<B: sdi12_bus::AsyncWriteByte> sdi12_bus::AsyncWriteByte for SupervisedResponderBus<B> {
        async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
            supervise_line(format_args!(
                "bus write_byte 0x{:02x} '{}' start",
                byte,
                printable_ascii(byte)
            ));
            let result = self.inner.write_byte(byte).await;
            supervise_line(format_args!(
                "bus write_byte 0x{:02x} {}",
                byte,
                result_label(result.is_ok())
            ));
            result
        }
    }

    impl<B: sdi12_bus::AsyncFlush> sdi12_bus::AsyncFlush for SupervisedResponderBus<B> {
        async fn flush(&mut self) -> Result<(), Self::Error> {
            supervise_line(format_args!("bus flush start"));
            let result = self.inner.flush().await;
            supervise_line(format_args!("bus flush {}", result_label(result.is_ok())));
            result
        }
    }

    impl<B: sdi12_bus::AsyncReadByte> sdi12_bus::AsyncReadByte for SupervisedResponderBus<B> {
        async fn read_byte(
            &mut self,
            timeout: sdi12_bus::Duration,
        ) -> Result<Option<u8>, Self::Error> {
            supervise_line(format_args!(
                "bus read_byte {} us start",
                timeout.as_micros()
            ));
            let result = self.inner.read_byte(timeout).await;
            match &result {
                Ok(Some(byte)) => supervise_line(format_args!(
                    "bus read_byte got 0x{:02x} '{}'",
                    byte,
                    printable_ascii(*byte)
                )),
                Ok(None) => supervise_line(format_args!("bus read_byte timeout")),
                Err(_) => supervise_line(format_args!("bus read_byte err")),
            }
            result
        }

        async fn read_event(
            &mut self,
            timeout: sdi12_bus::Duration,
        ) -> Result<sdi12_bus::BusEvent, Self::Error> {
            supervise_line(format_args!(
                "bus read_event {} us start",
                timeout.as_micros()
            ));
            let result = self.inner.read_event(timeout).await;
            match &result {
                Ok(event) => supervise_bus_event("read_event", *event),
                Err(_) => supervise_line(format_args!("bus read_event err")),
            }
            result
        }
    }

    impl<B: sdi12_bus::AsyncWaitForEvent> sdi12_bus::AsyncWaitForEvent for SupervisedResponderBus<B> {
        async fn wait_for_event(
            &mut self,
            timeout: sdi12_bus::Duration,
        ) -> Result<sdi12_bus::BusEvent, Self::Error> {
            supervise_line(format_args!(
                "bus wait_for_event {} us start",
                timeout.as_micros()
            ));
            let result = self.inner.wait_for_event(timeout).await;
            match &result {
                Ok(event) => supervise_bus_event("wait_for_event", *event),
                Err(_) => supervise_line(format_args!("bus wait_for_event err")),
            }
            result
        }
    }

    impl<B: sdi12_bus::AsyncDetectBreak> sdi12_bus::AsyncDetectBreak for SupervisedResponderBus<B> {
        async fn wait_for_break(
            &mut self,
            timeout: sdi12_bus::Duration,
        ) -> Result<Option<sdi12_bus::Duration>, Self::Error> {
            supervise_line(format_args!(
                "bus wait_for_break {} us start",
                timeout.as_micros()
            ));
            let result = self.inner.wait_for_break(timeout).await;
            match &result {
                Ok(Some(duration)) => supervise_line(format_args!(
                    "bus wait_for_break saw {} us",
                    duration.as_micros()
                )),
                Ok(None) => supervise_line(format_args!("bus wait_for_break timeout")),
                Err(_) => supervise_line(format_args!("bus wait_for_break err")),
            }
            result
        }
    }

    impl<B: sdi12_bus::AsyncDetectIdle> sdi12_bus::AsyncDetectIdle for SupervisedResponderBus<B> {
        async fn wait_for_idle(
            &mut self,
            timeout: sdi12_bus::Duration,
        ) -> Result<Option<sdi12_bus::Duration>, Self::Error> {
            supervise_line(format_args!(
                "bus wait_for_idle {} us start",
                timeout.as_micros()
            ));
            let result = self.inner.wait_for_idle(timeout).await;
            match &result {
                Ok(Some(duration)) => supervise_line(format_args!(
                    "bus wait_for_idle saw {} us",
                    duration.as_micros()
                )),
                Ok(None) => supervise_line(format_args!("bus wait_for_idle timeout")),
                Err(_) => supervise_line(format_args!("bus wait_for_idle err")),
            }
            result
        }
    }

    impl<B: sdi12_bus::AsyncMonotonicClock> sdi12_bus::AsyncMonotonicClock
        for SupervisedResponderBus<B>
    {
        async fn now(&mut self) -> Result<sdi12_bus::Duration, Self::Error> {
            self.inner.now().await
        }
    }

    fn log_outcome(prefix: &'static str, outcome: ServeOutcome) -> bool {
        match outcome {
            ServeOutcome::NoBreak => {
                info!("{=str}: no break detected", prefix);
                supervise_line(format_args!("{}: no break detected", prefix));
                false
            }
            ServeOutcome::IgnoredBreak { duration } => {
                info!(
                    "{=str}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                );
                supervise_line(format_args!(
                    "{}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                ));
                false
            }
            ServeOutcome::MissingMark {
                duration: Some(duration),
            } => {
                info!(
                    "{=str}: missing mark, saw {} us",
                    prefix,
                    duration.as_micros()
                );
                supervise_line(format_args!(
                    "{}: missing mark, saw {} us",
                    prefix,
                    duration.as_micros()
                ));
                false
            }
            ServeOutcome::MissingMark { duration: None } => {
                info!("{=str}: missing mark", prefix);
                supervise_line(format_args!("{}: missing mark", prefix));
                false
            }
            ServeOutcome::NoCommand => {
                info!("{=str}: no command", prefix);
                supervise_line(format_args!("{}: no command", prefix));
                false
            }
            ServeOutcome::CommandTimeout => {
                info!("{=str}: command timeout", prefix);
                supervise_line(format_args!("{}: command timeout", prefix));
                false
            }
            ServeOutcome::InvalidCommand(_error) => {
                info!("{=str}: invalid command", prefix);
                supervise_line(format_args!("{}: invalid command", prefix));
                false
            }
            ServeOutcome::IgnoredCommand => {
                info!("{=str}: ignored command", prefix);
                supervise_line(format_args!("{}: ignored command", prefix));
                false
            }
            ServeOutcome::AddressChangeQuiet { until } => {
                info!(
                    "{=str}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                );
                supervise_line(format_args!(
                    "{}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                ));
                false
            }
            ServeOutcome::LowPowerIdle { duration } => {
                info!("{=str}: low-power idle {} us", prefix, duration.as_micros());
                supervise_line(format_args!(
                    "{}: low-power idle {} us",
                    prefix,
                    duration.as_micros()
                ));
                false
            }
            ServeOutcome::Responded { action } => {
                let no_break_followup = action.opens_no_break_data_window();
                log_response_action(prefix, action);
                no_break_followup
            }
        }
    }

    fn log_response_action(prefix: &'static str, action: ResponseAction) {
        match action {
            ResponseAction::Ignored => {
                info!("{=str}: no response for command", prefix);
                supervise_line(format_args!("{}: no response for command", prefix));
            }
            ResponseAction::Responded => {
                info!("{=str}: responded", prefix);
                supervise_line(format_args!("{}: responded", prefix));
            }
            ResponseAction::MeasurementStarted {
                service_request_required,
            } => {
                info!(
                    "{=str}: measurement started, service_request_required={}",
                    prefix, service_request_required
                );
                supervise_line(format_args!(
                    "{}: measurement started, service_request_required={}",
                    prefix, service_request_required
                ));
            }
            ResponseAction::AddressChanged { quiet_period } => {
                if let Some(period) = quiet_period {
                    info!(
                        "{=str}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    );
                    supervise_line(format_args!(
                        "{}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    ));
                } else {
                    info!("{=str}: address changed", prefix);
                    supervise_line(format_args!("{}: address changed", prefix));
                }
            }
        }
    }

    fn supervise_line(_args: core::fmt::Arguments<'_>) {
        #[cfg(feature = "usb-supervision")]
        {
            let _ = usb_supervision::try_log_line(_args);
        }
    }

    const fn frame_mode_label(mode: sdi12_bus::FrameMode) -> &'static str {
        match mode {
            sdi12_bus::FrameMode::Ascii7E1 => "ascii7e1",
            sdi12_bus::FrameMode::PackedAscii7E1Over8N1 => "packed-ascii-over-8n1",
            sdi12_bus::FrameMode::Binary8N1 => "binary8n1",
        }
    }

    const fn line_state_label(state: sdi12_bus::LineState) -> &'static str {
        match state {
            sdi12_bus::LineState::Marking => "marking",
            sdi12_bus::LineState::Spacing => "spacing",
        }
    }

    const fn result_label(ok: bool) -> &'static str {
        if ok { "ok" } else { "err" }
    }

    const fn printable_ascii(byte: u8) -> char {
        if byte.is_ascii_graphic() || byte == b' ' {
            byte as char
        } else {
            '.'
        }
    }

    fn supervise_bus_event(prefix: &'static str, event: sdi12_bus::BusEvent) {
        match event {
            sdi12_bus::BusEvent::Break(duration) => supervise_line(format_args!(
                "bus {} break {} us",
                prefix,
                duration.as_micros()
            )),
            sdi12_bus::BusEvent::Byte(byte) => supervise_line(format_args!(
                "bus {} byte 0x{:02x} '{}'",
                prefix,
                byte,
                printable_ascii(byte)
            )),
            sdi12_bus::BusEvent::Idle(duration) => supervise_line(format_args!(
                "bus {} idle {} us",
                prefix,
                duration.as_micros()
            )),
            sdi12_bus::BusEvent::ParityError => {
                supervise_line(format_args!("bus {} parity-error", prefix));
            }
            sdi12_bus::BusEvent::FramingError => {
                supervise_line(format_args!("bus {} framing-error", prefix));
            }
            sdi12_bus::BusEvent::BusContention => {
                supervise_line(format_args!("bus {} bus-contention", prefix));
            }
            sdi12_bus::BusEvent::Timeout => {
                supervise_line(format_args!("bus {} timeout", prefix));
            }
        }
    }
}

#[cfg(not(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x"))))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features rp2040 or \
         --target thumbv8m.main-none-eabihf --features rp235x"
    );
}
