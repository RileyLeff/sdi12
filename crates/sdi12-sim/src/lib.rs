//! Deterministic host-side SDI-12 simulation.
//!
//! `sdi12-sim` lets recorder/logger logic and sensor handler logic communicate
//! through virtual SDI-12 endpoints on a host computer or in CI. It is a virtual
//! wire, scheduler, fault injector, and trace recorder; it is intentionally not
//! a second SDI-12 protocol implementation.
//!
//! Protocol bytes are produced by the real `sdi12-recorder`,
//! `sdi12-sensor`, and `sdi12-core` state machines. This crate mediates bus
//! timing, byte visibility, break/mark delivery, contention/fault events, and
//! deterministic virtual time.
//!
//! # What This Proves
//!
//! A green simulation can prove that the workspace's logical recorder and
//! responder state machines interoperate through the `sdi12-bus` trait surface
//! under deterministic virtual timing. It is useful for firmware development
//! before hardware is available, regression tests, retry-policy tests, and
//! semantic trace snapshots.
//!
//! # What This Does Not Prove
//!
//! This is not an electrical simulator. It does not model voltage thresholds,
//! impedance, cable capacitance, slew rate, grounding, power supply behavior,
//! interrupt latency, or a specific adapter's analog collision behavior. Passing
//! simulation is a reason to proceed to hardware validation, not a replacement
//! for it.
//!
//! # Host-Local Development
//!
//! Build sensor firmware logic by implementing `sdi12_sensor::AsyncSensorHandler`
//! or `sdi12_sensor::SensorHandler`, attach it with
//! [`SimulationBuilder::sensor`] or [`SimulationBuilder::blocking_sensor`], and
//! drive it with the real `sdi12_recorder::AsyncRecorder` provided to
//! [`Simulation::run`]. The same handler logic can later live behind a thin
//! target wrapper for an MCU or Linux adapter.
//!
//! The package examples are compile-checked starting points:
//!
//! - `byo_sensor`: define a custom virtual sensor handler.
//! - `byo_logger`: run recorder/logger logic against virtual sensors.
//! - `fault_injection`: add deterministic wire faults.
//! - `golden_trace`: compare stable semantic traces.
//!
//! # Traces and Faults
//!
//! [`Trace`] records detailed diagnostic events for debugging. Use
//! [`Trace::semantic`] to produce a [`TraceProjection`] for golden tests, because
//! projections keep stable wire-level facts while diagnostic traces may grow new
//! detail over time. [`Trace::bounded`] makes trace growth a hard simulator error
//! instead of silently dropping events.
//!
//! [`FaultPlan`] injects deterministic wire-level faults by endpoint, event
//! ordinal, virtual time, frame mode, or byte value. Faults do not fabricate
//! protocol responses; they alter delivered bus events while the real recorder
//! and responder state machines continue to run.
//!
//! # Self Echo
//!
//! The default [`SelfEchoMode::Suppress`] models a logical half-duplex bus where
//! an endpoint does not receive its own transmitted bytes. Use
//! [`SelfEchoMode::Echo`] when testing logic that must tolerate adapters whose
//! receive path echoes local transmission. Generic recorder APIs cannot infer
//! whether an echoed byte or break came from the local adapter or a remote
//! sensor, so raw echo mode is an adapter/filtering test surface rather than a
//! guarantee that unfiltered recorder transactions remain successful.
//!
//! # FakeBus Versus Simulation
//!
//! `sdi12_bus::fake::FakeBus` remains the one-sided scripted test tool for small
//! parser/encoder and workflow tests. `sdi12-sim` is for integration tests where
//! a real recorder and one or more real responders interact through virtual
//! endpoints, timing, break/idle synthesis, contention, and faults.
//!
//! # Async and Hardware Handoff
//!
//! The primary engine is async-first and deterministic. A blocking loopback
//! engine is deliberately absent until it can provide the same no-hang and
//! determinism guarantees. Simulation success should be followed by real
//! adapter validation; see the workspace hardware and platform validation docs
//! for electrical and target-specific checks.

#![deny(unsafe_code)]
#![allow(async_fn_in_trait)]

use core::convert::Infallible;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll, Waker};
use sdi12_bus::{
    AsyncDelay, AsyncDetectBreak, AsyncDetectIdle, AsyncDriveLine, AsyncFlush, AsyncMonotonicClock,
    AsyncReadByte, AsyncReleaseLine, AsyncSetFrameMode, AsyncWaitForEvent, AsyncWriteByte,
    BYTE_TIME_7E1_US, BusEvent, BusProvenance, Duration, ErrorType, FrameMode,
    IDLE_BEFORE_BREAK_REQUIRED, LineState, MARK_BEFORE_RESPONSE,
};
use sdi12_core::Address;
use sdi12_recorder::AsyncRecorder;
use sdi12_sensor::{
    AsyncResponder, AsyncSensorHandler, PendingTransferInfo, Responder, ResponseAction,
    RuntimeError, SensorHandler, ServeOutcome, ServiceRequestRuntimeOutcome,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt;
use std::ops::AsyncFnOnce;
use std::rc::Rc;
use std::sync::Arc;
use std::task::Wake;

type ResponderFuture = Pin<Box<dyn Future<Output = Result<Infallible, SimError>>>>;

const SIM_COMMAND_BYTES: usize = 256;
const SIM_ASCII_RESPONSE_BYTES: usize = 16 * (sdi12_core::MAX_EXTENDED_TEXT_LINE_CHARS + 2) + 3;
const SIM_BINARY_RESPONSE_BYTES: usize = sdi12_core::MAX_HIGH_VOLUME_BINARY_PAYLOAD + 6;
const SERVICE_REQUEST_RESPONSE_BYTES: u64 = 3;
const SERVICE_REQUEST_SCHEDULE_MARGIN: Duration = Duration::from_micros(2);

pub const SIM_PROVENANCE: BusProvenance = BusProvenance::deterministic_virtual();

#[derive(Debug, Clone, Eq, PartialEq)]
#[non_exhaustive]
pub enum SimError {
    Stalled,
    StepLimitExceeded { limit: u64 },
    VirtualTimeLimitExceeded { limit: Duration },
    TraceLimitExceeded { limit: usize },
    MissingSensor,
    Protocol(sdi12_core::Error),
    RecorderNoResponse,
    RecorderTimeout,
    RecorderParityError,
    RecorderFramingError,
    RecorderBusContention,
    RecorderUnexpectedAddress { expected: Address, actual: Address },
    RecorderIncompleteData { expected: u16, actual: u16 },
    RecorderMeasurementAborted,
    RecorderMeasurementNotReady,
    RecorderTooManyValues,
    SensorProtocol(sdi12_core::Error),
    SensorTooLong,
    SensorServiceRequestNotReady { at: Duration, deadline: Duration },
}

impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stalled => f.write_str("simulation stalled with no registered wake source"),
            Self::StepLimitExceeded { limit } => {
                write!(f, "simulation exceeded step limit {limit}")
            }
            Self::VirtualTimeLimitExceeded { limit } => {
                write!(
                    f,
                    "simulation exceeded virtual-time limit {} us",
                    limit.as_micros()
                )
            }
            Self::TraceLimitExceeded { limit } => {
                write!(f, "simulation trace exceeded bounded limit {limit}")
            }
            Self::MissingSensor => f.write_str("simulation requires a sensor"),
            Self::Protocol(error) => write!(f, "protocol error: {error}"),
            Self::RecorderNoResponse => f.write_str("recorder reported no response"),
            Self::RecorderTimeout => f.write_str("recorder reported timeout"),
            Self::RecorderParityError => f.write_str("recorder reported parity error"),
            Self::RecorderFramingError => f.write_str("recorder reported framing error"),
            Self::RecorderBusContention => f.write_str("recorder reported bus contention"),
            Self::RecorderUnexpectedAddress { expected, actual } => write!(
                f,
                "recorder expected address {:?}, got {:?}",
                expected, actual
            ),
            Self::RecorderIncompleteData { expected, actual } => {
                write!(f, "recorder expected {expected} values, collected {actual}")
            }
            Self::RecorderMeasurementAborted => f.write_str("recorder measurement aborted"),
            Self::RecorderMeasurementNotReady => f.write_str("recorder measurement not ready"),
            Self::RecorderTooManyValues => f.write_str("recorder collected too many values"),
            Self::SensorProtocol(error) => write!(f, "sensor protocol error: {error}"),
            Self::SensorTooLong => f.write_str("sensor response exceeded configured capacity"),
            Self::SensorServiceRequestNotReady { at, deadline } => write!(
                f,
                "sensor was not ready for a service request at {} us before deadline {} us",
                at.as_micros(),
                deadline.as_micros()
            ),
        }
    }
}

impl std::error::Error for SimError {}

impl From<Infallible> for SimError {
    fn from(value: Infallible) -> Self {
        match value {}
    }
}

impl From<sdi12_core::Error> for SimError {
    fn from(value: sdi12_core::Error) -> Self {
        Self::Protocol(value)
    }
}

impl From<sdi12_recorder::Error<SimError>> for SimError {
    fn from(value: sdi12_recorder::Error<SimError>) -> Self {
        match value {
            sdi12_recorder::Error::Bus(error) => error,
            sdi12_recorder::Error::Protocol(error) => Self::Protocol(error),
            sdi12_recorder::Error::NoResponse | sdi12_recorder::Error::RetryExhausted { .. } => {
                Self::RecorderNoResponse
            }
            sdi12_recorder::Error::Timeout => Self::RecorderTimeout,
            sdi12_recorder::Error::ResponseStartTimeout => Self::RecorderNoResponse,
            sdi12_recorder::Error::InterCharacterTimeout => Self::RecorderNoResponse,
            sdi12_recorder::Error::ParityError => Self::RecorderParityError,
            sdi12_recorder::Error::FramingError => Self::RecorderFramingError,
            sdi12_recorder::Error::BusContention => Self::RecorderBusContention,
            sdi12_recorder::Error::UnexpectedAddress { expected, actual } => {
                Self::RecorderUnexpectedAddress { expected, actual }
            }
            sdi12_recorder::Error::IncompleteData { expected, actual } => {
                Self::RecorderIncompleteData { expected, actual }
            }
            sdi12_recorder::Error::MeasurementAborted => Self::RecorderMeasurementAborted,
            sdi12_recorder::Error::MeasurementNotReady => Self::RecorderMeasurementNotReady,
            sdi12_recorder::Error::TooManyValues => Self::RecorderTooManyValues,
        }
    }
}

impl From<sdi12_sensor::Error<Infallible>> for SimError {
    fn from(value: sdi12_sensor::Error<Infallible>) -> Self {
        match value {
            sdi12_sensor::Error::Protocol(error) => Self::SensorProtocol(error),
            sdi12_sensor::Error::Handler(error) => match error {},
            sdi12_sensor::Error::TooLong => Self::SensorTooLong,
        }
    }
}

impl From<RuntimeError<SimError, Infallible>> for SimError {
    fn from(value: RuntimeError<SimError, Infallible>) -> Self {
        match value {
            RuntimeError::Bus(error) => error,
            RuntimeError::Sensor(error) => error.into(),
        }
    }
}

fn sensor_error_into_sim<E>(value: sdi12_sensor::Error<E>) -> SimError
where
    E: Into<SimError>,
{
    match value {
        sdi12_sensor::Error::Protocol(error) => SimError::SensorProtocol(error),
        sdi12_sensor::Error::Handler(error) => error.into(),
        sdi12_sensor::Error::TooLong => SimError::SensorTooLong,
    }
}

fn runtime_error_into_sim<E>(value: RuntimeError<SimError, E>) -> SimError
where
    E: Into<SimError>,
{
    match value {
        RuntimeError::Bus(error) => error,
        RuntimeError::Sensor(error) => sensor_error_into_sim(error),
    }
}

