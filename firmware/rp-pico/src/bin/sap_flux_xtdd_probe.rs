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
        MonotonicClock, RESPONSE_START_RECEIVE_MAX,
    };

    #[cfg(feature = "usb-supervision")]
    bind_interrupts!(struct Irqs {
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DIR_PIN: &str = "GP17";
    const ARM_DELAY_SECS: u64 = 30;
    const RESPONSE_BYTES: usize = 96;
    const RESPONSE_TEXT_BYTES: usize = 256;

    #[cfg(feature = "sap-flux-address-1")]
    const COMMAND: &[u8] = b"1XTDD!";
    #[cfg(not(feature = "sap-flux-address-1"))]
    const COMMAND: &[u8] = b"0XTDD!";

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
            "SDI-12 sap flux XTDD probe",
            "sdi12-sap-flux-xtdd",
            Irqs,
        );

        let mut bus = phy_data_dir_bus(p.PIN_16, p.PIN_17)
            .expect("RP DATA+DIR PHY line uses input-release DATA");
        bus.set_poll_interval(Duration::from_micros(BIT_TIME_US / 8));

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting sap-flux XTDD probe");
            usb_supervision::wait_host().await;
            info!("USB CDC sap-flux XTDD supervision connected");
        }
        #[cfg(feature = "usb-supervision")]
        if !usb_supervision_started {
            warn!("USB CDC sap-flux XTDD supervision did not start; using RTT logs only");
        }

        info!(
            "sap-flux XTDD one-shot probe booted on {=str}; DATA={=str} DIR={=str}",
            RP_CHIP, SDI12_DATA_PIN, SDI12_DIR_PIN
        );
        supervise(format_args!(
            "sap-flux XTDD one-shot probe booted on {RP_CHIP}; DATA={SDI12_DATA_PIN} DIR={SDI12_DIR_PIN}"
        ));
        info!(
            "will send exactly one allowlisted command after {} s: {=str}",
            ARM_DELAY_SECS,
            command_text()
        );
        supervise(format_args!(
            "will send exactly one allowlisted command after {ARM_DELAY_SECS} s: {}",
            command_text()
        ));
        info!("power the SDI-12 sensor during the arming delay, then leave firmware parked");
        supervise(format_args!(
            "power the SDI-12 sensor during the arming delay; firmware parks after one shot"
        ));
        Timer::after_secs(ARM_DELAY_SECS).await;

        info!(
            "sending one sap-flux diagnostic command: {=str}",
            command_text()
        );
        supervise(format_args!(
            "sending one sap-flux diagnostic command: {}",
            command_text()
        ));
        match transact_once(&mut bus) {
            Ok(outcome) => log_outcome(outcome),
            Err(_error) => {
                error!("sap-flux XTDD probe hit a local bus error; command was not retried");
                supervise(format_args!(
                    "sap-flux XTDD probe hit a local bus error; command was not retried"
                ));
            }
        }

        let _ = sdi12_bus::ReleaseLine::release_line(&mut bus);
        info!("sap-flux XTDD one-shot complete; parked with line released");
        supervise(format_args!(
            "sap-flux XTDD one-shot complete; parked with line released"
        ));
        loop {
            Timer::after_secs(60).await;
        }
    }

    fn command_text() -> &'static str {
        match core::str::from_utf8(COMMAND) {
            Ok(command) => command,
            Err(_) => "<non-ascii-command>",
        }
    }

    fn transact_once<B>(bus: &mut B) -> Result<ReadOutcome<RESPONSE_BYTES>, B::Error>
    where
        B: BlockingBus + MonotonicClock,
    {
        send_command_once(bus)?;
        read_response_line(bus)
    }

    fn send_command_once<B>(bus: &mut B) -> Result<(), B::Error>
    where
        B: BlockingBus,
    {
        let send_result = (|| {
            bus.send_break()?;
            bus.mark_before_command()?;
            bus.write_all(FrameMode::Ascii7E1, COMMAND)
        })();
        let release_result = sdi12_bus::ReleaseLine::release_line(bus);

        match (send_result, release_result) {
            (Err(error), _) | (Ok(()), Err(error)) => Err(error),
            (Ok(()), Ok(())) => Ok(()),
        }
    }

    fn read_response_line<B>(
        bus: &mut B,
    ) -> Result<ReadOutcome<RESPONSE_BYTES>, <B as sdi12_bus::ErrorType>::Error>
    where
        B: sdi12_bus::ReadByte + MonotonicClock,
    {
        let mut response = ResponseLine::<RESPONSE_BYTES>::new();
        let mut deadline = bus.now()?.saturating_add(RESPONSE_START_RECEIVE_MAX);

        loop {
            let now = bus.now()?;
            if now >= deadline {
                return Ok(response.timeout_outcome());
            }

            match bus.read_event(deadline.saturating_sub(now))? {
                BusEvent::Byte(byte) => {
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
                    response.parity_errors = response.parity_errors.saturating_add(1);
                    if !response.bytes.is_empty() {
                        return Ok(ReadOutcome::Partial(response));
                    }
                }
                BusEvent::FramingError => {
                    response.framing_errors = response.framing_errors.saturating_add(1);
                    if !response.bytes.is_empty() {
                        return Ok(ReadOutcome::Partial(response));
                    }
                }
                BusEvent::BusContention => {
                    response.bus_contentions = response.bus_contentions.saturating_add(1);
                    if !response.bytes.is_empty() {
                        return Ok(ReadOutcome::Partial(response));
                    }
                }
                BusEvent::Break(_) => {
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
        parity_errors: u16,
        framing_errors: u16,
        bus_contentions: u16,
        breaks: u16,
    }

    impl<const N: usize> ResponseLine<N> {
        fn new() -> Self {
            Self {
                bytes: Vec::new(),
                parity_errors: 0,
                framing_errors: 0,
                bus_contentions: 0,
                breaks: 0,
            }
        }

        fn push(&mut self, byte: u8) -> Result<(), u8> {
            self.bytes.push(byte)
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

    enum ReadOutcome<const N: usize> {
        Complete(ResponseLine<N>),
        NoResponse,
        WireActivityOnly(ResponseLine<N>),
        Partial(ResponseLine<N>),
        BufferFull(ResponseLine<N>),
    }

    fn log_outcome(outcome: ReadOutcome<RESPONSE_BYTES>) {
        match outcome {
            ReadOutcome::Complete(response) => {
                let text = response_text(&response);
                info!(
                    "sap-flux XTDD complete response, {} bytes: {=str}",
                    response.bytes.len(),
                    text.as_str()
                );
                supervise(format_args!(
                    "sap-flux XTDD complete response, {} bytes: {}",
                    response.bytes.len(),
                    text.as_str()
                ));
                log_wire_anomalies(&response);
            }
            ReadOutcome::NoResponse => {
                warn!("sap-flux XTDD got no response bytes or wire events");
                supervise(format_args!(
                    "sap-flux XTDD got no response bytes or wire events"
                ));
            }
            ReadOutcome::WireActivityOnly(response) => {
                warn!("sap-flux XTDD saw wire activity but no valid response bytes");
                supervise(format_args!(
                    "sap-flux XTDD saw wire activity but no valid response bytes"
                ));
                log_wire_anomalies(&response);
            }
            ReadOutcome::Partial(response) => {
                let text = response_text(&response);
                warn!(
                    "sap-flux XTDD partial response, {} bytes: {=str}",
                    response.bytes.len(),
                    text.as_str()
                );
                supervise(format_args!(
                    "sap-flux XTDD partial response, {} bytes: {}",
                    response.bytes.len(),
                    text.as_str()
                ));
                log_wire_anomalies(&response);
            }
            ReadOutcome::BufferFull(response) => {
                let text = response_text(&response);
                warn!(
                    "sap-flux XTDD response exceeded {} bytes; prefix: {=str}",
                    RESPONSE_BYTES,
                    text.as_str()
                );
                supervise(format_args!(
                    "sap-flux XTDD response exceeded {RESPONSE_BYTES} bytes; prefix: {}",
                    text.as_str()
                ));
                log_wire_anomalies(&response);
            }
        }
    }

    fn log_wire_anomalies<const N: usize>(response: &ResponseLine<N>) {
        if response.saw_wire_activity() {
            warn!(
                "wire anomalies before/during response: parity={} framing={} contention={} breaks={}",
                response.parity_errors,
                response.framing_errors,
                response.bus_contentions,
                response.breaks
            );
            supervise(format_args!(
                "wire anomalies before/during response: parity={} framing={} contention={} breaks={}",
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
         --target thumbv6m-none-eabi --features rp2040 or \
         --target thumbv8m.main-none-eabihf --features rp235x"
    );
}
