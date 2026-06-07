//! Deterministic host-side SDI-12 simulation.
//!
//! This crate is intentionally a virtual bus and scheduler, not a second
//! protocol implementation. Protocol bytes are produced by `sdi12-recorder`,
//! `sdi12-sensor`, and `sdi12-core`.

#![deny(unsafe_code)]
#![allow(async_fn_in_trait)]

use core::convert::Infallible;
use core::future::Future;
use core::task::{Context, Poll, Waker};
use heapless::Vec as HVec;
use sdi12_bus::{
    AsyncDelay, AsyncDetectBreak, AsyncDetectIdle, AsyncDriveLine, AsyncFlush, AsyncMonotonicClock,
    AsyncReadByte, AsyncReleaseLine, AsyncSetFrameMode, AsyncWaitForEvent, AsyncWriteByte,
    BYTE_TIME_7E1_US, BusEvent, Duration, ErrorType, FrameMode, LineState,
};
use sdi12_core::{Address, AsciiValue, BinaryDataType, Version};
use sdi12_recorder::AsyncRecorder;
use sdi12_sensor::{
    AsyncResponder, AsyncSensorHandler, BinaryDataInfo, BinaryDataRequest, DataRequest,
    IdentificationParts, MeasurementPlan, RuntimeError,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt;
use std::ops::AsyncFnOnce;
use std::rc::Rc;
use std::sync::Arc;
use std::task::Wake;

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
            sdi12_recorder::Error::NoResponse => Self::RecorderNoResponse,
            sdi12_recorder::Error::Timeout => Self::RecorderTimeout,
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
            format_version: 1,
            events: self.events.iter().map(SemanticTraceEvent::from).collect(),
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
pub enum SemanticTraceEvent {
    Start(u64),
    Stop(u64),
    Endpoint(usize, Option<u8>),
    Time(u64, u64),
    Mode(usize, &'static str),
    Drive(usize, &'static str),
    Release(usize),
    Break(usize, u64),
    Idle(usize, u64),
    Byte(usize, u8),
    Read(usize, SemanticBusEvent),
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum SemanticBusEvent {
    Byte(u8),
    Break(u64),
    Idle(u64),
    ParityError,
    FramingError,
    BusContention,
    Timeout,
}

impl From<&TraceEvent> for SemanticTraceEvent {
    fn from(value: &TraceEvent) -> Self {
        match value {
            TraceEvent::SimulationStart { at } => Self::Start(at.as_micros()),
            TraceEvent::SimulationStop { at } => Self::Stop(at.as_micros()),
            TraceEvent::EndpointAttached { endpoint, address } => {
                Self::Endpoint(*endpoint, address.map(|address| address.as_byte()))
            }
            TraceEvent::TimeAdvanced { from, to } => Self::Time(from.as_micros(), to.as_micros()),
            TraceEvent::FrameModeChanged { endpoint, mode, .. } => {
                let mode = match mode {
                    FrameMode::Ascii7E1 => "7E1",
                    FrameMode::PackedAscii7E1Over8N1 => "packed-7e1",
                    FrameMode::Binary8N1 => "8N1",
                };
                Self::Mode(*endpoint, mode)
            }
            TraceEvent::LineDriven {
                endpoint, state, ..
            } => {
                let state = match state {
                    LineState::Marking => "marking",
                    LineState::Spacing => "spacing",
                };
                Self::Drive(*endpoint, state)
            }
            TraceEvent::LineReleased { endpoint, .. } => Self::Release(*endpoint),
            TraceEvent::BreakDelivered { from, duration, .. } => {
                Self::Break(*from, duration.as_micros())
            }
            TraceEvent::IdleDelivered { from, duration, .. } => {
                Self::Idle(*from, duration.as_micros())
            }
            TraceEvent::ByteStarted { from, byte, .. } => Self::Byte(*from, *byte),
            TraceEvent::ByteCompleted { from, byte, .. } => Self::Byte(*from, *byte),
            TraceEvent::ReadStarted { endpoint, .. } => {
                Self::Read(*endpoint, SemanticBusEvent::Timeout)
            }
            TraceEvent::ReadCompleted {
                endpoint, event, ..
            } => Self::Read(*endpoint, SemanticBusEvent::from(*event)),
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

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SelfEchoMode {
    Suppress,
    Echo,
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
    inbox: VecDeque<InboxEvent>,
    line_events: VecDeque<BusEvent>,
}

impl EndpointState {
    fn new(address: Option<Address>) -> Self {
        let _ = address;
        Self {
            frame_mode: FrameMode::Ascii7E1,
            drive: None,
            inbox: VecDeque::new(),
            line_events: VecDeque::new(),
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
}

impl Inner {
    fn new(trace: Trace) -> Self {
        Self {
            now: Duration::zero(),
            trace,
            endpoints: std::vec::Vec::new(),
            pending_deadlines: std::vec::Vec::new(),
            self_echo: SelfEchoMode::Suppress,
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
        if from != to {
            self.push_trace(TraceEvent::TimeAdvanced { from, to })?;
        }
        Ok(())
    }

    fn endpoint_mut(&mut self, endpoint: usize) -> Result<&mut EndpointState, SimError> {
        self.endpoints.get_mut(endpoint).ok_or(SimError::Stalled)
    }

    fn deliver_bus_event(&mut self, from: usize, event: BusEvent, completed_at: Duration) {
        let inbox_event = InboxEvent {
            event,
            started_at: self.now,
            completed_at,
        };
        for (endpoint, state) in self.endpoints.iter_mut().enumerate() {
            if endpoint == from && self.self_echo == SelfEchoMode::Suppress {
                continue;
            }
            state.inbox.push_back(inbox_event);
        }
    }

    fn deliver_line_event(&mut self, from: usize, event: BusEvent) {
        for (endpoint, state) in self.endpoints.iter_mut().enumerate() {
            if endpoint == from && self.self_echo == SelfEchoMode::Suppress {
                continue;
            }
            state.line_events.push_back(event);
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
            let queue = &mut inner.endpoints[endpoint].line_events;
            if let Some(index) = queue.iter().position(|event| {
                matches!(
                    (want_break, event),
                    (true, BusEvent::Break(_)) | (false, BusEvent::Idle(_))
                )
            }) {
                let event = queue.remove(index).expect("line event index is valid");
                let duration = match event {
                    BusEvent::Break(duration) | BusEvent::Idle(duration) => duration,
                    _ => Duration::zero(),
                };
                return Poll::Ready(Ok(Some(duration)));
            }
            if now >= deadline_value {
                return Poll::Ready(Ok(None));
            }
            inner.register_deadline(deadline_value);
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
        inner.finish_mark_if_needed(self.endpoint)?;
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
        if let Some(drive) = inner.endpoint_mut(self.endpoint)?.drive.take() {
            match drive.state {
                LineState::Spacing => {
                    let duration = now.saturating_sub(drive.started_at);
                    inner.deliver_line_event(self.endpoint, BusEvent::Break(duration));
                    inner.push_trace(TraceEvent::BreakDelivered {
                        at: now,
                        from: self.endpoint,
                        duration,
                    })?;
                }
                LineState::Marking if !drive.idle_reported => {
                    let duration = now.saturating_sub(drive.started_at);
                    inner.deliver_line_event(self.endpoint, BusEvent::Idle(duration));
                    inner.push_trace(TraceEvent::IdleDelivered {
                        at: now,
                        from: self.endpoint,
                        duration,
                    })?;
                }
                LineState::Marking => {}
            }
        }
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
                let completed_at = now.saturating_add(Duration::from_micros(BYTE_TIME_7E1_US));
                inner.deliver_bus_event(endpoint, BusEvent::Byte(byte), completed_at);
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
            if let Some(event) = inner.endpoints[endpoint].inbox.front().copied() {
                if event.completed_at <= now {
                    let event = inner.endpoints[endpoint]
                        .inbox
                        .pop_front()
                        .expect("front event exists");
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

#[derive(Debug, Default)]
pub struct SimulationBuilder {
    sensor: Option<scaffold::StaticSensor>,
    trace: Trace,
    limits: RunLimits,
}

impl SimulationBuilder {
    pub fn sensor(mut self, sensor: scaffold::StaticSensor) -> Self {
        self.sensor = Some(sensor);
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

    pub fn build(self) -> Simulation {
        let sensor = self
            .sensor
            .expect("Phase 1 sdi12-sim requires exactly one StaticSensor");
        Simulation::new(sensor, self.trace, self.limits)
            .expect("Phase 1 simulation construction should not fail")
    }
}

pub struct Simulation {
    shared: Rc<RefCell<Inner>>,
    recorder_endpoint: SimEndpoint,
    sensor_endpoint: SimEndpoint,
    responder: AsyncResponder<scaffold::StaticSensor>,
    limits: RunLimits,
}

impl Simulation {
    pub fn builder() -> SimulationBuilder {
        SimulationBuilder::default()
    }

    fn new(
        sensor: scaffold::StaticSensor,
        trace: Trace,
        limits: RunLimits,
    ) -> Result<Self, SimError> {
        let shared = Rc::new(RefCell::new(Inner::new(trace)));
        {
            let mut inner = shared.borrow_mut();
            inner.push_trace(TraceEvent::SimulationStart {
                at: Duration::zero(),
            })?;
            let recorder_id = inner.attach_endpoint(None)?;
            let sensor_id = inner.attach_endpoint(Some(sensor.address()))?;
            drop(inner);
            Ok(Self {
                recorder_endpoint: SimEndpoint::new(recorder_id, Rc::clone(&shared)),
                sensor_endpoint: SimEndpoint::new(sensor_id, Rc::clone(&shared)),
                shared,
                responder: AsyncResponder::new(sensor),
                limits,
            })
        }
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
        let recorder_endpoint = self.recorder_endpoint.clone();
        let mut recorder = AsyncRecorder::new(recorder_endpoint);
        let mut sensor_endpoint = self.sensor_endpoint.clone();
        let recorder_future = operation(&mut recorder);
        let responder_future = self
            .responder
            .serve_one::<_, 64, 128, 128>(&mut sensor_endpoint);
        let mut recorder_future = std::pin::pin!(recorder_future);
        let mut responder_future = std::pin::pin!(responder_future);
        let waker = noop_waker();
        let mut context = Context::from_waker(&waker);
        let mut recorder_result = None;
        let mut responder_done = false;

        for step in 0..self.limits.max_steps {
            self.shared.borrow_mut().clear_deadlines();
            if recorder_result.is_none() {
                match recorder_future.as_mut().poll(&mut context) {
                    Poll::Ready(result) => recorder_result = Some(result),
                    Poll::Pending => {}
                }
            }
            if !responder_done {
                match responder_future.as_mut().poll(&mut context) {
                    Poll::Ready(result) => {
                        responder_done = true;
                        if let Err(error) = result {
                            return Err(E::from(SimError::from(error)));
                        }
                    }
                    Poll::Pending => {}
                }
            }
            if responder_done {
                if let Some(result) = recorder_result.take() {
                    let stop_at = self.shared.borrow().now;
                    if let Err(error) = self
                        .shared
                        .borrow_mut()
                        .push_trace(TraceEvent::SimulationStop { at: stop_at })
                    {
                        return Err(E::from(error));
                    }
                    return result;
                }
            }
            let Some(next_deadline) = self.shared.borrow().next_deadline() else {
                return Err(E::from(SimError::Stalled));
            };
            if next_deadline > self.limits.max_virtual_time {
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

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct StaticSensor {
        address: Address,
        compatibility: Version,
        vendor: &'static str,
        model: &'static str,
        sensor_version: &'static str,
        extra: &'static str,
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
            }
        }

        pub fn new(address: Address) -> Self {
            Self::minimal(address)
        }
    }

    impl AsyncSensorHandler for StaticSensor {
        type Error = Infallible;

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
            _kind: sdi12_core::MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan::unavailable())
        }

        async fn start_measurement(
            &mut self,
            _kind: sdi12_core::MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan::unavailable())
        }

        async fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            out: &mut HVec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            out.clear();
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
        assert_eq!(sim.trace().semantic().format_version(), 1);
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
    fn run_limits_prevent_infinite_virtual_time_progress() {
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

        assert!(matches!(result, Err(SimError::StepLimitExceeded { .. })));
    }
}