fn check_trace_limit(shared: &Rc<RefCell<Inner>>, limit: usize) -> Result<(), SimError> {
    if shared.borrow().trace.events.len() > limit {
        return Err(SimError::TraceLimitExceeded { limit });
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RunLimits {
    pub max_steps: u64,
    pub max_virtual_time: Duration,
    pub max_trace_events: usize,
}

impl Default for RunLimits {
    fn default() -> Self {
        Self {
            max_steps: 100_000,
            max_virtual_time: Duration::from_millis(60_000),
            max_trace_events: 100_000,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Trace {
    events: std::vec::Vec<TraceEvent>,
    limit: Option<usize>,
}

impl Trace {
    pub fn in_memory() -> Self {
        Self {
            events: std::vec::Vec::new(),
            limit: None,
        }
    }

    pub fn bounded(limit: usize) -> Self {
        Self {
            events: std::vec::Vec::new(),
            limit: Some(limit),
        }
    }

    pub fn events(&self) -> &[TraceEvent] {
        &self.events
    }

    pub fn semantic(&self) -> TraceProjection {
        TraceProjection {
            format_version: 2,
            events: self
                .events
                .iter()
                .filter_map(SemanticTraceEvent::from_trace_event)
                .collect(),
        }
    }

    pub fn pretty(&self) -> String {
        let mut out = String::new();
        for event in &self.events {
            use std::fmt::Write;
            let _ = writeln!(&mut out, "{event:?}");
        }
        out
    }

    pub fn to_best_effort_sink<S>(&self, sink: &mut S)
    where
        S: TraceSink,
    {
        for event in &self.events {
            let _ = sink.event(event);
        }
    }

    pub fn to_fallible_sink<S>(&self, sink: &mut S) -> Result<(), S::Error>
    where
        S: TraceSink,
    {
        for event in &self.events {
            sink.event(event)?;
        }
        Ok(())
    }

    fn push(&mut self, event: TraceEvent) -> Result<(), SimError> {
        if let Some(limit) = self.limit {
            if self.events.len() >= limit {
                return Err(SimError::TraceLimitExceeded { limit });
            }
        }
        self.events.push(event);
        Ok(())
    }
}

impl Default for Trace {
    fn default() -> Self {
        Self::in_memory()
    }
}

pub trait TraceSink {
    type Error;

    fn event(&mut self, event: &TraceEvent) -> Result<(), Self::Error>;
}

impl<F, E> TraceSink for F
where
    F: FnMut(&TraceEvent) -> Result<(), E>,
{
    type Error = E;

    fn event(&mut self, event: &TraceEvent) -> Result<(), Self::Error> {
        self(event)
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[non_exhaustive]
pub enum TraceEvent {
    SimulationStart {
        at: Duration,
    },
    SimulationStop {
        at: Duration,
    },
    EndpointAttached {
        endpoint: usize,
        address: Option<Address>,
    },
    TimeAdvanced {
        from: Duration,
        to: Duration,
    },
    FrameModeChanged {
        at: Duration,
        endpoint: usize,
        mode: FrameMode,
    },
    LineDriven {
        at: Duration,
        endpoint: usize,
        state: LineState,
    },
    LineReleased {
        at: Duration,
        endpoint: usize,
    },
    BreakDelivered {
        at: Duration,
        from: usize,
        duration: Duration,
    },
    IdleDelivered {
        at: Duration,
        from: usize,
        duration: Duration,
    },
    ByteStarted {
        at: Duration,
        from: usize,
        mode: FrameMode,
        byte: u8,
    },
    ByteCompleted {
        at: Duration,
        from: usize,
        mode: FrameMode,
        byte: u8,
    },
    FaultApplied {
        at: Duration,
        endpoint: usize,
        ordinal: u64,
        fault: Fault,
    },
    Contention {
        at: Duration,
        endpoint: usize,
    },
    ReadStarted {
        at: Duration,
        endpoint: usize,
        timeout: Duration,
    },
    ReadCompleted {
        at: Duration,
        endpoint: usize,
        event: BusEvent,
    },
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub struct TraceProjection {
    pub format_version: u16,
    pub events: std::vec::Vec<SemanticTraceEvent>,
}

impl TraceProjection {
    pub const fn format_version(&self) -> u16 {
        self.format_version
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum SemanticTraceEvent {
    Start(u64),
    Stop(u64),
    Endpoint(usize, Option<u8>),
    Time(u64, u64),
    Mode(usize, SemanticFrameMode),
    Drive(usize, SemanticLineState),
    Release(usize),
    Break(usize, u64),
    Idle(usize, u64),
    Byte(usize, u8),
    Read(usize, SemanticBusEvent),
    Fault(usize, u64, SemanticFault),
    Contention(usize),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum SemanticFrameMode {
    Ascii7E1,
    PackedAscii7E1Over8N1,
    Binary8N1,
}

impl SemanticFrameMode {
    fn matches(&self, mode: FrameMode) -> bool {
        matches!(
            (self, mode),
            (Self::Ascii7E1, FrameMode::Ascii7E1)
                | (
                    Self::PackedAscii7E1Over8N1,
                    FrameMode::PackedAscii7E1Over8N1
                )
                | (Self::Binary8N1, FrameMode::Binary8N1)
        )
    }
}

impl From<FrameMode> for SemanticFrameMode {
    fn from(value: FrameMode) -> Self {
        match value {
            FrameMode::Ascii7E1 => Self::Ascii7E1,
            FrameMode::PackedAscii7E1Over8N1 => Self::PackedAscii7E1Over8N1,
            FrameMode::Binary8N1 => Self::Binary8N1,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum SemanticLineState {
    Marking,
    Spacing,
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum SemanticBusEvent {
    Byte(u8),
    Break(u64),
    Idle(u64),
    ParityError,
    FramingError,
    BusContention,
    Timeout,
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum SemanticFault {
    DropByte,
    DelayByte(u64),
    ReplaceByte(u8),
    ParityError,
    FramingError,
    BusContention,
    ForceTimeout,
}

impl SemanticTraceEvent {
    fn from_trace_event(value: &TraceEvent) -> Option<Self> {
        match value {
            TraceEvent::SimulationStart { at } => Some(Self::Start(at.as_micros())),
            TraceEvent::SimulationStop { at } => Some(Self::Stop(at.as_micros())),
            TraceEvent::EndpointAttached { endpoint, address } => Some(Self::Endpoint(
                *endpoint,
                address.map(|address| address.as_byte()),
            )),
            TraceEvent::TimeAdvanced { from, to } => {
                Some(Self::Time(from.as_micros(), to.as_micros()))
            }
            TraceEvent::FrameModeChanged { endpoint, mode, .. } => {
                let mode = match mode {
                    FrameMode::Ascii7E1 => SemanticFrameMode::Ascii7E1,
                    FrameMode::PackedAscii7E1Over8N1 => SemanticFrameMode::PackedAscii7E1Over8N1,
                    FrameMode::Binary8N1 => SemanticFrameMode::Binary8N1,
                };
                Some(Self::Mode(*endpoint, mode))
            }
            TraceEvent::LineDriven {
                endpoint, state, ..
            } => {
                let state = match state {
                    LineState::Marking => SemanticLineState::Marking,
                    LineState::Spacing => SemanticLineState::Spacing,
                };
                Some(Self::Drive(*endpoint, state))
            }
            TraceEvent::LineReleased { endpoint, .. } => Some(Self::Release(*endpoint)),
            TraceEvent::BreakDelivered { from, duration, .. } => {
                Some(Self::Break(*from, duration.as_micros()))
            }
            TraceEvent::IdleDelivered { from, duration, .. } => {
                Some(Self::Idle(*from, duration.as_micros()))
            }
            TraceEvent::ByteStarted { .. } | TraceEvent::ReadStarted { .. } => None,
            TraceEvent::ByteCompleted { from, byte, .. } => Some(Self::Byte(*from, *byte)),
            TraceEvent::ReadCompleted {
                endpoint, event, ..
            } => Some(Self::Read(*endpoint, SemanticBusEvent::from(*event))),
            TraceEvent::FaultApplied {
                endpoint,
                ordinal,
                fault,
                ..
            } => Some(Self::Fault(
                *endpoint,
                *ordinal,
                SemanticFault::from(*fault),
            )),
            TraceEvent::Contention { endpoint, .. } => Some(Self::Contention(*endpoint)),
        }
    }
}

impl From<BusEvent> for SemanticBusEvent {
    fn from(value: BusEvent) -> Self {
        match value {
            BusEvent::Break(duration) => Self::Break(duration.as_micros()),
            BusEvent::Byte(byte) => Self::Byte(byte),
            BusEvent::Idle(duration) => Self::Idle(duration.as_micros()),
            BusEvent::ParityError => Self::ParityError,
            BusEvent::FramingError => Self::FramingError,
            BusEvent::BusContention => Self::BusContention,
            BusEvent::Timeout => Self::Timeout,
        }
    }
}

impl From<Fault> for SemanticFault {
    fn from(value: Fault) -> Self {
        match value {
            Fault::DropByte => Self::DropByte,
            Fault::DelayByte { micros } => Self::DelayByte(micros),
            Fault::ReplaceByte { byte } => Self::ReplaceByte(byte),
            Fault::ParityError => Self::ParityError,
            Fault::FramingError => Self::FramingError,
            Fault::BusContention => Self::BusContention,
            Fault::ForceTimeout => Self::ForceTimeout,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
#[non_exhaustive]
pub enum Fault {
    DropByte,
    DelayByte { micros: u64 },
    ReplaceByte { byte: u8 },
    ParityError,
    FramingError,
    BusContention,
    ForceTimeout,
}

#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub struct FaultPlan {
    scheduled: std::vec::Vec<ScheduledFault>,
}

impl FaultPlan {
    pub fn new() -> Self {
        Self {
            scheduled: std::vec::Vec::new(),
        }
    }

    pub fn seeded(seed: u64, count: u64, max_ordinal_exclusive: u64, fault: Fault) -> Self {
        Self::seeded_inner(None, seed, count, max_ordinal_exclusive, fault)
    }

    pub fn seeded_from(
        endpoint: usize,
        seed: u64,
        count: u64,
        max_ordinal_exclusive: u64,
        fault: Fault,
    ) -> Self {
        Self::seeded_inner(Some(endpoint), seed, count, max_ordinal_exclusive, fault)
    }

    pub fn on_byte(mut self, ordinal: u64, fault: Fault) -> Self {
        self.scheduled.push(ScheduledFault {
            ordinal: Some(ordinal),
            endpoint: None,
            at_or_after_micros: None,
            frame_mode: None,
            byte: None,
            fault,
        });
        self
    }

    pub fn on_byte_from(mut self, endpoint: usize, ordinal: u64, fault: Fault) -> Self {
        self.scheduled.push(ScheduledFault {
            ordinal: Some(ordinal),
            endpoint: Some(endpoint),
            at_or_after_micros: None,
            frame_mode: None,
            byte: None,
            fault,
        });
        self
    }

    pub fn at_or_after(mut self, at: Duration, fault: Fault) -> Self {
        self.scheduled.push(ScheduledFault {
            ordinal: None,
            endpoint: None,
            at_or_after_micros: Some(at.as_micros()),
            frame_mode: None,
            byte: None,
            fault,
        });
        self
    }

    pub fn at_or_after_from(mut self, endpoint: usize, at: Duration, fault: Fault) -> Self {
        self.scheduled.push(ScheduledFault {
            ordinal: None,
            endpoint: Some(endpoint),
            at_or_after_micros: Some(at.as_micros()),
            frame_mode: None,
            byte: None,
            fault,
        });
        self
    }

    pub fn on_byte_value(mut self, byte: u8, fault: Fault) -> Self {
        self.scheduled.push(ScheduledFault {
            ordinal: None,
            endpoint: None,
            at_or_after_micros: None,
            frame_mode: None,
            byte: Some(byte),
            fault,
        });
        self
    }

    pub fn on_byte_value_from(mut self, endpoint: usize, byte: u8, fault: Fault) -> Self {
        self.scheduled.push(ScheduledFault {
            ordinal: None,
            endpoint: Some(endpoint),
            at_or_after_micros: None,
            frame_mode: None,
            byte: Some(byte),
            fault,
        });
        self
    }

    pub fn on_frame_mode(mut self, mode: FrameMode, fault: Fault) -> Self {
        self.scheduled.push(ScheduledFault {
            ordinal: None,
            endpoint: None,
            at_or_after_micros: None,
            frame_mode: Some(SemanticFrameMode::from(mode)),
            byte: None,
            fault,
        });
        self
    }

    pub fn on_frame_mode_from(mut self, endpoint: usize, mode: FrameMode, fault: Fault) -> Self {
        self.scheduled.push(ScheduledFault {
            ordinal: None,
            endpoint: Some(endpoint),
            at_or_after_micros: None,
            frame_mode: Some(SemanticFrameMode::from(mode)),
            byte: None,
            fault,
        });
        self
    }

    pub fn scheduled(&self) -> &[ScheduledFault] {
        &self.scheduled
    }

    fn seeded_inner(
        endpoint: Option<usize>,
        seed: u64,
        count: u64,
        max_ordinal_exclusive: u64,
        fault: Fault,
    ) -> Self {
        if count == 0 || max_ordinal_exclusive == 0 {
            return Self::new();
        }

        let target = count.min(max_ordinal_exclusive) as usize;
        let mut rng = SplitMix64V1::new(seed);
        let mut ordinals = std::vec::Vec::with_capacity(target);
        while ordinals.len() < target {
            let ordinal = rng.next() % max_ordinal_exclusive;
            if !ordinals.contains(&ordinal) {
                ordinals.push(ordinal);
            }
        }
        ordinals.sort_unstable();

        let scheduled = ordinals
            .into_iter()
            .map(|ordinal| ScheduledFault {
                ordinal: Some(ordinal),
                endpoint,
                at_or_after_micros: None,
                frame_mode: None,
                byte: None,
                fault,
            })
            .collect();
        Self { scheduled }
    }

    fn take_for_byte(
        &mut self,
        endpoint: usize,
        ordinal: u64,
        at: Duration,
        mode: FrameMode,
        byte: u8,
    ) -> Option<Fault> {
        let index = self
            .scheduled
            .iter()
            .position(|scheduled| scheduled.matches(endpoint, ordinal, at, mode, byte))?;
        Some(self.scheduled.remove(index).fault)
    }
}

struct SplitMix64V1 {
    state: u64,
}

impl SplitMix64V1 {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }
}

impl Default for FaultPlan {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub struct ScheduledFault {
    pub ordinal: Option<u64>,
    pub endpoint: Option<usize>,
    pub at_or_after_micros: Option<u64>,
    pub frame_mode: Option<SemanticFrameMode>,
    pub byte: Option<u8>,
    pub fault: Fault,
}

impl ScheduledFault {
    fn matches(
        &self,
        endpoint: usize,
        ordinal: u64,
        at: Duration,
        mode: FrameMode,
        byte: u8,
    ) -> bool {
        self.ordinal.is_none_or(|expected| expected == ordinal)
            && self.endpoint.is_none_or(|expected| expected == endpoint)
            && self
                .at_or_after_micros
                .is_none_or(|expected| at.as_micros() >= expected)
            && self
                .frame_mode
                .as_ref()
                .is_none_or(|expected| expected.matches(mode))
            && self.byte.is_none_or(|expected| expected == byte)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SelfEchoMode {
    Suppress,
    Echo,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum ServiceRequestReadiness {
    #[default]
    LatestSafe,
    ReadyAfter(Duration),
    Disabled,
}

impl ServiceRequestReadiness {
    fn next_service_request_wake(self, pending: PendingTransferInfo) -> Option<ServiceRequestWake> {
        if !pending.service_request_required || pending.service_request_closed || pending.aborted {
            return None;
        }
        match self {
            Self::LatestSafe => latest_service_request_start(pending).map(ServiceRequestWake::Emit),
            Self::ReadyAfter(delay) => {
                let started_at = pending.started_at?;
                let ready_at = started_at.saturating_add(delay);
                let latest_safe = latest_service_request_start(pending)?;
                Some(if ready_at <= latest_safe {
                    ServiceRequestWake::Emit(ready_at)
                } else {
                    ServiceRequestWake::Close(service_request_processing_deadline(pending)?)
                })
            }
            Self::Disabled => {
                service_request_processing_deadline(pending).map(ServiceRequestWake::Close)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum ResponderInput {
    Break,
    NoBreakCommand,
    ServiceRequest,
    CloseServiceRequest,
    IdleTimeout,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum ServiceRequestWake {
    Emit(Duration),
    Close(Duration),
}

impl ServiceRequestWake {
    fn at(self) -> Duration {
        match self {
            Self::Emit(at) | Self::Close(at) => at,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct LineDrive {
    state: LineState,
    started_at: Duration,
    idle_reported: bool,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct InboxEvent {
    event: BusEvent,
    started_at: Duration,
    completed_at: Duration,
}

#[derive(Debug)]
struct EndpointState {
    frame_mode: FrameMode,
    drive: Option<LineDrive>,
    transmitting_until: Option<Duration>,
    inbox: VecDeque<InboxEvent>,
}

impl EndpointState {
    fn new(address: Option<Address>) -> Self {
        let _ = address;
        Self {
            frame_mode: FrameMode::Ascii7E1,
            drive: None,
            transmitting_until: None,
            inbox: VecDeque::new(),
        }
    }
}

#[derive(Debug)]
struct Inner {
    now: Duration,
    trace: Trace,
    endpoints: std::vec::Vec<EndpointState>,
    pending_deadlines: std::vec::Vec<Duration>,
    self_echo: SelfEchoMode,
    fault_plan: FaultPlan,
    next_wire_event_ordinal: u64,
}

impl Inner {
    fn new(trace: Trace, fault_plan: FaultPlan, self_echo: SelfEchoMode) -> Self {
        Self {
            now: Duration::zero(),
            trace,
            endpoints: std::vec::Vec::new(),
            pending_deadlines: std::vec::Vec::new(),
            self_echo,
            fault_plan,
            next_wire_event_ordinal: 0,
        }
    }

    fn push_trace(&mut self, event: TraceEvent) -> Result<(), SimError> {
        self.trace.push(event)
    }

    fn attach_endpoint(&mut self, address: Option<Address>) -> Result<usize, SimError> {
        let endpoint = self.endpoints.len();
        self.endpoints.push(EndpointState::new(address));
        self.push_trace(TraceEvent::EndpointAttached { endpoint, address })?;
        Ok(endpoint)
    }

    fn register_deadline(&mut self, deadline: Duration) {
        self.pending_deadlines.push(deadline);
    }

    fn clear_deadlines(&mut self) {
        self.pending_deadlines.clear();
    }

    fn next_deadline(&self) -> Option<Duration> {
        self.pending_deadlines.iter().copied().min()
    }

    fn advance_to(&mut self, to: Duration) -> Result<(), SimError> {
        let from = self.now;
        self.now = to;
        self.clear_expired_transmissions();
        if from != to {
            self.push_trace(TraceEvent::TimeAdvanced { from, to })?;
        }
        Ok(())
    }

    fn endpoint_mut(&mut self, endpoint: usize) -> Result<&mut EndpointState, SimError> {
        self.endpoints.get_mut(endpoint).ok_or(SimError::Stalled)
    }

    fn deliver_bus_event(&mut self, from: usize, event: BusEvent, completed_at: Duration) {
        self.deliver_bus_event_at(from, event, self.now, completed_at);
    }

    fn deliver_bus_event_at(
        &mut self,
        from: usize,
        event: BusEvent,
        started_at: Duration,
        completed_at: Duration,
    ) {
        let inbox_event = InboxEvent {
            event,
            started_at,
            completed_at,
        };
        for (endpoint, state) in self.endpoints.iter_mut().enumerate() {
            if endpoint == from && self.self_echo == SelfEchoMode::Suppress {
                continue;
            }
            state.inbox.push_back(inbox_event);
        }
    }

    fn clear_expired_transmissions(&mut self) {
        for state in &mut self.endpoints {
            if state
                .transmitting_until
                .is_some_and(|until| until <= self.now)
            {
                state.transmitting_until = None;
            }
        }
    }

    fn byte_contention_active(&mut self, endpoint: usize) -> bool {
        self.clear_expired_transmissions();
        self.endpoints.iter().enumerate().any(|(other, state)| {
            other != endpoint
                && state
                    .transmitting_until
                    .is_some_and(|until| until > self.now)
        })
    }

    fn line_contention_active(&mut self, endpoint: usize, state: LineState) -> bool {
        self.clear_expired_transmissions();
        self.endpoints
            .iter()
            .enumerate()
            .any(|(other, other_state)| {
                if other == endpoint {
                    return false;
                }
                other_state
                    .transmitting_until
                    .is_some_and(|until| until > self.now)
                    || other_state.drive.is_some_and(|drive| drive.state != state)
            })
    }

    fn mark_inflight_contention(&mut self) {
        for state in &mut self.endpoints {
            for event in &mut state.inbox {
                if event.started_at <= self.now && event.completed_at > self.now {
                    event.event = BusEvent::BusContention;
                }
            }
        }
    }

    fn next_byte_fault(
        &mut self,
        endpoint: usize,
        mode: FrameMode,
        byte: u8,
    ) -> (u64, Option<Fault>) {
        let ordinal = self.next_wire_event_ordinal;
        self.next_wire_event_ordinal = self.next_wire_event_ordinal.saturating_add(1);
        (
            ordinal,
            self.fault_plan
                .take_for_byte(endpoint, ordinal, self.now, mode, byte),
        )
    }

    fn deliver_line_event(&mut self, from: usize, event: BusEvent) {
        for (endpoint, state) in self.endpoints.iter_mut().enumerate() {
            if matches!(event, BusEvent::Break(_)) {
                state.inbox.clear();
            }
            if endpoint == from && self.self_echo == SelfEchoMode::Suppress {
                continue;
            }
            state.inbox.push_back(InboxEvent {
                event,
                started_at: self.now,
                completed_at: self.now,
            });
        }
    }

    fn finish_mark_if_needed(&mut self, endpoint: usize) -> Result<(), SimError> {
        let Some(drive) = self.endpoints[endpoint].drive else {
            return Ok(());
        };
        if drive.state != LineState::Marking || drive.idle_reported {
            return Ok(());
        }
        let duration = self.now.saturating_sub(drive.started_at);
        if let Some(state) = self.endpoints.get_mut(endpoint) {
            if let Some(active) = &mut state.drive {
                active.idle_reported = true;
            }
        }
        self.deliver_line_event(endpoint, BusEvent::Idle(duration));
        self.push_trace(TraceEvent::IdleDelivered {
            at: self.now,
            from: endpoint,
            duration,
        })
    }

    fn finish_drive_for_transition(&mut self, endpoint: usize) -> Result<(), SimError> {
        let Some(drive) = self.endpoint_mut(endpoint)?.drive.take() else {
            return Ok(());
        };
        let duration = self.now.saturating_sub(drive.started_at);
        match drive.state {
            LineState::Spacing => {
                self.deliver_line_event(endpoint, BusEvent::Break(duration));
                self.push_trace(TraceEvent::BreakDelivered {
                    at: self.now,
                    from: endpoint,
                    duration,
                })
            }
            LineState::Marking if !drive.idle_reported => {
                self.deliver_line_event(endpoint, BusEvent::Idle(duration));
                self.push_trace(TraceEvent::IdleDelivered {
                    at: self.now,
                    from: endpoint,
                    duration,
                })
            }
            LineState::Marking => Ok(()),
        }
    }

    fn active_line_run_for(&self, endpoint: usize, state: LineState) -> Option<LineDrive> {
        self.endpoints
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != endpoint || self.self_echo == SelfEchoMode::Echo)
            .filter_map(|(_, endpoint)| endpoint.drive)
            .find(|drive| drive.state == state)
    }
}

#[derive(Clone, Debug)]
pub struct SimEndpoint {
    endpoint: usize,
    shared: Rc<RefCell<Inner>>,
}

impl SimEndpoint {
    fn new(endpoint: usize, shared: Rc<RefCell<Inner>>) -> Self {
        Self { endpoint, shared }
    }

    fn current_time(&self) -> Duration {
        self.shared.borrow().now
    }

    async fn wait_line_event(
        &mut self,
        timeout: Duration,
        want_break: bool,
    ) -> Result<Option<Duration>, SimError> {
        let endpoint = self.endpoint;
        let shared = Rc::clone(&self.shared);
        let mut deadline = None;
        std::future::poll_fn(move |_context| {
            let mut inner = shared.borrow_mut();
            let now = inner.now;
            let deadline_value = *deadline.get_or_insert_with(|| now.saturating_add(timeout));
            if let Some(event) = inner.endpoints[endpoint].inbox.front().copied() {
                if event.completed_at <= now {
                    let wanted = matches!(
                        (want_break, event.event),
                        (true, BusEvent::Break(_)) | (false, BusEvent::Idle(_))
                    );
                    if wanted {
                        let event = inner.endpoints[endpoint]
                            .inbox
                            .pop_front()
                            .expect("front event exists");
                        let duration = match event.event {
                            BusEvent::Break(duration) | BusEvent::Idle(duration) => duration,
                            _ => Duration::zero(),
                        };
                        return Poll::Ready(Ok(Some(duration)));
                    }
                } else if event.started_at <= deadline_value {
                    inner.register_deadline(event.completed_at);
                    return Poll::Pending;
                }
            }
            let wanted_state = if want_break {
                LineState::Spacing
            } else {
                LineState::Marking
            };
            if let Some(run) = inner.active_line_run_for(endpoint, wanted_state) {
                let threshold_at = run.started_at.saturating_add(timeout);
                if now >= threshold_at {
                    return Poll::Ready(Ok(Some(now.saturating_sub(run.started_at))));
                }
                if threshold_at <= deadline_value {
                    inner.register_deadline(threshold_at);
                    return Poll::Pending;
                }
            }
            if now >= deadline_value {
                return Poll::Ready(Ok(None));
            }
            inner.register_deadline(deadline_value);
            Poll::Pending
        })
        .await
    }

    async fn wait_for_responder_input(
        &mut self,
        no_break_until: Option<Duration>,
        service_request_wake: Option<ServiceRequestWake>,
    ) -> Result<ResponderInput, SimError> {
        let endpoint = self.endpoint;
        let shared = Rc::clone(&self.shared);
        std::future::poll_fn(move |_context| {
            let mut inner = shared.borrow_mut();
            let now = inner.now;
            while let Some(event) = inner.endpoints[endpoint].inbox.front().copied() {
                let no_break_command_started =
                    no_break_command_started_before_deadline(event, no_break_until);
                if event.completed_at <= now {
                    if matches!(event.event, BusEvent::Idle(_)) {
                        inner.endpoints[endpoint].inbox.pop_front();
                        continue;
                    }
                    if matches!(event.event, BusEvent::Break(_)) {
                        return Poll::Ready(Ok(ResponderInput::Break));
                    }
                    if no_break_command_started {
                        return Poll::Ready(Ok(ResponderInput::NoBreakCommand));
                    }
                    inner.endpoints[endpoint].inbox.pop_front();
                    continue;
                }
                if no_break_command_started {
                    inner.register_deadline(event.completed_at);
                    return Poll::Pending;
                }
                inner.register_deadline(event.completed_at);
                break;
            }
            if let Some(wake) = service_request_wake.filter(|wake| now >= wake.at()) {
                return Poll::Ready(Ok(match wake {
                    ServiceRequestWake::Emit(_) => ResponderInput::ServiceRequest,
                    ServiceRequestWake::Close(_) => ResponderInput::CloseServiceRequest,
                }));
            }
            if no_break_until.is_some_and(|until| now >= until) {
                return Poll::Ready(Ok(ResponderInput::IdleTimeout));
            }
            if let Some(deadline_value) = next_responder_deadline(
                now,
                no_break_until,
                service_request_wake.map(|wake| wake.at()),
            ) {
                inner.register_deadline(deadline_value);
            }
            Poll::Pending
        })
        .await
    }
}

impl ErrorType for SimEndpoint {
    type Error = SimError;
}

impl AsyncSetFrameMode for SimEndpoint {
    async fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        let mut inner = self.shared.borrow_mut();
        let at = inner.now;
        inner.endpoint_mut(self.endpoint)?.frame_mode = mode;
        inner.push_trace(TraceEvent::FrameModeChanged {
            at,
            endpoint: self.endpoint,
            mode,
        })
    }
}

impl AsyncDriveLine for SimEndpoint {
    async fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
        let mut inner = self.shared.borrow_mut();
        let now = inner.now;
        if inner
            .endpoint_mut(self.endpoint)?
            .drive
            .is_some_and(|drive| drive.state == state)
        {
            return inner.push_trace(TraceEvent::LineDriven {
                at: now,
                endpoint: self.endpoint,
                state,
            });
        }
        inner.finish_drive_for_transition(self.endpoint)?;
        if inner.line_contention_active(self.endpoint, state) {
            inner.mark_inflight_contention();
            inner.deliver_bus_event(self.endpoint, BusEvent::BusContention, now);
            inner.push_trace(TraceEvent::Contention {
                at: now,
                endpoint: self.endpoint,
            })?;
        }
        inner.endpoint_mut(self.endpoint)?.drive = Some(LineDrive {
            state,
            started_at: now,
            idle_reported: false,
        });
        inner.push_trace(TraceEvent::LineDriven {
            at: now,
            endpoint: self.endpoint,
            state,
        })
    }
}

impl AsyncReleaseLine for SimEndpoint {
    async fn release_line(&mut self) -> Result<(), Self::Error> {
        let mut inner = self.shared.borrow_mut();
        let now = inner.now;
        inner.finish_drive_for_transition(self.endpoint)?;
        inner.push_trace(TraceEvent::LineReleased {
            at: now,
            endpoint: self.endpoint,
        })
    }
}

impl AsyncDelay for SimEndpoint {
    async fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
        let endpoint = self.endpoint;
        let shared = Rc::clone(&self.shared);
        let mut deadline = None;
        std::future::poll_fn(move |_context| {
            let mut inner = shared.borrow_mut();
            let now = inner.now;
            let deadline_value = *deadline.get_or_insert_with(|| now.saturating_add(duration));
            if now >= deadline_value {
                return Poll::Ready(inner.finish_mark_if_needed(endpoint));
            }
            inner.register_deadline(deadline_value);
            Poll::Pending
        })
        .await
    }
}

impl AsyncWriteByte for SimEndpoint {
    async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        let endpoint = self.endpoint;
        let shared = Rc::clone(&self.shared);
        let mut started = false;
        let mut deadline = None;
        let mut mode = FrameMode::Ascii7E1;
        std::future::poll_fn(move |_context| {
            let mut inner = shared.borrow_mut();
            let now = inner.now;
            if !started {
                if let Err(error) = inner.finish_mark_if_needed(endpoint) {
                    return Poll::Ready(Err(error));
                }
                mode = inner.endpoints[endpoint].frame_mode;
                let contention = inner.byte_contention_active(endpoint);
                let (ordinal, fault) = inner.next_byte_fault(endpoint, mode, byte);
                let suppress_transmission =
                    !contention && matches!(fault, Some(Fault::ForceTimeout));
                let byte_time = if suppress_transmission {
                    Duration::zero()
                } else {
                    Duration::from_micros(BYTE_TIME_7E1_US)
                };
                let completed_at = now.saturating_add(byte_time);
                match inner.endpoint_mut(endpoint) {
                    Ok(state) => {
                        state.transmitting_until = (!suppress_transmission).then_some(completed_at);
                    }
                    Err(error) => return Poll::Ready(Err(error)),
                }
                let delivered = if contention {
                    inner.mark_inflight_contention();
                    if let Err(error) =
                        inner.push_trace(TraceEvent::Contention { at: now, endpoint })
                    {
                        return Poll::Ready(Err(error));
                    }
                    Some(BusEvent::BusContention)
                } else {
                    match fault {
                        Some(Fault::DropByte | Fault::ForceTimeout) => None,
                        Some(Fault::DelayByte { .. }) => Some(BusEvent::Byte(byte)),
                        Some(Fault::ReplaceByte { byte }) => Some(BusEvent::Byte(byte)),
                        Some(Fault::ParityError) => Some(BusEvent::ParityError),
                        Some(Fault::FramingError) => Some(BusEvent::FramingError),
                        Some(Fault::BusContention) => Some(BusEvent::BusContention),
                        None => Some(BusEvent::Byte(byte)),
                    }
                };
                if let Some(fault) = fault {
                    if let Err(error) = inner.push_trace(TraceEvent::FaultApplied {
                        at: now,
                        endpoint,
                        ordinal,
                        fault,
                    }) {
                        return Poll::Ready(Err(error));
                    }
                }
                if let Some(event) = delivered {
                    match fault {
                        Some(Fault::DelayByte { micros }) if !contention => {
                            let delay = Duration::from_micros(micros);
                            inner.deliver_bus_event_at(
                                endpoint,
                                event,
                                now.saturating_add(delay),
                                completed_at.saturating_add(delay),
                            );
                        }
                        _ => inner.deliver_bus_event(endpoint, event, completed_at),
                    }
                }
                if let Err(error) = inner.push_trace(TraceEvent::ByteStarted {
                    at: now,
                    from: endpoint,
                    mode,
                    byte,
                }) {
                    return Poll::Ready(Err(error));
                }
                deadline = Some(completed_at);
                started = true;
            }
            let deadline_value = deadline.expect("write byte deadline set after start");
            if now >= deadline_value {
                inner.clear_expired_transmissions();
                return Poll::Ready(inner.push_trace(TraceEvent::ByteCompleted {
                    at: now,
                    from: endpoint,
                    mode,
                    byte,
                }));
            }
            inner.register_deadline(deadline_value);
            Poll::Pending
        })
        .await
    }
}

impl AsyncReadByte for SimEndpoint {
    async fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
        match self.read_event(timeout).await? {
            BusEvent::Byte(byte) => Ok(Some(byte)),
            BusEvent::Timeout => Ok(None),
            BusEvent::Break(_)
            | BusEvent::Idle(_)
            | BusEvent::ParityError
            | BusEvent::FramingError
            | BusEvent::BusContention => Ok(None),
        }
    }

    async fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        let endpoint = self.endpoint;
        let shared = Rc::clone(&self.shared);
        let mut deadline = None;
        let mut traced_pending = false;
        std::future::poll_fn(move |_context| {
            let mut inner = shared.borrow_mut();
            let now = inner.now;
            let deadline_value = *deadline.get_or_insert_with(|| now.saturating_add(timeout));
            while let Some(event) = inner.endpoints[endpoint].inbox.front().copied() {
                if event.completed_at <= now {
                    let event = inner.endpoints[endpoint]
                        .inbox
                        .pop_front()
                        .expect("front event exists");
                    if matches!(event.event, BusEvent::Idle(_)) {
                        continue;
                    }
                    let result = inner.push_trace(TraceEvent::ReadCompleted {
                        at: now,
                        endpoint,
                        event: event.event,
                    });
                    return Poll::Ready(result.map(|()| event.event));
                }
                if event.started_at <= deadline_value {
                    inner.register_deadline(event.completed_at);
                    return Poll::Pending;
                }
                break;
            }
            if now >= deadline_value {
                let result = inner.push_trace(TraceEvent::ReadCompleted {
                    at: now,
                    endpoint,
                    event: BusEvent::Timeout,
                });
                return Poll::Ready(result.map(|()| BusEvent::Timeout));
            }
            if !traced_pending {
                if let Err(error) = inner.push_trace(TraceEvent::ReadStarted {
                    at: now,
                    endpoint,
                    timeout,
                }) {
                    return Poll::Ready(Err(error));
                }
                traced_pending = true;
            }
            inner.register_deadline(deadline_value);
            Poll::Pending
        })
        .await
    }
}

impl AsyncFlush for SimEndpoint {
    async fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl AsyncMonotonicClock for SimEndpoint {
    async fn now(&mut self) -> Result<Duration, Self::Error> {
        Ok(self.shared.borrow().now)
    }
}

impl AsyncWaitForEvent for SimEndpoint {
    async fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        self.read_event(timeout).await
    }
}

impl AsyncDetectBreak for SimEndpoint {
    async fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.wait_line_event(timeout, true).await
    }
}

impl AsyncDetectIdle for SimEndpoint {
    async fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.wait_line_event(timeout, false).await
    }
}

trait PendingSensor {
    fn attach(
        self: Box<Self>,
        inner: &mut Inner,
        shared: Rc<RefCell<Inner>>,
    ) -> Result<Box<dyn SensorTask>, SimError>;
}

struct PendingAsyncSensor<H> {
    sensor: H,
    readiness: ServiceRequestReadiness,
}

struct PendingBlockingSensor<H> {
    sensor: H,
    readiness: ServiceRequestReadiness,
}

impl<H> PendingSensor for PendingAsyncSensor<H>
where
    H: AsyncSensorHandler + 'static,
    H::Error: Into<SimError> + 'static,
{
    fn attach(
        self: Box<Self>,
        inner: &mut Inner,
        shared: Rc<RefCell<Inner>>,
    ) -> Result<Box<dyn SensorTask>, SimError> {
        let endpoint_id = inner.attach_endpoint(Some(self.sensor.address()))?;
        Ok(Box::new(AsyncSensorSlot {
            future: Box::pin(drive_responder(
                AsyncResponder::new(self.sensor),
                SimEndpoint::new(endpoint_id, shared),
                self.readiness,
            )),
        }))
    }
}

impl<H> PendingSensor for PendingBlockingSensor<H>
where
    H: SensorHandler + 'static,
    H::Error: Into<SimError> + 'static,
{
    fn attach(
        self: Box<Self>,
        inner: &mut Inner,
        shared: Rc<RefCell<Inner>>,
    ) -> Result<Box<dyn SensorTask>, SimError> {
        let endpoint_id = inner.attach_endpoint(Some(self.sensor.address()))?;
        Ok(Box::new(BlockingSensorSlot {
            future: Box::pin(drive_blocking_responder(
                Responder::new(self.sensor),
                SimEndpoint::new(endpoint_id, shared),
                self.readiness,
            )),
        }))
    }
}

trait SensorTask {
    fn poll(&mut self, context: &mut Context<'_>) -> Poll<Result<Infallible, SimError>>;
}

enum SensorTaskState {
    Running(Box<dyn SensorTask>),
    Failed(SimError),
}

struct AsyncSensorSlot {
    future: ResponderFuture,
}

struct BlockingSensorSlot {
    future: ResponderFuture,
}

impl SensorTask for AsyncSensorSlot {
    fn poll(&mut self, context: &mut Context<'_>) -> Poll<Result<Infallible, SimError>> {
        self.future.as_mut().poll(context)
    }
}

impl SensorTask for BlockingSensorSlot {
    fn poll(&mut self, context: &mut Context<'_>) -> Poll<Result<Infallible, SimError>> {
        self.future.as_mut().poll(context)
    }
}

struct ErrorMappedAsyncSensor<H, F> {
    inner: H,
    map: F,
}

impl<H, F, E> AsyncSensorHandler for ErrorMappedAsyncSensor<H, F>
where
    H: AsyncSensorHandler<Error = E>,
    F: Fn(E) -> SimError,
{
    type Error = SimError;

    fn address(&self) -> Address {
        self.inner.address()
    }

    async fn set_address(
        &mut self,
        new_address: Address,
    ) -> core::result::Result<Address, Self::Error> {
        self.inner.set_address(new_address).await.map_err(&self.map)
    }

    fn address_change_quiet_period(&self, address: Address) -> Option<Duration> {
        self.inner.address_change_quiet_period(address)
    }

    async fn identification(&self) -> sdi12_sensor::IdentificationParts<'_> {
        self.inner.identification().await
    }

    async fn identify_measurement(
        &mut self,
        kind: sdi12_core::MeasurementKind,
    ) -> core::result::Result<sdi12_sensor::MeasurementPlan, Self::Error> {
        self.inner
            .identify_measurement(kind)
            .await
            .map_err(&self.map)
    }

    async fn start_measurement(
        &mut self,
        kind: sdi12_core::MeasurementKind,
    ) -> core::result::Result<sdi12_sensor::MeasurementPlan, Self::Error> {
        self.inner.start_measurement(kind).await.map_err(&self.map)
    }

    async fn measurement_ready(
        &mut self,
        kind: sdi12_core::MeasurementKind,
    ) -> core::result::Result<bool, Self::Error> {
        self.inner.measurement_ready(kind).await.map_err(&self.map)
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: sdi12_sensor::DataRequest,
        out: &mut heapless::Vec<sdi12_core::AsciiValue, N>,
    ) -> core::result::Result<(), Self::Error> {
        self.inner
            .read_ascii_data(request, out)
            .await
            .map_err(&self.map)
    }

    async fn read_all_ascii_data<const N: usize>(
        &mut self,
        request: sdi12_sensor::DataRequest,
        out: &mut heapless::Vec<sdi12_core::AsciiValue, N>,
    ) -> core::result::Result<bool, Self::Error> {
        self.inner
            .read_all_ascii_data(request, out)
            .await
            .map_err(&self.map)
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        request: sdi12_sensor::BinaryDataRequest,
        out: &mut heapless::Vec<u8, N>,
    ) -> core::result::Result<sdi12_sensor::BinaryDataInfo, Self::Error> {
        self.inner
            .read_binary_data(request, out)
            .await
            .map_err(&self.map)
    }

    async fn metadata_fields<'a, const N: usize>(
        &'a mut self,
        kind: sdi12_core::MeasurementKind,
        parameter: u16,
        out: &mut heapless::Vec<&'a str, N>,
    ) -> core::result::Result<(), Self::Error> {
        self.inner
            .metadata_fields(kind, parameter, out)
            .await
            .map_err(&self.map)
    }

    fn allow_reserved_extended_command(&self, body: &str) -> bool {
        self.inner.allow_reserved_extended_command(body)
    }

    async fn extended_command<const N: usize>(
        &mut self,
        body: &str,
        out: &mut heapless::String<N>,
    ) -> core::result::Result<bool, Self::Error> {
        self.inner
            .extended_command(body, out)
            .await
            .map_err(&self.map)
    }

    async fn extended_text_lines<'a, const N: usize>(
        &'a mut self,
        body: &str,
        out: &mut heapless::Vec<&'a str, N>,
    ) -> core::result::Result<bool, Self::Error> {
        self.inner
            .extended_text_lines(body, out)
            .await
            .map_err(&self.map)
    }
}

struct ErrorMappedSensor<H, F> {
    inner: H,
    map: F,
}

impl<H, F, E> SensorHandler for ErrorMappedSensor<H, F>
where
    H: SensorHandler<Error = E>,
    F: Fn(E) -> SimError,
{
    type Error = SimError;

    fn address(&self) -> Address {
        self.inner.address()
    }

    fn set_address(&mut self, new_address: Address) -> core::result::Result<Address, Self::Error> {
        self.inner.set_address(new_address).map_err(&self.map)
    }

    fn address_change_quiet_period(&self, address: Address) -> Option<Duration> {
        self.inner.address_change_quiet_period(address)
    }

    fn identification(&self) -> sdi12_sensor::IdentificationParts<'_> {
        self.inner.identification()
    }

    fn identify_measurement(
        &mut self,
        kind: sdi12_core::MeasurementKind,
    ) -> core::result::Result<sdi12_sensor::MeasurementPlan, Self::Error> {
        self.inner.identify_measurement(kind).map_err(&self.map)
    }

    fn start_measurement(
        &mut self,
        kind: sdi12_core::MeasurementKind,
    ) -> core::result::Result<sdi12_sensor::MeasurementPlan, Self::Error> {
        self.inner.start_measurement(kind).map_err(&self.map)
    }

    fn measurement_ready(
        &mut self,
        kind: sdi12_core::MeasurementKind,
    ) -> core::result::Result<bool, Self::Error> {
        self.inner.measurement_ready(kind).map_err(&self.map)
    }

    fn read_ascii_data<const N: usize>(
        &mut self,
        request: sdi12_sensor::DataRequest,
        out: &mut heapless::Vec<sdi12_core::AsciiValue, N>,
    ) -> core::result::Result<(), Self::Error> {
        self.inner.read_ascii_data(request, out).map_err(&self.map)
    }

    fn read_all_ascii_data<const N: usize>(
        &mut self,
        request: sdi12_sensor::DataRequest,
        out: &mut heapless::Vec<sdi12_core::AsciiValue, N>,
    ) -> core::result::Result<bool, Self::Error> {
        self.inner
            .read_all_ascii_data(request, out)
            .map_err(&self.map)
    }

    fn read_binary_data<const N: usize>(
        &mut self,
        request: sdi12_sensor::BinaryDataRequest,
        out: &mut heapless::Vec<u8, N>,
    ) -> core::result::Result<sdi12_sensor::BinaryDataInfo, Self::Error> {
        self.inner.read_binary_data(request, out).map_err(&self.map)
    }

    fn metadata_fields<'a, const N: usize>(
        &'a mut self,
        kind: sdi12_core::MeasurementKind,
        parameter: u16,
        out: &mut heapless::Vec<&'a str, N>,
    ) -> core::result::Result<(), Self::Error> {
        self.inner
            .metadata_fields(kind, parameter, out)
            .map_err(&self.map)
    }

    fn allow_reserved_extended_command(&self, body: &str) -> bool {
        self.inner.allow_reserved_extended_command(body)
    }

    fn extended_command<const N: usize>(
        &mut self,
        body: &str,
        out: &mut heapless::String<N>,
    ) -> core::result::Result<bool, Self::Error> {
        self.inner.extended_command(body, out).map_err(&self.map)
    }

    fn extended_text_lines<'a, const N: usize>(
        &'a mut self,
        body: &str,
        out: &mut heapless::Vec<&'a str, N>,
    ) -> core::result::Result<bool, Self::Error> {
        self.inner.extended_text_lines(body, out).map_err(&self.map)
    }
}

pub struct SimulationBuilder {
    sensors: std::vec::Vec<Box<dyn PendingSensor>>,
    trace: Trace,
    limits: RunLimits,
    faults: FaultPlan,
    self_echo: SelfEchoMode,
}

impl Default for SimulationBuilder {
    fn default() -> Self {
        Self {
            sensors: std::vec::Vec::new(),
            trace: Trace::in_memory(),
            limits: RunLimits::default(),
            faults: FaultPlan::new(),
            self_echo: SelfEchoMode::Suppress,
        }
    }
}

impl SimulationBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sensor<H>(mut self, sensor: H) -> Self
    where
        H: AsyncSensorHandler + 'static,
        H::Error: Into<SimError> + 'static,
    {
        self.sensors.push(Box::new(PendingAsyncSensor {
            sensor,
            readiness: ServiceRequestReadiness::default(),
        }));
        self
    }

    pub fn sensor_with_service_request_readiness<H>(
        mut self,
        sensor: H,
        readiness: ServiceRequestReadiness,
    ) -> Self
    where
        H: AsyncSensorHandler + 'static,
        H::Error: Into<SimError> + 'static,
    {
        self.sensors
            .push(Box::new(PendingAsyncSensor { sensor, readiness }));
        self
    }

    pub fn sensor_with_error_map<H, F, E>(mut self, sensor: H, map: F) -> Self
    where
        H: AsyncSensorHandler<Error = E> + 'static,
        F: Fn(E) -> SimError + 'static,
        E: 'static,
    {
        self.sensors.push(Box::new(PendingAsyncSensor {
            sensor: ErrorMappedAsyncSensor { inner: sensor, map },
            readiness: ServiceRequestReadiness::default(),
        }));
        self
    }

    pub fn blocking_sensor<H>(mut self, sensor: H) -> Self
    where
        H: SensorHandler + 'static,
        H::Error: Into<SimError> + 'static,
    {
        self.sensors.push(Box::new(PendingBlockingSensor {
            sensor,
            readiness: ServiceRequestReadiness::default(),
        }));
        self
    }

    pub fn blocking_sensor_with_service_request_readiness<H>(
        mut self,
        sensor: H,
        readiness: ServiceRequestReadiness,
    ) -> Self
    where
        H: SensorHandler + 'static,
        H::Error: Into<SimError> + 'static,
    {
        self.sensors
            .push(Box::new(PendingBlockingSensor { sensor, readiness }));
        self
    }

    pub fn blocking_sensor_with_error_map<H, F, E>(mut self, sensor: H, map: F) -> Self
    where
        H: SensorHandler<Error = E> + 'static,
        F: Fn(E) -> SimError + 'static,
        E: 'static,
    {
        self.sensors.push(Box::new(PendingBlockingSensor {
            sensor: ErrorMappedSensor { inner: sensor, map },
            readiness: ServiceRequestReadiness::default(),
        }));
        self
    }

    pub fn trace(mut self, trace: Trace) -> Self {
        self.trace = trace;
        self
    }

    pub fn limits(mut self, limits: RunLimits) -> Self {
        self.limits = limits;
        self
    }

    pub fn faults(mut self, faults: FaultPlan) -> Self {
        self.faults = faults;
        self
    }

    pub fn self_echo(mut self, mode: SelfEchoMode) -> Self {
        self.self_echo = mode;
        self
    }

    pub fn try_build(self) -> Result<Simulation, SimError> {
        Simulation::new(
            self.sensors,
            self.trace,
            self.limits,
            self.faults,
            self.self_echo,
        )
    }

    pub fn build(self) -> Simulation {
        self.try_build()
            .expect("simulation construction should not fail with the configured trace")
    }
}

pub struct Simulation {
    shared: Rc<RefCell<Inner>>,
    recorder_endpoint: SimEndpoint,
    sensors: std::vec::Vec<SensorTaskState>,
    limits: RunLimits,
}

impl Simulation {
    pub fn builder() -> SimulationBuilder {
        SimulationBuilder::default()
    }

    fn new(
        pending_sensors: std::vec::Vec<Box<dyn PendingSensor>>,
        trace: Trace,
        limits: RunLimits,
        faults: FaultPlan,
        self_echo: SelfEchoMode,
    ) -> Result<Self, SimError> {
        let shared = Rc::new(RefCell::new(Inner::new(trace, faults, self_echo)));
        let mut inner = shared.borrow_mut();
        inner.push_trace(TraceEvent::SimulationStart {
            at: Duration::zero(),
        })?;
        let recorder_id = inner.attach_endpoint(None)?;
        let mut sensors = std::vec::Vec::with_capacity(pending_sensors.len());
        for pending_sensor in pending_sensors {
            sensors.push(SensorTaskState::Running(
                pending_sensor.attach(&mut inner, Rc::clone(&shared))?,
            ));
        }
        if inner.trace.events.len() > limits.max_trace_events {
            return Err(SimError::TraceLimitExceeded {
                limit: limits.max_trace_events,
            });
        }
        drop(inner);
        Ok(Self {
            recorder_endpoint: SimEndpoint::new(recorder_id, Rc::clone(&shared)),
            sensors,
            shared,
            limits,
        })
    }

    pub fn trace(&self) -> Trace {
        self.shared.borrow().trace.clone()
    }

    pub fn elapsed(&self) -> Duration {
        self.shared.borrow().now
    }

    pub fn run<F, T, E>(&mut self, operation: F) -> Result<T, E>
    where
        F: for<'a> AsyncFnOnce(&'a mut AsyncRecorder<SimEndpoint>) -> Result<T, E>,
        E: From<SimError> + From<sdi12_recorder::Error<SimError>>,
    {
        let trace_limit = self.limits.max_trace_events;
        let shared_for_limits = Rc::clone(&self.shared);
        if let Err(error) = check_trace_limit(&shared_for_limits, trace_limit) {
            return Err(E::from(error));
        }
        let run_started_at = self.shared.borrow().now;
        let run_deadline = run_started_at.saturating_add(self.limits.max_virtual_time);
        let recorder_endpoint = self.recorder_endpoint.clone();
        let mut recorder = AsyncRecorder::new(recorder_endpoint);
        let recorder_future = operation(&mut recorder);
        let mut recorder_future = std::pin::pin!(recorder_future);
        let waker = noop_waker();
        let mut context = Context::from_waker(&waker);
        let mut recorder_result = None;

        for step in 0..self.limits.max_steps {
            self.shared.borrow_mut().clear_deadlines();
            if recorder_result.is_none() {
                match recorder_future.as_mut().poll(&mut context) {
                    Poll::Ready(result) => recorder_result = Some(result),
                    Poll::Pending => {}
                }
            }
            for sensor in &mut self.sensors {
                let poll = match sensor {
                    SensorTaskState::Running(task) => task.poll(&mut context),
                    SensorTaskState::Failed(error) => return Err(E::from(error.clone())),
                };
                match poll {
                    Poll::Ready(Ok(done)) => match done {},
                    Poll::Ready(Err(error)) => {
                        *sensor = SensorTaskState::Failed(error.clone());
                        return Err(E::from(error));
                    }
                    Poll::Pending => {}
                }
            }
            if let Err(error) = check_trace_limit(&shared_for_limits, trace_limit) {
                return Err(E::from(error));
            }
            if let Some(result) = recorder_result.take() {
                let stop_at = self.shared.borrow().now;
                if let Err(error) = self
                    .shared
                    .borrow_mut()
                    .push_trace(TraceEvent::SimulationStop { at: stop_at })
                {
                    return Err(E::from(error));
                }
                if let Err(error) = check_trace_limit(&shared_for_limits, trace_limit) {
                    return Err(E::from(error));
                }
                return result;
            }
            let Some(next_deadline) = self.shared.borrow().next_deadline() else {
                return Err(E::from(SimError::Stalled));
            };
            if next_deadline > run_deadline {
                return Err(E::from(SimError::VirtualTimeLimitExceeded {
                    limit: self.limits.max_virtual_time,
                }));
            }
            if let Err(error) = self.shared.borrow_mut().advance_to(next_deadline) {
                return Err(E::from(error));
            }
            if step + 1 == self.limits.max_steps {
                return Err(E::from(SimError::StepLimitExceeded {
                    limit: self.limits.max_steps,
                }));
            }
        }
        Err(E::from(SimError::StepLimitExceeded {
            limit: self.limits.max_steps,
        }))
    }

    pub fn run_for<F, T, E>(&mut self, limits: RunLimits, operation: F) -> Result<T, E>
    where
        F: for<'a> AsyncFnOnce(&'a mut AsyncRecorder<SimEndpoint>) -> Result<T, E>,
        E: From<SimError> + From<sdi12_recorder::Error<SimError>>,
    {
        let previous = self.limits;
        self.limits = limits;
        let result = self.run(operation);
        self.limits = previous;
        result
    }
}

async fn drive_responder<H>(
    mut responder: AsyncResponder<H>,
    mut endpoint: SimEndpoint,
    readiness: ServiceRequestReadiness,
) -> Result<Infallible, SimError>
where
    H: AsyncSensorHandler,
    H::Error: Into<SimError>,
{
    let mut no_break_until = None;
    loop {
        let service_request_wake = responder
            .pending_transfer()
            .and_then(|pending| readiness.next_service_request_wake(pending));
        match endpoint
            .wait_for_responder_input(no_break_until, service_request_wake)
            .await?
        {
            ResponderInput::Break => {
                let outcome = responder
                    .serve_one::<
                        _,
                        SIM_COMMAND_BYTES,
                        SIM_ASCII_RESPONSE_BYTES,
                        SIM_BINARY_RESPONSE_BYTES,
                    >(&mut endpoint)
                    .await
                    .map_err(runtime_error_into_sim)?;
                no_break_until = no_break_window_after_outcome(
                    outcome,
                    responder.pending_transfer(),
                    endpoint.current_time(),
                );
            }
            ResponderInput::NoBreakCommand => {
                let outcome = responder
                    .serve_one_without_break::<
                        _,
                        SIM_COMMAND_BYTES,
                        SIM_ASCII_RESPONSE_BYTES,
                        SIM_BINARY_RESPONSE_BYTES,
                    >(&mut endpoint)
                    .await
                    .map_err(runtime_error_into_sim)?;
                no_break_until = no_break_window_after_outcome(
                    outcome,
                    responder.pending_transfer(),
                    endpoint.current_time(),
                );
            }
            ResponderInput::ServiceRequest => {
                let Some(started_at) = responder
                    .pending_transfer()
                    .and_then(|pending| pending.started_at)
                else {
                    no_break_until = None;
                    continue;
                };
                let outcome = responder
                    .serve_service_request_since::<_, SIM_ASCII_RESPONSE_BYTES>(
                        &mut endpoint,
                        started_at,
                    )
                    .await
                    .map_err(runtime_error_into_sim)?;
                no_break_until = no_break_window_after_service_request(
                    outcome,
                    responder.pending_transfer(),
                    endpoint.current_time(),
                )?;
            }
            ResponderInput::CloseServiceRequest => {
                responder.close_pending_service_request();
                no_break_until = None;
            }
            ResponderInput::IdleTimeout => {
                no_break_until = None;
            }
        }
    }
}

async fn drive_blocking_responder<H>(
    mut responder: Responder<H>,
    mut endpoint: SimEndpoint,
    readiness: ServiceRequestReadiness,
) -> Result<Infallible, SimError>
where
    H: SensorHandler,
    H::Error: Into<SimError>,
{
    let mut no_break_until = None;
    loop {
        let service_request_wake = responder
            .pending_transfer()
            .and_then(|pending| readiness.next_service_request_wake(pending));
        match endpoint
            .wait_for_responder_input(no_break_until, service_request_wake)
            .await?
        {
            ResponderInput::Break => {
                let outcome = responder
                    .serve_one_async::<
                        _,
                        SIM_COMMAND_BYTES,
                        SIM_ASCII_RESPONSE_BYTES,
                        SIM_BINARY_RESPONSE_BYTES,
                    >(&mut endpoint)
                    .await
                    .map_err(runtime_error_into_sim)?;
                no_break_until = no_break_window_after_outcome(
                    outcome,
                    responder.pending_transfer(),
                    endpoint.current_time(),
                );
            }
            ResponderInput::NoBreakCommand => {
                let outcome = responder
                    .serve_one_without_break_async::<
                        _,
                        SIM_COMMAND_BYTES,
                        SIM_ASCII_RESPONSE_BYTES,
                        SIM_BINARY_RESPONSE_BYTES,
                    >(&mut endpoint)
                    .await
                    .map_err(runtime_error_into_sim)?;
                no_break_until = no_break_window_after_outcome(
                    outcome,
                    responder.pending_transfer(),
                    endpoint.current_time(),
                );
            }
            ResponderInput::ServiceRequest => {
                let Some(started_at) = responder
                    .pending_transfer()
                    .and_then(|pending| pending.started_at)
                else {
                    no_break_until = None;
                    continue;
                };
                let outcome = responder
                    .serve_service_request_since_async::<_, SIM_ASCII_RESPONSE_BYTES>(
                        &mut endpoint,
                        started_at,
                    )
                    .await
                    .map_err(runtime_error_into_sim)?;
                no_break_until = no_break_window_after_service_request(
                    outcome,
                    responder.pending_transfer(),
                    endpoint.current_time(),
                )?;
            }
            ResponderInput::CloseServiceRequest => {
                responder.close_pending_service_request();
                no_break_until = None;
            }
            ResponderInput::IdleTimeout => {
                no_break_until = None;
            }
        }
    }
}

fn latest_service_request_start(pending: PendingTransferInfo) -> Option<Duration> {
    if !pending.service_request_required || pending.service_request_closed || pending.aborted {
        return None;
    }
    let started_at = pending.started_at?;
    let response_wire_time =
        Duration::from_micros(BYTE_TIME_7E1_US.saturating_mul(SERVICE_REQUEST_RESPONSE_BYTES));
    let first_byte_completion_lead = Duration::from_micros(BYTE_TIME_7E1_US);
    let required_lead = MARK_BEFORE_RESPONSE
        .saturating_add(response_wire_time)
        .saturating_add(first_byte_completion_lead)
        .saturating_add(SERVICE_REQUEST_SCHEDULE_MARGIN);
    Some(started_at.saturating_add(pending.processing_time.saturating_sub(required_lead)))
}

fn service_request_processing_deadline(pending: PendingTransferInfo) -> Option<Duration> {
    if !pending.service_request_required || pending.service_request_closed || pending.aborted {
        return None;
    }
    pending
        .started_at
        .map(|started_at| started_at.saturating_add(pending.processing_time))
}

fn command_event_can_start_without_break(event: BusEvent) -> bool {
    matches!(
        event,
        BusEvent::Byte(_)
            | BusEvent::ParityError
            | BusEvent::FramingError
            | BusEvent::BusContention
    )
}

fn no_break_command_started_before_deadline(
    event: InboxEvent,
    no_break_until: Option<Duration>,
) -> bool {
    no_break_until.is_some_and(|until| event.started_at < until)
        && command_event_can_start_without_break(event.event)
}

fn next_responder_deadline(
    now: Duration,
    no_break_until: Option<Duration>,
    service_request_at: Option<Duration>,
) -> Option<Duration> {
    [no_break_until, service_request_at]
        .into_iter()
        .flatten()
        .filter(|deadline| *deadline > now)
        .min()
}

fn no_break_window_deadline(now: Duration) -> Duration {
    now.saturating_add(IDLE_BEFORE_BREAK_REQUIRED)
}

fn no_break_window_after_outcome(
    outcome: ServeOutcome,
    pending: Option<PendingTransferInfo>,
    now: Duration,
) -> Option<Duration> {
    let ServeOutcome::Responded {
        action:
            ResponseAction::MeasurementStarted {
                service_request_required: false,
            },
    } = outcome
    else {
        return None;
    };

    let pending = pending?;
    if pending.processing_time == Duration::zero() && !pending.aborted {
        Some(no_break_window_deadline(now))
    } else {
        None
    }
}

fn no_break_window_after_service_request(
    outcome: ServiceRequestRuntimeOutcome,
    pending: Option<PendingTransferInfo>,
    now: Duration,
) -> Result<Option<Duration>, SimError> {
    match outcome {
        ServiceRequestRuntimeOutcome::Sent => Ok(Some(no_break_window_deadline(now))),
        ServiceRequestRuntimeOutcome::Pending => {
            let deadline = pending
                .and_then(|pending| pending.started_at.map(|started| (started, pending)))
                .map(|(started, pending)| started.saturating_add(pending.processing_time))
                .unwrap_or(now);
            Err(SimError::SensorServiceRequestNotReady { at: now, deadline })
        }
        ServiceRequestRuntimeOutcome::NotRequired | ServiceRequestRuntimeOutcome::Expired => {
            Ok(None)
        }
    }
}

struct NoopWake;

impl Wake for NoopWake {
    fn wake(self: Arc<Self>) {}
}

fn noop_waker() -> Waker {
    Waker::from(Arc::new(NoopWake))
}

#[cfg(feature = "scaffold")]
pub mod scaffold {
    use super::*;
    use heapless::Vec as HVec;
    use sdi12_core::{AsciiValue, BinaryDataType, MeasurementKind, Version};
    use sdi12_sensor::{
        BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts, MeasurementPlan,
    };

    macro_rules! delegate_static_sensor {
        ($ty:ty, $field:ident) => {
            impl AsyncSensorHandler for $ty {
                type Error = SimError;

                fn address(&self) -> Address {
                    self.$field.address()
                }

                async fn set_address(
                    &mut self,
                    new_address: Address,
                ) -> core::result::Result<Address, Self::Error> {
                    self.$field.set_address(new_address).await
                }

                async fn identification(&self) -> IdentificationParts<'_> {
                    self.$field.identification().await
                }

                async fn identify_measurement(
                    &mut self,
                    kind: MeasurementKind,
                ) -> core::result::Result<MeasurementPlan, Self::Error> {
                    self.$field.identify_measurement(kind).await
                }

                async fn start_measurement(
                    &mut self,
                    kind: MeasurementKind,
                ) -> core::result::Result<MeasurementPlan, Self::Error> {
                    self.$field.start_measurement(kind).await
                }

                async fn read_ascii_data<const N: usize>(
                    &mut self,
                    request: DataRequest,
                    out: &mut HVec<AsciiValue, N>,
                ) -> core::result::Result<(), Self::Error> {
                    self.$field.read_ascii_data(request, out).await
                }

                async fn read_all_ascii_data<const N: usize>(
                    &mut self,
                    request: DataRequest,
                    out: &mut HVec<AsciiValue, N>,
                ) -> core::result::Result<bool, Self::Error> {
                    self.$field.read_all_ascii_data(request, out).await
                }

                async fn read_binary_data<const N: usize>(
                    &mut self,
                    request: BinaryDataRequest,
                    out: &mut HVec<u8, N>,
                ) -> core::result::Result<BinaryDataInfo, Self::Error> {
                    self.$field.read_binary_data(request, out).await
                }
            }
        };
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct StaticSensor {
        address: Address,
        compatibility: Version,
        vendor: &'static str,
        model: &'static str,
        sensor_version: &'static str,
        extra: &'static str,
        ascii_values: std::vec::Vec<AsciiValue>,
        measurement_seconds: u16,
    }

    impl StaticSensor {
        pub fn minimal(address: Address) -> Self {
            Self {
                address,
                compatibility: Version::new(1, 4),
                vendor: "SDI12SIM",
                model: "STATIC",
                sensor_version: "001",
                extra: "",
                ascii_values: std::vec::Vec::new(),
                measurement_seconds: 0,
            }
        }

        pub fn new(address: Address) -> Self {
            Self::minimal(address)
        }

        pub fn with_identity(
            mut self,
            vendor: &'static str,
            model: &'static str,
            sensor_version: &'static str,
            extra: &'static str,
        ) -> Self {
            self.vendor = vendor;
            self.model = model;
            self.sensor_version = sensor_version;
            self.extra = extra;
            self
        }

        pub fn with_ascii_values<const N: usize>(
            mut self,
            values: [&str; N],
        ) -> Result<Self, SimError> {
            self.ascii_values.clear();
            self.ascii_values.reserve(N);
            for value in values {
                self.ascii_values.push(AsciiValue::new(value)?);
            }
            Ok(self)
        }

        pub fn with_measurement_delay(mut self, seconds: u16) -> Self {
            self.measurement_seconds = seconds;
            self
        }
    }

    impl AsyncSensorHandler for StaticSensor {
        type Error = SimError;

        fn address(&self) -> Address {
            self.address
        }

        async fn set_address(
            &mut self,
            new_address: Address,
        ) -> core::result::Result<Address, Self::Error> {
            self.address = new_address;
            Ok(new_address)
        }

        async fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: self.compatibility,
                vendor: self.vendor,
                model: self.model,
                sensor_version: self.sensor_version,
                extra: self.extra,
            }
        }

        async fn identify_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(match kind {
                MeasurementKind::HighVolumeBinary if !self.ascii_values.is_empty() => {
                    MeasurementPlan::unavailable()
                }
                _ if self.ascii_values.is_empty() => MeasurementPlan::unavailable(),
                _ => {
                    MeasurementPlan::after(self.measurement_seconds, self.ascii_values.len() as u16)
                }
            })
        }

        async fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind).await
        }

        async fn read_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut HVec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            out.clear();
            if request.index == 0 {
                for value in &self.ascii_values {
                    out.push(value.clone())
                        .map_err(|_| SimError::SensorTooLong)?;
                }
            }
            Ok(())
        }

        async fn read_binary_data<const N: usize>(
            &mut self,
            _request: BinaryDataRequest,
            _out: &mut HVec<u8, N>,
        ) -> core::result::Result<BinaryDataInfo, Self::Error> {
            Ok(BinaryDataInfo {
                data_type: BinaryDataType::InvalidRequest,
            })
        }
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct SlowSensor {
        inner: StaticSensor,
    }

    impl SlowSensor {
        pub fn new(address: Address) -> Self {
            Self {
                inner: StaticSensor::minimal(address)
                    .with_identity("SDI12SIM", "SLOW01", "001", "")
                    .with_ascii_values(["+9.99"])
                    .expect("scaffold value is valid")
                    .with_measurement_delay(1),
            }
        }
    }

    delegate_static_sensor!(SlowSensor, inner);

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct ContinuousSensor {
        inner: StaticSensor,
    }

    impl ContinuousSensor {
        pub fn new(address: Address) -> Self {
            Self {
                inner: StaticSensor::minimal(address)
                    .with_identity("SDI12SIM", "CONT01", "001", "")
                    .with_ascii_values(["+1.0", "+2.0"])
                    .expect("scaffold values are valid"),
            }
        }
    }

    delegate_static_sensor!(ContinuousSensor, inner);

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct WeatherStation {
        inner: StaticSensor,
    }

    impl WeatherStation {
        pub fn new(address: Address) -> Self {
            Self {
                inner: StaticSensor::minimal(address)
                    .with_identity("SDI12SIM", "WEATHR", "001", "WX")
                    .with_ascii_values(["+21.5", "+48.0", "+101.3"])
                    .expect("scaffold values are valid"),
            }
        }
    }

    impl AsyncSensorHandler for WeatherStation {
        type Error = SimError;

        fn address(&self) -> Address {
            self.inner.address()
        }

        async fn set_address(
            &mut self,
            new_address: Address,
        ) -> core::result::Result<Address, Self::Error> {
            self.inner.set_address(new_address).await
        }

        async fn identification(&self) -> IdentificationParts<'_> {
            self.inner.identification().await
        }

        async fn identify_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.inner.identify_measurement(kind).await
        }

        async fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.inner.start_measurement(kind).await
        }

        async fn read_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut HVec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            self.inner.read_ascii_data(request, out).await
        }

        async fn metadata_fields<'a, const N: usize>(
            &'a mut self,
            _kind: MeasurementKind,
            parameter: u16,
            out: &mut HVec<&'a str, N>,
        ) -> core::result::Result<(), Self::Error> {
            if parameter == 1 {
                out.push("TA").map_err(|_| SimError::SensorTooLong)?;
                out.push("C").map_err(|_| SimError::SensorTooLong)?;
                out.push("air temperature")
                    .map_err(|_| SimError::SensorTooLong)?;
            } else if parameter == 2 {
                out.push("RH").map_err(|_| SimError::SensorTooLong)?;
                out.push("%").map_err(|_| SimError::SensorTooLong)?;
                out.push("relative humidity")
                    .map_err(|_| SimError::SensorTooLong)?;
            } else if parameter == 3 {
                out.push("BP").map_err(|_| SimError::SensorTooLong)?;
                out.push("kPa").map_err(|_| SimError::SensorTooLong)?;
                out.push("barometric pressure")
                    .map_err(|_| SimError::SensorTooLong)?;
            }
            Ok(())
        }
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct HighVolumeSensor {
        address: Address,
        ascii_values: std::vec::Vec<AsciiValue>,
        binary_values: std::vec::Vec<i16>,
    }

    impl HighVolumeSensor {
        pub fn new(address: Address) -> Self {
            Self {
                address,
                ascii_values: ["+1.0", "+2.0", "+3.0", "+4.0"]
                    .into_iter()
                    .map(|value| AsciiValue::new(value).expect("scaffold value is valid"))
                    .collect(),
                binary_values: vec![-1, 1, 2, 3],
            }
        }
    }

    impl AsyncSensorHandler for HighVolumeSensor {
        type Error = SimError;

        fn address(&self) -> Address {
            self.address
        }

        async fn set_address(
            &mut self,
            new_address: Address,
        ) -> core::result::Result<Address, Self::Error> {
            self.address = new_address;
            Ok(new_address)
        }

        async fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "SDI12SIM",
                model: "HIGHV1",
                sensor_version: "001",
                extra: "",
            }
        }

        async fn identify_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(match kind {
                MeasurementKind::HighVolumeAscii => {
                    MeasurementPlan::immediate(self.ascii_values.len() as u16)
                }
                MeasurementKind::HighVolumeBinary => {
                    MeasurementPlan::immediate(self.binary_values.len() as u16)
                }
                _ => MeasurementPlan::unavailable(),
            })
        }

        async fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind).await
        }

        async fn read_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut HVec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            out.clear();
            if matches!(request.kind, Some(MeasurementKind::HighVolumeAscii)) {
                for value in &self.ascii_values {
                    out.push(value.clone())
                        .map_err(|_| SimError::SensorTooLong)?;
                }
            }
            Ok(())
        }

        async fn read_all_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut HVec<AsciiValue, N>,
        ) -> core::result::Result<bool, Self::Error> {
            out.clear();
            if matches!(request.kind, Some(MeasurementKind::HighVolumeAscii)) {
                for value in &self.ascii_values {
                    out.push(value.clone())
                        .map_err(|_| SimError::SensorTooLong)?;
                }
                Ok(true)
            } else {
                Ok(false)
            }
        }

        async fn read_binary_data<const N: usize>(
            &mut self,
            request: BinaryDataRequest,
            out: &mut HVec<u8, N>,
        ) -> core::result::Result<BinaryDataInfo, Self::Error> {
            out.clear();
            if matches!(request.kind, Some(MeasurementKind::HighVolumeBinary)) {
                for value in &self.binary_values {
                    out.extend_from_slice(&value.to_le_bytes())
                        .map_err(|_| SimError::SensorTooLong)?;
                }
                Ok(BinaryDataInfo {
                    data_type: BinaryDataType::I16,
                })
            } else {
                Ok(BinaryDataInfo {
                    data_type: BinaryDataType::InvalidRequest,
                })
            }
        }
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct FlakySensor {
        inner: StaticSensor,
        drop_next_data: bool,
    }

    impl FlakySensor {
        pub fn new(address: Address) -> Self {
            Self {
                inner: StaticSensor::minimal(address)
                    .with_identity("SDI12SIM", "FLAKY1", "001", "")
                    .with_ascii_values(["+7.0"])
                    .expect("scaffold value is valid"),
                drop_next_data: true,
            }
        }
    }

    impl AsyncSensorHandler for FlakySensor {
        type Error = SimError;

        fn address(&self) -> Address {
            self.inner.address()
        }

        async fn set_address(
            &mut self,
            new_address: Address,
        ) -> core::result::Result<Address, Self::Error> {
            self.inner.set_address(new_address).await
        }

        async fn identification(&self) -> IdentificationParts<'_> {
            self.inner.identification().await
        }

        async fn identify_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.inner.identify_measurement(kind).await
        }

        async fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.inner.start_measurement(kind).await
        }

        async fn read_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut HVec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            if self.drop_next_data {
                self.drop_next_data = false;
                out.clear();
                Ok(())
            } else {
                self.inner.read_ascii_data(request, out).await
            }
        }
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct MemoryObservation {
        pub address: Address,
        pub values: std::vec::Vec<String>,
    }

    #[derive(Debug, Clone, Default, Eq, PartialEq)]
    pub struct MemoryLogger {
        observations: std::vec::Vec<MemoryObservation>,
    }

    impl MemoryLogger {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn record_ascii<I, S>(&mut self, address: Address, values: I)
        where
            I: IntoIterator<Item = S>,
            S: Into<String>,
        {
            self.observations.push(MemoryObservation {
                address,
                values: values.into_iter().map(Into::into).collect(),
            });
        }

        pub fn observations(&self) -> &[MemoryObservation] {
            &self.observations
        }
    }
}

