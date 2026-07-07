//! Hardware-agnostic SDI-12 bus traits, frame modes, timing constants, and fake
//! transports.
//!
//! SDI-12 is UART-adjacent but not simply "serial": normal traffic uses 1200
//! baud 7E1, high-volume binary uses 8N1, and compliant recorders/sensors need
//! break generation or detection plus explicit line drive/release behavior. This
//! crate models those capabilities as traits so adapters can expose the pieces a
//! platform actually supports.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]
#![allow(async_fn_in_trait)]

pub use sdi12_core as protocol;

pub mod line;

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Duration {
    micros: u64,
}

impl Duration {
    pub const fn zero() -> Self {
        Self { micros: 0 }
    }

    pub const fn from_micros(micros: u64) -> Self {
        Self { micros }
    }

    pub const fn from_millis(millis: u64) -> Self {
        Self {
            micros: millis.saturating_mul(1_000),
        }
    }

    pub const fn as_micros(self) -> u64 {
        self.micros
    }

    pub const fn as_millis(self) -> u64 {
        self.micros / 1_000
    }

    pub const fn saturating_add(self, other: Self) -> Self {
        Self {
            micros: self.micros.saturating_add(other.micros),
        }
    }

    pub const fn saturating_sub(self, other: Self) -> Self {
        Self {
            micros: self.micros.saturating_sub(other.micros),
        }
    }
}

pub const BAUD_RATE: u32 = 1200;
pub const BIT_TIME_US: u64 = 833;
pub const BYTE_TIME_7E1_US: u64 = 8_333;
pub const BYTE_COMPLETION_ALLOWANCE: Duration = Duration::from_micros(BYTE_TIME_7E1_US);
pub const TIMING_TOLERANCE_US: u64 = 400;
pub const BREAK_MIN: Duration = Duration::from_millis(12);
pub const BREAK_RECOGNIZE_ALWAYS: Duration = Duration::from_millis(12);
pub const BREAK_RECOGNIZE_MIN: Duration =
    Duration::from_micros(BREAK_MIN.as_micros().saturating_sub(TIMING_TOLERANCE_US));
pub const BREAK_RECOGNIZE_NEVER_BELOW_US: u64 = 6_500;
pub const MARK_BEFORE_COMMAND: Duration = Duration::from_micros(8_330);
pub const MARK_RECOGNIZE_MIN: Duration = Duration::from_micros(
    MARK_BEFORE_COMMAND
        .as_micros()
        .saturating_sub(TIMING_TOLERANCE_US),
);
pub const MARK_BEFORE_RESPONSE: Duration = Duration::from_micros(8_330);
// Recorder command marking is intentionally roomier than the spec minimum.
// GPIO bitbang backends can lose usable mark time to interrupt and
// direction-switch jitter, while longer marking remains compliant.
pub const RECORDER_FLOWCHART_MARK_BEFORE_COMMAND: Duration = Duration::from_millis(12);
// Conservative responder marking duration for board-specific adapters that
// choose extra margin over the minimum response-start budget.
pub const SENSOR_FLOWCHART_MARK_BEFORE_RESPONSE: Duration = Duration::from_millis(9);
pub const SENSOR_WAKE_MAX: Duration = Duration::from_millis(100);
pub const RESPONSE_START_MAX: Duration = Duration::from_millis(15);
pub const RESPONSE_START_RECEIVE_MAX: Duration = Duration::from_micros(
    RESPONSE_START_MAX
        .as_micros()
        .saturating_add(TIMING_TOLERANCE_US),
);
pub const RECORDER_RELEASE_MAX: Duration = Duration::from_micros(7_500);
pub const SENSOR_RELEASE_MAX: Duration = Duration::from_micros(7_500);
pub const INTER_CHARACTER_MAX: Duration = Duration::from_micros(1_660);
pub const INTER_CHARACTER_RECEIVE_MAX: Duration = Duration::from_micros(
    INTER_CHARACTER_MAX
        .as_micros()
        .saturating_add(TIMING_TOLERANCE_US),
);
pub const IDLE_BEFORE_BREAK_REQUIRED: Duration = Duration::from_millis(87);
pub const LOW_POWER_IDLE: Duration = Duration::from_millis(100);
pub const RETRY_RESPONSE_WAIT_MIN: Duration = Duration::from_micros(16_670);
pub const EXTENDED_TEXT_INTERLINE_MAX: Duration = Duration::from_millis(150);
pub const RECORDER_FLOWCHART_BREAK: Duration = Duration::from_micros(12_500);
pub const RECORDER_FLOWCHART_RETRY_WINDOW: Duration = Duration::from_micros(112_500);

