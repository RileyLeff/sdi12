//! Hardware-in-the-loop profiles and evidence records.
//!
//! These types do not validate hardware by themselves. They give board firmware,
//! ignored HIL tests, and bench notes a common vocabulary for recording what was
//! actually measured before an adapter is marked hardware-validated.

use core::fmt;
use heapless::{String, Vec};
use sdi12_bus::{
    BIT_TIME_US, BREAK_MIN, BusProvenance, Duration, MARK_BEFORE_COMMAND, MARK_BEFORE_RESPONSE,
    RECORDER_RELEASE_MAX, RESPONSE_START_MAX, SENSOR_RELEASE_MAX,
};

#[cfg(feature = "async")]
use crate::run_async_recorder_smoke;
use crate::{
    BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, NoopObserver,
    RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeObserver, RecorderSmokeOptions,
    RecorderSmokeSummary, run_recorder_smoke, write_bringup_demo_sensor_command_sequence,
};

pub const TRANSMITTER_ON_SOURCE_RESISTANCE_MIN_OHMS: u32 = 1_000;
pub const TRANSMITTER_ON_SOURCE_RESISTANCE_MAX_OHMS: u32 = 2_000;
pub const TRANSMITTER_OFF_RESISTANCE_MIN_OHMS: u32 = 160_000;
pub const TRANSMITTER_OFF_RESISTANCE_MAX_OHMS: u32 = 360_000;
pub const MAX_DATA_LINE_SLEW_RATE_MV_PER_US: u32 = 1_500;
pub const DATA_LINE_MARKING_MIN_MV: i32 = -500;
pub const DATA_LINE_MARKING_MAX_MV: i32 = 1_000;
pub const DATA_LINE_SPACING_MIN_MV: i32 = 3_500;
pub const DATA_LINE_SPACING_MAX_MV: i32 = 5_500;
pub const BUS_POWER_MIN_MV: u32 = 9_600;
pub const BUS_POWER_MAX_MV: u32 = 16_000;
/// Section 7 timing values have a +/-0.40 ms tolerance.
///
/// This applies to protocol intervals such as break, mark, response start, and
/// line release timing. It is not used as the baud/bit-period acceptance band.
pub const SECTION_7_TIMING_TOLERANCE: Duration = Duration::from_micros(400);
/// Strict project bench gate for measured 1200-baud bit periods.
///
/// One 1200-baud bit is about 833 us, so using the Section 7 +/-0.40 ms timing
/// tolerance as a bit-period band would allow almost half-bit skew. Keep this
/// gate tight until a platform-specific UART/PIO tolerance policy is added.
pub const BIT_PERIOD_TOLERANCE: Duration = Duration::from_micros(40);

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum HardwareRole {
    Recorder,
    Sensor,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum BoardFamily<'a> {
    RpPico,
    RpPicoW,
    RpPico2,
    RpPico2W,
    Stm32NucleoH7s3l8,
    Esp32S3Wroom1,
    LinuxSbc,
    HostSerial,
    Other(&'a str),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Counterpart<'a> {
    KnownGoodSensor(&'a str),
    KnownGoodRecorder(&'a str),
    Board {
        family: BoardFamily<'a>,
        role: HardwareRole,
        label: &'a str,
    },
    Unknown,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum BackendDetail<'a> {
    RpPio { pio: &'a str },
    RpTimerGpioBitbang { timer: &'a str },
    Stm32UsartGpioTimer { uart: &'a str, timer: &'a str },
    Stm32PackedUartGpioTimer { uart: &'a str, timer: &'a str },
    Stm32TimerGpioBitbang { timer: &'a str },
    EspUartGpioTimer { uart: &'a str, timer: &'a str },
    EspPackedUartGpioTimer { uart: &'a str, timer: &'a str },
    EspRmtGpio { rmt_channel: &'a str },
    EspRmtUartRx { rmt_channel: &'a str, uart: &'a str },
    EspTimerGpioBitbang { timer: &'a str },
    Other(&'a str),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct HardwareProfile<'a> {
    pub label: &'a str,
    pub board: BoardFamily<'a>,
    pub role: HardwareRole,
    pub adapter_crate: &'a str,
    pub backend: Option<&'a str>,
    pub backend_detail: Option<BackendDetail<'a>>,
    pub target_triple: Option<&'a str>,
    pub data_pin: Option<&'a str>,
    pub interface_circuit: Option<&'a str>,
    pub counterpart: Counterpart<'a>,
    pub capabilities: BusProvenance,
}

impl<'a> HardwareProfile<'a> {
    pub const fn new(
        label: &'a str,
        board: BoardFamily<'a>,
        role: HardwareRole,
        adapter_crate: &'a str,
    ) -> Self {
        Self {
            label,
            board,
            role,
            adapter_crate,
            backend: None,
            backend_detail: None,
            target_triple: None,
            data_pin: None,
            interface_circuit: None,
            counterpart: Counterpart::Unknown,
            capabilities: BusProvenance::UNKNOWN,
        }
    }

    pub const fn with_backend(mut self, backend: &'a str) -> Self {
        self.backend = Some(backend);
        self
    }

    pub const fn with_backend_detail(mut self, backend_detail: BackendDetail<'a>) -> Self {
        self.backend_detail = Some(backend_detail);
        self
    }

    pub const fn with_target_triple(mut self, target_triple: &'a str) -> Self {
        self.target_triple = Some(target_triple);
        self
    }

    pub const fn with_data_pin(mut self, data_pin: &'a str) -> Self {
        self.data_pin = Some(data_pin);
        self
    }

    pub const fn with_interface_circuit(mut self, interface_circuit: &'a str) -> Self {
        self.interface_circuit = Some(interface_circuit);
        self
    }

    pub const fn with_counterpart(mut self, counterpart: Counterpart<'a>) -> Self {
        self.counterpart = counterpart;
        self
    }

    pub const fn with_capabilities(mut self, capabilities: BusProvenance) -> Self {
        self.capabilities = capabilities;
        self
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RecorderHilCase<'a> {
    pub profile: HardwareProfile<'a>,
    pub options: RecorderSmokeOptions,
}

impl<'a> RecorderHilCase<'a> {
    pub const fn new(profile: HardwareProfile<'a>, options: RecorderSmokeOptions) -> Self {
        Self { profile, options }
    }

    pub fn run_with_observer<B, O, const BUF: usize>(
        &self,
        recorder: &mut sdi12_recorder::Recorder<B>,
        buf: &mut Vec<u8, BUF>,
        observer: &mut O,
    ) -> sdi12_recorder::Result<RecorderSmokeSummary, B::Error>
    where
        B: sdi12_bus::BlockingBus + sdi12_bus::MonotonicClock,
        O: RecorderSmokeObserver,
    {
        run_recorder_smoke(recorder, self.options, buf, observer)
    }

    pub fn run<B, const BUF: usize>(
        &self,
        recorder: &mut sdi12_recorder::Recorder<B>,
        buf: &mut Vec<u8, BUF>,
    ) -> sdi12_recorder::Result<RecorderSmokeSummary, B::Error>
    where
        B: sdi12_bus::BlockingBus + sdi12_bus::MonotonicClock,
    {
        let mut observer = NoopObserver;
        self.run_with_observer(recorder, buf, &mut observer)
    }

    #[cfg(feature = "async")]
    pub async fn run_async_with_observer<B, O, const BUF: usize>(
        &self,
        recorder: &mut sdi12_recorder::AsyncRecorder<B>,
        buf: &mut Vec<u8, BUF>,
        observer: &mut O,
    ) -> sdi12_recorder::Result<RecorderSmokeSummary, B::Error>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
        O: RecorderSmokeObserver,
    {
        run_async_recorder_smoke(recorder, self.options, buf, observer).await
    }

    #[cfg(feature = "async")]
    pub async fn run_async<B, const BUF: usize>(
        &self,
        recorder: &mut sdi12_recorder::AsyncRecorder<B>,
        buf: &mut Vec<u8, BUF>,
    ) -> sdi12_recorder::Result<RecorderSmokeSummary, B::Error>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        let mut observer = NoopObserver;
        self.run_async_with_observer(recorder, buf, &mut observer)
            .await
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct SensorHilCase<'a> {
    pub profile: HardwareProfile<'a>,
}

impl<'a> SensorHilCase<'a> {
    pub const fn new(profile: HardwareProfile<'a>) -> Self {
        Self { profile }
    }

    pub fn serve_one<H, B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &self,
        responder: &mut sdi12_sensor::Responder<H>,
        bus: &mut B,
    ) -> core::result::Result<
        sdi12_sensor::ServeOutcome,
        sdi12_sensor::RuntimeError<B::Error, H::Error>,
    >
    where
        H: sdi12_sensor::SensorHandler,
        B: sdi12_bus::BlockingResponderBus + sdi12_bus::MonotonicClock,
    {
        responder.serve_one::<B, CMD, ASCII, BINARY>(bus)
    }

    pub fn serve_one_without_break<
        H,
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &self,
        responder: &mut sdi12_sensor::Responder<H>,
        bus: &mut B,
    ) -> core::result::Result<
        sdi12_sensor::ServeOutcome,
        sdi12_sensor::RuntimeError<B::Error, H::Error>,
    >
    where
        H: sdi12_sensor::SensorHandler,
        B: sdi12_bus::BlockingBus + sdi12_bus::MonotonicClock,
    {
        responder.serve_one_without_break::<B, CMD, ASCII, BINARY>(bus)
    }

    #[cfg(feature = "async")]
    pub async fn serve_one_async<H, B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &self,
        responder: &mut sdi12_sensor::AsyncResponder<H>,
        bus: &mut B,
    ) -> core::result::Result<
        sdi12_sensor::ServeOutcome,
        sdi12_sensor::RuntimeError<B::Error, H::Error>,
    >
    where
        H: sdi12_sensor::AsyncSensorHandler,
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        responder.serve_one::<B, CMD, ASCII, BINARY>(bus).await
    }

    #[cfg(feature = "async")]
    pub async fn serve_one_without_break_async<
        H,
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &self,
        responder: &mut sdi12_sensor::AsyncResponder<H>,
        bus: &mut B,
    ) -> core::result::Result<
        sdi12_sensor::ServeOutcome,
        sdi12_sensor::RuntimeError<B::Error, H::Error>,
    >
    where
        H: sdi12_sensor::AsyncSensorHandler,
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        responder
            .serve_one_without_break::<B, CMD, ASCII, BINARY>(bus)
            .await
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct TimingEvidence {
    /// Measured recorder-generated break spacing duration.
    pub recorder_break: Option<Duration>,
    /// Measured responder-visible break duration.
    ///
    /// Do not populate this from a detector that only returns the configured
    /// recognition threshold; use an external capture or a timestamping backend.
    pub detected_break: Option<Duration>,
    /// Measured responder-visible post-break marking-idle duration.
    ///
    /// Do not populate this from a detector that only returns the configured
    /// recognition threshold; use an external capture or a timestamping backend.
    pub detected_idle_before_command: Option<Duration>,
    /// Measured recorder-driven mark before the command bytes.
    pub mark_before_command: Option<Duration>,
    /// Measured sensor-driven mark before the response bytes.
    pub mark_before_response: Option<Duration>,
    /// Measured 1200-baud ASCII 7E1 bit period.
    pub ascii_bit_period: Option<Duration>,
    /// Measured 1200-baud binary 8N1 bit period.
    pub binary_bit_period: Option<Duration>,
    /// Measured delay from command stop bit to first response start bit.
    pub response_start_latency: Option<Duration>,
    /// Measured recorder line-release latency after command transmission.
    pub recorder_release: Option<Duration>,
    /// Measured sensor line-release latency after response transmission.
    pub sensor_release: Option<Duration>,
}

impl TimingEvidence {
    pub const fn expected_bit_period() -> Duration {
        Duration::from_micros(BIT_TIME_US)
    }

    pub const fn minimum_bit_period() -> Duration {
        Self::expected_bit_period().saturating_sub(BIT_PERIOD_TOLERANCE)
    }

    pub const fn maximum_bit_period() -> Duration {
        Self::expected_bit_period().saturating_add(BIT_PERIOD_TOLERANCE)
    }

    pub fn check_limits<const N: usize>(&self, out: &mut Vec<TimingLimitIssue, N>) -> usize {
        let mut count = 0;
        if let Some(duration) = self.recorder_break {
            if duration.as_micros() < BREAK_MIN.as_micros() {
                push_issue(
                    out,
                    &mut count,
                    TimingLimitIssue::RecorderBreakTooShort {
                        measured: duration,
                        minimum: BREAK_MIN,
                    },
                );
            }
        }
        if let Some(duration) = self.detected_break {
            if duration.as_micros() < BREAK_MIN.as_micros() {
                push_issue(
                    out,
                    &mut count,
                    TimingLimitIssue::DetectedBreakTooShort {
                        measured: duration,
                        minimum: BREAK_MIN,
                    },
                );
            }
        }
        if let Some(duration) = self.detected_idle_before_command {
            if duration.as_micros() < MARK_BEFORE_COMMAND.as_micros() {
                push_issue(
                    out,
                    &mut count,
                    TimingLimitIssue::DetectedIdleBeforeCommandTooShort {
                        measured: duration,
                        minimum: MARK_BEFORE_COMMAND,
                    },
                );
            }
        }
        if let Some(duration) = self.mark_before_command {
            if duration.as_micros() < MARK_BEFORE_COMMAND.as_micros() {
                push_issue(
                    out,
                    &mut count,
                    TimingLimitIssue::MarkBeforeCommandTooShort {
                        measured: duration,
                        minimum: MARK_BEFORE_COMMAND,
                    },
                );
            }
        }
        if let Some(duration) = self.mark_before_response {
            if duration.as_micros() < MARK_BEFORE_RESPONSE.as_micros() {
                push_issue(
                    out,
                    &mut count,
                    TimingLimitIssue::MarkBeforeResponseTooShort {
                        measured: duration,
                        minimum: MARK_BEFORE_RESPONSE,
                    },
                );
            }
        }
        check_bit_period(self.ascii_bit_period, BitPeriodKind::Ascii, out, &mut count);
        check_bit_period(
            self.binary_bit_period,
            BitPeriodKind::Binary,
            out,
            &mut count,
        );
        if let Some(duration) = self.response_start_latency {
            if duration.as_micros() > RESPONSE_START_MAX.as_micros() {
                push_issue(
                    out,
                    &mut count,
                    TimingLimitIssue::ResponseStartTooLate {
                        measured: duration,
                        maximum: RESPONSE_START_MAX,
                    },
                );
            }
        }
        if let Some(duration) = self.recorder_release {
            if duration.as_micros() > RECORDER_RELEASE_MAX.as_micros() {
                push_issue(
                    out,
                    &mut count,
                    TimingLimitIssue::RecorderReleaseTooLate {
                        measured: duration,
                        maximum: RECORDER_RELEASE_MAX,
                    },
                );
            }
        }
        if let Some(duration) = self.sensor_release {
            if duration.as_micros() > SENSOR_RELEASE_MAX.as_micros() {
                push_issue(
                    out,
                    &mut count,
                    TimingLimitIssue::SensorReleaseTooLate {
                        measured: duration,
                        maximum: SENSOR_RELEASE_MAX,
                    },
                );
            }
        }
        count
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum TimingLimitIssue {
    RecorderBreakTooShort {
        measured: Duration,
        minimum: Duration,
    },
    DetectedBreakTooShort {
        measured: Duration,
        minimum: Duration,
    },
    DetectedIdleBeforeCommandTooShort {
        measured: Duration,
        minimum: Duration,
    },
    MarkBeforeCommandTooShort {
        measured: Duration,
        minimum: Duration,
    },
    MarkBeforeResponseTooShort {
        measured: Duration,
        minimum: Duration,
    },
    AsciiBitPeriodTooShort {
        measured: Duration,
        minimum: Duration,
    },
    AsciiBitPeriodTooLong {
        measured: Duration,
        maximum: Duration,
    },
    BinaryBitPeriodTooShort {
        measured: Duration,
        minimum: Duration,
    },
    BinaryBitPeriodTooLong {
        measured: Duration,
        maximum: Duration,
    },
    ResponseStartTooLate {
        measured: Duration,
        maximum: Duration,
    },
    RecorderReleaseTooLate {
        measured: Duration,
        maximum: Duration,
    },
    SensorReleaseTooLate {
        measured: Duration,
        maximum: Duration,
    },
}

impl TimingLimitIssue {
    pub const fn label(self) -> &'static str {
        match self {
            Self::RecorderBreakTooShort { .. } => "recorder break too short",
            Self::DetectedBreakTooShort { .. } => "detected break too short",
            Self::DetectedIdleBeforeCommandTooShort { .. } => {
                "detected idle before command too short"
            }
            Self::MarkBeforeCommandTooShort { .. } => "mark before command too short",
            Self::MarkBeforeResponseTooShort { .. } => "mark before response too short",
            Self::AsciiBitPeriodTooShort { .. } => "ASCII bit period too short",
            Self::AsciiBitPeriodTooLong { .. } => "ASCII bit period too long",
            Self::BinaryBitPeriodTooShort { .. } => "binary bit period too short",
            Self::BinaryBitPeriodTooLong { .. } => "binary bit period too long",
            Self::ResponseStartTooLate { .. } => "response start too late",
            Self::RecorderReleaseTooLate { .. } => "recorder release too late",
            Self::SensorReleaseTooLate { .. } => "sensor release too late",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum BitPeriodKind {
    Ascii,
    Binary,
}

fn check_bit_period<const N: usize>(
    measured: Option<Duration>,
    kind: BitPeriodKind,
    out: &mut Vec<TimingLimitIssue, N>,
    count: &mut usize,
) {
    let Some(measured) = measured else {
        return;
    };
    let minimum = TimingEvidence::minimum_bit_period();
    let maximum = TimingEvidence::maximum_bit_period();
    if measured.as_micros() < minimum.as_micros() {
        let issue = match kind {
            BitPeriodKind::Ascii => TimingLimitIssue::AsciiBitPeriodTooShort { measured, minimum },
            BitPeriodKind::Binary => {
                TimingLimitIssue::BinaryBitPeriodTooShort { measured, minimum }
            }
        };
        push_issue(out, count, issue);
    }
    if measured.as_micros() > maximum.as_micros() {
        let issue = match kind {
            BitPeriodKind::Ascii => TimingLimitIssue::AsciiBitPeriodTooLong { measured, maximum },
            BitPeriodKind::Binary => TimingLimitIssue::BinaryBitPeriodTooLong { measured, maximum },
        };
        push_issue(out, count, issue);
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct ElectricalEvidence {
    pub transmitter_on_source_resistance_ohms: Option<u32>,
    pub transmitter_off_resistance_ohms: Option<u32>,
    pub data_line_marking_mv: Option<i32>,
    pub data_line_spacing_mv: Option<i32>,
    pub data_line_slew_rate_mv_per_us: Option<u32>,
    pub loaded_bus_power_mv: Option<u32>,
}

impl ElectricalEvidence {
    pub fn check_limits<const N: usize>(&self, out: &mut Vec<ElectricalLimitIssue, N>) -> usize {
        let mut count = 0;
        if let Some(ohms) = self.transmitter_on_source_resistance_ohms {
            if ohms <= TRANSMITTER_ON_SOURCE_RESISTANCE_MIN_OHMS {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::TransmitterOnSourceResistanceTooLow {
                        measured_ohms: ohms,
                        minimum_ohms: TRANSMITTER_ON_SOURCE_RESISTANCE_MIN_OHMS,
                    },
                );
            }
            if ohms >= TRANSMITTER_ON_SOURCE_RESISTANCE_MAX_OHMS {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::TransmitterOnSourceResistanceTooHigh {
                        measured_ohms: ohms,
                        maximum_ohms: TRANSMITTER_ON_SOURCE_RESISTANCE_MAX_OHMS,
                    },
                );
            }
        }
        if let Some(ohms) = self.transmitter_off_resistance_ohms {
            if ohms < TRANSMITTER_OFF_RESISTANCE_MIN_OHMS {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::TransmitterOffResistanceTooLow {
                        measured_ohms: ohms,
                        minimum_ohms: TRANSMITTER_OFF_RESISTANCE_MIN_OHMS,
                    },
                );
            }
            if ohms > TRANSMITTER_OFF_RESISTANCE_MAX_OHMS {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::TransmitterOffResistanceTooHigh {
                        measured_ohms: ohms,
                        maximum_ohms: TRANSMITTER_OFF_RESISTANCE_MAX_OHMS,
                    },
                );
            }
        }
        if let Some(mv) = self.data_line_marking_mv {
            if mv < DATA_LINE_MARKING_MIN_MV {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::DataLineMarkingVoltageTooLow {
                        measured_mv: mv,
                        minimum_mv: DATA_LINE_MARKING_MIN_MV,
                    },
                );
            }
            if mv > DATA_LINE_MARKING_MAX_MV {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::DataLineMarkingVoltageTooHigh {
                        measured_mv: mv,
                        maximum_mv: DATA_LINE_MARKING_MAX_MV,
                    },
                );
            }
        }
        if let Some(mv) = self.data_line_spacing_mv {
            if mv < DATA_LINE_SPACING_MIN_MV {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::DataLineSpacingVoltageTooLow {
                        measured_mv: mv,
                        minimum_mv: DATA_LINE_SPACING_MIN_MV,
                    },
                );
            }
            if mv > DATA_LINE_SPACING_MAX_MV {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::DataLineSpacingVoltageTooHigh {
                        measured_mv: mv,
                        maximum_mv: DATA_LINE_SPACING_MAX_MV,
                    },
                );
            }
        }
        if let Some(mv_per_us) = self.data_line_slew_rate_mv_per_us {
            if mv_per_us > MAX_DATA_LINE_SLEW_RATE_MV_PER_US {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::DataLineSlewRateTooHigh {
                        measured_mv_per_us: mv_per_us,
                        maximum_mv_per_us: MAX_DATA_LINE_SLEW_RATE_MV_PER_US,
                    },
                );
            }
        }
        if let Some(mv) = self.loaded_bus_power_mv {
            if mv < BUS_POWER_MIN_MV {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::LoadedBusPowerTooLow {
                        measured_mv: mv,
                        minimum_mv: BUS_POWER_MIN_MV,
                    },
                );
            }
            if mv > BUS_POWER_MAX_MV {
                push_issue(
                    out,
                    &mut count,
                    ElectricalLimitIssue::LoadedBusPowerTooHigh {
                        measured_mv: mv,
                        maximum_mv: BUS_POWER_MAX_MV,
                    },
                );
            }
        }
        count
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ElectricalLimitIssue {
    TransmitterOnSourceResistanceTooLow {
        measured_ohms: u32,
        minimum_ohms: u32,
    },
    TransmitterOnSourceResistanceTooHigh {
        measured_ohms: u32,
        maximum_ohms: u32,
    },
    TransmitterOffResistanceTooLow {
        measured_ohms: u32,
        minimum_ohms: u32,
    },
    TransmitterOffResistanceTooHigh {
        measured_ohms: u32,
        maximum_ohms: u32,
    },
    DataLineMarkingVoltageTooLow {
        measured_mv: i32,
        minimum_mv: i32,
    },
    DataLineMarkingVoltageTooHigh {
        measured_mv: i32,
        maximum_mv: i32,
    },
    DataLineSpacingVoltageTooLow {
        measured_mv: i32,
        minimum_mv: i32,
    },
    DataLineSpacingVoltageTooHigh {
        measured_mv: i32,
        maximum_mv: i32,
    },
    DataLineSlewRateTooHigh {
        measured_mv_per_us: u32,
        maximum_mv_per_us: u32,
    },
    LoadedBusPowerTooLow {
        measured_mv: u32,
        minimum_mv: u32,
    },
    LoadedBusPowerTooHigh {
        measured_mv: u32,
        maximum_mv: u32,
    },
}

impl ElectricalLimitIssue {
    pub const fn label(self) -> &'static str {
        match self {
            Self::TransmitterOnSourceResistanceTooLow { .. } => {
                "transmitter-on source resistance too low"
            }
            Self::TransmitterOnSourceResistanceTooHigh { .. } => {
                "transmitter-on source resistance too high"
            }
            Self::TransmitterOffResistanceTooLow { .. } => "transmitter-off resistance too low",
            Self::TransmitterOffResistanceTooHigh { .. } => "transmitter-off resistance too high",
            Self::DataLineMarkingVoltageTooLow { .. } => "data-line marking voltage too low",
            Self::DataLineMarkingVoltageTooHigh { .. } => "data-line marking voltage too high",
            Self::DataLineSpacingVoltageTooLow { .. } => "data-line spacing voltage too low",
            Self::DataLineSpacingVoltageTooHigh { .. } => "data-line spacing voltage too high",
            Self::DataLineSlewRateTooHigh { .. } => "data-line slew rate too high",
            Self::LoadedBusPowerTooLow { .. } => "loaded bus power too low",
            Self::LoadedBusPowerTooHigh { .. } => "loaded bus power too high",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct EvidenceCheckSummary {
    pub missing_required_fields: usize,
    pub timing_limit_issues: usize,
    pub electrical_limit_issues: usize,
}

impl EvidenceCheckSummary {
    pub const fn passed(self) -> bool {
        self.missing_required_fields == 0
            && self.timing_limit_issues == 0
            && self.electrical_limit_issues == 0
    }

    pub const fn evidence_status(self) -> &'static str {
        if self.passed() {
            "COMPLETE"
        } else if self.timing_limit_issues > 0 || self.electrical_limit_issues > 0 {
            "OUT_OF_LIMITS"
        } else {
            "INCOMPLETE"
        }
    }

    pub const fn total_issues(self) -> usize {
        self.missing_required_fields + self.timing_limit_issues + self.electrical_limit_issues
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct EvidenceReport<'a> {
    pub summary: EvidenceCheckSummary,
    pub capabilities: BusProvenance,
    pub missing_required_fields: &'a [EvidenceField],
    pub timing_limit_issues: &'a [TimingLimitIssue],
    pub electrical_limit_issues: &'a [ElectricalLimitIssue],
}

impl<'a> EvidenceReport<'a> {
    pub const fn new(
        summary: EvidenceCheckSummary,
        missing_required_fields: &'a [EvidenceField],
        timing_limit_issues: &'a [TimingLimitIssue],
        electrical_limit_issues: &'a [ElectricalLimitIssue],
    ) -> Self {
        Self {
            summary,
            capabilities: BusProvenance::UNKNOWN,
            missing_required_fields,
            timing_limit_issues,
            electrical_limit_issues,
        }
    }

    pub const fn passed(&self) -> bool {
        self.summary.passed()
    }

    pub const fn with_capabilities(mut self, capabilities: BusProvenance) -> Self {
        self.capabilities = capabilities;
        self
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct BringupEvidence<'a> {
    pub profile: HardwareProfile<'a>,
    pub git_commit: Option<&'a str>,
    pub firmware_binary: Option<&'a str>,
    pub hal_or_runtime: Option<&'a str>,
    pub pinout: Option<&'a str>,
    pub wiring: Option<&'a str>,
    pub command_sequence: Option<&'a str>,
    pub parsed_output: Option<&'a str>,
    pub timing: TimingEvidence,
    pub electrical: ElectricalEvidence,
    pub scope_captures: Option<&'a str>,
    pub limitations: Option<&'a str>,
    pub next_action: Option<&'a str>,
    pub recorder_smoke_summary: Option<RecorderSmokeSummary>,
}

impl<'a> BringupEvidence<'a> {
    pub const fn new(profile: HardwareProfile<'a>) -> Self {
        Self {
            profile,
            git_commit: None,
            firmware_binary: None,
            hal_or_runtime: None,
            pinout: None,
            wiring: None,
            command_sequence: None,
            parsed_output: None,
            timing: TimingEvidence {
                recorder_break: None,
                detected_break: None,
                detected_idle_before_command: None,
                mark_before_command: None,
                mark_before_response: None,
                ascii_bit_period: None,
                binary_bit_period: None,
                response_start_latency: None,
                recorder_release: None,
                sensor_release: None,
            },
            electrical: ElectricalEvidence {
                transmitter_on_source_resistance_ohms: None,
                transmitter_off_resistance_ohms: None,
                data_line_marking_mv: None,
                data_line_spacing_mv: None,
                data_line_slew_rate_mv_per_us: None,
                loaded_bus_power_mv: None,
            },
            scope_captures: None,
            limitations: None,
            next_action: None,
            recorder_smoke_summary: None,
        }
    }

    pub const fn with_git_commit(mut self, git_commit: &'a str) -> Self {
        self.git_commit = Some(git_commit);
        self
    }

    pub const fn with_firmware_binary(mut self, firmware_binary: &'a str) -> Self {
        self.firmware_binary = Some(firmware_binary);
        self
    }

    pub const fn with_hal_or_runtime(mut self, hal_or_runtime: &'a str) -> Self {
        self.hal_or_runtime = Some(hal_or_runtime);
        self
    }

    pub const fn with_pinout(mut self, pinout: &'a str) -> Self {
        self.pinout = Some(pinout);
        self
    }

    pub const fn with_wiring(mut self, wiring: &'a str) -> Self {
        self.wiring = Some(wiring);
        self
    }

    pub const fn with_command_sequence(mut self, command_sequence: &'a str) -> Self {
        self.command_sequence = Some(command_sequence);
        self
    }

    pub const fn with_parsed_output(mut self, parsed_output: &'a str) -> Self {
        self.parsed_output = Some(parsed_output);
        self
    }

    pub const fn with_timing(mut self, timing: TimingEvidence) -> Self {
        self.timing = timing;
        self
    }

    pub const fn with_electrical(mut self, electrical: ElectricalEvidence) -> Self {
        self.electrical = electrical;
        self
    }

    pub const fn with_scope_captures(mut self, scope_captures: &'a str) -> Self {
        self.scope_captures = Some(scope_captures);
        self
    }

    pub const fn with_limitations(mut self, limitations: &'a str) -> Self {
        self.limitations = Some(limitations);
        self
    }

    pub const fn with_next_action(mut self, next_action: &'a str) -> Self {
        self.next_action = Some(next_action);
        self
    }

    pub const fn with_recorder_smoke_summary(
        mut self,
        recorder_smoke_summary: RecorderSmokeSummary,
    ) -> Self {
        self.recorder_smoke_summary = Some(recorder_smoke_summary);
        self
    }

    pub fn missing_required_fields<const N: usize>(
        &self,
        out: &mut Vec<EvidenceField, N>,
    ) -> usize {
        let mut count = 0;
        if !required_text_is_present(self.profile.target_triple) {
            push_issue(out, &mut count, EvidenceField::TargetTriple);
        }
        if !required_text_is_present(self.profile.backend) {
            push_issue(out, &mut count, EvidenceField::Backend);
        }
        if requires_backend_detail(self.profile.board)
            && !backend_detail_is_valid_for_profile(&self.profile)
        {
            push_issue(out, &mut count, EvidenceField::BackendDetail);
        }
        if !required_text_is_present(self.profile.data_pin) {
            push_issue(out, &mut count, EvidenceField::DataPin);
        }
        if !required_text_is_present(self.profile.interface_circuit) {
            push_issue(out, &mut count, EvidenceField::InterfaceCircuit);
        }
        if !counterpart_is_valid(self.profile.counterpart) {
            push_issue(out, &mut count, EvidenceField::Counterpart);
        }
        if !required_text_is_present(self.git_commit) {
            push_issue(out, &mut count, EvidenceField::GitCommit);
        }
        if !required_text_is_present(self.firmware_binary) {
            push_issue(out, &mut count, EvidenceField::FirmwareBinary);
        }
        if !required_text_is_present(self.hal_or_runtime) {
            push_issue(out, &mut count, EvidenceField::HalOrRuntime);
        }
        if !required_text_is_present(self.pinout) {
            push_issue(out, &mut count, EvidenceField::Pinout);
        }
        if !required_text_is_present(self.wiring) {
            push_issue(out, &mut count, EvidenceField::Wiring);
        }
        if !required_text_is_present(self.command_sequence) {
            push_issue(out, &mut count, EvidenceField::CommandSequence);
        }
        if !required_text_is_present(self.parsed_output) {
            push_issue(out, &mut count, EvidenceField::ParsedOutput);
        }
        if !required_text_is_present(self.scope_captures) {
            push_issue(out, &mut count, EvidenceField::ScopeCaptures);
        }
        if !required_text_is_present(self.limitations) {
            push_issue(out, &mut count, EvidenceField::Limitations);
        }
        if !required_text_is_present(self.next_action) {
            push_issue(out, &mut count, EvidenceField::NextAction);
        }
        match self.profile.role {
            HardwareRole::Recorder => {
                if self.timing.recorder_break.is_none() {
                    push_issue(out, &mut count, EvidenceField::RecorderBreakTiming);
                }
                if self.timing.mark_before_command.is_none() {
                    push_issue(out, &mut count, EvidenceField::MarkBeforeCommandTiming);
                }
                if self.timing.ascii_bit_period.is_none() {
                    push_issue(out, &mut count, EvidenceField::AsciiBitPeriod);
                }
                if self.timing.recorder_release.is_none() {
                    push_issue(out, &mut count, EvidenceField::RecorderReleaseTiming);
                }
                if self.recorder_smoke_summary.is_none() {
                    push_issue(out, &mut count, EvidenceField::RecorderSmokeSummary);
                }
            }
            HardwareRole::Sensor => {
                if self.timing.detected_break.is_none() {
                    push_issue(out, &mut count, EvidenceField::DetectedBreakTiming);
                }
                if self.timing.detected_idle_before_command.is_none() {
                    push_issue(out, &mut count, EvidenceField::DetectedIdleTiming);
                }
                if self.timing.mark_before_response.is_none() {
                    push_issue(out, &mut count, EvidenceField::MarkBeforeResponseTiming);
                }
                if self.timing.response_start_latency.is_none() {
                    push_issue(out, &mut count, EvidenceField::ResponseStartLatency);
                }
                if self.timing.sensor_release.is_none() {
                    push_issue(out, &mut count, EvidenceField::SensorReleaseTiming);
                }
            }
        }
        if self
            .electrical
            .transmitter_on_source_resistance_ohms
            .is_none()
        {
            push_issue(
                out,
                &mut count,
                EvidenceField::TransmitterOnSourceResistance,
            );
        }
        if self.electrical.transmitter_off_resistance_ohms.is_none() {
            push_issue(out, &mut count, EvidenceField::TransmitterOffResistance);
        }
        if self.electrical.data_line_marking_mv.is_none() {
            push_issue(out, &mut count, EvidenceField::DataLineMarkingVoltage);
        }
        if self.electrical.data_line_spacing_mv.is_none() {
            push_issue(out, &mut count, EvidenceField::DataLineSpacingVoltage);
        }
        if self.electrical.data_line_slew_rate_mv_per_us.is_none() {
            push_issue(out, &mut count, EvidenceField::DataLineSlewRate);
        }
        if self.electrical.loaded_bus_power_mv.is_none() {
            push_issue(out, &mut count, EvidenceField::LoadedBusPower);
        }
        count
    }

    pub fn missing_required_fields_for_recorder_options<const N: usize>(
        &self,
        options: RecorderSmokeOptions,
        out: &mut Vec<EvidenceField, N>,
    ) -> usize {
        let mut count = self.missing_required_fields(out);
        if matches!(self.profile.role, HardwareRole::Recorder)
            && self
                .recorder_smoke_summary
                .is_some_and(|summary| !recorder_smoke_summary_matches_options(summary, options))
        {
            push_issue(out, &mut count, EvidenceField::RecorderSmokeSummary);
        }
        if matches!(self.profile.role, HardwareRole::Recorder)
            && self.command_sequence.is_some_and(|commands| {
                !recorder_command_sequence_matches_options(commands, options)
            })
        {
            push_issue(out, &mut count, EvidenceField::CommandSequence);
        }
        if matches!(self.profile.role, HardwareRole::Recorder)
            && options.high_volume_binary
            && self.timing.binary_bit_period.is_none()
        {
            push_issue(out, &mut count, EvidenceField::BinaryBitPeriod);
        }
        count
    }

    pub fn check<const MISSING: usize, const TIMING: usize, const ELECTRICAL: usize>(
        &self,
        missing: &mut Vec<EvidenceField, MISSING>,
        timing_issues: &mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceCheckSummary {
        EvidenceCheckSummary {
            missing_required_fields: self.missing_required_fields(missing),
            timing_limit_issues: self.timing.check_limits(timing_issues),
            electrical_limit_issues: self.electrical.check_limits(electrical_issues),
        }
    }

    pub fn check_report<
        'report,
        const MISSING: usize,
        const TIMING: usize,
        const ELECTRICAL: usize,
    >(
        &self,
        missing: &'report mut Vec<EvidenceField, MISSING>,
        timing_issues: &'report mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &'report mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceReport<'report> {
        missing.clear();
        timing_issues.clear();
        electrical_issues.clear();

        let summary = self.check(missing, timing_issues, electrical_issues);
        EvidenceReport::new(
            summary,
            missing.as_slice(),
            timing_issues.as_slice(),
            electrical_issues.as_slice(),
        )
        .with_capabilities(self.profile.capabilities)
    }

    pub fn check_for_recorder_options<
        const MISSING: usize,
        const TIMING: usize,
        const ELECTRICAL: usize,
    >(
        &self,
        options: RecorderSmokeOptions,
        missing: &mut Vec<EvidenceField, MISSING>,
        timing_issues: &mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceCheckSummary {
        EvidenceCheckSummary {
            missing_required_fields: self
                .missing_required_fields_for_recorder_options(options, missing),
            timing_limit_issues: self.timing.check_limits(timing_issues),
            electrical_limit_issues: self.electrical.check_limits(electrical_issues),
        }
    }

    pub fn check_report_for_recorder_options<
        'report,
        const MISSING: usize,
        const TIMING: usize,
        const ELECTRICAL: usize,
    >(
        &self,
        options: RecorderSmokeOptions,
        missing: &'report mut Vec<EvidenceField, MISSING>,
        timing_issues: &'report mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &'report mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceReport<'report> {
        missing.clear();
        timing_issues.clear();
        electrical_issues.clear();

        let summary =
            self.check_for_recorder_options(options, missing, timing_issues, electrical_issues);
        EvidenceReport::new(
            summary,
            missing.as_slice(),
            timing_issues.as_slice(),
            electrical_issues.as_slice(),
        )
        .with_capabilities(self.profile.capabilities)
    }
}

impl<'a> RecorderHilCase<'a> {
    pub fn write_command_sequence<const N: usize>(
        &self,
        out: &mut String<N>,
    ) -> sdi12_core::Result<()> {
        self.options.write_command_sequence(out)
    }

    pub fn missing_required_evidence_fields<const N: usize>(
        &self,
        evidence: &BringupEvidence<'_>,
        out: &mut Vec<EvidenceField, N>,
    ) -> usize {
        let mut count = 0;
        if !hardware_profiles_match(&self.profile, &evidence.profile) {
            push_issue(out, &mut count, EvidenceField::Profile);
        }
        count + evidence.missing_required_fields_for_recorder_options(self.options, out)
    }

    pub fn check_evidence<const MISSING: usize, const TIMING: usize, const ELECTRICAL: usize>(
        &self,
        evidence: &BringupEvidence<'_>,
        missing: &mut Vec<EvidenceField, MISSING>,
        timing_issues: &mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceCheckSummary {
        EvidenceCheckSummary {
            missing_required_fields: self.missing_required_evidence_fields(evidence, missing),
            timing_limit_issues: evidence.timing.check_limits(timing_issues),
            electrical_limit_issues: evidence.electrical.check_limits(electrical_issues),
        }
    }

    pub fn check_evidence_report<
        'report,
        const MISSING: usize,
        const TIMING: usize,
        const ELECTRICAL: usize,
    >(
        &self,
        evidence: &BringupEvidence<'_>,
        missing: &'report mut Vec<EvidenceField, MISSING>,
        timing_issues: &'report mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &'report mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceReport<'report> {
        missing.clear();
        timing_issues.clear();
        electrical_issues.clear();

        let summary = self.check_evidence(evidence, missing, timing_issues, electrical_issues);
        EvidenceReport::new(
            summary,
            missing.as_slice(),
            timing_issues.as_slice(),
            electrical_issues.as_slice(),
        )
        .with_capabilities(evidence.profile.capabilities)
    }
}

impl<'a> SensorHilCase<'a> {
    pub fn write_demo_command_sequence<const N: usize>(
        &self,
        address: sdi12_core::Address,
        out: &mut String<N>,
    ) -> sdi12_core::Result<()> {
        write_bringup_demo_sensor_command_sequence(address, out)
    }

    pub fn missing_required_evidence_fields<const N: usize>(
        &self,
        evidence: &BringupEvidence<'_>,
        out: &mut Vec<EvidenceField, N>,
    ) -> usize {
        let mut count = 0;
        if !hardware_profiles_match(&self.profile, &evidence.profile) {
            push_issue(out, &mut count, EvidenceField::Profile);
        }
        count + evidence.missing_required_fields(out)
    }

    pub fn missing_required_demo_sensor_evidence_fields<const N: usize>(
        &self,
        address: sdi12_core::Address,
        evidence: &BringupEvidence<'_>,
        out: &mut Vec<EvidenceField, N>,
    ) -> usize {
        let mut count = self.missing_required_evidence_fields(evidence, out);
        if matches!(evidence.profile.role, HardwareRole::Sensor)
            && evidence.command_sequence.is_some_and(|commands| {
                required_text_is_present(Some(commands))
                    && !demo_sensor_command_sequence_matches(address, commands)
            })
        {
            push_issue(out, &mut count, EvidenceField::CommandSequence);
        }
        count
    }

    pub fn check_evidence<const MISSING: usize, const TIMING: usize, const ELECTRICAL: usize>(
        &self,
        evidence: &BringupEvidence<'_>,
        missing: &mut Vec<EvidenceField, MISSING>,
        timing_issues: &mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceCheckSummary {
        EvidenceCheckSummary {
            missing_required_fields: self.missing_required_evidence_fields(evidence, missing),
            timing_limit_issues: evidence.timing.check_limits(timing_issues),
            electrical_limit_issues: evidence.electrical.check_limits(electrical_issues),
        }
    }

    pub fn check_evidence_report<
        'report,
        const MISSING: usize,
        const TIMING: usize,
        const ELECTRICAL: usize,
    >(
        &self,
        evidence: &BringupEvidence<'_>,
        missing: &'report mut Vec<EvidenceField, MISSING>,
        timing_issues: &'report mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &'report mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceReport<'report> {
        missing.clear();
        timing_issues.clear();
        electrical_issues.clear();

        let summary = self.check_evidence(evidence, missing, timing_issues, electrical_issues);
        EvidenceReport::new(
            summary,
            missing.as_slice(),
            timing_issues.as_slice(),
            electrical_issues.as_slice(),
        )
        .with_capabilities(evidence.profile.capabilities)
    }

    pub fn check_demo_sensor_evidence<
        const MISSING: usize,
        const TIMING: usize,
        const ELECTRICAL: usize,
    >(
        &self,
        address: sdi12_core::Address,
        evidence: &BringupEvidence<'_>,
        missing: &mut Vec<EvidenceField, MISSING>,
        timing_issues: &mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceCheckSummary {
        EvidenceCheckSummary {
            missing_required_fields: self
                .missing_required_demo_sensor_evidence_fields(address, evidence, missing),
            timing_limit_issues: evidence.timing.check_limits(timing_issues),
            electrical_limit_issues: evidence.electrical.check_limits(electrical_issues),
        }
    }

    pub fn check_demo_sensor_evidence_report<
        'report,
        const MISSING: usize,
        const TIMING: usize,
        const ELECTRICAL: usize,
    >(
        &self,
        address: sdi12_core::Address,
        evidence: &BringupEvidence<'_>,
        missing: &'report mut Vec<EvidenceField, MISSING>,
        timing_issues: &'report mut Vec<TimingLimitIssue, TIMING>,
        electrical_issues: &'report mut Vec<ElectricalLimitIssue, ELECTRICAL>,
    ) -> EvidenceReport<'report> {
        missing.clear();
        timing_issues.clear();
        electrical_issues.clear();

        let summary = self.check_demo_sensor_evidence(
            address,
            evidence,
            missing,
            timing_issues,
            electrical_issues,
        );
        EvidenceReport::new(
            summary,
            missing.as_slice(),
            timing_issues.as_slice(),
            electrical_issues.as_slice(),
        )
        .with_capabilities(evidence.profile.capabilities)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EvidenceField {
    Profile,
    TargetTriple,
    Backend,
    BackendDetail,
    DataPin,
    InterfaceCircuit,
    Counterpart,
    GitCommit,
    FirmwareBinary,
    HalOrRuntime,
    Pinout,
    Wiring,
    CommandSequence,
    ParsedOutput,
    ScopeCaptures,
    Limitations,
    NextAction,
    RecorderBreakTiming,
    DetectedBreakTiming,
    DetectedIdleTiming,
    MarkBeforeCommandTiming,
    MarkBeforeResponseTiming,
    AsciiBitPeriod,
    BinaryBitPeriod,
    RecorderReleaseTiming,
    ResponseStartLatency,
    SensorReleaseTiming,
    RecorderSmokeSummary,
    TransmitterOnSourceResistance,
    TransmitterOffResistance,
    DataLineMarkingVoltage,
    DataLineSpacingVoltage,
    DataLineSlewRate,
    LoadedBusPower,
}

impl EvidenceField {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::TargetTriple => "target triple",
            Self::Backend => "backend",
            Self::BackendDetail => "backend detail",
            Self::DataPin => "data pin",
            Self::InterfaceCircuit => "interface circuit",
            Self::Counterpart => "counterpart",
            Self::GitCommit => "git commit",
            Self::FirmwareBinary => "firmware binary",
            Self::HalOrRuntime => "HAL or runtime",
            Self::Pinout => "pinout",
            Self::Wiring => "wiring",
            Self::CommandSequence => "command sequence",
            Self::ParsedOutput => "parsed output",
            Self::ScopeCaptures => "scope captures",
            Self::Limitations => "limitations",
            Self::NextAction => "next action",
            Self::RecorderBreakTiming => "recorder break timing",
            Self::DetectedBreakTiming => "detected break timing",
            Self::DetectedIdleTiming => "detected idle timing",
            Self::MarkBeforeCommandTiming => "mark before command timing",
            Self::MarkBeforeResponseTiming => "mark before response timing",
            Self::AsciiBitPeriod => "ASCII bit period",
            Self::BinaryBitPeriod => "binary bit period",
            Self::RecorderReleaseTiming => "recorder release timing",
            Self::ResponseStartLatency => "response start latency",
            Self::SensorReleaseTiming => "sensor release timing",
            Self::RecorderSmokeSummary => "recorder smoke summary",
            Self::TransmitterOnSourceResistance => "transmitter-on source resistance",
            Self::TransmitterOffResistance => "transmitter-off resistance",
            Self::DataLineMarkingVoltage => "data-line marking voltage",
            Self::DataLineSpacingVoltage => "data-line spacing voltage",
            Self::DataLineSlewRate => "data-line slew rate",
            Self::LoadedBusPower => "loaded bus power",
        }
    }
}

pub fn write_evidence_report<W: fmt::Write>(
    out: &mut W,
    report: &EvidenceReport<'_>,
) -> fmt::Result {
    let status = report.summary.evidence_status();
    writeln!(out, "hardware evidence: {status}")?;
    writeln!(out, "total issues: {}", report.summary.total_issues())?;

    write_evidence_field_section(
        out,
        "missing required fields",
        report.summary.missing_required_fields,
        report.missing_required_fields,
    )?;
    write_timing_issue_section(
        out,
        "timing limit issues",
        report.summary.timing_limit_issues,
        report.timing_limit_issues,
    )?;
    write_electrical_issue_section(
        out,
        "electrical limit issues",
        report.summary.electrical_limit_issues,
        report.electrical_limit_issues,
    )?;
    write_capability_provenance_section(out, report.capabilities)
}

fn write_capability_provenance_section<W: fmt::Write>(
    out: &mut W,
    capabilities: BusProvenance,
) -> fmt::Result {
    writeln!(out, "capability provenance:")?;
    writeln!(out, "  - TX timing: {}", capabilities.tx_timing.label())?;
    writeln!(out, "  - RX timing: {}", capabilities.rx_timing.label())?;
    writeln!(
        out,
        "  - break detection: {}",
        capabilities.break_detection.label()
    )?;
    writeln!(
        out,
        "  - idle detection: {}",
        capabilities.idle_detection.label()
    )?;
    writeln!(
        out,
        "  - release behavior: {}",
        capabilities.release_behavior.label()
    )?;
    writeln!(
        out,
        "  - echo handling: {}",
        capabilities.echo_handling.label()
    )
}

fn write_evidence_field_section<W: fmt::Write>(
    out: &mut W,
    title: &str,
    total: usize,
    fields: &[EvidenceField],
) -> fmt::Result {
    writeln!(out, "{title}: {total}")?;
    for field in fields {
        writeln!(out, "  - {}", field.label())?;
    }
    write_truncated_count(
        out,
        total,
        fields.len(),
        "missing required field",
        "missing required fields",
    )
}

fn write_timing_issue_section<W: fmt::Write>(
    out: &mut W,
    title: &str,
    total: usize,
    issues: &[TimingLimitIssue],
) -> fmt::Result {
    writeln!(out, "{title}: {total}")?;
    for issue in issues {
        out.write_str("  - ")?;
        write_timing_issue(out, *issue)?;
        out.write_str("\n")?;
    }
    write_truncated_count(
        out,
        total,
        issues.len(),
        "timing limit issue",
        "timing limit issues",
    )
}

fn write_electrical_issue_section<W: fmt::Write>(
    out: &mut W,
    title: &str,
    total: usize,
    issues: &[ElectricalLimitIssue],
) -> fmt::Result {
    writeln!(out, "{title}: {total}")?;
    for issue in issues {
        out.write_str("  - ")?;
        write_electrical_issue(out, *issue)?;
        out.write_str("\n")?;
    }
    write_truncated_count(
        out,
        total,
        issues.len(),
        "electrical limit issue",
        "electrical limit issues",
    )
}

fn write_truncated_count<W: fmt::Write>(
    out: &mut W,
    total: usize,
    shown: usize,
    singular: &str,
    plural: &str,
) -> fmt::Result {
    if total > shown {
        let remaining = total - shown;
        let noun = if remaining == 1 { singular } else { plural };
        writeln!(out, "  - ... {remaining} more {noun} not stored")?;
    }
    Ok(())
}

fn write_timing_issue<W: fmt::Write>(out: &mut W, issue: TimingLimitIssue) -> fmt::Result {
    match issue {
        TimingLimitIssue::RecorderBreakTooShort { measured, minimum }
        | TimingLimitIssue::DetectedBreakTooShort { measured, minimum }
        | TimingLimitIssue::DetectedIdleBeforeCommandTooShort { measured, minimum }
        | TimingLimitIssue::MarkBeforeCommandTooShort { measured, minimum }
        | TimingLimitIssue::MarkBeforeResponseTooShort { measured, minimum }
        | TimingLimitIssue::AsciiBitPeriodTooShort { measured, minimum }
        | TimingLimitIssue::BinaryBitPeriodTooShort { measured, minimum } => write!(
            out,
            "{} (measured {} us, minimum {} us)",
            issue.label(),
            measured.as_micros(),
            minimum.as_micros()
        ),
        TimingLimitIssue::AsciiBitPeriodTooLong { measured, maximum }
        | TimingLimitIssue::BinaryBitPeriodTooLong { measured, maximum }
        | TimingLimitIssue::ResponseStartTooLate { measured, maximum }
        | TimingLimitIssue::RecorderReleaseTooLate { measured, maximum }
        | TimingLimitIssue::SensorReleaseTooLate { measured, maximum } => write!(
            out,
            "{} (measured {} us, maximum {} us)",
            issue.label(),
            measured.as_micros(),
            maximum.as_micros()
        ),
    }
}

fn write_electrical_issue<W: fmt::Write>(out: &mut W, issue: ElectricalLimitIssue) -> fmt::Result {
    match issue {
        ElectricalLimitIssue::TransmitterOnSourceResistanceTooLow {
            measured_ohms,
            minimum_ohms,
        }
        | ElectricalLimitIssue::TransmitterOffResistanceTooLow {
            measured_ohms,
            minimum_ohms,
        } => write!(
            out,
            "{} (measured {measured_ohms} ohms, minimum {minimum_ohms} ohms)",
            issue.label()
        ),
        ElectricalLimitIssue::TransmitterOnSourceResistanceTooHigh {
            measured_ohms,
            maximum_ohms,
        }
        | ElectricalLimitIssue::TransmitterOffResistanceTooHigh {
            measured_ohms,
            maximum_ohms,
        } => write!(
            out,
            "{} (measured {measured_ohms} ohms, maximum {maximum_ohms} ohms)",
            issue.label()
        ),
        ElectricalLimitIssue::DataLineMarkingVoltageTooLow {
            measured_mv,
            minimum_mv,
        }
        | ElectricalLimitIssue::DataLineSpacingVoltageTooLow {
            measured_mv,
            minimum_mv,
        } => write!(
            out,
            "{} (measured {measured_mv} mV, minimum {minimum_mv} mV)",
            issue.label()
        ),
        ElectricalLimitIssue::DataLineMarkingVoltageTooHigh {
            measured_mv,
            maximum_mv,
        }
        | ElectricalLimitIssue::DataLineSpacingVoltageTooHigh {
            measured_mv,
            maximum_mv,
        } => write!(
            out,
            "{} (measured {measured_mv} mV, maximum {maximum_mv} mV)",
            issue.label()
        ),
        ElectricalLimitIssue::DataLineSlewRateTooHigh {
            measured_mv_per_us,
            maximum_mv_per_us,
        } => write!(
            out,
            "{} (measured {measured_mv_per_us} mV/us, maximum {maximum_mv_per_us} mV/us)",
            issue.label()
        ),
        ElectricalLimitIssue::LoadedBusPowerTooLow {
            measured_mv,
            minimum_mv,
        } => write!(
            out,
            "{} (measured {measured_mv} mV, minimum {minimum_mv} mV)",
            issue.label()
        ),
        ElectricalLimitIssue::LoadedBusPowerTooHigh {
            measured_mv,
            maximum_mv,
        } => write!(
            out,
            "{} (measured {measured_mv} mV, maximum {maximum_mv} mV)",
            issue.label()
        ),
    }
}

fn requires_backend_detail(board: BoardFamily<'_>) -> bool {
    matches!(
        board,
        BoardFamily::RpPico
            | BoardFamily::RpPicoW
            | BoardFamily::RpPico2
            | BoardFamily::RpPico2W
            | BoardFamily::Stm32NucleoH7s3l8
            | BoardFamily::Esp32S3Wroom1
    )
}

fn hardware_profiles_match(left: &HardwareProfile<'_>, right: &HardwareProfile<'_>) -> bool {
    left.label == right.label
        && board_family_matches(left.board, right.board)
        && left.role == right.role
        && left.adapter_crate == right.adapter_crate
        && left.backend == right.backend
        && backend_detail_matches(left.backend_detail, right.backend_detail)
        && left.target_triple == right.target_triple
        && left.data_pin == right.data_pin
        && left.interface_circuit == right.interface_circuit
        && counterpart_matches(left.counterpart, right.counterpart)
        && left.capabilities == right.capabilities
}

fn board_family_matches(left: BoardFamily<'_>, right: BoardFamily<'_>) -> bool {
    match (left, right) {
        (BoardFamily::RpPico, BoardFamily::RpPico)
        | (BoardFamily::RpPicoW, BoardFamily::RpPicoW)
        | (BoardFamily::RpPico2, BoardFamily::RpPico2)
        | (BoardFamily::RpPico2W, BoardFamily::RpPico2W)
        | (BoardFamily::Stm32NucleoH7s3l8, BoardFamily::Stm32NucleoH7s3l8)
        | (BoardFamily::Esp32S3Wroom1, BoardFamily::Esp32S3Wroom1)
        | (BoardFamily::LinuxSbc, BoardFamily::LinuxSbc)
        | (BoardFamily::HostSerial, BoardFamily::HostSerial) => true,
        (BoardFamily::Other(left), BoardFamily::Other(right)) => left == right,
        _ => false,
    }
}

fn counterpart_matches(left: Counterpart<'_>, right: Counterpart<'_>) -> bool {
    match (left, right) {
        (Counterpart::KnownGoodSensor(left), Counterpart::KnownGoodSensor(right))
        | (Counterpart::KnownGoodRecorder(left), Counterpart::KnownGoodRecorder(right)) => {
            left == right
        }
        (
            Counterpart::Board {
                family: left_family,
                role: left_role,
                label: left_label,
            },
            Counterpart::Board {
                family: right_family,
                role: right_role,
                label: right_label,
            },
        ) => {
            board_family_matches(left_family, right_family)
                && left_role == right_role
                && left_label == right_label
        }
        (Counterpart::Unknown, Counterpart::Unknown) => true,
        _ => false,
    }
}

fn backend_detail_matches(
    left: Option<BackendDetail<'_>>,
    right: Option<BackendDetail<'_>>,
) -> bool {
    left == right
}

fn required_text_is_present(value: Option<&str>) -> bool {
    value.is_some_and(non_empty)
}

fn counterpart_is_valid(counterpart: Counterpart<'_>) -> bool {
    match counterpart {
        Counterpart::KnownGoodSensor(label) | Counterpart::KnownGoodRecorder(label) => {
            non_empty(label)
        }
        Counterpart::Board { family, label, .. } => {
            board_family_label_is_valid(family) && non_empty(label)
        }
        Counterpart::Unknown => false,
    }
}

fn board_family_label_is_valid(family: BoardFamily<'_>) -> bool {
    match family {
        BoardFamily::Other(label) => non_empty(label),
        _ => true,
    }
}

fn backend_detail_is_valid_for_profile(profile: &HardwareProfile<'_>) -> bool {
    let Some(backend) = profile.backend else {
        return false;
    };

    match (profile.board, profile.backend_detail) {
        (
            BoardFamily::RpPico
            | BoardFamily::RpPicoW
            | BoardFamily::RpPico2
            | BoardFamily::RpPico2W,
            Some(BackendDetail::RpPio { pio }),
        ) => non_empty(pio) && backend == pio,
        (
            BoardFamily::RpPico
            | BoardFamily::RpPicoW
            | BoardFamily::RpPico2
            | BoardFamily::RpPico2W,
            Some(BackendDetail::RpTimerGpioBitbang { timer }),
        ) => backend == "timer/GPIO bitbang" && non_empty(timer),
        (
            BoardFamily::Stm32NucleoH7s3l8,
            Some(BackendDetail::Stm32UsartGpioTimer { uart, timer }),
        ) => backend == "USART/GPIO/timer" && non_empty(uart) && non_empty(timer),
        (
            BoardFamily::Stm32NucleoH7s3l8,
            Some(BackendDetail::Stm32PackedUartGpioTimer { uart, timer }),
        ) => backend == "packed UART/GPIO/timer" && non_empty(uart) && non_empty(timer),
        (BoardFamily::Stm32NucleoH7s3l8, Some(BackendDetail::Stm32TimerGpioBitbang { timer })) => {
            backend == "timer/GPIO bitbang" && non_empty(timer)
        }
        (BoardFamily::Esp32S3Wroom1, Some(BackendDetail::EspUartGpioTimer { uart, timer })) => {
            backend == "UART/GPIO/timer" && non_empty(uart) && non_empty(timer)
        }
        (
            BoardFamily::Esp32S3Wroom1,
            Some(BackendDetail::EspPackedUartGpioTimer { uart, timer }),
        ) => backend == "packed UART/GPIO/timer" && non_empty(uart) && non_empty(timer),
        (BoardFamily::Esp32S3Wroom1, Some(BackendDetail::EspRmtGpio { rmt_channel })) => {
            backend == "RMT/GPIO" && non_empty(rmt_channel)
        }
        (BoardFamily::Esp32S3Wroom1, Some(BackendDetail::EspRmtUartRx { rmt_channel, uart })) => {
            backend == "RMT/UART-RX" && non_empty(rmt_channel) && non_empty(uart)
        }
        (BoardFamily::Esp32S3Wroom1, Some(BackendDetail::EspTimerGpioBitbang { timer })) => {
            backend == "timer/GPIO bitbang" && non_empty(timer)
        }
        _ => false,
    }
}

fn non_empty(value: &str) -> bool {
    !value.trim().is_empty()
}

fn recorder_smoke_summary_matches_options(
    summary: RecorderSmokeSummary,
    options: RecorderSmokeOptions,
) -> bool {
    summary.matches_options(options)
}

fn recorder_command_sequence_matches_options(
    sequence: &str,
    options: RecorderSmokeOptions,
) -> bool {
    let mut expected = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
    options.write_command_sequence(&mut expected).is_ok() && sequence.trim() == expected.as_str()
}

fn demo_sensor_command_sequence_matches(address: sdi12_core::Address, sequence: &str) -> bool {
    let mut expected = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();
    write_bringup_demo_sensor_command_sequence(address, &mut expected).is_ok()
        && sequence.trim() == expected.as_str()
}

fn push_issue<T: Copy, const N: usize>(out: &mut Vec<T, N>, count: &mut usize, issue: T) {
    *count += 1;
    let _ = out.push(issue);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdi12_core::Address;

    fn recorder_profile() -> HardwareProfile<'static> {
        HardwareProfile::new(
            "pico recorder",
            BoardFamily::RpPico,
            HardwareRole::Recorder,
            "sdi12-adapter-embassy-rp",
        )
        .with_backend("PIO0 SM0")
        .with_backend_detail(BackendDetail::RpPio { pio: "PIO0 SM0" })
        .with_target_triple("thumbv6m-none-eabi")
        .with_data_pin("GP16")
        .with_interface_circuit("bench rev A")
        .with_counterpart(Counterpart::KnownGoodSensor("bench sensor"))
    }

    fn sensor_profile() -> HardwareProfile<'static> {
        HardwareProfile::new(
            "pico sensor",
            BoardFamily::RpPico,
            HardwareRole::Sensor,
            "sdi12-adapter-embassy-rp",
        )
        .with_backend("PIO0 SM1")
        .with_backend_detail(BackendDetail::RpPio { pio: "PIO0 SM1" })
        .with_target_triple("thumbv6m-none-eabi")
        .with_data_pin("GP16")
        .with_interface_circuit("bench rev A")
        .with_counterpart(Counterpart::KnownGoodRecorder("bench recorder"))
    }

    fn complete_recorder_evidence() -> BringupEvidence<'static> {
        BringupEvidence::new(recorder_profile())
            .with_git_commit("abc123")
            .with_firmware_binary("rp-recorder-smoke")
            .with_hal_or_runtime("embassy-rp")
            .with_pinout("GP16 data")
            .with_wiring("shared ground, protocol-level bench interface")
            .with_command_sequence(
                "?!, 0!, 0I!, 0M!, 0D0!, 0MC!, 0D0!, 0R0!, 0IM_001!, 0HA!, 0D0!, 0HB!, 0DB0!",
            )
            .with_parsed_output("address 0, three values")
            .with_scope_captures("scope/rp-recorder")
            .with_limitations("full smoke all commands passed")
            .with_next_action("run RP sensor mode")
            .with_recorder_smoke_summary(RecorderSmokeSummary {
                attempted: 9,
                succeeded: 9,
                skipped: 0,
            })
            .with_timing(TimingEvidence {
                recorder_break: Some(BREAK_MIN),
                mark_before_command: Some(MARK_BEFORE_COMMAND),
                ascii_bit_period: Some(TimingEvidence::expected_bit_period()),
                recorder_release: Some(RECORDER_RELEASE_MAX),
                ..TimingEvidence::default()
            })
            .with_electrical(complete_electrical_evidence())
    }

    fn complete_sensor_evidence() -> BringupEvidence<'static> {
        BringupEvidence::new(sensor_profile())
            .with_git_commit("def456")
            .with_firmware_binary("rp-sensor-smoke")
            .with_hal_or_runtime("embassy-rp")
            .with_pinout("GP16 data")
            .with_wiring("shared ground, protocol-level bench interface")
            .with_command_sequence(
                "?!, 0!, 0I!, 0M!, 0D0!, 0MC!, 0D0!, 0R0!, 0IM_001!, 0HA!, 0D0!, 0HB!, 0DB0!",
            )
            .with_parsed_output("known-good recorder accepted demo sensor")
            .with_scope_captures("scope/rp-sensor")
            .with_limitations("bench-only single-drop harness")
            .with_next_action("run cross-board recorder/sensor pair")
            .with_timing(TimingEvidence {
                detected_break: Some(BREAK_MIN),
                detected_idle_before_command: Some(MARK_BEFORE_COMMAND),
                mark_before_response: Some(MARK_BEFORE_RESPONSE),
                response_start_latency: Some(RESPONSE_START_MAX),
                sensor_release: Some(SENSOR_RELEASE_MAX),
                ..TimingEvidence::default()
            })
            .with_electrical(complete_electrical_evidence())
    }

    fn complete_electrical_evidence() -> ElectricalEvidence {
        ElectricalEvidence {
            transmitter_on_source_resistance_ohms: Some(1_500),
            transmitter_off_resistance_ohms: Some(220_000),
            data_line_marking_mv: Some(0),
            data_line_spacing_mv: Some(5_000),
            data_line_slew_rate_mv_per_us: Some(1_000),
            loaded_bus_power_mv: Some(12_000),
        }
    }

    #[test]
    fn complete_recorder_evidence_has_no_missing_fields() {
        let evidence = complete_recorder_evidence();
        let mut missing = Vec::<EvidenceField, 32>::new();

        assert_eq!(evidence.missing_required_fields(&mut missing), 0);
        assert!(missing.is_empty());
    }

    #[test]
    fn mcu_evidence_requires_backend_detail() {
        let evidence = BringupEvidence::new(
            HardwareProfile::new(
                "pico recorder",
                BoardFamily::RpPico,
                HardwareRole::Recorder,
                "sdi12-adapter-embassy-rp",
            )
            .with_backend("PIO0")
            .with_target_triple("thumbv6m-none-eabi")
            .with_data_pin("GP16")
            .with_interface_circuit("bench rev A")
            .with_counterpart(Counterpart::KnownGoodSensor("bench sensor")),
        );
        let mut missing = Vec::<EvidenceField, 32>::new();

        evidence.missing_required_fields(&mut missing);

        assert!(missing.contains(&EvidenceField::BackendDetail));
    }

    #[test]
    fn mcu_evidence_rejects_mismatched_backend_detail() {
        let evidence = BringupEvidence::new(
            HardwareProfile::new(
                "stm32 sensor",
                BoardFamily::Stm32NucleoH7s3l8,
                HardwareRole::Sensor,
                "sdi12-adapter-embassy-stm32",
            )
            .with_backend("timer/GPIO bitbang")
            .with_backend_detail(BackendDetail::Stm32UsartGpioTimer {
                uart: "USART1",
                timer: "TIM2",
            })
            .with_target_triple("thumbv7em-none-eabihf")
            .with_data_pin("PA9")
            .with_interface_circuit("bench rev A")
            .with_counterpart(Counterpart::KnownGoodRecorder("bench recorder")),
        );
        let mut missing = Vec::<EvidenceField, 32>::new();

        evidence.missing_required_fields(&mut missing);

        assert!(missing.contains(&EvidenceField::BackendDetail));
    }

    #[test]
    fn rp_gpio_bitbang_backend_detail_is_valid_for_rp_boards() {
        let evidence = BringupEvidence::new(
            HardwareProfile::new(
                "pico gpio recorder",
                BoardFamily::RpPico,
                HardwareRole::Recorder,
                "sdi12-adapter-embassy-rp",
            )
            .with_backend("timer/GPIO bitbang")
            .with_backend_detail(BackendDetail::RpTimerGpioBitbang {
                timer: "Embassy time",
            })
            .with_target_triple("thumbv6m-none-eabi")
            .with_data_pin("GP16")
            .with_interface_circuit("bench rev A")
            .with_counterpart(Counterpart::KnownGoodSensor("bench sensor")),
        );
        let mut missing = Vec::<EvidenceField, 32>::new();

        evidence.missing_required_fields(&mut missing);

        assert!(!missing.contains(&EvidenceField::BackendDetail));
    }

    #[test]
    fn mcu_evidence_rejects_incomplete_backend_detail_resources() {
        let rmt_evidence = BringupEvidence::new(
            HardwareProfile::new(
                "esp recorder",
                BoardFamily::Esp32S3Wroom1,
                HardwareRole::Recorder,
                "sdi12-adapter-esp",
            )
            .with_backend("RMT/GPIO")
            .with_backend_detail(BackendDetail::EspRmtGpio { rmt_channel: "" })
            .with_target_triple("xtensa-esp32s3-none-elf")
            .with_data_pin("GPIO4")
            .with_interface_circuit("bench rev A")
            .with_counterpart(Counterpart::KnownGoodSensor("bench sensor")),
        );
        let mut missing = Vec::<EvidenceField, 32>::new();

        rmt_evidence.missing_required_fields(&mut missing);

        assert!(missing.contains(&EvidenceField::BackendDetail));

        let gpio_evidence = BringupEvidence::new(
            HardwareProfile::new(
                "esp gpio recorder",
                BoardFamily::Esp32S3Wroom1,
                HardwareRole::Recorder,
                "sdi12-adapter-esp",
            )
            .with_backend("timer/GPIO bitbang")
            .with_backend_detail(BackendDetail::EspTimerGpioBitbang { timer: "" })
            .with_target_triple("xtensa-esp32s3-none-elf")
            .with_data_pin("GPIO4")
            .with_interface_circuit("bench rev A")
            .with_counterpart(Counterpart::KnownGoodSensor("bench sensor")),
        );
        missing.clear();

        gpio_evidence.missing_required_fields(&mut missing);

        assert!(missing.contains(&EvidenceField::BackendDetail));
    }

    #[test]
    fn evidence_rejects_empty_required_text_fields() {
        let mut evidence = complete_recorder_evidence();
        evidence.git_commit = Some("");
        evidence.firmware_binary = Some(" ");
        evidence.hal_or_runtime = Some("\t");
        evidence.pinout = Some("");
        evidence.wiring = Some(" ");
        evidence.command_sequence = Some("\n");
        evidence.parsed_output = Some("");
        evidence.scope_captures = Some(" ");
        evidence.limitations = Some("\t");
        evidence.next_action = Some("");
        let mut missing = Vec::<EvidenceField, 32>::new();

        let count = evidence.missing_required_fields(&mut missing);

        assert_eq!(count, 10);
        assert_eq!(
            missing.as_slice(),
            &[
                EvidenceField::GitCommit,
                EvidenceField::FirmwareBinary,
                EvidenceField::HalOrRuntime,
                EvidenceField::Pinout,
                EvidenceField::Wiring,
                EvidenceField::CommandSequence,
                EvidenceField::ParsedOutput,
                EvidenceField::ScopeCaptures,
                EvidenceField::Limitations,
                EvidenceField::NextAction,
            ]
        );
    }

    #[test]
    fn evidence_rejects_empty_profile_text_and_counterpart() {
        let mut evidence = complete_recorder_evidence();
        evidence.profile.target_triple = Some(" ");
        evidence.profile.data_pin = Some("\t");
        evidence.profile.interface_circuit = Some("");
        evidence.profile.counterpart = Counterpart::KnownGoodSensor("\n");
        let mut missing = Vec::<EvidenceField, 32>::new();

        let count = evidence.missing_required_fields(&mut missing);

        assert_eq!(count, 4);
        assert_eq!(
            missing.as_slice(),
            &[
                EvidenceField::TargetTriple,
                EvidenceField::DataPin,
                EvidenceField::InterfaceCircuit,
                EvidenceField::Counterpart,
            ]
        );
    }

    #[test]
    fn recorder_hil_case_rejects_wrong_profile_evidence() {
        let case = RecorderHilCase::new(
            recorder_profile(),
            RecorderSmokeOptions::full(Address::zero()),
        );
        let mut evidence = complete_recorder_evidence();
        evidence.timing.binary_bit_period = Some(TimingEvidence::expected_bit_period());
        evidence.profile = HardwareProfile::new(
            "other recorder",
            BoardFamily::RpPicoW,
            HardwareRole::Recorder,
            "sdi12-adapter-embassy-rp",
        )
        .with_backend("PIO1 SM0")
        .with_backend_detail(BackendDetail::RpPio { pio: "PIO1 SM0" })
        .with_target_triple("thumbv6m-none-eabi")
        .with_data_pin("GP17")
        .with_interface_circuit("bench rev A")
        .with_counterpart(Counterpart::KnownGoodSensor("bench sensor"));
        let mut missing = Vec::<EvidenceField, 32>::new();

        let count = case.missing_required_evidence_fields(&evidence, &mut missing);

        assert_eq!(count, 1);
        assert_eq!(missing.as_slice(), &[EvidenceField::Profile]);
    }

    #[test]
    fn full_recorder_hil_case_requires_binary_bit_period_evidence() {
        let address = Address::zero();
        let case = RecorderHilCase::new(recorder_profile(), RecorderSmokeOptions::full(address));
        let mut evidence = complete_recorder_evidence();
        let mut missing = Vec::<EvidenceField, 32>::new();

        let count = case.missing_required_evidence_fields(&evidence, &mut missing);

        assert_eq!(count, 1);
        assert_eq!(missing.as_slice(), &[EvidenceField::BinaryBitPeriod]);

        evidence.timing.binary_bit_period = Some(TimingEvidence::expected_bit_period());
        missing.clear();

        assert_eq!(
            case.missing_required_evidence_fields(&evidence, &mut missing),
            0
        );
        assert!(missing.is_empty());
    }

    #[test]
    fn recorder_hil_case_rejects_inconsistent_smoke_summary() {
        let address = Address::zero();
        let case = RecorderHilCase::new(recorder_profile(), RecorderSmokeOptions::full(address));
        let mut evidence = complete_recorder_evidence();
        evidence.timing.binary_bit_period = Some(TimingEvidence::expected_bit_period());
        evidence.recorder_smoke_summary = Some(RecorderSmokeSummary {
            attempted: 9,
            succeeded: 8,
            skipped: 0,
        });
        let mut missing = Vec::<EvidenceField, 32>::new();

        let count = case.missing_required_evidence_fields(&evidence, &mut missing);

        assert_eq!(count, 1);
        assert_eq!(missing.as_slice(), &[EvidenceField::RecorderSmokeSummary]);
    }

    #[test]
    fn recorder_hil_case_rejects_inconsistent_command_sequence() {
        let address = Address::zero();
        let case = RecorderHilCase::new(recorder_profile(), RecorderSmokeOptions::full(address));
        let mut evidence = complete_recorder_evidence();
        evidence.timing.binary_bit_period = Some(TimingEvidence::expected_bit_period());
        evidence.command_sequence = Some("0!, 0I!, 0M!, 0D0!");
        let mut missing = Vec::<EvidenceField, 32>::new();

        let count = case.missing_required_evidence_fields(&evidence, &mut missing);

        assert_eq!(count, 1);
        assert_eq!(missing.as_slice(), &[EvidenceField::CommandSequence]);
    }

    #[test]
    fn recorder_hil_case_writes_canonical_command_sequence() {
        let address = Address::zero();
        let case = RecorderHilCase::new(recorder_profile(), RecorderSmokeOptions::minimal(address));
        let mut sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();

        case.write_command_sequence(&mut sequence).unwrap();

        assert_eq!(sequence.as_str(), "0!, 0I!, 0M!, 0D0!");
    }

    #[test]
    fn evidence_check_summary_reports_missing_and_limit_failures_together() {
        let address = Address::zero();
        let case = RecorderHilCase::new(recorder_profile(), RecorderSmokeOptions::full(address));
        let mut evidence = complete_recorder_evidence();
        evidence.timing.recorder_break = Some(Duration::from_millis(11));
        evidence.electrical.loaded_bus_power_mv = Some(9_000);

        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();

        let summary = case.check_evidence(&evidence, &mut missing, &mut timing, &mut electrical);

        assert_eq!(
            summary,
            EvidenceCheckSummary {
                missing_required_fields: 1,
                timing_limit_issues: 1,
                electrical_limit_issues: 1,
            }
        );
        assert!(!summary.passed());
        assert_eq!(missing.as_slice(), &[EvidenceField::BinaryBitPeriod]);
        assert!(matches!(
            timing[0],
            TimingLimitIssue::RecorderBreakTooShort { .. }
        ));
        assert!(matches!(
            electrical[0],
            ElectricalLimitIssue::LoadedBusPowerTooLow { .. }
        ));

        evidence.timing.recorder_break = Some(BREAK_MIN);
        evidence.timing.binary_bit_period = Some(TimingEvidence::expected_bit_period());
        evidence.electrical.loaded_bus_power_mv = Some(12_000);
        missing.clear();
        timing.clear();
        electrical.clear();

        let summary = case.check_evidence(&evidence, &mut missing, &mut timing, &mut electrical);

        assert!(summary.passed());
        assert!(missing.is_empty());
        assert!(timing.is_empty());
        assert!(electrical.is_empty());
    }

    #[test]
    fn evidence_report_writes_missing_fields_and_limit_details() {
        let address = Address::zero();
        let case = RecorderHilCase::new(recorder_profile(), RecorderSmokeOptions::full(address));
        let mut evidence = complete_recorder_evidence();
        evidence.timing.recorder_break = Some(Duration::from_millis(11));
        evidence.electrical.loaded_bus_power_mv = Some(9_000);

        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();

        let report =
            case.check_evidence_report(&evidence, &mut missing, &mut timing, &mut electrical);

        assert_eq!(report.summary.total_issues(), 3);
        assert!(!report.passed());
        assert_eq!(
            report.missing_required_fields,
            &[EvidenceField::BinaryBitPeriod]
        );

        let mut text = String::<1024>::new();
        write_evidence_report(&mut text, &report).unwrap();

        assert!(text.as_str().contains("hardware evidence: OUT_OF_LIMITS"));
        assert!(text.as_str().contains("total issues: 3"));
        assert!(text.as_str().contains("capability provenance:"));
        assert!(text.as_str().contains("TX timing: not supported"));
        assert!(text.as_str().contains("  - binary bit period"));
        assert!(
            text.as_str()
                .contains("recorder break too short (measured 11000 us, minimum 12000 us)")
        );
        assert!(
            text.as_str()
                .contains("loaded bus power too low (measured 9000 mV, minimum 9600 mV)")
        );
    }

    #[test]
    fn evidence_report_preserves_profile_capability_provenance() {
        let capabilities = BusProvenance::new(
            sdi12_bus::TxTimingProvenance::HardwareWaveform,
            sdi12_bus::RxTimingProvenance::PeripheralByte,
            sdi12_bus::DetectionProvenance::NotSupported,
            sdi12_bus::DetectionProvenance::NotSupported,
            sdi12_bus::ReleaseProvenance::HighImpedance,
            sdi12_bus::EchoProvenance::Drained,
        );
        let profile = recorder_profile().with_capabilities(capabilities);
        let case = RecorderHilCase::new(profile, RecorderSmokeOptions::minimal(Address::zero()));
        let mut evidence = complete_recorder_evidence();
        evidence.profile = profile;

        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();
        let report =
            case.check_evidence_report(&evidence, &mut missing, &mut timing, &mut electrical);

        assert_eq!(report.capabilities, capabilities);
        let mut text = String::<1024>::new();
        write_evidence_report(&mut text, &report).unwrap();
        assert!(text.as_str().contains("TX timing: hardware waveform"));
        assert!(text.as_str().contains("RX timing: peripheral byte"));
        assert!(text.as_str().contains("echo handling: drained"));
    }

    #[test]
    fn evidence_report_counts_failures_beyond_embedded_buffers() {
        let evidence = BringupEvidence::new(HardwareProfile::new(
            "pico recorder",
            BoardFamily::RpPico,
            HardwareRole::Recorder,
            "sdi12-adapter-embassy-rp",
        ));
        let mut missing = Vec::<EvidenceField, 2>::new();
        let mut timing = Vec::<TimingLimitIssue, 0>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 0>::new();

        let report = evidence.check_report(&mut missing, &mut timing, &mut electrical);

        assert!(report.summary.missing_required_fields > report.missing_required_fields.len());
        assert_eq!(report.missing_required_fields.len(), 2);

        let mut text = String::<512>::new();
        write_evidence_report(&mut text, &report).unwrap();

        assert!(text.as_str().contains("hardware evidence: INCOMPLETE"));
        assert!(text.as_str().contains("missing required fields:"));
        assert!(
            text.as_str()
                .contains("more missing required fields not stored")
        );
    }

    #[test]
    fn missing_fields_are_counted_even_when_report_buffer_is_small() {
        let evidence = BringupEvidence::new(HardwareProfile::new(
            "pico recorder",
            BoardFamily::RpPico,
            HardwareRole::Recorder,
            "sdi12-adapter-embassy-rp",
        ));
        let mut missing = Vec::<EvidenceField, 2>::new();

        let count = evidence.missing_required_fields(&mut missing);

        assert!(count > missing.len());
        assert_eq!(missing.len(), 2);
    }

    #[test]
    fn evidence_fields_have_human_readable_labels() {
        assert_eq!(EvidenceField::Profile.label(), "profile");
        assert_eq!(
            EvidenceField::RecorderBreakTiming.label(),
            "recorder break timing"
        );
        assert_eq!(
            EvidenceField::DataLineSlewRate.label(),
            "data-line slew rate"
        );
        assert_eq!(
            TimingLimitIssue::AsciiBitPeriodTooShort {
                measured: TimingEvidence::minimum_bit_period()
                    .saturating_sub(Duration::from_micros(1)),
                minimum: TimingEvidence::minimum_bit_period()
            }
            .label(),
            "ASCII bit period too short"
        );
        assert_eq!(
            TimingLimitIssue::ResponseStartTooLate {
                measured: RESPONSE_START_MAX.saturating_add(Duration::from_micros(1)),
                maximum: RESPONSE_START_MAX
            }
            .label(),
            "response start too late"
        );
        assert_eq!(
            ElectricalLimitIssue::TransmitterOffResistanceTooLow {
                measured_ohms: TRANSMITTER_OFF_RESISTANCE_MIN_OHMS - 1,
                minimum_ohms: TRANSMITTER_OFF_RESISTANCE_MIN_OHMS
            }
            .label(),
            "transmitter-off resistance too low"
        );
        assert_eq!(
            ElectricalLimitIssue::LoadedBusPowerTooHigh {
                measured_mv: BUS_POWER_MAX_MV + 1,
                maximum_mv: BUS_POWER_MAX_MV
            }
            .label(),
            "loaded bus power too high"
        );
    }

    #[test]
    fn sensor_evidence_requires_break_idle_response_and_release_timing() {
        let evidence = BringupEvidence::new(sensor_profile());
        let mut missing = Vec::<EvidenceField, 32>::new();

        evidence.missing_required_fields(&mut missing);

        assert!(missing.contains(&EvidenceField::DetectedBreakTiming));
        assert!(missing.contains(&EvidenceField::DetectedIdleTiming));
        assert!(missing.contains(&EvidenceField::MarkBeforeResponseTiming));
        assert!(missing.contains(&EvidenceField::ResponseStartLatency));
        assert!(missing.contains(&EvidenceField::SensorReleaseTiming));
        assert!(!missing.contains(&EvidenceField::RecorderSmokeSummary));
    }

    #[test]
    fn sensor_hil_case_checks_complete_sensor_evidence() {
        let case = SensorHilCase::new(sensor_profile());
        let evidence = complete_sensor_evidence();
        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();

        let summary = case.check_evidence(&evidence, &mut missing, &mut timing, &mut electrical);

        assert!(summary.passed());
        assert!(missing.is_empty());
        assert!(timing.is_empty());
        assert!(electrical.is_empty());
    }

    #[test]
    fn sensor_hil_case_writes_demo_command_sequence() {
        let address = Address::zero();
        let case = SensorHilCase::new(sensor_profile());
        let mut sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

        case.write_demo_command_sequence(address, &mut sequence)
            .unwrap();

        assert_eq!(
            sequence.as_str(),
            "?!, 0!, 0I!, 0M!, 0D0!, 0MC!, 0D0!, 0R0!, 0IM_001!, 0HA!, 0D0!, 0HB!, 0DB0!"
        );
    }

    #[test]
    fn sensor_hil_case_checks_complete_demo_sensor_evidence() {
        let address = Address::zero();
        let case = SensorHilCase::new(sensor_profile());
        let evidence = complete_sensor_evidence();
        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();

        let summary = case.check_demo_sensor_evidence(
            address,
            &evidence,
            &mut missing,
            &mut timing,
            &mut electrical,
        );

        assert!(summary.passed());
        assert!(missing.is_empty());
        assert!(timing.is_empty());
        assert!(electrical.is_empty());
    }

    #[test]
    fn sensor_hil_case_rejects_inconsistent_demo_command_sequence() {
        let address = Address::zero();
        let case = SensorHilCase::new(sensor_profile());
        let mut evidence = complete_sensor_evidence();
        evidence.command_sequence = Some("0!, 0I!, 0M!, 0D0!");
        let mut missing = Vec::<EvidenceField, 32>::new();

        let count =
            case.missing_required_demo_sensor_evidence_fields(address, &evidence, &mut missing);

        assert_eq!(count, 1);
        assert_eq!(missing.as_slice(), &[EvidenceField::CommandSequence]);
    }

    #[test]
    fn sensor_hil_case_rejects_wrong_profile_evidence() {
        let case = SensorHilCase::new(sensor_profile());
        let mut evidence = complete_sensor_evidence();
        evidence.profile = HardwareProfile::new(
            "other sensor",
            BoardFamily::RpPico2,
            HardwareRole::Sensor,
            "sdi12-adapter-embassy-rp",
        )
        .with_backend("PIO1 SM1")
        .with_backend_detail(BackendDetail::RpPio { pio: "PIO1 SM1" })
        .with_target_triple("thumbv8m.main-none-eabihf")
        .with_data_pin("GP17")
        .with_interface_circuit("bench rev A")
        .with_counterpart(Counterpart::KnownGoodRecorder("bench recorder"));
        let mut missing = Vec::<EvidenceField, 32>::new();

        let count = case.missing_required_evidence_fields(&evidence, &mut missing);

        assert_eq!(count, 1);
        assert_eq!(missing.as_slice(), &[EvidenceField::Profile]);
    }

    #[test]
    fn sensor_hil_case_reports_sensor_timing_limit_failures() {
        let case = SensorHilCase::new(sensor_profile());
        let mut evidence = complete_sensor_evidence();
        evidence.timing.response_start_latency =
            Some(RESPONSE_START_MAX.saturating_add(Duration::from_micros(1)));
        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();

        let summary = case.check_evidence(&evidence, &mut missing, &mut timing, &mut electrical);

        assert_eq!(
            summary,
            EvidenceCheckSummary {
                missing_required_fields: 0,
                timing_limit_issues: 1,
                electrical_limit_issues: 0,
            }
        );
        assert!(matches!(
            timing[0],
            TimingLimitIssue::ResponseStartTooLate { .. }
        ));
    }

    #[test]
    fn electrical_limits_flag_out_of_range_measurements() {
        let evidence = ElectricalEvidence {
            transmitter_on_source_resistance_ohms: Some(900),
            transmitter_off_resistance_ohms: Some(400_000),
            data_line_marking_mv: Some(1_200),
            data_line_spacing_mv: Some(3_000),
            data_line_slew_rate_mv_per_us: Some(1_600),
            loaded_bus_power_mv: Some(9_000),
        };
        let mut issues = Vec::<ElectricalLimitIssue, 8>::new();

        let count = evidence.check_limits(&mut issues);

        assert_eq!(count, 6);
        assert_eq!(
            issues[0],
            ElectricalLimitIssue::TransmitterOnSourceResistanceTooLow {
                measured_ohms: 900,
                minimum_ohms: 1_000,
            }
        );
        assert!(issues.iter().any(|issue| matches!(
            issue,
            ElectricalLimitIssue::DataLineMarkingVoltageTooHigh { .. }
        )));
        assert!(issues.iter().any(|issue| matches!(
            issue,
            ElectricalLimitIssue::DataLineSpacingVoltageTooLow { .. }
        )));
    }

    #[test]
    fn timing_limits_flag_protocol_boundary_violations() {
        let evidence = TimingEvidence {
            recorder_break: Some(Duration::from_millis(11)),
            mark_before_command: Some(Duration::from_micros(8_000)),
            ascii_bit_period: Some(Duration::from_micros(400)),
            binary_bit_period: Some(Duration::from_micros(1_300)),
            response_start_latency: Some(Duration::from_millis(16)),
            recorder_release: Some(Duration::from_micros(8_000)),
            ..TimingEvidence::default()
        };
        let mut issues = Vec::<TimingLimitIssue, 8>::new();

        let count = evidence.check_limits(&mut issues);

        assert_eq!(count, 6);
        assert!(matches!(
            issues[0],
            TimingLimitIssue::RecorderBreakTooShort { .. }
        ));
        assert!(
            issues
                .iter()
                .any(|issue| matches!(issue, TimingLimitIssue::AsciiBitPeriodTooShort { .. }))
        );
        assert!(
            issues
                .iter()
                .any(|issue| matches!(issue, TimingLimitIssue::BinaryBitPeriodTooLong { .. }))
        );
    }

    #[test]
    fn bit_period_tolerance_is_a_tight_bench_gate() {
        let minimum = TimingEvidence::minimum_bit_period();
        let maximum = TimingEvidence::maximum_bit_period();
        let expected = TimingEvidence::expected_bit_period();

        assert_eq!(SECTION_7_TIMING_TOLERANCE, Duration::from_micros(400));
        assert_eq!(minimum, expected.saturating_sub(Duration::from_micros(40)));
        assert_eq!(maximum, expected.saturating_add(Duration::from_micros(40)));

        let evidence = TimingEvidence {
            ascii_bit_period: Some(expected.saturating_sub(Duration::from_micros(41))),
            binary_bit_period: Some(expected.saturating_add(Duration::from_micros(41))),
            ..TimingEvidence::default()
        };
        let mut issues = Vec::<TimingLimitIssue, 4>::new();

        let count = evidence.check_limits(&mut issues);

        assert_eq!(count, 2);
        assert!(matches!(
            issues[0],
            TimingLimitIssue::AsciiBitPeriodTooShort { .. }
        ));
        assert!(matches!(
            issues[1],
            TimingLimitIssue::BinaryBitPeriodTooLong { .. }
        ));
    }
}