#[cfg(feature = "conformance")]
pub mod conformance {
    use super::*;
    use sdi12_core::MeasurementKind;

    pub const SOFTWARE_ONLY_SCOPE: &str = concat!(
        "sdi12-sim conformance reports cover deterministic software protocol ",
        "behavior only; they do not prove electrical, adapter, platform timing, ",
        "or physical SDI-12 compliance."
    );

    #[derive(Debug, Clone, Eq, PartialEq)]
    #[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
    pub struct SensorConformancePlan {
        pub address: Address,
        pub ascii_measurement: Option<MeasurementKind>,
    }

    impl SensorConformancePlan {
        pub const fn new(address: Address) -> Self {
            Self {
                address,
                ascii_measurement: None,
            }
        }

        pub const fn ascii_measurement(mut self, kind: MeasurementKind) -> Self {
            self.ascii_measurement = Some(kind);
            self
        }
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    #[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
    pub struct SensorReport {
        checks: std::vec::Vec<CheckResult>,
    }

    impl SensorReport {
        pub const fn scope_disclaimer(&self) -> &'static str {
            SOFTWARE_ONLY_SCOPE
        }

        pub fn checks(&self) -> &[CheckResult] {
            &self.checks
        }

        pub fn is_clean(&self) -> bool {
            self.checks
                .iter()
                .all(|check| matches!(check.status, CheckStatus::Passed | CheckStatus::Skipped(_)))
        }