/// Translate a bus-level byte-start deadline into a complete-byte deadline.
///
/// [`ReadByte`] timeouts bound when the next frame may start on the wire.
/// Byte-oriented peripherals such as UARTs and host serial drivers usually
/// expose the byte only after the stop bit has been sampled, so their internal
/// read timeout must allow one full SDI-12 frame after the requested start
/// deadline.
pub const fn byte_completion_timeout(start_deadline: Duration) -> Duration {
    start_deadline.saturating_add(BYTE_COMPLETION_ALLOWANCE)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum LineState {
    Marking,
    Spacing,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum TxTimingProvenance {
    NotSupported,
    SoftwareTimed,
    HardwareWaveform,
    PeripheralByte,
    DeterministicVirtual,
}

impl TxTimingProvenance {
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotSupported => "not supported",
            Self::SoftwareTimed => "software timed",
            Self::HardwareWaveform => "hardware waveform",
            Self::PeripheralByte => "peripheral byte",
            Self::DeterministicVirtual => "deterministic virtual",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RxTimingProvenance {
    NotSupported,
    SoftwareSampled,
    PeripheralByte,
    HardwareEdge,
    DeterministicVirtual,
}

impl RxTimingProvenance {
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotSupported => "not supported",
            Self::SoftwareSampled => "software sampled",
            Self::PeripheralByte => "peripheral byte",
            Self::HardwareEdge => "hardware edge",
            Self::DeterministicVirtual => "deterministic virtual",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum DetectionProvenance {
    NotSupported,
    SoftwareThreshold,
    SoftwareMeasured,
    HardwareThreshold,
    HardwareMeasured,
    DeterministicVirtual,
}

impl DetectionProvenance {
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotSupported => "not supported",
            Self::SoftwareThreshold => "software threshold",
            Self::SoftwareMeasured => "software measured",
            Self::HardwareThreshold => "hardware threshold",
            Self::HardwareMeasured => "hardware measured",
            Self::DeterministicVirtual => "deterministic virtual",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ReleaseProvenance {
    NotSupported,
    DriveMarking,
    HighImpedance,
    PeripheralControlled,
    ExternalAdapter,
    DeterministicVirtual,
}

impl ReleaseProvenance {
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotSupported => "not supported",
            Self::DriveMarking => "drive marking",
            Self::HighImpedance => "high impedance",
            Self::PeripheralControlled => "peripheral controlled",
            Self::ExternalAdapter => "external adapter",
            Self::DeterministicVirtual => "deterministic virtual",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EchoProvenance {
    Unknown,
    NotApplicable,
    NotHandled,
    Suppressed,
    Drained,
    Verified,
    DeterministicVirtual,
}

impl EchoProvenance {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::NotApplicable => "not applicable",
            Self::NotHandled => "not handled",
            Self::Suppressed => "suppressed",
            Self::Drained => "drained",
            Self::Verified => "verified",
            Self::DeterministicVirtual => "deterministic virtual",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct BusProvenance {
    pub tx_timing: TxTimingProvenance,
    pub rx_timing: RxTimingProvenance,
    pub break_detection: DetectionProvenance,
    pub idle_detection: DetectionProvenance,
    pub release_behavior: ReleaseProvenance,
    pub echo_handling: EchoProvenance,
}

impl BusProvenance {
    pub const UNKNOWN: Self = Self {
        tx_timing: TxTimingProvenance::NotSupported,
        rx_timing: RxTimingProvenance::NotSupported,
        break_detection: DetectionProvenance::NotSupported,
        idle_detection: DetectionProvenance::NotSupported,
        release_behavior: ReleaseProvenance::NotSupported,
        echo_handling: EchoProvenance::Unknown,
    };

    pub const fn new(
        tx_timing: TxTimingProvenance,
        rx_timing: RxTimingProvenance,
        break_detection: DetectionProvenance,
        idle_detection: DetectionProvenance,
        release_behavior: ReleaseProvenance,
        echo_handling: EchoProvenance,
    ) -> Self {
        Self {
            tx_timing,
            rx_timing,
            break_detection,
            idle_detection,
            release_behavior,
            echo_handling,
        }
    }

    pub const fn deterministic_virtual() -> Self {
        Self::new(
            TxTimingProvenance::DeterministicVirtual,
            RxTimingProvenance::DeterministicVirtual,
            DetectionProvenance::DeterministicVirtual,
            DetectionProvenance::DeterministicVirtual,
            ReleaseProvenance::DeterministicVirtual,
            EchoProvenance::DeterministicVirtual,
        )
    }

    pub const fn byte_stream(echo_handling: EchoProvenance) -> Self {
        Self::new(
            TxTimingProvenance::PeripheralByte,
            RxTimingProvenance::PeripheralByte,
            DetectionProvenance::NotSupported,
            DetectionProvenance::NotSupported,
            ReleaseProvenance::ExternalAdapter,
            echo_handling,
        )
    }

    pub const fn software_gpio(release_behavior: ReleaseProvenance) -> Self {
        Self::new(
            TxTimingProvenance::SoftwareTimed,
            RxTimingProvenance::SoftwareSampled,
            DetectionProvenance::SoftwareMeasured,
            DetectionProvenance::SoftwareMeasured,
            release_behavior,
            EchoProvenance::Suppressed,
        )
    }
}

impl Default for BusProvenance {
    fn default() -> Self {
        Self::UNKNOWN
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum FrameMode {
    Ascii7E1,
    PackedAscii7E1Over8N1,
    Binary8N1,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum BusEvent {
    Break(Duration),
    Byte(u8),
    Idle(Duration),
    ParityError,
    FramingError,
    BusContention,
    Timeout,
}

pub trait ErrorType {
    type Error;
}

pub trait DriveLine: ErrorType {
    fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error>;
}

pub trait ReleaseLine: ErrorType {
    fn release_line(&mut self) -> Result<(), Self::Error>;
}

/// Generate the recorder break pulse and leave the bus actively marking.
///
/// SDI-12 commands are sent as break spacing followed by at least one character
/// time of marking before the command bytes. Releasing the line belongs after
/// the command frame, not between the break and the post-break mark.
pub trait SendBreak: DriveLine + Delay {
    fn send_break(&mut self) -> Result<(), Self::Error> {
        self.drive_line(LineState::Spacing)?;
        self.delay(RECORDER_FLOWCHART_BREAK)?;
        self.drive_line(LineState::Marking)
    }
}

impl<T> SendBreak for T where T: DriveLine + Delay {}

pub trait DetectBreak: ErrorType {
    /// Wait for a continuous spacing run.
    ///
    /// Implementations that only recognize a configured threshold may return
    /// that threshold duration. Such values are useful protocol events, but
    /// should not be copied into hardware evidence as measured timing unless
    /// the backend actually measured the elapsed run.
    fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error>;
}

pub trait DetectIdle: ErrorType {
    /// Wait for a continuous marking run.
    ///
    /// Implementations that only recognize a configured threshold may return
    /// that threshold duration. Such values are useful protocol events, but
    /// should not be copied into hardware evidence as measured timing unless
    /// the backend actually measured the elapsed run.
    fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error>;
}

pub trait SetFrameMode: ErrorType {
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error>;
}

pub trait ReadByte: ErrorType {
    /// Wait for the next byte to become available on the SDI-12 bus.
    ///
    /// The timeout is a bus-level availability deadline: it bounds how long the
    /// caller is willing to wait for the next byte to start arriving. It does
    /// not include the time needed to transmit the full byte after the start
    /// bit has been detected. Byte-oriented host APIs that can only wait for a
    /// complete byte should add an appropriate byte-time allowance before
    /// passing the timeout to their underlying driver.
    fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error>;

    /// Wait for the next bus event.
    ///
    /// The timeout has the same availability-deadline semantics as
    /// [`ReadByte::read_byte`]. Implementations that can observe parity,
    /// framing, breaks, or contention should override this method and report
    /// those as [`BusEvent`] variants instead of collapsing them into transport
    /// errors.
    fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        Ok(match self.read_byte(timeout)? {
            Some(byte) => BusEvent::Byte(byte),
            None => BusEvent::Timeout,
        })
    }
}

pub trait WriteByte: ErrorType {
    fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error>;
}

pub trait Flush: ErrorType {
    fn flush(&mut self) -> Result<(), Self::Error>;
}

pub trait Delay: ErrorType {
    fn delay(&mut self, duration: Duration) -> Result<(), Self::Error>;
}

pub trait MonotonicClock: ErrorType {
    fn now(&mut self) -> Result<Duration, Self::Error>;
}

pub trait WaitForEvent: ErrorType {
    fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error>;
}

pub trait BlockingBus:
    SetFrameMode + DriveLine + ReleaseLine + SendBreak + Delay + WriteByte + ReadByte + Flush
{
    fn mark_before_command(&mut self) -> Result<(), Self::Error> {
        self.drive_line(LineState::Marking)?;
        self.delay(RECORDER_FLOWCHART_MARK_BEFORE_COMMAND)
    }

    fn mark_before_response(&mut self) -> Result<(), Self::Error> {
        self.drive_line(LineState::Marking)?;
        self.delay(MARK_BEFORE_RESPONSE)
    }

    fn write_all(&mut self, mode: FrameMode, bytes: &[u8]) -> Result<(), Self::Error> {
        self.set_frame_mode(mode)?;
        for &byte in bytes {
            self.write_byte(byte)?;
        }
        self.flush()
    }
}

impl<T> BlockingBus for T where
    T: SetFrameMode + DriveLine + ReleaseLine + SendBreak + Delay + WriteByte + ReadByte + Flush
{
}

/// Complete blocking bus capability set required by recorder/logger workflows.
pub trait BlockingRecorderBus: BlockingBus + MonotonicClock {}

impl<T> BlockingRecorderBus for T where T: BlockingBus + MonotonicClock {}

pub trait BlockingResponderBus: BlockingBus + WaitForEvent + DetectBreak + DetectIdle {}

impl<T> BlockingResponderBus for T where T: BlockingBus + WaitForEvent + DetectBreak + DetectIdle {}

pub trait PollingBus: ErrorType {
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error>;
    fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error>;
    fn release_line(&mut self) -> Result<(), Self::Error>;
    fn write_byte(&mut self, byte: u8) -> nb::Result<(), Self::Error>;
    fn read_byte(&mut self) -> nb::Result<u8, Self::Error>;
    fn flush(&mut self) -> nb::Result<(), Self::Error>;
}

pub trait PollingResponderBus: PollingBus {
    fn poll_event(&mut self) -> nb::Result<BusEvent, Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncSetFrameMode: ErrorType {
    async fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncDriveLine: ErrorType {
    async fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncReleaseLine: ErrorType {
    async fn release_line(&mut self) -> Result<(), Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncDelay: ErrorType {
    async fn delay(&mut self, duration: Duration) -> Result<(), Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncWriteByte: ErrorType {
    async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncReadByte: ErrorType {
    /// Wait for the next byte to become available on the SDI-12 bus.
    ///
    /// The timeout is a bus-level availability deadline: it bounds how long the
    /// caller is willing to wait for the next byte to start arriving. It does
    /// not include the time needed to transmit the full byte after the start
    /// bit has been detected. Byte-oriented host APIs that can only wait for a
    /// complete byte should add an appropriate byte-time allowance before
    /// passing the timeout to their underlying driver.
    async fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error>;

    /// Wait for the next bus event.
    ///
    /// The timeout has the same availability-deadline semantics as
    /// [`AsyncReadByte::read_byte`]. Implementations that can observe parity,
    /// framing, breaks, or contention should override this method and report
    /// those as [`BusEvent`] variants instead of collapsing them into transport
    /// errors.
    async fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        Ok(match self.read_byte(timeout).await? {
            Some(byte) => BusEvent::Byte(byte),
            None => BusEvent::Timeout,
        })
    }
}

#[cfg(feature = "async")]
pub trait AsyncFlush: ErrorType {
    async fn flush(&mut self) -> Result<(), Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncBus:
    AsyncSetFrameMode
    + AsyncDriveLine
    + AsyncReleaseLine
    + AsyncDelay
    + AsyncWriteByte
    + AsyncReadByte
    + AsyncFlush
{
    /// Generate the recorder break pulse and leave the bus actively marking.
    ///
    /// Callers normally follow this with [`AsyncBus::mark_before_command`] and
    /// release the line only after the command bytes have been flushed.
    async fn send_break(&mut self) -> Result<(), Self::Error> {
        self.drive_line(LineState::Spacing).await?;
        self.delay(RECORDER_FLOWCHART_BREAK).await?;
        self.drive_line(LineState::Marking).await
    }

    async fn mark_before_command(&mut self) -> Result<(), Self::Error> {
        self.drive_line(LineState::Marking).await?;
        self.delay(RECORDER_FLOWCHART_MARK_BEFORE_COMMAND).await
    }

    async fn mark_before_response(&mut self) -> Result<(), Self::Error> {
        self.drive_line(LineState::Marking).await?;
        self.delay(MARK_BEFORE_RESPONSE).await
    }

    async fn write_all(&mut self, mode: FrameMode, bytes: &[u8]) -> Result<(), Self::Error> {
        self.set_frame_mode(mode).await?;
        for &byte in bytes {
            self.write_byte(byte).await?;
        }
        self.flush().await
    }
}

#[cfg(feature = "async")]
impl<T> AsyncBus for T where
    T: AsyncSetFrameMode
        + AsyncDriveLine
        + AsyncReleaseLine
        + AsyncDelay
        + AsyncWriteByte
        + AsyncReadByte
        + AsyncFlush
{
}

#[cfg(feature = "async")]
pub trait AsyncMonotonicClock: ErrorType {
    async fn now(&mut self) -> Result<Duration, Self::Error>;
}

/// Complete async bus capability set required by recorder/logger workflows.
#[cfg(feature = "async")]
pub trait AsyncRecorderBus: AsyncBus + AsyncMonotonicClock {}

#[cfg(feature = "async")]
impl<T> AsyncRecorderBus for T where T: AsyncBus + AsyncMonotonicClock {}

#[cfg(feature = "async")]
pub trait AsyncWaitForEvent: ErrorType {
    async fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncDetectBreak: ErrorType {
    /// Wait for a continuous spacing run.
    ///
    /// Implementations that only recognize a configured threshold may return
    /// that threshold duration. Such values are useful protocol events, but
    /// should not be copied into hardware evidence as measured timing unless
    /// the backend actually measured the elapsed run.
    async fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncDetectIdle: ErrorType {
    /// Wait for a continuous marking run.
    ///
    /// Implementations that only recognize a configured threshold may return
    /// that threshold duration. Such values are useful protocol events, but
    /// should not be copied into hardware evidence as measured timing unless
    /// the backend actually measured the elapsed run.
    async fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error>;
}

#[cfg(feature = "async")]
pub trait AsyncResponderBus:
    AsyncBus + AsyncWaitForEvent + AsyncDetectBreak + AsyncDetectIdle
{
}

#[cfg(feature = "async")]
impl<T> AsyncResponderBus for T where
    T: AsyncBus + AsyncWaitForEvent + AsyncDetectBreak + AsyncDetectIdle
{
}

pub trait SerialLike {
    type Error;

    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error>;
}

#[cfg(feature = "std")]
pub mod fake {
    use super::*;
    use std::collections::VecDeque;
    use std::vec::Vec;

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub enum ReadOp {
        Byte(u8),
        ByteAfter(Duration, u8),
        Idle(Duration),
        Timeout,
        ParityError,
        FramingError,
        BusContention,
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub enum WriteOp {
        SetFrameMode(FrameMode),
        Drive(LineState),
        Release,
        Delay(Duration),
        Byte(FrameMode, u8),
        Flush,
        Read(Duration),
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct WriteRecord {
        pub at: Duration,
        pub op: WriteOp,
    }

    #[derive(Debug, Default)]
    pub struct FakeBus {
        frame_mode: Option<FrameMode>,
        now: Duration,
        reads: VecDeque<ReadOp>,
        events: VecDeque<BusEvent>,
        writes: Vec<WriteOp>,
        write_records: Vec<WriteRecord>,
    }

    impl FakeBus {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn push_read(&mut self, op: ReadOp) {
            self.reads.push_back(op);
        }

        pub fn push_bytes(&mut self, bytes: &[u8]) {
            for &byte in bytes {
                self.push_read(ReadOp::Byte(byte));
            }
        }

        pub fn push_event(&mut self, event: BusEvent) {
            self.events.push_back(event);
        }

        pub fn writes(&self) -> &[WriteOp] {
            &self.writes
        }

        pub fn write_records(&self) -> &[WriteRecord] {
            &self.write_records
        }

        pub fn written_bytes(&self) -> Vec<u8> {
            self.writes
                .iter()
                .filter_map(|op| match *op {
                    WriteOp::Byte(_, byte) => Some(byte),
                    _ => None,
                })
                .collect()
        }

        pub fn current_frame_mode(&self) -> Option<FrameMode> {
            self.frame_mode
        }

        pub fn current_time(&self) -> Duration {
            self.now
        }

        pub fn advance_time(&mut self, duration: Duration) {
            self.now = self.now.saturating_add(duration);
        }

        fn record_write(&mut self, op: WriteOp) {
            self.write_records.push(WriteRecord {
                at: self.now,
                op: op.clone(),
            });
            self.writes.push(op);
        }
    }

    impl ErrorType for FakeBus {
        type Error = ::core::convert::Infallible;
    }

    impl SetFrameMode for FakeBus {
        fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            self.frame_mode = Some(mode);
            self.record_write(WriteOp::SetFrameMode(mode));
            Ok(())
        }
    }

    impl DriveLine for FakeBus {
        fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.record_write(WriteOp::Drive(state));
            Ok(())
        }
    }

    impl ReleaseLine for FakeBus {
        fn release_line(&mut self) -> Result<(), Self::Error> {
            self.record_write(WriteOp::Release);
            Ok(())
        }
    }

    impl Delay for FakeBus {
        fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
            self.record_write(WriteOp::Delay(duration));
            self.advance_time(duration);
            Ok(())
        }
    }

    impl WriteByte for FakeBus {
        fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
            self.record_write(WriteOp::Byte(
                self.frame_mode.unwrap_or(FrameMode::Ascii7E1),
                byte,
            ));
            self.advance_time(Duration::from_micros(BYTE_TIME_7E1_US));
            Ok(())
        }
    }

    impl ReadByte for FakeBus {
        fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            self.record_write(WriteOp::Read(timeout));
            match self.reads.pop_front() {
                Some(ReadOp::Byte(byte)) => Ok(Some(byte)),
                Some(ReadOp::ByteAfter(delay, byte)) => {
                    if delay > timeout {
                        self.advance_time(timeout);
                        self.reads
                            .push_front(ReadOp::ByteAfter(delay.saturating_sub(timeout), byte));
                        Ok(None)
                    } else {
                        self.advance_time(delay);
                        Ok(Some(byte))
                    }
                }
                Some(ReadOp::Idle(duration)) => {
                    if duration > timeout {
                        self.advance_time(timeout);
                        self.reads
                            .push_front(ReadOp::Idle(duration.saturating_sub(timeout)));
                    } else {
                        self.advance_time(duration);
                    }
                    Ok(None)
                }
                Some(
                    ReadOp::Timeout
                    | ReadOp::ParityError
                    | ReadOp::FramingError
                    | ReadOp::BusContention,
                )
                | None => {
                    self.advance_time(timeout);
                    Ok(None)
                }
            }
        }

        fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            self.record_write(WriteOp::Read(timeout));
            match self.reads.pop_front() {
                Some(ReadOp::Byte(byte)) => Ok(BusEvent::Byte(byte)),
                Some(ReadOp::ByteAfter(delay, byte)) => {
                    if delay > timeout {
                        self.advance_time(timeout);
                        self.reads
                            .push_front(ReadOp::ByteAfter(delay.saturating_sub(timeout), byte));
                        Ok(BusEvent::Timeout)
                    } else {
                        self.advance_time(delay);
                        Ok(BusEvent::Byte(byte))
                    }
                }
                Some(ReadOp::Idle(duration)) => {
                    if duration > timeout {
                        self.advance_time(timeout);
                        self.reads
                            .push_front(ReadOp::Idle(duration.saturating_sub(timeout)));
                        Ok(BusEvent::Timeout)
                    } else {
                        self.advance_time(duration);
                        Ok(BusEvent::Idle(duration))
                    }
                }
                Some(ReadOp::ParityError) => Ok(BusEvent::ParityError),
                Some(ReadOp::FramingError) => Ok(BusEvent::FramingError),
                Some(ReadOp::BusContention) => Ok(BusEvent::BusContention),
                Some(ReadOp::Timeout) | None => {
                    self.advance_time(timeout);
                    Ok(BusEvent::Timeout)
                }
            }
        }
    }

    impl Flush for FakeBus {
        fn flush(&mut self) -> Result<(), Self::Error> {
            self.record_write(WriteOp::Flush);
            Ok(())
        }
    }

    impl MonotonicClock for FakeBus {
        fn now(&mut self) -> Result<Duration, Self::Error> {
            Ok(self.now)
        }
    }

    impl WaitForEvent for FakeBus {
        fn wait_for_event(&mut self, _timeout: Duration) -> Result<BusEvent, Self::Error> {
            Ok(self.events.pop_front().unwrap_or(BusEvent::Timeout))
        }
    }

    impl DetectBreak for FakeBus {
        fn wait_for_break(&mut self, _timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            Ok(match self.events.pop_front() {
                Some(BusEvent::Break(duration)) => Some(duration),
                _ => None,
            })
        }
    }

    impl DetectIdle for FakeBus {
        fn wait_for_idle(&mut self, _timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            Ok(match self.events.pop_front() {
                Some(BusEvent::Idle(duration)) => Some(duration),
                _ => None,
            })
        }
    }

    #[cfg(feature = "async")]
    impl AsyncSetFrameMode for FakeBus {
        async fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            SetFrameMode::set_frame_mode(self, mode)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncDriveLine for FakeBus {
        async fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
            DriveLine::drive_line(self, state)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncReleaseLine for FakeBus {
        async fn release_line(&mut self) -> Result<(), Self::Error> {
            ReleaseLine::release_line(self)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncDelay for FakeBus {
        async fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
            Delay::delay(self, duration)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncWriteByte for FakeBus {
        async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
            WriteByte::write_byte(self, byte)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncReadByte for FakeBus {
        async fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            ReadByte::read_byte(self, timeout)
        }

        async fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            ReadByte::read_event(self, timeout)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncFlush for FakeBus {
        async fn flush(&mut self) -> Result<(), Self::Error> {
            Flush::flush(self)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncMonotonicClock for FakeBus {
        async fn now(&mut self) -> Result<Duration, Self::Error> {
            MonotonicClock::now(self)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncWaitForEvent for FakeBus {
        async fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            WaitForEvent::wait_for_event(self, timeout)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncDetectBreak for FakeBus {
        async fn wait_for_break(
            &mut self,
            timeout: Duration,
        ) -> Result<Option<Duration>, Self::Error> {
            DetectBreak::wait_for_break(self, timeout)
        }
    }

    #[cfg(feature = "async")]
    impl AsyncDetectIdle for FakeBus {
        async fn wait_for_idle(
            &mut self,
            timeout: Duration,
        ) -> Result<Option<Duration>, Self::Error> {
            DetectIdle::wait_for_idle(self, timeout)
        }
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use fake::{FakeBus, WriteOp};

    #[cfg(feature = "async")]
    fn block_on<F>(future: F) -> F::Output
    where
        F: std::future::Future,
    {
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        let mut future = std::boxed::Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                std::task::Poll::Ready(output) => return output,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn break_drives_spacing_then_marks() {
        let mut bus = FakeBus::new();
        SendBreak::send_break(&mut bus).unwrap();
        assert_eq!(
            bus.writes(),
            &[
                WriteOp::Drive(LineState::Spacing),
                WriteOp::Delay(RECORDER_FLOWCHART_BREAK),
                WriteOp::Drive(LineState::Marking)
            ]
        );
    }

    #[test]
    fn mark_helpers_use_generated_timing_margin() {
        let mut bus = FakeBus::new();
        BlockingBus::mark_before_command(&mut bus).unwrap();
        BlockingBus::mark_before_response(&mut bus).unwrap();

        assert_eq!(
            bus.writes(),
            &[
                WriteOp::Drive(LineState::Marking),
                WriteOp::Delay(RECORDER_FLOWCHART_MARK_BEFORE_COMMAND),
                WriteOp::Drive(LineState::Marking),
                WriteOp::Delay(MARK_BEFORE_RESPONSE),
            ]
        );
        assert!(RECORDER_FLOWCHART_MARK_BEFORE_COMMAND >= MARK_BEFORE_COMMAND);
        assert!(SENSOR_FLOWCHART_MARK_BEFORE_RESPONSE >= MARK_BEFORE_RESPONSE);
    }

    #[test]
    fn write_all_records_frame_mode() {
        let mut bus = FakeBus::new();
        BlockingBus::write_all(&mut bus, FrameMode::Binary8N1, &[1, 2]).unwrap();
        assert_eq!(bus.current_frame_mode(), Some(FrameMode::Binary8N1));
        assert_eq!(bus.written_bytes(), vec![1, 2]);

        BlockingBus::write_all(&mut bus, FrameMode::PackedAscii7E1Over8N1, &[3]).unwrap();
        assert_eq!(
            bus.current_frame_mode(),
            Some(FrameMode::PackedAscii7E1Over8N1)
        );
    }

    #[test]
    fn fake_bus_timestamps_writes_and_advances_byte_time() {
        let mut bus = FakeBus::new();
        BlockingBus::write_all(&mut bus, FrameMode::Ascii7E1, b"0!").unwrap();

        let byte_starts: Vec<_> = bus
            .write_records()
            .iter()
            .filter_map(|record| match &record.op {
                WriteOp::Byte(_, byte) => Some((*byte, record.at)),
                _ => None,
            })
            .collect();

        assert_eq!(
            byte_starts,
            vec![
                (b'0', Duration::zero()),
                (b'!', Duration::from_micros(BYTE_TIME_7E1_US))
            ]
        );
        assert_eq!(
            bus.current_time(),
            Duration::from_micros(BYTE_TIME_7E1_US * 2)
        );
    }

    #[test]
    fn byte_completion_timeout_adds_one_frame_allowance() {
        assert_eq!(
            byte_completion_timeout(INTER_CHARACTER_MAX),
            Duration::from_micros(INTER_CHARACTER_MAX.as_micros() + BYTE_TIME_7E1_US)
        );
        assert_eq!(
            byte_completion_timeout(RESPONSE_START_MAX),
            Duration::from_micros(RESPONSE_START_MAX.as_micros() + BYTE_TIME_7E1_US)
        );
    }

    #[test]
    fn fake_bus_reports_timed_break_and_idle_events() {
        let mut bus = FakeBus::new();
        bus.push_event(BusEvent::Break(BREAK_MIN));
        assert_eq!(
            DetectBreak::wait_for_break(&mut bus, SENSOR_WAKE_MAX).unwrap(),
            Some(BREAK_MIN)
        );

        bus.push_event(BusEvent::Idle(LOW_POWER_IDLE));
        assert_eq!(
            DetectIdle::wait_for_idle(&mut bus, SENSOR_WAKE_MAX).unwrap(),
            Some(LOW_POWER_IDLE)
        );

        assert_eq!(
            WaitForEvent::wait_for_event(&mut bus, SENSOR_WAKE_MAX).unwrap(),
            BusEvent::Timeout
        );
    }

    #[test]
    fn fake_bus_advances_deterministic_time() {
        let mut bus = FakeBus::new();
        assert_eq!(bus.current_time(), Duration::zero());

        Delay::delay(&mut bus, Duration::from_millis(10)).unwrap();
        assert_eq!(bus.current_time(), Duration::from_millis(10));
        assert_eq!(
            MonotonicClock::now(&mut bus).unwrap(),
            Duration::from_millis(10)
        );
        assert_eq!(
            bus.current_time().saturating_sub(Duration::from_millis(7)),
            Duration::from_millis(3)
        );
        assert_eq!(
            Duration::from_millis(3).saturating_sub(Duration::from_millis(7)),
            Duration::zero()
        );

        bus.push_read(fake::ReadOp::Byte(b'0'));
        assert_eq!(
            ReadByte::read_byte(&mut bus, RESPONSE_START_MAX).unwrap(),
            Some(b'0')
        );
        assert_eq!(bus.current_time(), Duration::from_millis(10));

        bus.push_read(fake::ReadOp::Timeout);
        assert_eq!(
            ReadByte::read_byte(&mut bus, RESPONSE_START_MAX).unwrap(),
            None
        );
        assert_eq!(
            bus.current_time(),
            Duration::from_millis(10).saturating_add(RESPONSE_START_MAX)
        );
    }

    #[test]
    fn duration_from_millis_saturates() {
        assert_eq!(Duration::from_millis(u64::MAX).as_micros(), u64::MAX);
    }

    #[test]
    fn fake_bus_delayed_byte_respects_read_timeout() {
        let mut bus = FakeBus::new();
        bus.push_read(fake::ReadOp::ByteAfter(Duration::from_millis(10), b'0'));

        assert_eq!(
            ReadByte::read_byte(&mut bus, Duration::from_millis(5)).unwrap(),
            None
        );
        assert_eq!(bus.current_time(), Duration::from_millis(5));
        assert_eq!(
            ReadByte::read_byte(&mut bus, Duration::from_millis(5)).unwrap(),
            Some(b'0')
        );
        assert_eq!(bus.current_time(), Duration::from_millis(10));
    }

    #[test]
    fn fake_bus_read_event_reports_wire_failures() {
        let mut bus = FakeBus::new();
        bus.push_read(fake::ReadOp::ParityError);
        bus.push_read(fake::ReadOp::FramingError);
        bus.push_read(fake::ReadOp::BusContention);
        bus.push_read(fake::ReadOp::Byte(b'0'));

        assert_eq!(
            ReadByte::read_event(&mut bus, RESPONSE_START_MAX).unwrap(),
            BusEvent::ParityError
        );
        assert_eq!(
            ReadByte::read_event(&mut bus, RESPONSE_START_MAX).unwrap(),
            BusEvent::FramingError
        );
        assert_eq!(
            ReadByte::read_event(&mut bus, RESPONSE_START_MAX).unwrap(),
            BusEvent::BusContention
        );
        assert_eq!(
            ReadByte::read_event(&mut bus, RESPONSE_START_MAX).unwrap(),
            BusEvent::Byte(b'0')
        );
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_fake_bus_mirrors_blocking_capabilities() {
        let mut bus = FakeBus::new();
        bus.push_read(fake::ReadOp::ParityError);
        bus.push_event(BusEvent::Break(BREAK_MIN));
        bus.push_event(BusEvent::Idle(LOW_POWER_IDLE));

        block_on(async {
            AsyncBus::send_break(&mut bus).await.unwrap();
            AsyncBus::write_all(&mut bus, FrameMode::Binary8N1, &[1, 2])
                .await
                .unwrap();
            assert_eq!(
                AsyncReadByte::read_event(&mut bus, RESPONSE_START_MAX)
                    .await
                    .unwrap(),
                BusEvent::ParityError
            );
            assert_eq!(
                AsyncDetectBreak::wait_for_break(&mut bus, SENSOR_WAKE_MAX)
                    .await
                    .unwrap(),
                Some(BREAK_MIN)
            );
            assert_eq!(
                AsyncDetectIdle::wait_for_idle(&mut bus, SENSOR_WAKE_MAX)
                    .await
                    .unwrap(),
                Some(LOW_POWER_IDLE)
            );
            assert_eq!(
                AsyncMonotonicClock::now(&mut bus).await.unwrap(),
                bus.current_time()
            );
        });

        assert_eq!(bus.current_frame_mode(), Some(FrameMode::Binary8N1));
        assert_eq!(bus.written_bytes(), vec![1, 2]);
        assert!(bus.writes().contains(&WriteOp::Drive(LineState::Spacing)));
    }
}
