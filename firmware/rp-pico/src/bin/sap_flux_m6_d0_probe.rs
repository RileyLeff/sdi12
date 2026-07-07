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
    use core::fmt::Write as _;

    use defmt::{error, info, warn};
    use defmt_rtt as _;
    use embassy_executor::Spawner;
    #[cfg(feature = "usb-supervision")]
    use embassy_rp::{bind_interrupts, peripherals};
    use embassy_time::Timer;
    use heapless::{String, Vec};
    use panic_probe as _;
    use sdi12_adapter_embassy_rp::embassy_gpio::phy_data_dir_bus;
    #[cfg(feature = "usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;
    use sdi12_bus::{
        BIT_TIME_US, BlockingBus, BusEvent, Duration, FrameMode, INTER_CHARACTER_RECEIVE_MAX,
        MonotonicClock,
    };

    #[cfg(feature = "usb-supervision")]
    bind_interrupts!(struct Irqs {
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DIR_PIN: &str = "GP17";
    const START_DELAY_SECS: u64 = 5;
    const M6_COMMAND: &[u8] = b"0M6!";
    const D0_COMMAND: &[u8] = b"0D0!";
    const RESPONSE_START_WAIT: Duration = Duration::from_millis(2_000);
    const RESPONSE_BYTES: usize = 128;
    const TRACE_EVENTS: usize = 24;
    const RESPONSE_TEXT_BYTES: usize = 320;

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
            "SDI-12 sap flux M6 D0 probe",
            "sdi12-sap-flux-m6-d0",
            Irqs,
        );

        let mut bus = phy_data_dir_bus(p.PIN_16, p.PIN_17)
            .expect("RP DATA+DIR PHY line uses input-release DATA");
        bus.set_poll_interval(Duration::from_micros(BIT_TIME_US / 8));

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting sap-flux M6/D0 probe");
            usb_supervision::wait_host().await;
            info!("USB CDC sap-flux M6/D0 supervision connected");
        }
        #[cfg(feature = "usb-supervision")]
        if !usb_supervision_started {
            warn!("USB CDC sap-flux M6/D0 supervision did not start; using RTT logs only");
        }

        info!(
            "sap-flux M6/D0 probe booted on {=str}; DATA={=str} DIR={=str}",
            RP_CHIP, SDI12_DATA_PIN, SDI12_DIR_PIN
        );
        supervise(format_args!(
            "sap-flux M6/D0 probe booted on {RP_CHIP}; DATA={SDI12_DATA_PIN} DIR={SDI12_DIR_PIN}"
        ));
        supervise(format_args!(
            "one-shot sequence: {} -> parse wait -> {} -> park",
            command_text(M6_COMMAND),
            command_text(D0_COMMAND)
        ));
        Timer::after_secs(START_DELAY_SECS).await;

        if let Err(_error) = run_sequence(&mut bus).await {
            error!("sap-flux M6/D0 probe hit a local bus error; line released and parked");
            supervise(format_args!(
                "sap-flux M6/D0 probe hit a local bus error; line released and parked"
            ));
            let _ = sdi12_bus::ReleaseLine::release_line(&mut bus);
        }

        info!("sap-flux M6/D0 probe complete; parked with line released");
        supervise(format_args!(
            "sap-flux M6/D0 probe complete; parked with line released"
        ));
        loop {
            Timer::after_secs(60).await;
        }
    }

    async fn run_sequence<B>(bus: &mut B) -> Result<(), B::Error>
    where
        B: BlockingBus + MonotonicClock,
    {
        log_attempt_start(M6_COMMAND);
        let m6 = transact_once(bus, M6_COMMAND, RESPONSE_START_WAIT)?;
        let wait_secs = match m6 {
            ReadOutcome::Complete(response) => {
                log_outcome(M6_COMMAND, ReadOutcome::Complete(response.clone()));
                match measurement_wait_seconds(&response.bytes) {
                    Some(wait_secs) => wait_secs,
                    None => {
                        warn!("0M6! response did not include a parseable measurement wait");
                        supervise(format_args!(
                            "0M6! response did not include a parseable measurement wait"
                        ));
                        return Ok(());
                    }
                }
            }
            other => {
                log_outcome(M6_COMMAND, other);
                return Ok(());
            }
        };

        let wait_with_margin = wait_secs.saturating_add(1);
        info!(
            "0M6! reported wait {} s; waiting {} s",
            wait_secs, wait_with_margin
        );
        supervise(format_args!(
            "0M6! reported wait {wait_secs} s; waiting {wait_with_margin} s"
        ));
        Timer::after_secs(wait_with_margin).await;

        info!("skipping service-request drain before 0D0! in receiver diagnostic mode");
        supervise(format_args!(
            "skipping service-request drain before 0D0! in receiver diagnostic mode"
        ));

        log_attempt_start(D0_COMMAND);
        let d0 = transact_once(bus, D0_COMMAND, RESPONSE_START_WAIT)?;
        log_outcome(D0_COMMAND, d0);
        Ok(())
    }

    fn measurement_wait_seconds(bytes: &[u8]) -> Option<u64> {
        let mut index = 0;
        while index + 4 <= bytes.len() {
            if bytes[index] == b'0'
                && bytes[index + 1].is_ascii_digit()
                && bytes[index + 2].is_ascii_digit()
                && bytes[index + 3].is_ascii_digit()
            {
                return Some(
                    u64::from(bytes[index + 1] - b'0') * 100
                        + u64::from(bytes[index + 2] - b'0') * 10
                        + u64::from(bytes[index + 3] - b'0'),
                );
            }
            index += 1;
        }
        None
    }

    fn log_attempt_start(command: &[u8]) {
        info!("sap-flux M6/D0 command {=str}", command_text(command));
        supervise(format_args!(
            "sap-flux M6/D0 command {}",
            command_text(command)
        ));
    }

    fn command_text(command: &[u8]) -> &str {
        match core::str::from_utf8(command) {
            Ok(command) => command,
            Err(_) => "<non-ascii-command>",
        }
    }

    fn transact_once<B>(
        bus: &mut B,
        command: &[u8],
        first_timeout: Duration,
    ) -> Result<ReadOutcome<RESPONSE_BYTES>, B::Error>
    where
        B: BlockingBus + MonotonicClock,
    {
        send_command_once(bus, command)?;
        read_response_line(bus, first_timeout)
    }

    fn send_command_once<B>(bus: &mut B, command: &[u8]) -> Result<(), B::Error>
    where
        B: BlockingBus,
    {
        let send_result = (|| {
            bus.send_break()?;
            bus.mark_before_command()?;
            bus.write_all(FrameMode::Ascii7E1, command)
        })();
        let release_result = sdi12_bus::ReleaseLine::release_line(bus);

        match (send_result, release_result) {
            (Err(error), _) | (Ok(()), Err(error)) => Err(error),
            (Ok(()), Ok(())) => Ok(()),
        }
    }

    fn read_response_line<B>(
        bus: &mut B,
        first_timeout: Duration,
    ) -> Result<ReadOutcome<RESPONSE_BYTES>, <B as sdi12_bus::ErrorType>::Error>
    where
        B: sdi12_bus::ReadByte + MonotonicClock,
    {
        let mut response = ResponseLine::<RESPONSE_BYTES>::new();
        let started_at = bus.now()?;
        let mut deadline = started_at.saturating_add(first_timeout);

        loop {
            let now = bus.now()?;
            if now >= deadline {
                return Ok(response.timeout_outcome());
            }

            match bus.read_event(deadline.saturating_sub(now))? {
                BusEvent::Byte(byte) => {
                    response.record_event(started_at, bus.now()?, TraceEventKind::Byte(byte));
                    if response.push(byte).is_err() {
                        return Ok(ReadOutcome::BufferFull(response));
                    }
                    if response.has_crlf() {
                        return Ok(ReadOutcome::Complete(response));
                    }
                    deadline = bus.now()?.saturating_add(INTER_CHARACTER_RECEIVE_MAX);
                }
                BusEvent::Timeout => return Ok(response.timeout_outcome()),
                BusEvent::Idle(_) => {}
                BusEvent::ParityError => {
                    response.record_event(started_at, bus.now()?, TraceEventKind::Parity);
                    response.parity_errors = response.parity_errors.saturating_add(1);
                    if !response.bytes.is_empty() {
                        return Ok(ReadOutcome::Partial(response));
                    }
                }
                BusEvent::FramingError => {
                    response.record_event(started_at, bus.now()?, TraceEventKind::Framing);
                    response.framing_errors = response.framing_errors.saturating_add(1);
                    if !response.bytes.is_empty() {
                        return Ok(ReadOutcome::Partial(response));
                    }
                }
                BusEvent::BusContention => {
                    response.record_event(started_at, bus.now()?, TraceEventKind::Contention);
                    response.bus_contentions = response.bus_contentions.saturating_add(1);
                    if !response.bytes.is_empty() {
                        return Ok(ReadOutcome::Partial(response));
                    }
                }
                BusEvent::Break(_) => {
                    response.record_event(started_at, bus.now()?, TraceEventKind::Break);
                    response.breaks = response.breaks.saturating_add(1);
                    if !response.bytes.is_empty() {
                        return Ok(ReadOutcome::Partial(response));
                    }
                }
            }
        }
    }

    #[derive(Clone)]
    struct ResponseLine<const N: usize> {
        bytes: Vec<u8, N>,
        trace: Vec<TraceEvent, TRACE_EVENTS>,
        trace_dropped: u16,
        parity_errors: u16,
        framing_errors: u16,
        bus_contentions: u16,
        breaks: u16,
    }

    impl<const N: usize> ResponseLine<N> {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                trace: Vec::new(),
                trace_dropped: 0,
                parity_errors: 0,
                framing_errors: 0,
                bus_contentions: 0,
                breaks: 0,
            }
        }

        fn push(&mut self, byte: u8) -> Result<(), u8> {
            self.bytes.push(byte)
        }

        fn record_event(&mut self, started_at: Duration, now: Duration, kind: TraceEventKind) {
            let event = TraceEvent {
                elapsed_us: now.saturating_sub(started_at).as_micros(),
                kind,
            };
            if self.trace.push(event).is_err() {
                self.trace_dropped = self.trace_dropped.saturating_add(1);
            }
        }

        fn has_crlf(&self) -> bool {
            self.bytes.len() >= 2
                && self.bytes[self.bytes.len() - 2] == sdi12_core::CR
                && self.bytes[self.bytes.len() - 1] == sdi12_core::LF
        }

        fn saw_wire_activity(&self) -> bool {
            self.parity_errors != 0
                || self.framing_errors != 0
                || self.bus_contentions != 0
                || self.breaks != 0
        }

        fn timeout_outcome(self) -> ReadOutcome<N> {
            if self.bytes.is_empty() {
                if self.saw_wire_activity() {
                    ReadOutcome::WireActivityOnly(self)
                } else {
                    ReadOutcome::NoResponse
                }
            } else {
                ReadOutcome::Partial(self)
            }
        }
    }

    #[derive(Clone, Copy)]
    struct TraceEvent {
        elapsed_us: u64,
        kind: TraceEventKind,
    }

    #[derive(Clone, Copy)]
    enum TraceEventKind {
        Byte(u8),
        Parity,
        Framing,
        Contention,
        Break,
    }

    enum ReadOutcome<const N: usize> {
        Complete(ResponseLine<N>),
        NoResponse,
        WireActivityOnly(ResponseLine<N>),
        Partial(ResponseLine<N>),
        BufferFull(ResponseLine<N>),
    }

    fn log_outcome(command: &[u8], outcome: ReadOutcome<RESPONSE_BYTES>) {
        match outcome {
            ReadOutcome::Complete(response) => {
                let text = response_text(&response);
                info!(
                    "{=str} complete response, {} bytes: {=str}",
                    command_text(command),
                    response.bytes.len(),
                    text.as_str()
                );
                supervise(format_args!(
                    "{} complete response, {} bytes: {}",
                    command_text(command),
                    response.bytes.len(),
                    text.as_str()
                ));
                log_wire_anomalies(command, &response);
                log_trace(command, &response);
            }
            ReadOutcome::NoResponse => {
                warn!(
                    "{=str} no response bytes or wire events",
                    command_text(command)
                );
                supervise(format_args!(
                    "{} no response bytes or wire events",
                    command_text(command)
                ));
            }
            ReadOutcome::WireActivityOnly(response) => {
                warn!(
                    "{=str} wire activity but no valid response bytes",
                    command_text(command)
                );
                supervise(format_args!(
                    "{} wire activity but no valid response bytes",
                    command_text(command)
                ));
                log_wire_anomalies(command, &response);
                log_trace(command, &response);
            }
            ReadOutcome::Partial(response) => {
                let text = response_text(&response);
                warn!(
                    "{=str} partial response, {} bytes: {=str}",
                    command_text(command),
                    response.bytes.len(),
                    text.as_str()
                );
                supervise(format_args!(
                    "{} partial response, {} bytes: {}",
                    command_text(command),
                    response.bytes.len(),
                    text.as_str()
                ));
                log_wire_anomalies(command, &response);
                log_trace(command, &response);
            }
            ReadOutcome::BufferFull(response) => {
                let text = response_text(&response);
                warn!(
                    "{=str} response exceeded {} bytes; prefix: {=str}",
                    command_text(command),
                    RESPONSE_BYTES,
                    text.as_str()
                );
                supervise(format_args!(
                    "{} response exceeded {RESPONSE_BYTES} bytes; prefix: {}",
                    command_text(command),
                    text.as_str()
                ));
                log_wire_anomalies(command, &response);
                log_trace(command, &response);
            }
        }
    }

    fn log_trace<const N: usize>(command: &[u8], response: &ResponseLine<N>) {
        if response.trace.is_empty() && response.trace_dropped == 0 {
            return;
        }
        supervise(format_args!(
            "{} rx trace: events={} dropped={}",
            command_text(command),
            response.trace.len(),
            response.trace_dropped
        ));
        for event in response.trace.iter() {
            match event.kind {
                TraceEventKind::Byte(byte) => {
                    let printable = if (0x20..=0x7e).contains(&byte) {
                        byte as char
                    } else {
                        '.'
                    };
                    supervise(format_args!(
                        "{} rx +{} us byte=0x{:02X} char={}",
                        command_text(command),
                        event.elapsed_us,
                        byte,
                        printable
                    ));
                }
                TraceEventKind::Parity => supervise(format_args!(
                    "{} rx +{} us parity",
                    command_text(command),
                    event.elapsed_us
                )),
                TraceEventKind::Framing => supervise(format_args!(
                    "{} rx +{} us framing",
                    command_text(command),
                    event.elapsed_us
                )),
                TraceEventKind::Contention => supervise(format_args!(
                    "{} rx +{} us contention",
                    command_text(command),
                    event.elapsed_us
                )),
                TraceEventKind::Break => supervise(format_args!(
                    "{} rx +{} us break",
                    command_text(command),
                    event.elapsed_us
                )),
            }
        }
    }

    fn log_wire_anomalies<const N: usize>(command: &[u8], response: &ResponseLine<N>) {
        if response.saw_wire_activity() {
            warn!(
                "{=str} wire anomalies: parity={} framing={} contention={} breaks={}",
                command_text(command),
                response.parity_errors,
                response.framing_errors,
                response.bus_contentions,
                response.breaks
            );
            supervise(format_args!(
                "{} wire anomalies: parity={} framing={} contention={} breaks={}",
                command_text(command),
                response.parity_errors,
                response.framing_errors,
                response.bus_contentions,
                response.breaks
            ));
        }
    }

    fn response_text<const N: usize>(response: &ResponseLine<N>) -> String<RESPONSE_TEXT_BYTES> {
        let mut out = String::new();
        for &byte in response.bytes.iter() {
            match byte {
                b'\r' => {
                    let _ = out.push_str("\\r");
                }
                b'\n' => {
                    let _ = out.push_str("\\n");
                }
                0x20..=0x7e => {
                    let _ = out.push(byte as char);
                }
                _ => {
                    let _ = write!(out, "\\x{byte:02X}");
                }
            }
        }
        out
    }

    fn supervise(_args: core::fmt::Arguments<'_>) {
        #[cfg(feature = "usb-supervision")]
        {
            let _ = usb_supervision::try_log_line(_args);
        }
    }
}

#[cfg(not(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x"))))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features rp2040,usb-supervision or \
         --target thumbv8m.main-none-eabihf --features rp235x,usb-supervision"
    );
}