        fn new() -> Self {
            Self {
                checks: std::vec::Vec::new(),
            }
        }

        fn push(&mut self, name: &'static str, result: Result<(), SimError>) {
            self.checks.push(CheckResult {
                name: name.to_owned(),
                status: match result {
                    Ok(()) => CheckStatus::Passed,
                    Err(error) => CheckStatus::Failed(error.to_string()),
                },
            });
        }

        fn skip(&mut self, name: &'static str, reason: &'static str) {
            self.checks.push(CheckResult {
                name: name.to_owned(),
                status: CheckStatus::Skipped(reason.to_owned()),
            });
        }
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    #[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
    pub struct CheckResult {
        pub name: String,
        pub status: CheckStatus,
    }

    #[derive(Debug, Clone, Eq, PartialEq)]
    #[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
    pub enum CheckStatus {
        Passed,
        Failed(String),
        Skipped(String),
    }

    pub fn check_sensor<F, H>(mut factory: F, plan: SensorConformancePlan) -> SensorReport
    where
        F: FnMut() -> H,
        H: AsyncSensorHandler + 'static,
        H::Error: Into<SimError> + 'static,
    {
        let mut report = SensorReport::new();
        report.push(
            "software-identification",
            check_identification(factory(), plan.address),
        );
        if let Some(kind) = plan.ascii_measurement {
            report.push(
                "software-ascii-measurement",
                check_ascii_measurement(factory(), plan.address, kind),
            );
        } else {
            report.skip(
                "software-ascii-measurement",
                "no measurement kind configured",
            );
        }
        report
    }

