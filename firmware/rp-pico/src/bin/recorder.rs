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
    #[cfg(feature = "usb-supervision")]
    use core::fmt::Write as _;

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
            embassy::{AsyncRpPioRecorderBus, load_recorder_programs},
        },
    };
    use sdi12_bringup::{
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeEvent, RecorderSmokeObserver,
        RecorderSmokeOptions, RecorderSmokeStep, RecorderSmokeSummary, SmokeSkipReason,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, RecorderHilCase,
            TimingLimitIssue, write_evidence_report,
        },
        run_async_recorder_smoke,
    };
    #[cfg(feature = "usb-supervision")]
    use sdi12_core::BinaryDataType;
    use sdi12_core::{
        Address, DataResponse, Identification, MeasurementKind, MeasurementStatus, MetadataResponse,
    };
    use sdi12_recorder::{AsyncRecorder, CollectedBinaryData, CollectedData};

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => PioInterruptHandler<peripherals::PIO0>;
        #[cfg(feature = "usb-supervision")]
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DATA_PIN_NUMBER: u8 = 16;
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const SMOKE_BUFFER_BYTES: usize = 256;
    const SMOKE_RETRY_DELAY_SECS: u64 = 2;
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
            "SDI-12 Pico recorder",
            "sdi12-pico-recorder",
            Irqs,
        );
        let system_clock_hz = embassy_rp::clocks::clk_sys_freq();
        let mut pio = Pio::new(p.PIO0, Irqs);
        let timing = PioTimingPlan::new(system_clock_hz);
        let programs = load_recorder_programs(&mut pio.common);
        let data_pin = pio.common.make_pio_pin(p.PIN_16);
        let bus = AsyncRpPioRecorderBus::new(
            pio.sm0,
            pio.sm1,
            pio.sm2,
            data_pin,
            pio.irq_flags,
            pio.irq0,
            &programs,
            timing,
        );
        let bus = SupervisedRecorderBus::new(bus);
        let address = Address::zero();
        let options = RecorderSmokeOptions::full(address);
        let rp_profile = RpPioProfile::recorder(rp_board(), SDI12_DATA_PIN_NUMBER);
        let recorder_case = rp_profile.recorder_hil_case(
            "rp pico recorder smoke",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            options,
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
        let mut recorder = AsyncRecorder::new(bus);
        let mut observer = RttSmokeObserver;

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting recorder smoke");
            usb_supervision::wait_host().await;
            info!("USB CDC recorder supervision connected");
        }
        info!("RP PIO timing clk_sys_hz={}", system_clock_hz);
        #[cfg(feature = "usb-supervision")]
        let _ = usb_supervision::try_log_line(format_args!(
            "RP PIO timing clk_sys_hz={system_clock_hz}"
        ));

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            info!(
                "SDI-12 recorder smoke command sequence: {=str}",
                command_sequence.as_str()
            );
        } else {
            warn!("SDI-12 recorder smoke command sequence did not fit log buffer");
        }

        info!(
            "starting {=str} SDI-12 recorder smoke on {=str} with PIO0 SM0/SM1/SM2",
            RP_CHIP, SDI12_DATA_PIN
        );

        let mut attempt = 0u32;
        loop {
            attempt = attempt.wrapping_add(1);
            buffer.clear();
            info!("recorder smoke attempt {} starting", attempt);
            supervise_bus(format_args!("smoke attempt {attempt} starting"));

            match run_async_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer).await
            {
                Ok(summary) => {
                    info!(
                        "recorder smoke attempt {} passed: attempted={} succeeded={} skipped={}",
                        attempt, summary.attempted, summary.succeeded, summary.skipped
                    );
                    supervise_bus(format_args!(
                        "smoke attempt {attempt} passed attempted={} succeeded={} skipped={}",
                        summary.attempted, summary.succeeded, summary.skipped
                    ));
                    log_evidence_report(&recorder_case, command_sequence.as_str(), Some(summary));
                }
                Err(_error) => {
                    error!("recorder smoke attempt {} failed; retrying", attempt);
                    supervise_bus(format_args!("smoke attempt {attempt} failed; retrying"));
                }
            }

            Timer::after_secs(SMOKE_RETRY_DELAY_SECS).await;
        }
    }

    struct RttSmokeObserver;

    struct SupervisedRecorderBus<B> {
        inner: B,
    }

    impl<B> SupervisedRecorderBus<B> {
        const fn new(inner: B) -> Self {
            Self { inner }
        }
    }

    impl<B: sdi12_bus::ErrorType> sdi12_bus::ErrorType for SupervisedRecorderBus<B> {
        type Error = B::Error;
    }

    impl<B: sdi12_bus::AsyncSetFrameMode> sdi12_bus::AsyncSetFrameMode for SupervisedRecorderBus<B> {
        async fn set_frame_mode(&mut self, mode: sdi12_bus::FrameMode) -> Result<(), Self::Error> {
            supervise_bus(format_args!(
                "bus set_frame_mode {}",
                frame_mode_label(mode)
            ));
            self.inner.set_frame_mode(mode).await
        }
    }

    impl<B: sdi12_bus::AsyncDriveLine> sdi12_bus::AsyncDriveLine for SupervisedRecorderBus<B> {
        async fn drive_line(&mut self, state: sdi12_bus::LineState) -> Result<(), Self::Error> {
            supervise_bus(format_args!(
                "bus drive_line {} start",
                line_state_label(state)
            ));
            let result = self.inner.drive_line(state).await;
            supervise_bus(format_args!(
                "bus drive_line {} {}",
                line_state_label(state),
                result_label(result.is_ok())
            ));
            result
        }
    }

    impl<B: sdi12_bus::AsyncReleaseLine> sdi12_bus::AsyncReleaseLine for SupervisedRecorderBus<B> {
        async fn release_line(&mut self) -> Result<(), Self::Error> {
            supervise_bus(format_args!("bus release_line start"));
            let result = self.inner.release_line().await;
            supervise_bus(format_args!(
                "bus release_line {}",
                result_label(result.is_ok())
            ));
            result
        }
    }

    impl<B: sdi12_bus::AsyncDelay> sdi12_bus::AsyncDelay for SupervisedRecorderBus<B> {
        async fn delay(&mut self, duration: sdi12_bus::Duration) -> Result<(), Self::Error> {
            supervise_bus(format_args!("bus delay {} us start", duration.as_micros()));
            let result = self.inner.delay(duration).await;
            supervise_bus(format_args!(
                "bus delay {} us {}",
                duration.as_micros(),
                result_label(result.is_ok())
            ));
            result
        }
    }

    impl<B: sdi12_bus::AsyncWriteByte> sdi12_bus::AsyncWriteByte for SupervisedRecorderBus<B> {
        async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
            supervise_bus(format_args!(
                "bus write_byte 0x{:02x} '{}' start",
                byte,
                printable_ascii(byte)
            ));
            let result = self.inner.write_byte(byte).await;
            supervise_bus(format_args!(
                "bus write_byte 0x{:02x} {}",
                byte,
                result_label(result.is_ok())
            ));
            result
        }
    }

    impl<B: sdi12_bus::AsyncFlush> sdi12_bus::AsyncFlush for SupervisedRecorderBus<B> {
        async fn flush(&mut self) -> Result<(), Self::Error> {
            supervise_bus(format_args!("bus flush start"));
            let result = self.inner.flush().await;
            supervise_bus(format_args!("bus flush {}", result_label(result.is_ok())));
            result
        }
    }

    impl<B: sdi12_bus::AsyncReadByte> sdi12_bus::AsyncReadByte for SupervisedRecorderBus<B> {
        async fn read_byte(
            &mut self,
            timeout: sdi12_bus::Duration,
        ) -> Result<Option<u8>, Self::Error> {
            supervise_bus(format_args!(
                "bus read_byte {} us start",
                timeout.as_micros()
            ));
            let result = self.inner.read_byte(timeout).await;
            match &result {
                Ok(Some(byte)) => supervise_bus(format_args!(
                    "bus read_byte got 0x{:02x} '{}'",
                    byte,
                    printable_ascii(*byte)
                )),
                Ok(None) => supervise_bus(format_args!("bus read_byte timeout")),
                Err(_) => supervise_bus(format_args!("bus read_byte err")),
            }
            result
        }

        async fn read_event(
            &mut self,
            timeout: sdi12_bus::Duration,
        ) -> Result<sdi12_bus::BusEvent, Self::Error> {
            supervise_bus(format_args!(
                "bus read_event {} us start",
                timeout.as_micros()
            ));
            let result = self.inner.read_event(timeout).await;
            match &result {
                Ok(event) => {
                    supervise_bus(format_args!("bus read_event {}", bus_event_label(*event)))
                }
                Err(_) => supervise_bus(format_args!("bus read_event err")),
            }
            result
        }
    }

    impl<B: sdi12_bus::AsyncMonotonicClock> sdi12_bus::AsyncMonotonicClock
        for SupervisedRecorderBus<B>
    {
        async fn now(&mut self) -> Result<sdi12_bus::Duration, Self::Error> {
            self.inner.now().await
        }
    }

    impl RecorderSmokeObserver for RttSmokeObserver {
        fn step_started(&mut self, step: RecorderSmokeStep) {
            info!("smoke step started: {=str}", step.label());
            supervise_event(RecorderSmokeEvent::StepStarted { step });
        }

        fn step_skipped(&mut self, step: RecorderSmokeStep, reason: SmokeSkipReason) {
            info!("smoke step skipped: {=str}", step.label());
            supervise_event(RecorderSmokeEvent::StepSkipped { step, reason });
        }

        fn address_query(&mut self, actual: Address) {
            info!("address query response: {=u8}", actual.as_byte());
            supervise_event(RecorderSmokeEvent::AddressQuery { actual });
        }

        fn acknowledged(&mut self, address: Address) {
            info!("acknowledged address: {=u8}", address.as_byte());
            supervise_event(RecorderSmokeEvent::Acknowledged { address });
        }

        fn identification(&mut self, identification: &Identification<'_>) {
            info!(
                "identification: address={=u8} version={}.{}",
                identification.address.as_byte(),
                identification.compatibility.major,
                identification.compatibility.minor
            );
            supervise_event(RecorderSmokeEvent::Identification {
                address: identification.address,
                compatibility: identification.compatibility,
            });
        }

        fn measurement_status(&mut self, kind: MeasurementKind, status: &MeasurementStatus) {
            log_kind("measurement status", kind);
            info!(
                "status: address={=u8} seconds={} count={}",
                status.address.as_byte(),
                status.seconds,
                status.count
            );
            supervise_event(RecorderSmokeEvent::MeasurementStatus {
                kind,
                address: status.address,
                seconds: status.seconds,
                count: status.count,
            });
        }

        fn ascii_collection<const N: usize>(
            &mut self,
            kind: MeasurementKind,
            data: &CollectedData<N>,
        ) {
            log_kind("ASCII collection", kind);
            info!(
                "ASCII values={} fragments={}",
                data.values.len(),
                data.fragments
            );
            supervise_event(RecorderSmokeEvent::AsciiCollection {
                kind,
                values: data.values.len(),
                fragments: data.fragments,
            });
        }

        fn continuous_data<const N: usize>(&mut self, crc: bool, response: &DataResponse<N>) {
            info!(
                "continuous data: crc={} address={=u8} values={}",
                crc,
                response.address.as_byte(),
                response.values.len()
            );
            supervise_event(RecorderSmokeEvent::ContinuousData {
                crc,
                address: response.address,
                values: response.values.len(),
            });
        }

        fn metadata<const N: usize>(
            &mut self,
            kind: MeasurementKind,
            parameter: u16,
            response: &MetadataResponse<'_, N>,
        ) {
            log_kind("metadata", kind);
            info!(
                "metadata: parameter={} address={=u8} fields={}",
                parameter,
                response.address.as_byte(),
                response.fields.len()
            );
            supervise_event(RecorderSmokeEvent::Metadata {
                kind,
                parameter,
                address: response.address,
                fields: response.fields.len(),
            });
        }

        fn binary_collection<const N: usize>(&mut self, data: &CollectedBinaryData<N>) {
            info!(
                "binary values={} packets={}",
                data.values.len(),
                data.packets
            );
            supervise_event(RecorderSmokeEvent::BinaryCollection {
                values: data.values.len(),
                packets: data.packets,
                data_type: data.data_type,
            });
        }
    }

    fn log_evidence_report(
        recorder_case: &RecorderHilCase<'static>,
        command_sequence: &str,
        summary: Option<RecorderSmokeSummary>,
    ) {
        let mut evidence = BringupEvidence::new(recorder_case.profile)
            .with_firmware_binary("recorder")
            .with_hal_or_runtime("embassy-rp PIO")
            .with_pinout("GP16 SDI-12 data")
            .with_command_sequence(command_sequence);
        if let Some(summary) = summary {
            evidence = evidence.with_recorder_smoke_summary(summary);
        }

        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();
        let report = recorder_case.check_evidence_report(
            &evidence,
            &mut missing,
            &mut timing,
            &mut electrical,
        );
        let mut report_text = String::<EVIDENCE_REPORT_BYTES>::new();

        if write_evidence_report(&mut report_text, &report).is_ok() {
            info!("RP recorder evidence report:\n{=str}", report_text.as_str());
        } else {
            warn!("RP recorder evidence report did not fit log buffer");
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

    fn supervise_event(_event: RecorderSmokeEvent) {
        #[cfg(feature = "usb-supervision")]
        {
            let mut line = String::<128>::new();
            format_usb_event(_event, &mut line);
            let _ = usb_supervision::try_log_line(format_args!("{}", line.as_str()));
        }
    }

    fn log_kind(prefix: &'static str, kind: MeasurementKind) {
        match kind {
            MeasurementKind::Measurement { index, crc } => {
                info!("{=str}: M index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::Concurrent { index, crc } => {
                info!("{=str}: C index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::Continuous { index, crc } => {
                info!("{=str}: R index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::HighVolumeAscii => info!("{=str}: HA", prefix),
            MeasurementKind::HighVolumeBinary => info!("{=str}: HB", prefix),
            MeasurementKind::Verification => info!("{=str}: V", prefix),
        }
    }

    fn supervise_bus(args: core::fmt::Arguments<'_>) {
        #[cfg(feature = "usb-supervision")]
        {
            let _ = usb_supervision::try_log_line(args);
        }
        #[cfg(not(feature = "usb-supervision"))]
        let _ = args;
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

    const fn bus_event_label(event: sdi12_bus::BusEvent) -> &'static str {
        match event {
            sdi12_bus::BusEvent::Break(_) => "break",
            sdi12_bus::BusEvent::Byte(_) => "byte",
            sdi12_bus::BusEvent::Idle(_) => "idle",
            sdi12_bus::BusEvent::ParityError => "parity-error",
            sdi12_bus::BusEvent::FramingError => "framing-error",
            sdi12_bus::BusEvent::BusContention => "bus-contention",
            sdi12_bus::BusEvent::Timeout => "timeout",
        }
    }

    #[cfg(feature = "usb-supervision")]
    fn format_usb_event(event: RecorderSmokeEvent, out: &mut String<128>) {
        out.clear();
        match event {
            RecorderSmokeEvent::StepStarted { step } => {
                let _ = writeln!(out, "step started: {}", step.label());
            }
            RecorderSmokeEvent::StepSkipped { step, reason: _ } => {
                let _ = writeln!(out, "step skipped: {}", step.label());
            }
            RecorderSmokeEvent::AddressQuery { actual } => {
                let _ = writeln!(out, "address query: {}", char::from(actual.as_byte()));
            }
            RecorderSmokeEvent::Acknowledged { address } => {
                let _ = writeln!(out, "acknowledged: {}", char::from(address.as_byte()));
            }
            RecorderSmokeEvent::Identification {
                address,
                compatibility,
            } => {
                let _ = writeln!(
                    out,
                    "identification: address={} version={}.{}",
                    char::from(address.as_byte()),
                    compatibility.major,
                    compatibility.minor
                );
            }
            RecorderSmokeEvent::MeasurementStatus {
                kind,
                address,
                seconds,
                count,
            } => {
                let _ = write!(out, "measurement status: ");
                write_measurement_kind(out, kind);
                let _ = writeln!(
                    out,
                    " address={} seconds={} count={}",
                    char::from(address.as_byte()),
                    seconds,
                    count
                );
            }
            RecorderSmokeEvent::AsciiCollection {
                kind,
                values,
                fragments,
            } => {
                let _ = write!(out, "ASCII collection: ");
                write_measurement_kind(out, kind);
                let _ = writeln!(out, " values={} fragments={}", values, fragments);
            }
            RecorderSmokeEvent::ContinuousData {
                crc,
                address,
                values,
            } => {
                let _ = writeln!(
                    out,
                    "continuous data: crc={} address={} values={}",
                    crc,
                    char::from(address.as_byte()),
                    values
                );
            }
            RecorderSmokeEvent::Metadata {
                kind,
                parameter,
                address,
                fields,
            } => {
                let _ = write!(out, "metadata: ");
                write_measurement_kind(out, kind);
                let _ = writeln!(
                    out,
                    " parameter={} address={} fields={}",
                    parameter,
                    char::from(address.as_byte()),
                    fields
                );
            }
            RecorderSmokeEvent::BinaryCollection {
                values,
                packets,
                data_type,
            } => {
                let _ = write!(
                    out,
                    "binary collection: values={} packets={} type=",
                    values, packets
                );
                write_binary_type(out, data_type);
                let _ = writeln!(out);
            }
        }
    }

    #[cfg(feature = "usb-supervision")]
    fn write_measurement_kind(out: &mut String<128>, kind: MeasurementKind) {
        match kind {
            MeasurementKind::Measurement { index, crc } => {
                let _ = write!(out, "M{} crc={}", index, crc);
            }
            MeasurementKind::Concurrent { index, crc } => {
                let _ = write!(out, "C{} crc={}", index, crc);
            }
            MeasurementKind::Continuous { index, crc } => {
                let _ = write!(out, "R{} crc={}", index, crc);
            }
            MeasurementKind::HighVolumeAscii => {
                let _ = write!(out, "HA");
            }
            MeasurementKind::HighVolumeBinary => {
                let _ = write!(out, "HB");
            }
            MeasurementKind::Verification => {
                let _ = write!(out, "V");
            }
        }
    }

    #[cfg(feature = "usb-supervision")]
    fn write_binary_type(out: &mut String<128>, data_type: Option<BinaryDataType>) {
        let label = match data_type {
            Some(BinaryDataType::I8) => "i8",
            Some(BinaryDataType::I16) => "i16",
            Some(BinaryDataType::I32) => "i32",
            Some(BinaryDataType::F32) => "f32",
            Some(BinaryDataType::F64) => "f64",
            Some(BinaryDataType::InvalidRequest) => "invalid-request",
            Some(BinaryDataType::U8) => "u8",
            Some(BinaryDataType::U16) => "u16",
            Some(BinaryDataType::U32) => "u32",
            Some(BinaryDataType::I64) => "i64",
            Some(BinaryDataType::U64) => "u64",
            None => "mixed-or-none",
        };
        let _ = write!(out, "{label}");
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