    pub fn check_identification<H>(sensor: H, address: Address) -> Result<(), SimError>
    where
        H: AsyncSensorHandler + 'static,
        H::Error: Into<SimError> + 'static,
    {
        let mut buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(sensor)
            .trace(Trace::bounded(256))
            .build();
        sim.run(async |recorder| {
            let identification = recorder.identify(address, &mut buf).await?;
            if identification.address == address {
                Ok::<_, SimError>(())
            } else {
                Err(SimError::RecorderUnexpectedAddress {
                    expected: address,
                    actual: identification.address,
                })
            }
        })
    }

    pub fn check_ascii_measurement<H>(
        sensor: H,
        address: Address,
        kind: MeasurementKind,
    ) -> Result<(), SimError>
    where
        H: AsyncSensorHandler + 'static,
        H::Error: Into<SimError> + 'static,
    {
        let mut buf = heapless::Vec::<u8, 128>::new();
        let mut sim = Simulation::builder()
            .sensor(sensor)
            .trace(Trace::bounded(512))
            .build();
        sim.run(async |recorder| {
            let _data = recorder
                .collect_ascii::<16, 16, 128>(address, kind, &mut buf)
                .await?;
            Ok::<_, SimError>(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorder_identifies_static_sensor() {
        let address = Address::zero();
        let mut ident_buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(address))
            .trace(Trace::in_memory())
            .build();

        let vendor: Result<String, SimError> = sim.run(async |recorder| {
            let identification = recorder.identify(address, &mut ident_buf).await?;
            Ok::<_, SimError>(identification.vendor.to_owned())
        });

        if let Err(error) = &vendor {
            panic!("{error:?}\n{}", sim.trace().pretty());
        }
        assert_eq!(vendor.unwrap(), "SDI12SIM");
        assert_eq!(sim.trace().semantic().format_version(), 2);
    }

    #[test]
    fn repeated_identify_trace_projection_is_deterministic() {
        fn run_once() -> TraceProjection {
            let address = Address::zero();
            let mut ident_buf = heapless::Vec::<u8, 64>::new();
            let mut sim = Simulation::builder()
                .sensor(scaffold::StaticSensor::minimal(address))
                .trace(Trace::in_memory())
                .build();
            let _: Result<String, SimError> = sim.run(async |recorder| {
                let identification = recorder.identify(address, &mut ident_buf).await?;
                Ok::<_, SimError>(identification.vendor.to_owned())
            });
            sim.trace().semantic()
        }

        assert_eq!(run_once(), run_once());
    }

    #[test]
    fn semantic_projection_uses_completed_events_only() {
        let address = Address::zero();
        let mut ident_buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(address))
            .trace(Trace::in_memory())
            .build();

        let _: Result<String, SimError> = sim.run(async |recorder| {
            let identification = recorder.identify(address, &mut ident_buf).await?;
            Ok::<_, SimError>(identification.vendor.to_owned())
        });

        let trace = sim.trace();
        let projection = trace.semantic();
        let completed_bytes = trace
            .events()
            .iter()
            .filter(|event| matches!(event, TraceEvent::ByteCompleted { .. }))
            .count();
        let completed_reads = trace
            .events()
            .iter()
            .filter(|event| matches!(event, TraceEvent::ReadCompleted { .. }))
            .count();
        let semantic_bytes = projection
            .events
            .iter()
            .filter(|event| matches!(event, SemanticTraceEvent::Byte(_, _)))
            .count();
        let semantic_reads = projection
            .events
            .iter()
            .filter(|event| matches!(event, SemanticTraceEvent::Read(_, _)))
            .count();

        assert_eq!(semantic_bytes, completed_bytes);
        assert_eq!(semantic_reads, completed_reads);
    }

    #[test]
    fn no_break_window_opens_only_for_immediate_data_or_service_request() {
        let now = Duration::from_millis(10);
        let immediate = PendingTransferInfo {
            kind: sdi12_core::MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            crc: false,
            count: 1,
            aborted: false,
            processing_time: Duration::zero(),
            started_at: Some(now),
            service_request_required: false,
            service_request_closed: false,
        };
        let delayed = PendingTransferInfo {
            processing_time: Duration::from_millis(1_000),
            ..immediate
        };

        assert!(
            no_break_window_after_outcome(
                ServeOutcome::Responded {
                    action: ResponseAction::MeasurementStarted {
                        service_request_required: false,
                    },
                },
                Some(immediate),
                now,
            )
            .is_some()
        );
        assert!(
            no_break_window_after_outcome(
                ServeOutcome::Responded {
                    action: ResponseAction::MeasurementStarted {
                        service_request_required: false,
                    },
                },
                Some(delayed),
                now,
            )
            .is_none()
        );
        assert!(
            no_break_window_after_outcome(
                ServeOutcome::Responded {
                    action: ResponseAction::Responded,
                },
                Some(immediate),
                now,
            )
            .is_none()
        );
        assert_eq!(
            no_break_window_after_service_request(
                ServiceRequestRuntimeOutcome::Sent,
                Some(delayed),
                now,
            )
            .unwrap(),
            Some(now.saturating_add(IDLE_BEFORE_BREAK_REQUIRED))
        );
    }

    #[test]
    fn no_break_dispatch_honors_byte_start_time_at_window_boundary() {
        let address = Address::zero();
        let no_break_until = Duration::from_millis(10).saturating_add(IDLE_BEFORE_BREAK_REQUIRED);
        let byte_start = no_break_until.saturating_sub(Duration::from_micros(BYTE_TIME_7E1_US / 2));
        let byte_completed = byte_start.saturating_add(Duration::from_micros(BYTE_TIME_7E1_US));
        assert!(byte_start < no_break_until);
        assert!(byte_completed > no_break_until);

        let shared = Rc::new(RefCell::new(Inner::new(
            Trace::in_memory(),
            FaultPlan::new(),
            SelfEchoMode::Suppress,
        )));
        let endpoint_id = {
            let mut inner = shared.borrow_mut();
            inner.attach_endpoint(None).unwrap();
            let endpoint_id = inner.attach_endpoint(Some(address)).unwrap();
            inner.endpoints[endpoint_id].inbox.push_back(InboxEvent {
                event: BusEvent::Byte(address.as_byte()),
                started_at: byte_start,
                completed_at: byte_completed,
            });
            inner.advance_to(no_break_until).unwrap();
            endpoint_id
        };

        let mut endpoint = SimEndpoint::new(endpoint_id, Rc::clone(&shared));
        let mut input = Box::pin(endpoint.wait_for_responder_input(Some(no_break_until), None));
        let waker = noop_waker();
        let mut context = Context::from_waker(&waker);

        assert!(input.as_mut().poll(&mut context).is_pending());
        shared.borrow_mut().advance_to(byte_completed).unwrap();
        assert_eq!(
            input.as_mut().poll(&mut context),
            Poll::Ready(Ok(ResponderInput::NoBreakCommand))
        );
    }

    #[test]
    fn recorder_identifies_multiple_static_sensors() {
        let zero = Address::zero();
        let one = Address::new(b'1').unwrap();
        let mut first_buf = heapless::Vec::<u8, 64>::new();
        let mut second_buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(zero))
            .sensor(scaffold::StaticSensor::minimal(one))
            .trace(Trace::in_memory())
            .build();

        let vendors: Result<(String, String), SimError> = sim.run(async |recorder| {
            let first = recorder.identify(zero, &mut first_buf).await?;
            let first_vendor = first.vendor.to_owned();
            let second = recorder.identify(one, &mut second_buf).await?;
            Ok::<_, SimError>((first_vendor, second.vendor.to_owned()))
        });

        assert_eq!(
            vendors.unwrap(),
            ("SDI12SIM".to_owned(), "SDI12SIM".to_owned())
        );
    }

    #[test]
    fn sensor_state_persists_across_run_calls() {
        let zero = Address::zero();
        let one = Address::new(b'1').unwrap();
        let mut buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(zero))
            .trace(Trace::in_memory())
            .build();

        let changed: Result<Address, SimError> = sim.run(async |recorder| {
            let changed = recorder.change_address(zero, one, &mut buf).await?;
            Ok::<_, SimError>(changed)
        });
        assert_eq!(changed.unwrap(), one);

        buf.clear();
        let vendor: Result<String, SimError> = sim.run(async |recorder| {
            let identification = recorder.identify(one, &mut buf).await?;
            Ok::<_, SimError>(identification.vendor.to_owned())
        });
        assert_eq!(vendor.unwrap(), "SDI12SIM");
    }

    #[test]
    fn immediate_measurement_uses_no_break_data_command() {
        let address = Address::zero();
        let sensor = scaffold::StaticSensor::minimal(address)
            .with_ascii_values(["+1.23", "-4"])
            .unwrap();
        let mut buf = heapless::Vec::<u8, 96>::new();
        let mut sim = Simulation::builder()
            .sensor(sensor)
            .trace(Trace::in_memory())
            .build();

        let collected: Result<(u16, std::vec::Vec<String>), SimError> = sim.run(async |recorder| {
            let data = recorder
                .collect_ascii::<4, 4, 96>(
                    address,
                    sdi12_core::MeasurementKind::Measurement {
                        index: 0,
                        crc: false,
                    },
                    &mut buf,
                )
                .await?;
            let values = data
                .values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect();
            Ok::<_, SimError>((data.fragments, values))
        });

        assert_eq!(
            collected.unwrap(),
            (1, vec!["+1.23".to_owned(), "-4".to_owned()])
        );
    }

    #[test]
    fn recorder_retries_after_wire_level_parity_fault() {
        let address = Address::zero();
        let mut ident_buf = heapless::Vec::<u8, 64>::new();
        const IDENTIFICATION_LF_ORDINAL: u64 = 24;
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(address))
            .faults(FaultPlan::new().on_byte_from(1, IDENTIFICATION_LF_ORDINAL, Fault::ParityError))
            .trace(Trace::in_memory())
            .build();

        let vendor: Result<String, SimError> = sim.run(async |recorder| {
            let identification = recorder.identify(address, &mut ident_buf).await?;
            Ok::<_, SimError>(identification.vendor.to_owned())
        });

        assert_eq!(vendor.unwrap(), "SDI12SIM");
        assert!(sim.trace().semantic().events.iter().any(|event| matches!(
            event,
            SemanticTraceEvent::Fault(1, IDENTIFICATION_LF_ORDINAL, SemanticFault::ParityError)
        )));
    }

    #[test]
    fn trace_replays_to_best_effort_and_fallible_sinks() {
        let address = Address::zero();
        let mut ident_buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(address))
            .trace(Trace::in_memory())
            .build();

        let _: Result<String, SimError> = sim.run(async |recorder| {
            let identification = recorder.identify(address, &mut ident_buf).await?;
            Ok::<_, SimError>(identification.vendor.to_owned())
        });

        let trace = sim.trace();
        let mut best_effort_events = 0usize;
        trace.to_best_effort_sink(&mut |_event: &TraceEvent| -> Result<(), SimError> {
            best_effort_events += 1;
            Ok(())
        });
        assert_eq!(best_effort_events, trace.events().len());

        let mut fallible_events = 0usize;
        trace
            .to_fallible_sink(&mut |_event: &TraceEvent| -> Result<(), SimError> {
                fallible_events += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(fallible_events, trace.events().len());
    }

    #[test]
    fn run_for_applies_temporary_limits() {
        let address = Address::zero();
        let mut ident_buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(address))
            .trace(Trace::in_memory())
            .build();

        let limited: Result<String, SimError> = sim.run_for(
            RunLimits {
                max_steps: 1,
                ..RunLimits::default()
            },
            async |recorder| {
                let identification = recorder.identify(address, &mut ident_buf).await?;
                Ok::<_, SimError>(identification.vendor.to_owned())
            },
        );
        assert!(matches!(limited, Err(SimError::StepLimitExceeded { .. })));

        ident_buf.clear();
        let normal: Result<String, SimError> = sim.run(async |recorder| {
            let identification = recorder.identify(address, &mut ident_buf).await?;
            Ok::<_, SimError>(identification.vendor.to_owned())
        });
        assert_eq!(normal.unwrap(), "SDI12SIM");
    }

    #[test]
    fn run_limits_report_stalled_future_without_wake_source() {
        let address = Address::zero();
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(address))
            .limits(RunLimits {
                max_steps: 1,
                ..RunLimits::default()
            })
            .build();

        let result: Result<(), SimError> = sim.run(async |_recorder| {
            core::future::pending::<()>().await;
            Ok::<_, SimError>(())
        });

        assert!(matches!(result, Err(SimError::Stalled)));
    }

    #[test]
    fn run_limits_enforce_trace_event_cap() {
        let address = Address::zero();
        let build_error = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(address))
            .limits(RunLimits {
                max_trace_events: 2,
                ..RunLimits::default()
            })
            .try_build();
        assert!(matches!(
            build_error,
            Err(SimError::TraceLimitExceeded { limit: 2 })
        ));

        let mut ident_buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(scaffold::StaticSensor::minimal(address))
            .limits(RunLimits {
                max_trace_events: 4,
                ..RunLimits::default()
            })
            .build();
        let result: Result<(), SimError> = sim.run(async |recorder| {
            let _identification = recorder.identify(address, &mut ident_buf).await?;
            Ok::<_, SimError>(())
        });
        assert!(matches!(
            result,
            Err(SimError::TraceLimitExceeded { limit: 4 })
        ));
    }

    #[test]
    fn max_virtual_time_is_per_run_not_absolute_elapsed() {
        let address = Address::zero();
        let sensor = scaffold::StaticSensor::minimal(address)
            .with_ascii_values(["+1"])
            .unwrap()
            .with_measurement_delay(1);
        let mut buf = heapless::Vec::<u8, 96>::new();
        let mut sim = Simulation::builder()
            .sensor(sensor)
            .limits(RunLimits {
                max_virtual_time: Duration::from_millis(2_000),
                ..RunLimits::default()
            })
            .trace(Trace::in_memory())
            .build();

        for _ in 0..2 {
            buf.clear();
            let result: Result<(), SimError> = sim.run(async |recorder| {
                let _data = recorder
                    .collect_ascii::<4, 4, 96>(
                        address,
                        sdi12_core::MeasurementKind::Measurement {
                            index: 0,
                            crc: false,
                        },
                        &mut buf,
                    )
                    .await?;
                Ok::<_, SimError>(())
            });
            assert!(result.is_ok(), "{result:?}");
        }

        assert!(sim.elapsed() > Duration::from_millis(2_000));
    }

    #[test]
    fn simulation_provenance_is_deterministic_virtual() {
        assert_eq!(SIM_PROVENANCE, BusProvenance::deterministic_virtual());
    }
}
