//! Sensor/responder framework for building SDI-12 devices.
//!
//! The responder parses SDI-12 commands, checks addressing, calls a
//! user-provided [`SensorHandler`], and writes protocol responses for
//! acknowledgement, identification, measurement status, ASCII data, metadata,
//! high-volume binary packets, and extended text.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]
#![allow(async_fn_in_trait)]

pub use sdi12_bus as bus;
pub use sdi12_core as protocol;

use core::fmt;
use heapless::{String, Vec};
use sdi12_bus::{
    BYTE_TIME_7E1_US, BlockingBus, BlockingResponderBus, BusEvent, Duration, FrameMode,
    IDLE_BEFORE_BREAK_REQUIRED, INTER_CHARACTER_MAX, LOW_POWER_IDLE, MARK_BEFORE_COMMAND,
    MARK_BEFORE_RESPONSE, MonotonicClock, SENSOR_WAKE_MAX,
};
use sdi12_core::{
    Address, AsciiValue, BinaryDataType, Command, Error as ProtocolError, MeasurementKind, Target,
    Version,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct IdentificationParts<'a> {
    pub compatibility: Version,
    pub vendor: &'a str,
    pub model: &'a str,
    pub sensor_version: &'a str,
    pub extra: &'a str,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct MeasurementPlan {
    pub seconds: u16,
    pub count: u16,
}

impl MeasurementPlan {
    pub const fn immediate(count: u16) -> Self {
        Self { seconds: 0, count }
    }

    pub const fn after(seconds: u16, count: u16) -> Self {
        Self { seconds, count }
    }

    pub const fn delayed(seconds: u16, count: u16) -> Self {
        Self::after(seconds, count)
    }

    pub const fn unavailable() -> Self {
        Self {
            seconds: 0,
            count: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct DataRequest {
    pub kind: Option<MeasurementKind>,
    pub index: u16,
    pub crc: bool,
    pub advertised_count: Option<u16>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct BinaryDataRequest {
    pub kind: Option<MeasurementKind>,
    pub index: u16,
    pub advertised_count: Option<u16>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct BinaryDataInfo {
    pub data_type: BinaryDataType,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error<E> {
    Protocol(ProtocolError),
    Handler(E),
    TooLong,
}

impl<E> From<ProtocolError> for Error<E> {
    fn from(value: ProtocolError) -> Self {
        Self::Protocol(value)
    }
}

impl<E> fmt::Display for Error<E>
where
    E: fmt::Display,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Protocol(error) => write!(f, "protocol error: {error}"),
            Self::Handler(error) => write!(f, "sensor handler error: {error}"),
            Self::TooLong => f.write_str("sensor response exceeded configured capacity"),
        }
    }
}

#[cfg(feature = "std")]
impl<E> std::error::Error for Error<E>
where
    E: std::error::Error + 'static,
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Protocol(error) => Some(error),
            Self::Handler(error) => Some(error),
            Self::TooLong => None,
        }
    }
}

pub type Result<T, E> = core::result::Result<T, Error<E>>;

pub const ADDRESS_CHANGE_QUIET_PERIOD: Duration = Duration::from_millis(1_000);
pub const DEFAULT_RETAINED_ASCII_VALUES: usize = 40;
const RESPONSE_ASCII_VALUES: usize = DEFAULT_RETAINED_ASCII_VALUES;
const SERVICE_REQUEST_RESPONSE_BYTES: usize = 3;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RuntimeError<BusE, HandlerE> {
    Bus(BusE),
    Sensor(Error<HandlerE>),
}

impl<BusE, HandlerE> fmt::Display for RuntimeError<BusE, HandlerE>
where
    BusE: fmt::Display,
    HandlerE: fmt::Display,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bus(error) => write!(f, "bus runtime error: {error}"),
            Self::Sensor(error) => write!(f, "sensor runtime error: {error}"),
        }
    }
}

#[cfg(feature = "std")]
impl<BusE, HandlerE> std::error::Error for RuntimeError<BusE, HandlerE>
where
    BusE: std::error::Error + 'static,
    HandlerE: std::error::Error + 'static,
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bus(error) => Some(error),
            Self::Sensor(error) => Some(error),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ServeOutcome {
    NoBreak,
    IgnoredBreak { duration: Duration },
    MissingMark { duration: Option<Duration> },
    NoCommand,
    CommandTimeout,
    InvalidCommand(ProtocolError),
    IgnoredCommand,
    AddressChangeQuiet { until: Duration },
    LowPowerIdle { duration: Duration },
    Responded { action: ResponseAction },
}

impl ServeOutcome {
    /// Returns true when this response opens the SDI-12 no-break data window.
    ///
    /// This is the immediate-measurement case where the next `D0` may arrive
    /// without a fresh break. Service-request measurements open their no-break
    /// window when the service request is sent, not when the measurement status
    /// response is written.
    pub const fn opens_no_break_data_window(self) -> bool {
        match self {
            Self::Responded { action } => action.opens_no_break_data_window(),
            _ => false,
        }
    }

    /// Returns true when the responder should remain awake for break-less
    /// retry/follow-up commands until the SDI-12 idle-before-break interval
    /// expires.
    pub const fn keeps_awake_window(self) -> bool {
        matches!(
            self,
            Self::CommandTimeout
                | Self::InvalidCommand(_)
                | Self::IgnoredCommand
                | Self::Responded { .. }
        )
    }
}

pub trait SensorHandler {
    type Error;

    fn address(&self) -> Address;

    fn set_address(&mut self, _new_address: Address) -> core::result::Result<Address, Self::Error> {
        Ok(self.address())
    }

    fn address_change_quiet_period(&self, _address: Address) -> Option<Duration> {
        None
    }

    fn identification(&self) -> IdentificationParts<'_>;

    fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> core::result::Result<MeasurementPlan, Self::Error>;

    fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> core::result::Result<MeasurementPlan, Self::Error>;

    fn measurement_ready(
        &mut self,
        _kind: MeasurementKind,
    ) -> core::result::Result<bool, Self::Error> {
        Ok(true)
    }

    fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut Vec<AsciiValue, N>,
    ) -> core::result::Result<(), Self::Error>;

    fn read_all_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        _out: &mut Vec<AsciiValue, N>,
    ) -> core::result::Result<bool, Self::Error> {
        Ok(false)
    }

    fn read_binary_data<const N: usize>(
        &mut self,
        _request: BinaryDataRequest,
        _out: &mut Vec<u8, N>,
    ) -> core::result::Result<BinaryDataInfo, Self::Error> {
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::InvalidRequest,
        })
    }

    fn metadata_fields<'a, const N: usize>(
        &'a mut self,
        _kind: MeasurementKind,
        _parameter: u16,
        _out: &mut Vec<&'a str, N>,
    ) -> core::result::Result<(), Self::Error> {
        Ok(())
    }

    fn allow_reserved_extended_command(&self, _body: &str) -> bool {
        false
    }

    fn extended_command<const N: usize>(
        &mut self,
        _body: &str,
        _out: &mut String<N>,
    ) -> core::result::Result<bool, Self::Error> {
        Ok(false)
    }

    fn extended_text_lines<'a, const N: usize>(
        &'a mut self,
        _body: &str,
        _out: &mut Vec<&'a str, N>,
    ) -> core::result::Result<bool, Self::Error> {
        Ok(false)
    }
}

#[cfg(feature = "async")]
pub trait AsyncSensorHandler {
    type Error;

    fn address(&self) -> Address;

    async fn set_address(
        &mut self,
        _new_address: Address,
    ) -> core::result::Result<Address, Self::Error> {
        Ok(self.address())
    }

    fn address_change_quiet_period(&self, _address: Address) -> Option<Duration> {
        None
    }

    async fn identification(&self) -> IdentificationParts<'_>;

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> core::result::Result<MeasurementPlan, Self::Error>;

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> core::result::Result<MeasurementPlan, Self::Error>;

    async fn measurement_ready(
        &mut self,
        _kind: MeasurementKind,
    ) -> core::result::Result<bool, Self::Error> {
        Ok(true)
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut Vec<AsciiValue, N>,
    ) -> core::result::Result<(), Self::Error>;

    async fn read_all_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        _out: &mut Vec<AsciiValue, N>,
    ) -> core::result::Result<bool, Self::Error> {
        Ok(false)
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        _request: BinaryDataRequest,
        _out: &mut Vec<u8, N>,
    ) -> core::result::Result<BinaryDataInfo, Self::Error> {
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::InvalidRequest,
        })
    }

    async fn metadata_fields<'a, const N: usize>(
        &'a mut self,
        _kind: MeasurementKind,
        _parameter: u16,
        _out: &mut Vec<&'a str, N>,
    ) -> core::result::Result<(), Self::Error> {
        Ok(())
    }

    fn allow_reserved_extended_command(&self, _body: &str) -> bool {
        false
    }

    async fn extended_command<const N: usize>(
        &mut self,
        _body: &str,
        _out: &mut String<N>,
    ) -> core::result::Result<bool, Self::Error> {
        Ok(false)
    }

    async fn extended_text_lines<'a, const N: usize>(
        &'a mut self,
        _body: &str,
        _out: &mut Vec<&'a str, N>,
    ) -> core::result::Result<bool, Self::Error> {
        Ok(false)
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum WireResponse<const ASCII: usize, const BINARY: usize> {
    None,
    Ascii(String<ASCII>),
    Binary(Vec<u8, BINARY>),
}

impl<const ASCII: usize, const BINARY: usize> WireResponse<ASCII, BINARY> {
    pub const fn none() -> Self {
        Self::None
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub fn as_ascii(&self) -> Option<&str> {
        match self {
            Self::Ascii(value) => Some(value.as_str()),
            _ => None,
        }
    }

    pub fn as_binary(&self) -> Option<&[u8]> {
        match self {
            Self::Binary(value) => Some(value.as_slice()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ResponseAction {
    Ignored,
    Responded,
    AddressChanged { quiet_period: Option<Duration> },
    MeasurementStarted { service_request_required: bool },
}

impl ResponseAction {
    /// Returns true when this action opens the SDI-12 no-break data window.
    ///
    /// A recorder can send the following `D0` command without a break only
    /// after an immediate measurement status response that does not require a
    /// service request.
    pub const fn opens_no_break_data_window(self) -> bool {
        matches!(
            self,
            Self::MeasurementStarted {
                service_request_required: false
            }
        )
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ServiceRequestOutcome<const ASCII: usize> {
    NotRequired,
    Pending,
    Expired,
    Ready(String<ASCII>),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ServiceRequestRuntimeOutcome {
    NotRequired,
    Pending,
    Expired,
    Sent,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct PendingTransferInfo {
    pub kind: MeasurementKind,
    pub crc: bool,
    pub count: u16,
    pub aborted: bool,
    pub processing_time: Duration,
    pub started_at: Option<Duration>,
    pub service_request_required: bool,
    pub service_request_closed: bool,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct PendingTransfer {
    kind: MeasurementKind,
    crc: bool,
    count: u16,
    aborted: bool,
    processing_time: Duration,
    started_at: Option<Duration>,
    service_request_required: bool,
    service_request_closed: bool,
}

impl From<PendingTransfer> for PendingTransferInfo {
    fn from(value: PendingTransfer) -> Self {
        Self {
            kind: value.kind,
            crc: value.crc,
            count: value.count,
            aborted: value.aborted,
            processing_time: value.processing_time,
            started_at: value.started_at,
            service_request_required: value.service_request_required,
            service_request_closed: value.service_request_closed,
        }
    }
}

fn pending_allows_ascii_data(kind: MeasurementKind, index: u16) -> bool {
    match kind {
        MeasurementKind::HighVolumeAscii => true,
        MeasurementKind::HighVolumeBinary => false,
        _ => index <= 9,
    }
}

fn status_count_must_be_nonzero(kind: MeasurementKind) -> bool {
    matches!(
        kind,
        MeasurementKind::Measurement { index: 0, .. }
            | MeasurementKind::Concurrent { index: 0, .. }
    )
}

fn validate_measurement_plan<E>(kind: MeasurementKind, plan: MeasurementPlan) -> Result<(), E> {
    if status_count_must_be_nonzero(kind) && plan.count == 0 {
        Err(Error::Protocol(ProtocolError::InvalidNumber))
    } else {
        Ok(())
    }
}

fn pending_from_measurement_plan(
    kind: MeasurementKind,
    plan: MeasurementPlan,
) -> Option<PendingTransfer> {
    if plan.count == 0 {
        return None;
    }
    let service_request_required = !kind.is_concurrent() && plan.seconds > 0;
    Some(PendingTransfer {
        kind,
        crc: kind.expects_data_crc(),
        count: plan.count,
        aborted: false,
        processing_time: Duration::from_millis(u64::from(plan.seconds) * 1_000),
        started_at: None,
        service_request_required,
        service_request_closed: false,
    })
}

fn enforce_advertised_count<E>(values_len: usize, count: u16) -> Result<(), E> {
    if values_len > usize::from(count) {
        Err(Error::Protocol(ProtocolError::TooManyValues))
    } else {
        Ok(())
    }
}

fn enforce_binary_advertised_count<E>(
    data_type: BinaryDataType,
    payload_len: usize,
    count: u16,
) -> Result<(), E> {
    let value_size = data_type.value_size();
    if value_size == 0 {
        return Ok(());
    }
    if payload_len % value_size != 0 {
        return Err(Error::Protocol(ProtocolError::PacketSizeMismatch));
    }
    enforce_advertised_count(payload_len / value_size, count)
}

fn ascii_wire_time(bytes_len: usize) -> Duration {
    Duration::from_micros(BYTE_TIME_7E1_US.saturating_mul(bytes_len as u64))
}

fn command_timeout_outcome(command_is_empty: bool) -> ServeOutcome {
    if command_is_empty {
        ServeOutcome::NoCommand
    } else {
        ServeOutcome::CommandTimeout
    }
}

fn service_request_cannot_finish_before_deadline(
    elapsed: Duration,
    processing_time: Duration,
    pre_response_delay: Duration,
) -> bool {
    elapsed
        .saturating_add(pre_response_delay)
        .saturating_add(ascii_wire_time(SERVICE_REQUEST_RESPONSE_BYTES))
        >= processing_time
}

pub struct Responder<H> {
    handler: H,
    pending: Option<PendingTransfer>,
    address_change_quiet_until: Option<Duration>,
}

impl<H> Responder<H> {
    pub fn new(handler: H) -> Self {
        Self {
            handler,
            pending: None,
            address_change_quiet_until: None,
        }
    }

    pub fn into_inner(self) -> H {
        self.handler
    }

    pub fn handler_mut(&mut self) -> &mut H {
        &mut self.handler
    }

    pub fn address_change_quiet_until(&self) -> Option<Duration> {
        self.address_change_quiet_until
    }

    pub fn pending_transfer(&self) -> Option<PendingTransferInfo> {
        self.pending.map(PendingTransferInfo::from)
    }

    pub fn close_pending_service_request(&mut self) -> bool {
        let Some(pending) = &mut self.pending else {
            return false;
        };
        if pending.service_request_required && !pending.service_request_closed {
            pending.service_request_closed = true;
            true
        } else {
            false
        }
    }
}

impl<H> Responder<H>
where
    H: SensorHandler,
{
    pub fn on_break(&mut self) -> Result<(), H::Error> {
        self.apply_break_to_pending(None)
    }

    pub fn on_break_after_elapsed(
        &mut self,
        elapsed_since_measurement_start: Duration,
    ) -> Result<(), H::Error> {
        self.apply_break_to_pending(Some(elapsed_since_measurement_start))
    }

    fn abort_pending_measurement(&mut self) {
        if let Some(pending) = &mut self.pending {
            if !pending.kind.is_concurrent() {
                pending.aborted = true;
            }
        }
    }

    pub fn service_request<const ASCII: usize>(
        &mut self,
    ) -> Result<Option<String<ASCII>>, H::Error> {
        match self.service_request_outcome::<ASCII>(None, Duration::zero())? {
            ServiceRequestOutcome::Ready(response) => Ok(Some(response)),
            ServiceRequestOutcome::NotRequired
            | ServiceRequestOutcome::Pending
            | ServiceRequestOutcome::Expired => Ok(None),
        }
    }

    pub fn service_request_after_elapsed<const ASCII: usize>(
        &mut self,
        elapsed_since_measurement_start: Duration,
    ) -> Result<ServiceRequestOutcome<ASCII>, H::Error> {
        self.service_request_outcome(Some(elapsed_since_measurement_start), Duration::zero())
    }

    fn service_request_outcome<const ASCII: usize>(
        &mut self,
        elapsed_since_measurement_start: Option<Duration>,
        pre_response_delay: Duration,
    ) -> Result<ServiceRequestOutcome<ASCII>, H::Error> {
        let Some(kind) = self.pending.and_then(|pending| {
            if pending.service_request_required
                && !pending.service_request_closed
                && !pending.aborted
            {
                Some(pending.kind)
            } else {
                None
            }
        }) else {
            return Ok(ServiceRequestOutcome::NotRequired);
        };

        if let Some(elapsed) = elapsed_since_measurement_start {
            if self.pending.is_some_and(|pending| {
                elapsed >= pending.processing_time
                    || service_request_cannot_finish_before_deadline(
                        elapsed,
                        pending.processing_time,
                        pre_response_delay,
                    )
            }) {
                if let Some(pending) = &mut self.pending {
                    pending.service_request_closed = true;
                }
                return Ok(ServiceRequestOutcome::Expired);
            }
        }

        if !self
            .handler
            .measurement_ready(kind)
            .map_err(Error::Handler)?
        {
            return Ok(ServiceRequestOutcome::Pending);
        }
        let mut out = String::new();
        sdi12_core::write_ack_response(self.handler.address(), &mut out)?;
        if let Some(pending) = &mut self.pending {
            pending.service_request_closed = true;
        }
        Ok(ServiceRequestOutcome::Ready(out))
    }

    pub fn handle_command<const ASCII: usize, const BINARY: usize>(
        &mut self,
        command: &[u8],
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        self.handle_command_with_value_capacity::<ASCII, BINARY, DEFAULT_RETAINED_ASCII_VALUES>(
            command,
        )
    }

    pub fn handle_command_with_value_capacity<
        const ASCII: usize,
        const BINARY: usize,
        const VALUES: usize,
    >(
        &mut self,
        command: &[u8],
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let command = self.parse_sensor_command(command)?;
        self.handle_parsed_command_with_value_capacity::<ASCII, BINARY, VALUES>(command)
    }

    pub fn serve_one<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingResponderBus + MonotonicClock,
    {
        let Some(break_duration) = bus
            .wait_for_break(SENSOR_WAKE_MAX)
            .map_err(RuntimeError::Bus)?
        else {
            return Ok(ServeOutcome::NoBreak);
        };
        self.serve_after_break::<_, CMD, ASCII, BINARY>(bus, break_duration)
    }

    fn serve_after_break<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
        break_duration: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingResponderBus + MonotonicClock,
    {
        if break_duration < sdi12_bus::BREAK_RECOGNIZE_MIN {
            return Ok(ServeOutcome::IgnoredBreak {
                duration: break_duration,
            });
        }

        let break_seen_at = bus.now().map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(break_seen_at) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }

        let elapsed_since_start = self.pending.and_then(|pending| {
            pending
                .started_at
                .map(|started_at| break_seen_at.saturating_sub(started_at))
        });
        self.apply_break_to_pending(elapsed_since_start)
            .map_err(RuntimeError::Sensor)?;

        let mark_duration = bus
            .wait_for_idle(MARK_BEFORE_COMMAND)
            .map_err(RuntimeError::Bus)?;
        let Some(mark_duration) = mark_duration else {
            return Ok(ServeOutcome::MissingMark {
                duration: mark_duration,
            });
        };
        let timeout = match Self::command_start_timeout(mark_duration) {
            Some(timeout) if mark_duration >= MARK_BEFORE_COMMAND => timeout,
            Some(_) => {
                return Ok(ServeOutcome::MissingMark {
                    duration: Some(mark_duration),
                });
            }
            None => {
                return Ok(ServeOutcome::LowPowerIdle {
                    duration: mark_duration,
                });
            }
        };

        self.serve_command_after_start::<_, CMD, ASCII, BINARY>(bus, timeout)
    }

    pub fn serve_one_without_break<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingBus + MonotonicClock,
    {
        let now = bus.now().map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(now) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }
        self.serve_command_after_start::<_, CMD, ASCII, BINARY>(bus, IDLE_BEFORE_BREAK_REQUIRED)
    }

    pub fn serve_one_with_awake_window<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingResponderBus + MonotonicClock,
    {
        let first = self.serve_one::<_, CMD, ASCII, BINARY>(bus)?;
        if first.keeps_awake_window() {
            self.serve_awake_window::<_, CMD, ASCII, BINARY>(bus)?;
        }
        Ok(first)
    }

    pub fn serve_awake_window<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingResponderBus + MonotonicClock,
    {
        loop {
            let outcome = self.serve_awake_window_command::<_, CMD, ASCII, BINARY>(bus)?;
            match outcome {
                ServeOutcome::NoCommand | ServeOutcome::AddressChangeQuiet { .. } => {
                    return Ok(outcome);
                }
                _ => {}
            }
        }
    }

    fn serve_awake_window_command<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingResponderBus + MonotonicClock,
    {
        let now = bus.now().map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(now) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }

        bus.set_frame_mode(FrameMode::Ascii7E1)
            .map_err(RuntimeError::Bus)?;
        let mut remaining = IDLE_BEFORE_BREAK_REQUIRED;
        loop {
            match sdi12_bus::ReadByte::read_event(bus, remaining).map_err(RuntimeError::Bus)? {
                BusEvent::Byte(byte) => {
                    let mut command: Vec<u8, CMD> = Vec::new();
                    command.push(byte).map_err(|_| {
                        RuntimeError::Sensor(Error::Protocol(ProtocolError::TooLong))
                    })?;
                    return self.serve_command_after_start_with_prefix::<_, CMD, ASCII, BINARY>(
                        bus,
                        command,
                        INTER_CHARACTER_MAX,
                    );
                }
                BusEvent::Break(duration) => {
                    return self.serve_after_break::<_, CMD, ASCII, BINARY>(bus, duration);
                }
                BusEvent::Timeout => return Ok(ServeOutcome::NoCommand),
                BusEvent::Idle(duration) => {
                    if duration.as_micros() == 0 || duration >= remaining {
                        return Ok(ServeOutcome::NoCommand);
                    }
                    remaining = remaining.saturating_sub(duration);
                }
                BusEvent::ParityError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::ParityError));
                }
                BusEvent::FramingError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::FramingError));
                }
                BusEvent::BusContention => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::BusContention));
                }
            }
        }
    }

    fn serve_command_after_start<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
        timeout: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingBus + MonotonicClock,
    {
        self.serve_command_after_start_with_prefix::<_, CMD, ASCII, BINARY>(
            bus,
            Vec::new(),
            timeout,
        )
    }

    fn serve_command_after_start_with_prefix<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
        mut command: Vec<u8, CMD>,
        mut timeout: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingBus + MonotonicClock,
    {
        bus.set_frame_mode(FrameMode::Ascii7E1)
            .map_err(RuntimeError::Bus)?;
        let mut first_byte_remaining = timeout;
        loop {
            if command.last().copied() == Some(b'!') {
                break;
            }
            let byte =
                match sdi12_bus::ReadByte::read_event(bus, timeout).map_err(RuntimeError::Bus)? {
                    BusEvent::Byte(byte) => byte,
                    BusEvent::Timeout => {
                        return Ok(command_timeout_outcome(command.is_empty()));
                    }
                    BusEvent::Idle(duration) if command.is_empty() => {
                        if duration.as_micros() == 0 || duration >= first_byte_remaining {
                            return Ok(ServeOutcome::NoCommand);
                        }
                        first_byte_remaining = first_byte_remaining.saturating_sub(duration);
                        timeout = first_byte_remaining;
                        continue;
                    }
                    BusEvent::Idle(_) => return Ok(ServeOutcome::CommandTimeout),
                    BusEvent::ParityError => {
                        return Ok(ServeOutcome::InvalidCommand(ProtocolError::ParityError));
                    }
                    BusEvent::FramingError => {
                        return Ok(ServeOutcome::InvalidCommand(ProtocolError::FramingError));
                    }
                    BusEvent::BusContention => {
                        return Ok(ServeOutcome::InvalidCommand(ProtocolError::BusContention));
                    }
                    BusEvent::Break(_) => {
                        return Ok(ServeOutcome::InvalidCommand(ProtocolError::InvalidCommand));
                    }
                };
            command
                .push(byte)
                .map_err(|_| RuntimeError::Sensor(Error::Protocol(ProtocolError::TooLong)))?;
            if byte == b'!' {
                break;
            }
            timeout = INTER_CHARACTER_MAX;
        }

        let command = match self.parse_sensor_command(command.as_slice()) {
            Ok(command) => command,
            Err(error) => return Ok(ServeOutcome::InvalidCommand(error)),
        };
        if !self.is_addressed(command.target()) {
            return Ok(ServeOutcome::IgnoredCommand);
        }

        let response_mark_started = self.runtime_command_starts_response_mark(command);
        if response_mark_started {
            bus.mark_before_response().map_err(RuntimeError::Bus)?;
        }
        let (action, response) = self
            .handle_parsed_command::<ASCII, BINARY>(command)
            .map_err(RuntimeError::Sensor)?;
        let outcome = match response {
            WireResponse::None => {
                if response_mark_started {
                    bus.release_line().map_err(RuntimeError::Bus)?;
                }
                return Ok(ServeOutcome::IgnoredCommand);
            }
            WireResponse::Ascii(response) => {
                self.write_runtime_response(
                    bus,
                    FrameMode::Ascii7E1,
                    response.as_bytes(),
                    response_mark_started,
                )?;
                ServeOutcome::Responded { action }
            }
            WireResponse::Binary(response) => {
                self.write_runtime_response(
                    bus,
                    FrameMode::Binary8N1,
                    response.as_slice(),
                    response_mark_started,
                )?;
                ServeOutcome::Responded { action }
            }
        };
        let completed_at = bus.now().map_err(RuntimeError::Bus)?;
        self.mark_runtime_action_completed(action, completed_at);
        Ok(outcome)
    }

    pub fn serve_service_request<B, const ASCII: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<bool, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingBus,
    {
        let Some(response) = self
            .service_request::<ASCII>()
            .map_err(RuntimeError::Sensor)?
        else {
            return Ok(false);
        };
        self.write_runtime_response(bus, FrameMode::Ascii7E1, response.as_bytes(), false)?;
        Ok(true)
    }

    pub fn serve_service_request_since<B, const ASCII: usize>(
        &mut self,
        bus: &mut B,
        measurement_started_at: Duration,
    ) -> core::result::Result<ServiceRequestRuntimeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: BlockingBus + MonotonicClock,
    {
        let now = bus.now().map_err(RuntimeError::Bus)?;
        let elapsed = now.saturating_sub(measurement_started_at);
        match self
            .service_request_outcome::<ASCII>(Some(elapsed), MARK_BEFORE_RESPONSE)
            .map_err(RuntimeError::Sensor)?
        {
            ServiceRequestOutcome::NotRequired => Ok(ServiceRequestRuntimeOutcome::NotRequired),
            ServiceRequestOutcome::Pending => Ok(ServiceRequestRuntimeOutcome::Pending),
            ServiceRequestOutcome::Expired => Ok(ServiceRequestRuntimeOutcome::Expired),
            ServiceRequestOutcome::Ready(response) => {
                self.write_runtime_response(bus, FrameMode::Ascii7E1, response.as_bytes(), false)?;
                Ok(ServiceRequestRuntimeOutcome::Sent)
            }
        }
    }

    #[cfg(feature = "async")]
    pub async fn serve_one_async<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        let Some(break_duration) =
            sdi12_bus::AsyncDetectBreak::wait_for_break(bus, SENSOR_WAKE_MAX)
                .await
                .map_err(RuntimeError::Bus)?
        else {
            return Ok(ServeOutcome::NoBreak);
        };
        self.serve_after_break_async::<_, CMD, ASCII, BINARY>(bus, break_duration)
            .await
    }

    #[cfg(feature = "async")]
    async fn serve_after_break_async<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
        break_duration: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        if break_duration < sdi12_bus::BREAK_RECOGNIZE_MIN {
            return Ok(ServeOutcome::IgnoredBreak {
                duration: break_duration,
            });
        }

        let break_seen_at = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(break_seen_at) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }

        let elapsed_since_start = self.pending.and_then(|pending| {
            pending
                .started_at
                .map(|started_at| break_seen_at.saturating_sub(started_at))
        });
        self.apply_break_to_pending(elapsed_since_start)
            .map_err(RuntimeError::Sensor)?;

        let mark_duration = sdi12_bus::AsyncDetectIdle::wait_for_idle(bus, MARK_BEFORE_COMMAND)
            .await
            .map_err(RuntimeError::Bus)?;
        let Some(mark_duration) = mark_duration else {
            return Ok(ServeOutcome::MissingMark {
                duration: mark_duration,
            });
        };
        let timeout = match Self::command_start_timeout(mark_duration) {
            Some(timeout) if mark_duration >= MARK_BEFORE_COMMAND => timeout,
            Some(_) => {
                return Ok(ServeOutcome::MissingMark {
                    duration: Some(mark_duration),
                });
            }
            None => {
                return Ok(ServeOutcome::LowPowerIdle {
                    duration: mark_duration,
                });
            }
        };

        self.serve_command_after_start_async::<_, CMD, ASCII, BINARY>(bus, timeout)
            .await
    }

    #[cfg(feature = "async")]
    pub async fn serve_one_without_break_async<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        let now = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(now) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }
        self.serve_command_after_start_async::<_, CMD, ASCII, BINARY>(
            bus,
            IDLE_BEFORE_BREAK_REQUIRED,
        )
        .await
    }

    #[cfg(feature = "async")]
    pub async fn serve_one_with_awake_window_async<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        let first = self.serve_one_async::<_, CMD, ASCII, BINARY>(bus).await?;
        if first.keeps_awake_window() {
            self.serve_awake_window_async::<_, CMD, ASCII, BINARY>(bus)
                .await?;
        }
        Ok(first)
    }

    #[cfg(feature = "async")]
    pub async fn serve_awake_window_async<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        loop {
            let outcome = self
                .serve_awake_window_command_async::<_, CMD, ASCII, BINARY>(bus)
                .await?;
            match outcome {
                ServeOutcome::NoCommand | ServeOutcome::AddressChangeQuiet { .. } => {
                    return Ok(outcome);
                }
                _ => {}
            }
        }
    }

    #[cfg(feature = "async")]
    async fn serve_awake_window_command_async<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        let now = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(now) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }

        sdi12_bus::AsyncSetFrameMode::set_frame_mode(bus, FrameMode::Ascii7E1)
            .await
            .map_err(RuntimeError::Bus)?;
        let mut remaining = IDLE_BEFORE_BREAK_REQUIRED;
        loop {
            match sdi12_bus::AsyncReadByte::read_event(bus, remaining)
                .await
                .map_err(RuntimeError::Bus)?
            {
                BusEvent::Byte(byte) => {
                    let mut command: Vec<u8, CMD> = Vec::new();
                    command.push(byte).map_err(|_| {
                        RuntimeError::Sensor(Error::Protocol(ProtocolError::TooLong))
                    })?;
                    return self
                        .serve_command_after_start_with_prefix_async::<_, CMD, ASCII, BINARY>(
                            bus,
                            command,
                            INTER_CHARACTER_MAX,
                        )
                        .await;
                }
                BusEvent::Break(duration) => {
                    return self
                        .serve_after_break_async::<_, CMD, ASCII, BINARY>(bus, duration)
                        .await;
                }
                BusEvent::Timeout => return Ok(ServeOutcome::NoCommand),
                BusEvent::Idle(duration) => {
                    if duration.as_micros() == 0 || duration >= remaining {
                        return Ok(ServeOutcome::NoCommand);
                    }
                    remaining = remaining.saturating_sub(duration);
                }
                BusEvent::ParityError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::ParityError));
                }
                BusEvent::FramingError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::FramingError));
                }
                BusEvent::BusContention => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::BusContention));
                }
            }
        }
    }

    #[cfg(feature = "async")]
    async fn serve_command_after_start_async<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
        timeout: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        self.serve_command_after_start_with_prefix_async::<_, CMD, ASCII, BINARY>(
            bus,
            Vec::new(),
            timeout,
        )
        .await
    }

    #[cfg(feature = "async")]
    async fn serve_command_after_start_with_prefix_async<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
        mut command: Vec<u8, CMD>,
        mut timeout: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        sdi12_bus::AsyncSetFrameMode::set_frame_mode(bus, FrameMode::Ascii7E1)
            .await
            .map_err(RuntimeError::Bus)?;
        let mut first_byte_remaining = timeout;
        loop {
            if command.last().copied() == Some(b'!') {
                break;
            }
            let byte = match sdi12_bus::AsyncReadByte::read_event(bus, timeout)
                .await
                .map_err(RuntimeError::Bus)?
            {
                BusEvent::Byte(byte) => byte,
                BusEvent::Timeout => {
                    return Ok(command_timeout_outcome(command.is_empty()));
                }
                BusEvent::Idle(duration) if command.is_empty() => {
                    if duration.as_micros() == 0 || duration >= first_byte_remaining {
                        return Ok(ServeOutcome::NoCommand);
                    }
                    first_byte_remaining = first_byte_remaining.saturating_sub(duration);
                    timeout = first_byte_remaining;
                    continue;
                }
                BusEvent::Idle(_) => return Ok(ServeOutcome::CommandTimeout),
                BusEvent::ParityError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::ParityError));
                }
                BusEvent::FramingError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::FramingError));
                }
                BusEvent::BusContention => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::BusContention));
                }
                BusEvent::Break(_) => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::InvalidCommand));
                }
            };
            command
                .push(byte)
                .map_err(|_| RuntimeError::Sensor(Error::Protocol(ProtocolError::TooLong)))?;
            if byte == b'!' {
                break;
            }
            timeout = INTER_CHARACTER_MAX;
        }

        let command = match self.parse_sensor_command(command.as_slice()) {
            Ok(command) => command,
            Err(error) => return Ok(ServeOutcome::InvalidCommand(error)),
        };
        if !self.is_addressed(command.target()) {
            return Ok(ServeOutcome::IgnoredCommand);
        }
        let response_mark_started = self.runtime_command_starts_response_mark(command);
        if response_mark_started {
            sdi12_bus::AsyncBus::mark_before_response(bus)
                .await
                .map_err(RuntimeError::Bus)?;
        }
        let (action, response) = self
            .handle_parsed_command::<ASCII, BINARY>(command)
            .map_err(RuntimeError::Sensor)?;
        let outcome = match response {
            WireResponse::None => {
                if response_mark_started {
                    sdi12_bus::AsyncReleaseLine::release_line(bus)
                        .await
                        .map_err(RuntimeError::Bus)?;
                }
                return Ok(ServeOutcome::IgnoredCommand);
            }
            WireResponse::Ascii(response) => {
                self.write_runtime_response_async(
                    bus,
                    FrameMode::Ascii7E1,
                    response.as_bytes(),
                    response_mark_started,
                )
                .await?;
                ServeOutcome::Responded { action }
            }
            WireResponse::Binary(response) => {
                self.write_runtime_response_async(
                    bus,
                    FrameMode::Binary8N1,
                    response.as_slice(),
                    response_mark_started,
                )
                .await?;
                ServeOutcome::Responded { action }
            }
        };
        let completed_at = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        self.mark_runtime_action_completed(action, completed_at);
        Ok(outcome)
    }

    #[cfg(feature = "async")]
    pub async fn serve_service_request_async<B, const ASCII: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<bool, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus,
    {
        let Some(response) = self
            .service_request::<ASCII>()
            .map_err(RuntimeError::Sensor)?
        else {
            return Ok(false);
        };
        self.write_runtime_response_async(bus, FrameMode::Ascii7E1, response.as_bytes(), false)
            .await?;
        Ok(true)
    }

    #[cfg(feature = "async")]
    pub async fn serve_service_request_since_async<B, const ASCII: usize>(
        &mut self,
        bus: &mut B,
        measurement_started_at: Duration,
    ) -> core::result::Result<ServiceRequestRuntimeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        let now = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        let elapsed = now.saturating_sub(measurement_started_at);
        match self
            .service_request_outcome::<ASCII>(Some(elapsed), MARK_BEFORE_RESPONSE)
            .map_err(RuntimeError::Sensor)?
        {
            ServiceRequestOutcome::NotRequired => Ok(ServiceRequestRuntimeOutcome::NotRequired),
            ServiceRequestOutcome::Pending => Ok(ServiceRequestRuntimeOutcome::Pending),
            ServiceRequestOutcome::Expired => Ok(ServiceRequestRuntimeOutcome::Expired),
            ServiceRequestOutcome::Ready(response) => {
                self.write_runtime_response_async(
                    bus,
                    FrameMode::Ascii7E1,
                    response.as_bytes(),
                    false,
                )
                .await?;
                Ok(ServiceRequestRuntimeOutcome::Sent)
            }
        }
    }

    fn handle_parsed_command<const ASCII: usize, const BINARY: usize>(
        &mut self,
        command: Command<'_>,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        self.handle_parsed_command_with_value_capacity::<
            ASCII,
            BINARY,
            DEFAULT_RETAINED_ASCII_VALUES,
        >(command)
    }

    fn handle_parsed_command_with_value_capacity<
        const ASCII: usize,
        const BINARY: usize,
        const VALUES: usize,
    >(
        &mut self,
        command: Command<'_>,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        if !self.is_addressed(command.target()) {
            return Ok((ResponseAction::Ignored, WireResponse::None));
        }

        self.apply_concurrent_abort_rule(command)?;

        match command {
            Command::AddressQuery | Command::Acknowledge { .. } => {
                let mut out = String::new();
                sdi12_core::write_ack_response(self.handler.address(), &mut out)?;
                Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
            }
            Command::SendIdentification { .. } => {
                let id = self.handler.identification();
                let mut out = String::new();
                sdi12_core::write_identification_response(
                    self.handler.address(),
                    id.compatibility,
                    id.vendor,
                    id.model,
                    id.sensor_version,
                    id.extra,
                    &mut out,
                )?;
                Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
            }
            Command::ChangeAddress { new_address, .. } => {
                let address = self
                    .handler
                    .set_address(new_address)
                    .map_err(Error::Handler)?;
                let quiet_period = self.handler.address_change_quiet_period(address);
                self.pending = None;
                let mut out = String::new();
                sdi12_core::write_ack_response(address, &mut out)?;
                Ok((
                    ResponseAction::AddressChanged { quiet_period },
                    WireResponse::Ascii(out),
                ))
            }
            Command::StartMeasurement {
                kind,
                identify,
                parameter,
                ..
            } => {
                if let Some(parameter) = parameter {
                    self.respond_metadata::<ASCII, BINARY>(kind, parameter)
                } else if identify {
                    self.respond_measurement_plan::<ASCII, BINARY>(kind, false)
                } else if matches!(kind, MeasurementKind::Continuous { .. }) {
                    self.respond_continuous::<ASCII, BINARY>(kind)
                } else {
                    self.respond_measurement_plan::<ASCII, BINARY>(kind, true)
                }
            }
            Command::SendData {
                index,
                binary: true,
                ..
            } => self.respond_binary_data::<ASCII, BINARY>(index),
            Command::SendData {
                index,
                binary: false,
                ..
            } => self.respond_ascii_data::<ASCII, BINARY, VALUES>(index),
            Command::Extended { body, .. } => {
                let mut out = String::new();
                let handled = self
                    .handler
                    .extended_command(body, &mut out)
                    .map_err(Error::Handler)?;
                if handled {
                    Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
                } else {
                    let address = self.handler.address();
                    let mut lines: Vec<&str, 16> = Vec::new();
                    let handled = self
                        .handler
                        .extended_text_lines(body, &mut lines)
                        .map_err(Error::Handler)?;
                    if handled {
                        let mut out = String::new();
                        sdi12_core::write_extended_text_response(
                            address,
                            lines.as_slice(),
                            &mut out,
                        )?;
                        Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
                    } else {
                        Ok((ResponseAction::Ignored, WireResponse::None))
                    }
                }
            }
        }
    }

    fn write_runtime_response<B>(
        &mut self,
        bus: &mut B,
        mode: FrameMode,
        bytes: &[u8],
        response_mark_started: bool,
    ) -> core::result::Result<(), RuntimeError<B::Error, H::Error>>
    where
        B: BlockingBus,
    {
        if !response_mark_started {
            bus.mark_before_response().map_err(RuntimeError::Bus)?;
        }
        bus.write_all(mode, bytes).map_err(RuntimeError::Bus)?;
        bus.release_line().map_err(RuntimeError::Bus)
    }

    #[cfg(feature = "async")]
    async fn write_runtime_response_async<B>(
        &mut self,
        bus: &mut B,
        mode: FrameMode,
        bytes: &[u8],
        response_mark_started: bool,
    ) -> core::result::Result<(), RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus,
    {
        if !response_mark_started {
            sdi12_bus::AsyncBus::mark_before_response(bus)
                .await
                .map_err(RuntimeError::Bus)?;
        }
        sdi12_bus::AsyncBus::write_all(bus, mode, bytes)
            .await
            .map_err(RuntimeError::Bus)?;
        sdi12_bus::AsyncReleaseLine::release_line(bus)
            .await
            .map_err(RuntimeError::Bus)
    }

    fn is_addressed(&self, target: Target) -> bool {
        matches!(target, Target::Query) || target.address() == Some(self.handler.address())
    }

    fn parse_sensor_command<'a>(&self, input: &'a [u8]) -> sdi12_core::Result<Command<'a>> {
        match sdi12_core::parse_command(input) {
            Ok(command) => Ok(command),
            Err(error) => {
                match sdi12_core::parse_extended_command_allowing_reserved_prefix(input) {
                    Ok(command @ Command::Extended { body, .. })
                        if self.handler.allow_reserved_extended_command(body) =>
                    {
                        Ok(command)
                    }
                    _ => Err(error),
                }
            }
        }
    }

    fn runtime_command_starts_response_mark(&self, command: Command<'_>) -> bool {
        !matches!(command, Command::Extended { .. })
    }

    fn apply_concurrent_abort_rule(&mut self, _command: Command<'_>) -> Result<(), H::Error> {
        let Some(pending) = self.pending else {
            return Ok(());
        };
        if !pending.kind.is_concurrent() || pending.aborted {
            return Ok(());
        }

        if self
            .handler
            .measurement_ready(pending.kind)
            .map_err(Error::Handler)?
        {
            return Ok(());
        }

        self.pending = Some(PendingTransfer {
            aborted: true,
            ..pending
        });
        Ok(())
    }

    fn apply_break_to_pending(
        &mut self,
        elapsed_since_measurement_start: Option<Duration>,
    ) -> Result<(), H::Error> {
        let Some(pending) = self.pending else {
            return Ok(());
        };
        if pending.kind.is_concurrent() || pending.aborted {
            return Ok(());
        }

        if pending.service_request_required && !pending.service_request_closed {
            match elapsed_since_measurement_start {
                Some(elapsed) if elapsed >= pending.processing_time => {}
                _ => {
                    self.abort_pending_measurement();
                    return Ok(());
                }
            }
        }

        let still_processing = match elapsed_since_measurement_start {
            Some(elapsed) if elapsed >= pending.processing_time => false,
            Some(_) => !self
                .handler
                .measurement_ready(pending.kind)
                .map_err(Error::Handler)?,
            None if pending.processing_time == Duration::zero() => false,
            None => !self
                .handler
                .measurement_ready(pending.kind)
                .map_err(Error::Handler)?,
        };
        if still_processing {
            self.abort_pending_measurement();
        }
        Ok(())
    }

    fn mark_pending_started_at(&mut self, started_at: Duration) {
        if let Some(pending) = &mut self.pending {
            pending.started_at = Some(started_at);
        }
    }

    fn active_address_change_quiet_until(&mut self, now: Duration) -> Option<Duration> {
        let until = self.address_change_quiet_until?;
        if now < until {
            Some(until)
        } else {
            self.address_change_quiet_until = None;
            None
        }
    }

    fn mark_runtime_action_completed(&mut self, action: ResponseAction, completed_at: Duration) {
        match action {
            ResponseAction::MeasurementStarted { .. } => self.mark_pending_started_at(completed_at),
            ResponseAction::AddressChanged {
                quiet_period: Some(period),
            } => {
                self.address_change_quiet_until = Some(completed_at.saturating_add(period));
            }
            ResponseAction::AddressChanged { quiet_period: None } => {
                self.address_change_quiet_until = None;
            }
            ResponseAction::Ignored | ResponseAction::Responded => {}
        }
    }

    fn command_start_timeout(mark_duration: Duration) -> Option<Duration> {
        if mark_duration >= LOW_POWER_IDLE {
            None
        } else {
            Some(SENSOR_WAKE_MAX.saturating_sub(mark_duration))
        }
    }

    fn respond_measurement_plan<const ASCII: usize, const BINARY: usize>(
        &mut self,
        kind: MeasurementKind,
        start: bool,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let plan = if start {
            self.handler
                .start_measurement(kind)
                .map_err(Error::Handler)?
        } else {
            self.handler
                .identify_measurement(kind)
                .map_err(Error::Handler)?
        };
        validate_measurement_plan(kind, plan)?;
        let mut out = String::new();
        sdi12_core::write_measurement_status_response(
            self.handler.address(),
            plan.seconds,
            plan.count,
            kind.count_width(),
            &mut out,
        )?;
        if start {
            self.pending = pending_from_measurement_plan(kind, plan);
        }
        let action = if start {
            ResponseAction::MeasurementStarted {
                service_request_required: !kind.is_concurrent() && plan.seconds > 0,
            }
        } else {
            ResponseAction::Responded
        };
        Ok((action, WireResponse::Ascii(out)))
    }

    fn respond_continuous<const ASCII: usize, const BINARY: usize>(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let MeasurementKind::Continuous { crc, .. } = kind else {
            unreachable!();
        };
        let mut values: Vec<AsciiValue, RESPONSE_ASCII_VALUES> = Vec::new();
        self.handler
            .read_ascii_data(
                DataRequest {
                    kind: Some(kind),
                    index: 0,
                    crc,
                    advertised_count: None,
                },
                &mut values,
            )
            .map_err(Error::Handler)?;
        let mut out = String::new();
        sdi12_core::write_data_response_limited(
            self.handler.address(),
            values.as_slice(),
            crc,
            kind.values_field_limit(),
            &mut out,
        )?;
        Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
    }

    fn respond_ascii_data<const ASCII: usize, const BINARY: usize, const VALUES: usize>(
        &mut self,
        index: u16,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let pending = self.pending.unwrap_or(PendingTransfer {
            kind: MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            crc: false,
            count: 0,
            aborted: true,
            processing_time: Duration::zero(),
            started_at: None,
            service_request_required: false,
            service_request_closed: false,
        });
        let mut values: Vec<AsciiValue, RESPONSE_ASCII_VALUES> = Vec::new();
        if !pending.aborted && pending_allows_ascii_data(pending.kind, index) {
            let request = DataRequest {
                kind: Some(pending.kind),
                index,
                crc: pending.crc,
                advertised_count: Some(pending.count),
            };
            let mut all_values: Vec<AsciiValue, VALUES> = Vec::new();
            if self
                .handler
                .read_all_ascii_data(request, &mut all_values)
                .map_err(Error::Handler)?
            {
                enforce_advertised_count(all_values.len(), pending.count)?;
                let fragment = sdi12_core::ascii_values_fragment(
                    all_values.as_slice(),
                    pending.kind.values_field_limit(),
                    index,
                )?;
                values
                    .extend_from_slice(fragment)
                    .map_err(|_| Error::Protocol(ProtocolError::TooManyValues))?;
            } else {
                self.handler
                    .read_ascii_data(request, &mut values)
                    .map_err(Error::Handler)?;
                enforce_advertised_count(values.len(), pending.count)?;
            }
        }
        let mut out = String::new();
        sdi12_core::write_data_response_limited(
            self.handler.address(),
            values.as_slice(),
            pending.crc,
            pending.kind.values_field_limit(),
            &mut out,
        )?;
        Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
    }

    fn respond_binary_data<const ASCII: usize, const BINARY: usize>(
        &mut self,
        index: u16,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let mut payload: Vec<u8, BINARY> = Vec::new();
        let info = match self.pending {
            Some(pending)
                if !pending.aborted
                    && matches!(pending.kind, MeasurementKind::HighVolumeBinary) =>
            {
                let request = BinaryDataRequest {
                    kind: Some(pending.kind),
                    index,
                    advertised_count: Some(pending.count),
                };
                self.handler
                    .read_binary_data(request, &mut payload)
                    .map_err(Error::Handler)?
            }
            _ => BinaryDataInfo {
                data_type: BinaryDataType::InvalidRequest,
            },
        };
        if let Some(pending) = self.pending
            && !pending.aborted
            && matches!(pending.kind, MeasurementKind::HighVolumeBinary)
        {
            enforce_binary_advertised_count(info.data_type, payload.len(), pending.count)?;
        }
        let mut out = Vec::new();
        sdi12_core::write_binary_packet(
            self.handler.address(),
            info.data_type,
            payload.as_slice(),
            &mut out,
        )?;
        Ok((ResponseAction::Responded, WireResponse::Binary(out)))
    }

    fn respond_metadata<const ASCII: usize, const BINARY: usize>(
        &mut self,
        kind: MeasurementKind,
        parameter: u16,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let address = self.handler.address();
        let mut fields: Vec<&str, 16> = Vec::new();
        self.handler
            .metadata_fields(kind, parameter, &mut fields)
            .map_err(Error::Handler)?;
        let mut out = String::new();
        if fields.is_empty() {
            sdi12_core::write_metadata_invalid_parameter_response(
                address,
                kind.expects_data_crc(),
                &mut out,
            )?;
        } else {
            sdi12_core::write_metadata_response(
                address,
                fields.as_slice(),
                kind.expects_data_crc(),
                &mut out,
            )?;
        }
        Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
    }
}

#[cfg(feature = "async")]
pub struct AsyncResponder<H> {
    inner: Responder<H>,
}

#[cfg(feature = "async")]
impl<H> AsyncResponder<H> {
    pub fn new(handler: H) -> Self {
        Self {
            inner: Responder::new(handler),
        }
    }

    pub fn from_responder(responder: Responder<H>) -> Self {
        Self { inner: responder }
    }

    pub fn into_responder(self) -> Responder<H> {
        self.inner
    }

    pub fn into_inner(self) -> H {
        self.inner.into_inner()
    }

    pub fn handler_mut(&mut self) -> &mut H {
        self.inner.handler_mut()
    }

    pub fn address_change_quiet_until(&self) -> Option<Duration> {
        self.inner.address_change_quiet_until()
    }

    pub fn pending_transfer(&self) -> Option<PendingTransferInfo> {
        self.inner.pending_transfer()
    }

    pub fn close_pending_service_request(&mut self) -> bool {
        self.inner.close_pending_service_request()
    }
}

#[cfg(feature = "async")]
impl<H> AsyncResponder<H>
where
    H: AsyncSensorHandler,
{
    pub async fn on_break(&mut self) -> Result<(), H::Error> {
        self.apply_break_to_pending(None).await
    }

    pub async fn on_break_after_elapsed(
        &mut self,
        elapsed_since_measurement_start: Duration,
    ) -> Result<(), H::Error> {
        self.apply_break_to_pending(Some(elapsed_since_measurement_start))
            .await
    }

    pub async fn service_request<const ASCII: usize>(
        &mut self,
    ) -> Result<Option<String<ASCII>>, H::Error> {
        match self
            .service_request_outcome::<ASCII>(None, Duration::zero())
            .await?
        {
            ServiceRequestOutcome::Ready(response) => Ok(Some(response)),
            ServiceRequestOutcome::NotRequired
            | ServiceRequestOutcome::Pending
            | ServiceRequestOutcome::Expired => Ok(None),
        }
    }

    pub async fn service_request_after_elapsed<const ASCII: usize>(
        &mut self,
        elapsed_since_measurement_start: Duration,
    ) -> Result<ServiceRequestOutcome<ASCII>, H::Error> {
        self.service_request_outcome(Some(elapsed_since_measurement_start), Duration::zero())
            .await
    }

    async fn service_request_outcome<const ASCII: usize>(
        &mut self,
        elapsed_since_measurement_start: Option<Duration>,
        pre_response_delay: Duration,
    ) -> Result<ServiceRequestOutcome<ASCII>, H::Error> {
        let Some(kind) = self.inner.pending.and_then(|pending| {
            if pending.service_request_required
                && !pending.service_request_closed
                && !pending.aborted
            {
                Some(pending.kind)
            } else {
                None
            }
        }) else {
            return Ok(ServiceRequestOutcome::NotRequired);
        };

        if let Some(elapsed) = elapsed_since_measurement_start {
            if self.inner.pending.is_some_and(|pending| {
                elapsed >= pending.processing_time
                    || service_request_cannot_finish_before_deadline(
                        elapsed,
                        pending.processing_time,
                        pre_response_delay,
                    )
            }) {
                if let Some(pending) = &mut self.inner.pending {
                    pending.service_request_closed = true;
                }
                return Ok(ServiceRequestOutcome::Expired);
            }
        }

        if !self
            .inner
            .handler
            .measurement_ready(kind)
            .await
            .map_err(Error::Handler)?
        {
            return Ok(ServiceRequestOutcome::Pending);
        }
        let mut out = String::new();
        sdi12_core::write_ack_response(self.inner.handler.address(), &mut out)?;
        if let Some(pending) = &mut self.inner.pending {
            pending.service_request_closed = true;
        }
        Ok(ServiceRequestOutcome::Ready(out))
    }

    pub async fn handle_command<const ASCII: usize, const BINARY: usize>(
        &mut self,
        command: &[u8],
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        self.handle_command_with_value_capacity::<ASCII, BINARY, DEFAULT_RETAINED_ASCII_VALUES>(
            command,
        )
        .await
    }

    pub async fn handle_command_with_value_capacity<
        const ASCII: usize,
        const BINARY: usize,
        const VALUES: usize,
    >(
        &mut self,
        command: &[u8],
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let command = self.parse_sensor_command(command)?;
        self.handle_parsed_command_with_value_capacity::<ASCII, BINARY, VALUES>(command)
            .await
    }

    pub async fn serve_one<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        let Some(break_duration) =
            sdi12_bus::AsyncDetectBreak::wait_for_break(bus, SENSOR_WAKE_MAX)
                .await
                .map_err(RuntimeError::Bus)?
        else {
            return Ok(ServeOutcome::NoBreak);
        };
        self.serve_after_break::<_, CMD, ASCII, BINARY>(bus, break_duration)
            .await
    }

    async fn serve_after_break<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
        break_duration: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        if break_duration < sdi12_bus::BREAK_RECOGNIZE_MIN {
            return Ok(ServeOutcome::IgnoredBreak {
                duration: break_duration,
            });
        }

        let break_seen_at = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(break_seen_at) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }

        let elapsed_since_start = self.inner.pending.and_then(|pending| {
            pending
                .started_at
                .map(|started_at| break_seen_at.saturating_sub(started_at))
        });
        self.apply_break_to_pending(elapsed_since_start)
            .await
            .map_err(RuntimeError::Sensor)?;

        let mark_duration = sdi12_bus::AsyncDetectIdle::wait_for_idle(bus, MARK_BEFORE_COMMAND)
            .await
            .map_err(RuntimeError::Bus)?;
        let Some(mark_duration) = mark_duration else {
            return Ok(ServeOutcome::MissingMark {
                duration: mark_duration,
            });
        };
        let timeout = match Self::command_start_timeout(mark_duration) {
            Some(timeout) if mark_duration >= MARK_BEFORE_COMMAND => timeout,
            Some(_) => {
                return Ok(ServeOutcome::MissingMark {
                    duration: Some(mark_duration),
                });
            }
            None => {
                return Ok(ServeOutcome::LowPowerIdle {
                    duration: mark_duration,
                });
            }
        };

        self.serve_command_after_start::<_, CMD, ASCII, BINARY>(bus, timeout)
            .await
    }

    pub async fn serve_one_without_break<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        let now = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(now) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }
        self.serve_command_after_start::<_, CMD, ASCII, BINARY>(bus, IDLE_BEFORE_BREAK_REQUIRED)
            .await
    }

    pub async fn serve_one_with_awake_window<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        let first = self.serve_one::<_, CMD, ASCII, BINARY>(bus).await?;
        if first.keeps_awake_window() {
            self.serve_awake_window::<_, CMD, ASCII, BINARY>(bus)
                .await?;
        }
        Ok(first)
    }

    pub async fn serve_awake_window<B, const CMD: usize, const ASCII: usize, const BINARY: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        loop {
            let outcome = self
                .serve_awake_window_command::<_, CMD, ASCII, BINARY>(bus)
                .await?;
            match outcome {
                ServeOutcome::NoCommand | ServeOutcome::AddressChangeQuiet { .. } => {
                    return Ok(outcome);
                }
                _ => {}
            }
        }
    }

    async fn serve_awake_window_command<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncResponderBus + sdi12_bus::AsyncMonotonicClock,
    {
        let now = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        if let Some(until) = self.active_address_change_quiet_until(now) {
            return Ok(ServeOutcome::AddressChangeQuiet { until });
        }

        sdi12_bus::AsyncSetFrameMode::set_frame_mode(bus, FrameMode::Ascii7E1)
            .await
            .map_err(RuntimeError::Bus)?;
        let mut remaining = IDLE_BEFORE_BREAK_REQUIRED;
        loop {
            match sdi12_bus::AsyncReadByte::read_event(bus, remaining)
                .await
                .map_err(RuntimeError::Bus)?
            {
                BusEvent::Byte(byte) => {
                    let mut command: Vec<u8, CMD> = Vec::new();
                    command.push(byte).map_err(|_| {
                        RuntimeError::Sensor(Error::Protocol(ProtocolError::TooLong))
                    })?;
                    return self
                        .serve_command_after_start_with_prefix::<_, CMD, ASCII, BINARY>(
                            bus,
                            command,
                            INTER_CHARACTER_MAX,
                        )
                        .await;
                }
                BusEvent::Break(duration) => {
                    return self
                        .serve_after_break::<_, CMD, ASCII, BINARY>(bus, duration)
                        .await;
                }
                BusEvent::Timeout => return Ok(ServeOutcome::NoCommand),
                BusEvent::Idle(duration) => {
                    if duration.as_micros() == 0 || duration >= remaining {
                        return Ok(ServeOutcome::NoCommand);
                    }
                    remaining = remaining.saturating_sub(duration);
                }
                BusEvent::ParityError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::ParityError));
                }
                BusEvent::FramingError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::FramingError));
                }
                BusEvent::BusContention => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::BusContention));
                }
            }
        }
    }

    async fn serve_command_after_start<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
        timeout: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        self.serve_command_after_start_with_prefix::<_, CMD, ASCII, BINARY>(
            bus,
            Vec::new(),
            timeout,
        )
        .await
    }

    async fn serve_command_after_start_with_prefix<
        B,
        const CMD: usize,
        const ASCII: usize,
        const BINARY: usize,
    >(
        &mut self,
        bus: &mut B,
        mut command: Vec<u8, CMD>,
        mut timeout: Duration,
    ) -> core::result::Result<ServeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        sdi12_bus::AsyncSetFrameMode::set_frame_mode(bus, FrameMode::Ascii7E1)
            .await
            .map_err(RuntimeError::Bus)?;
        let mut first_byte_remaining = timeout;
        loop {
            if command.last().copied() == Some(b'!') {
                break;
            }
            let byte = match sdi12_bus::AsyncReadByte::read_event(bus, timeout)
                .await
                .map_err(RuntimeError::Bus)?
            {
                BusEvent::Byte(byte) => byte,
                BusEvent::Timeout => {
                    return Ok(command_timeout_outcome(command.is_empty()));
                }
                BusEvent::Idle(duration) if command.is_empty() => {
                    if duration.as_micros() == 0 || duration >= first_byte_remaining {
                        return Ok(ServeOutcome::NoCommand);
                    }
                    first_byte_remaining = first_byte_remaining.saturating_sub(duration);
                    timeout = first_byte_remaining;
                    continue;
                }
                BusEvent::Idle(_) => return Ok(ServeOutcome::CommandTimeout),
                BusEvent::ParityError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::ParityError));
                }
                BusEvent::FramingError => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::FramingError));
                }
                BusEvent::BusContention => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::BusContention));
                }
                BusEvent::Break(_) => {
                    return Ok(ServeOutcome::InvalidCommand(ProtocolError::InvalidCommand));
                }
            };
            command
                .push(byte)
                .map_err(|_| RuntimeError::Sensor(Error::Protocol(ProtocolError::TooLong)))?;
            if byte == b'!' {
                break;
            }
            timeout = INTER_CHARACTER_MAX;
        }

        let command = match self.parse_sensor_command(command.as_slice()) {
            Ok(command) => command,
            Err(error) => return Ok(ServeOutcome::InvalidCommand(error)),
        };
        if !self.is_addressed(command.target()) {
            return Ok(ServeOutcome::IgnoredCommand);
        }
        let response_mark_started = self.runtime_command_starts_response_mark(command);
        if response_mark_started {
            sdi12_bus::AsyncBus::mark_before_response(bus)
                .await
                .map_err(RuntimeError::Bus)?;
        }
        let (action, response) = self
            .handle_parsed_command::<ASCII, BINARY>(command)
            .await
            .map_err(RuntimeError::Sensor)?;
        let outcome = match response {
            WireResponse::None => {
                if response_mark_started {
                    sdi12_bus::AsyncReleaseLine::release_line(bus)
                        .await
                        .map_err(RuntimeError::Bus)?;
                }
                return Ok(ServeOutcome::IgnoredCommand);
            }
            WireResponse::Ascii(response) => {
                self.write_runtime_response(
                    bus,
                    FrameMode::Ascii7E1,
                    response.as_bytes(),
                    response_mark_started,
                )
                .await?;
                ServeOutcome::Responded { action }
            }
            WireResponse::Binary(response) => {
                self.write_runtime_response(
                    bus,
                    FrameMode::Binary8N1,
                    response.as_slice(),
                    response_mark_started,
                )
                .await?;
                ServeOutcome::Responded { action }
            }
        };
        let completed_at = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        self.mark_runtime_action_completed(action, completed_at);
        Ok(outcome)
    }

    pub async fn serve_service_request<B, const ASCII: usize>(
        &mut self,
        bus: &mut B,
    ) -> core::result::Result<bool, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus,
    {
        let Some(response) = self
            .service_request::<ASCII>()
            .await
            .map_err(RuntimeError::Sensor)?
        else {
            return Ok(false);
        };
        self.write_runtime_response(bus, FrameMode::Ascii7E1, response.as_bytes(), false)
            .await?;
        Ok(true)
    }

    pub async fn serve_service_request_since<B, const ASCII: usize>(
        &mut self,
        bus: &mut B,
        measurement_started_at: Duration,
    ) -> core::result::Result<ServiceRequestRuntimeOutcome, RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus + sdi12_bus::AsyncMonotonicClock,
    {
        let now = sdi12_bus::AsyncMonotonicClock::now(bus)
            .await
            .map_err(RuntimeError::Bus)?;
        let elapsed = now.saturating_sub(measurement_started_at);
        match self
            .service_request_outcome::<ASCII>(Some(elapsed), MARK_BEFORE_RESPONSE)
            .await
            .map_err(RuntimeError::Sensor)?
        {
            ServiceRequestOutcome::NotRequired => Ok(ServiceRequestRuntimeOutcome::NotRequired),
            ServiceRequestOutcome::Pending => Ok(ServiceRequestRuntimeOutcome::Pending),
            ServiceRequestOutcome::Expired => Ok(ServiceRequestRuntimeOutcome::Expired),
            ServiceRequestOutcome::Ready(response) => {
                self.write_runtime_response(bus, FrameMode::Ascii7E1, response.as_bytes(), false)
                    .await?;
                Ok(ServiceRequestRuntimeOutcome::Sent)
            }
        }
    }

    async fn handle_parsed_command<const ASCII: usize, const BINARY: usize>(
        &mut self,
        command: Command<'_>,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        self.handle_parsed_command_with_value_capacity::<
            ASCII,
            BINARY,
            DEFAULT_RETAINED_ASCII_VALUES,
        >(command)
        .await
    }

    async fn handle_parsed_command_with_value_capacity<
        const ASCII: usize,
        const BINARY: usize,
        const VALUES: usize,
    >(
        &mut self,
        command: Command<'_>,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        if !self.is_addressed(command.target()) {
            return Ok((ResponseAction::Ignored, WireResponse::None));
        }

        self.apply_concurrent_abort_rule(command).await?;

        match command {
            Command::AddressQuery | Command::Acknowledge { .. } => {
                let mut out = String::new();
                sdi12_core::write_ack_response(self.inner.handler.address(), &mut out)?;
                Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
            }
            Command::SendIdentification { .. } => {
                let id = self.inner.handler.identification().await;
                let mut out = String::new();
                sdi12_core::write_identification_response(
                    self.inner.handler.address(),
                    id.compatibility,
                    id.vendor,
                    id.model,
                    id.sensor_version,
                    id.extra,
                    &mut out,
                )?;
                Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
            }
            Command::ChangeAddress { new_address, .. } => {
                let address = self
                    .inner
                    .handler
                    .set_address(new_address)
                    .await
                    .map_err(Error::Handler)?;
                let quiet_period = self.inner.handler.address_change_quiet_period(address);
                self.inner.pending = None;
                let mut out = String::new();
                sdi12_core::write_ack_response(address, &mut out)?;
                Ok((
                    ResponseAction::AddressChanged { quiet_period },
                    WireResponse::Ascii(out),
                ))
            }
            Command::StartMeasurement {
                kind,
                identify,
                parameter,
                ..
            } => {
                if let Some(parameter) = parameter {
                    self.respond_metadata::<ASCII, BINARY>(kind, parameter)
                        .await
                } else if identify {
                    self.respond_measurement_plan::<ASCII, BINARY>(kind, false)
                        .await
                } else if matches!(kind, MeasurementKind::Continuous { .. }) {
                    self.respond_continuous::<ASCII, BINARY>(kind).await
                } else {
                    self.respond_measurement_plan::<ASCII, BINARY>(kind, true)
                        .await
                }
            }
            Command::SendData {
                index,
                binary: true,
                ..
            } => self.respond_binary_data::<ASCII, BINARY>(index).await,
            Command::SendData {
                index,
                binary: false,
                ..
            } => {
                self.respond_ascii_data::<ASCII, BINARY, VALUES>(index)
                    .await
            }
            Command::Extended { body, .. } => {
                let mut out = String::new();
                let handled = self
                    .inner
                    .handler
                    .extended_command(body, &mut out)
                    .await
                    .map_err(Error::Handler)?;
                if handled {
                    Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
                } else {
                    let address = self.inner.handler.address();
                    let mut lines: Vec<&str, 16> = Vec::new();
                    let handled = self
                        .inner
                        .handler
                        .extended_text_lines(body, &mut lines)
                        .await
                        .map_err(Error::Handler)?;
                    if handled {
                        let mut out = String::new();
                        sdi12_core::write_extended_text_response(
                            address,
                            lines.as_slice(),
                            &mut out,
                        )?;
                        Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
                    } else {
                        Ok((ResponseAction::Ignored, WireResponse::None))
                    }
                }
            }
        }
    }

    async fn write_runtime_response<B>(
        &mut self,
        bus: &mut B,
        mode: FrameMode,
        bytes: &[u8],
        response_mark_started: bool,
    ) -> core::result::Result<(), RuntimeError<B::Error, H::Error>>
    where
        B: sdi12_bus::AsyncBus,
    {
        if !response_mark_started {
            sdi12_bus::AsyncBus::mark_before_response(bus)
                .await
                .map_err(RuntimeError::Bus)?;
        }
        sdi12_bus::AsyncBus::write_all(bus, mode, bytes)
            .await
            .map_err(RuntimeError::Bus)?;
        sdi12_bus::AsyncReleaseLine::release_line(bus)
            .await
            .map_err(RuntimeError::Bus)
    }

    fn is_addressed(&self, target: Target) -> bool {
        matches!(target, Target::Query) || target.address() == Some(self.inner.handler.address())
    }

    fn parse_sensor_command<'a>(&self, input: &'a [u8]) -> sdi12_core::Result<Command<'a>> {
        match sdi12_core::parse_command(input) {
            Ok(command) => Ok(command),
            Err(error) => {
                match sdi12_core::parse_extended_command_allowing_reserved_prefix(input) {
                    Ok(command @ Command::Extended { body, .. })
                        if self.inner.handler.allow_reserved_extended_command(body) =>
                    {
                        Ok(command)
                    }
                    _ => Err(error),
                }
            }
        }
    }

    fn runtime_command_starts_response_mark(&self, command: Command<'_>) -> bool {
        !matches!(command, Command::Extended { .. })
    }

    async fn apply_concurrent_abort_rule(&mut self, _command: Command<'_>) -> Result<(), H::Error> {
        let Some(pending) = self.inner.pending else {
            return Ok(());
        };
        if !pending.kind.is_concurrent() || pending.aborted {
            return Ok(());
        }

        if self
            .inner
            .handler
            .measurement_ready(pending.kind)
            .await
            .map_err(Error::Handler)?
        {
            return Ok(());
        }

        self.inner.pending = Some(PendingTransfer {
            aborted: true,
            ..pending
        });
        Ok(())
    }

    async fn apply_break_to_pending(
        &mut self,
        elapsed_since_measurement_start: Option<Duration>,
    ) -> Result<(), H::Error> {
        let Some(pending) = self.inner.pending else {
            return Ok(());
        };
        if pending.kind.is_concurrent() || pending.aborted {
            return Ok(());
        }

        if pending.service_request_required && !pending.service_request_closed {
            match elapsed_since_measurement_start {
                Some(elapsed) if elapsed >= pending.processing_time => {}
                _ => {
                    self.abort_pending_measurement();
                    return Ok(());
                }
            }
        }

        let still_processing = match elapsed_since_measurement_start {
            Some(elapsed) if elapsed >= pending.processing_time => false,
            Some(_) => !self
                .inner
                .handler
                .measurement_ready(pending.kind)
                .await
                .map_err(Error::Handler)?,
            None if pending.processing_time == Duration::zero() => false,
            None => !self
                .inner
                .handler
                .measurement_ready(pending.kind)
                .await
                .map_err(Error::Handler)?,
        };
        if still_processing {
            self.abort_pending_measurement();
        }
        Ok(())
    }

    fn abort_pending_measurement(&mut self) {
        if let Some(pending) = &mut self.inner.pending {
            if !pending.kind.is_concurrent() {
                pending.aborted = true;
            }
        }
    }

    fn active_address_change_quiet_until(&mut self, now: Duration) -> Option<Duration> {
        let until = self.inner.address_change_quiet_until?;
        if now < until {
            Some(until)
        } else {
            self.inner.address_change_quiet_until = None;
            None
        }
    }

    fn mark_pending_started_at(&mut self, started_at: Duration) {
        if let Some(pending) = &mut self.inner.pending {
            pending.started_at = Some(started_at);
        }
    }

    fn mark_runtime_action_completed(&mut self, action: ResponseAction, completed_at: Duration) {
        match action {
            ResponseAction::MeasurementStarted { .. } => self.mark_pending_started_at(completed_at),
            ResponseAction::AddressChanged {
                quiet_period: Some(period),
            } => {
                self.inner.address_change_quiet_until = Some(completed_at.saturating_add(period));
            }
            ResponseAction::AddressChanged { quiet_period: None } => {
                self.inner.address_change_quiet_until = None;
            }
            ResponseAction::Ignored | ResponseAction::Responded => {}
        }
    }

    fn command_start_timeout(mark_duration: Duration) -> Option<Duration> {
        if mark_duration >= LOW_POWER_IDLE {
            None
        } else {
            Some(SENSOR_WAKE_MAX.saturating_sub(mark_duration))
        }
    }

    async fn respond_measurement_plan<const ASCII: usize, const BINARY: usize>(
        &mut self,
        kind: MeasurementKind,
        start: bool,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let plan = if start {
            self.inner
                .handler
                .start_measurement(kind)
                .await
                .map_err(Error::Handler)?
        } else {
            self.inner
                .handler
                .identify_measurement(kind)
                .await
                .map_err(Error::Handler)?
        };
        validate_measurement_plan(kind, plan)?;
        let mut out = String::new();
        sdi12_core::write_measurement_status_response(
            self.inner.handler.address(),
            plan.seconds,
            plan.count,
            kind.count_width(),
            &mut out,
        )?;
        if start {
            self.inner.pending = pending_from_measurement_plan(kind, plan);
        }
        let action = if start {
            ResponseAction::MeasurementStarted {
                service_request_required: !kind.is_concurrent() && plan.seconds > 0,
            }
        } else {
            ResponseAction::Responded
        };
        Ok((action, WireResponse::Ascii(out)))
    }

    async fn respond_continuous<const ASCII: usize, const BINARY: usize>(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let MeasurementKind::Continuous { crc, .. } = kind else {
            unreachable!();
        };
        let mut values: Vec<AsciiValue, RESPONSE_ASCII_VALUES> = Vec::new();
        self.inner
            .handler
            .read_ascii_data(
                DataRequest {
                    kind: Some(kind),
                    index: 0,
                    crc,
                    advertised_count: None,
                },
                &mut values,
            )
            .await
            .map_err(Error::Handler)?;
        let mut out = String::new();
        sdi12_core::write_data_response_limited(
            self.inner.handler.address(),
            values.as_slice(),
            crc,
            kind.values_field_limit(),
            &mut out,
        )?;
        Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
    }

    async fn respond_ascii_data<const ASCII: usize, const BINARY: usize, const VALUES: usize>(
        &mut self,
        index: u16,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let pending = self.inner.pending.unwrap_or(PendingTransfer {
            kind: MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            crc: false,
            count: 0,
            aborted: true,
            processing_time: Duration::zero(),
            started_at: None,
            service_request_required: false,
            service_request_closed: false,
        });
        let mut values: Vec<AsciiValue, RESPONSE_ASCII_VALUES> = Vec::new();
        if !pending.aborted && pending_allows_ascii_data(pending.kind, index) {
            let request = DataRequest {
                kind: Some(pending.kind),
                index,
                crc: pending.crc,
                advertised_count: Some(pending.count),
            };
            let mut all_values: Vec<AsciiValue, VALUES> = Vec::new();
            if self
                .inner
                .handler
                .read_all_ascii_data(request, &mut all_values)
                .await
                .map_err(Error::Handler)?
            {
                enforce_advertised_count(all_values.len(), pending.count)?;
                let fragment = sdi12_core::ascii_values_fragment(
                    all_values.as_slice(),
                    pending.kind.values_field_limit(),
                    index,
                )?;
                values
                    .extend_from_slice(fragment)
                    .map_err(|_| Error::Protocol(ProtocolError::TooManyValues))?;
            } else {
                self.inner
                    .handler
                    .read_ascii_data(request, &mut values)
                    .await
                    .map_err(Error::Handler)?;
                enforce_advertised_count(values.len(), pending.count)?;
            }
        }
        let mut out = String::new();
        sdi12_core::write_data_response_limited(
            self.inner.handler.address(),
            values.as_slice(),
            pending.crc,
            pending.kind.values_field_limit(),
            &mut out,
        )?;
        Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
    }

    async fn respond_binary_data<const ASCII: usize, const BINARY: usize>(
        &mut self,
        index: u16,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let mut payload: Vec<u8, BINARY> = Vec::new();
        let info = match self.inner.pending {
            Some(pending)
                if !pending.aborted
                    && matches!(pending.kind, MeasurementKind::HighVolumeBinary) =>
            {
                let request = BinaryDataRequest {
                    kind: Some(pending.kind),
                    index,
                    advertised_count: Some(pending.count),
                };
                self.inner
                    .handler
                    .read_binary_data(request, &mut payload)
                    .await
                    .map_err(Error::Handler)?
            }
            _ => BinaryDataInfo {
                data_type: BinaryDataType::InvalidRequest,
            },
        };
        if let Some(pending) = self.inner.pending
            && !pending.aborted
            && matches!(pending.kind, MeasurementKind::HighVolumeBinary)
        {
            enforce_binary_advertised_count(info.data_type, payload.len(), pending.count)?;
        }
        let mut out = Vec::new();
        sdi12_core::write_binary_packet(
            self.inner.handler.address(),
            info.data_type,
            payload.as_slice(),
            &mut out,
        )?;
        Ok((ResponseAction::Responded, WireResponse::Binary(out)))
    }

    async fn respond_metadata<const ASCII: usize, const BINARY: usize>(
        &mut self,
        kind: MeasurementKind,
        parameter: u16,
    ) -> Result<(ResponseAction, WireResponse<ASCII, BINARY>), H::Error> {
        let address = self.inner.handler.address();
        let mut fields: Vec<&str, 16> = Vec::new();
        self.inner
            .handler
            .metadata_fields(kind, parameter, &mut fields)
            .await
            .map_err(Error::Handler)?;
        let mut out = String::new();
        if fields.is_empty() {
            sdi12_core::write_metadata_invalid_parameter_response(
                address,
                kind.expects_data_crc(),
                &mut out,
            )?;
        } else {
            sdi12_core::write_metadata_response(
                address,
                fields.as_slice(),
                kind.expects_data_crc(),
                &mut out,
            )?;
        }
        Ok((ResponseAction::Responded, WireResponse::Ascii(out)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdi12_core::BinaryValue;

    struct MockSensor {
        address: Address,
        measurement_seconds: u16,
        address_change_quiet_period: Option<Duration>,
    }

    impl MockSensor {
        fn new() -> Self {
            Self {
                address: Address::zero(),
                measurement_seconds: 0,
                address_change_quiet_period: None,
            }
        }

        fn delayed() -> Self {
            Self {
                address: Address::zero(),
                measurement_seconds: 1,
                address_change_quiet_period: None,
            }
        }

        #[allow(dead_code)]
        fn quiet_after_address_change() -> Self {
            Self {
                address: Address::zero(),
                measurement_seconds: 0,
                address_change_quiet_period: Some(ADDRESS_CHANGE_QUIET_PERIOD),
            }
        }
    }

    #[test]
    fn response_action_reports_no_break_data_window_only_for_immediate_data() {
        assert!(
            ResponseAction::MeasurementStarted {
                service_request_required: false
            }
            .opens_no_break_data_window()
        );
        assert!(
            !ResponseAction::MeasurementStarted {
                service_request_required: true
            }
            .opens_no_break_data_window()
        );
        assert!(!ResponseAction::Responded.opens_no_break_data_window());
        assert!(
            !ResponseAction::AddressChanged { quiet_period: None }.opens_no_break_data_window()
        );
        assert!(!ResponseAction::Ignored.opens_no_break_data_window());
    }

    #[test]
    fn serve_outcome_reports_no_break_data_window_from_response_action() {
        assert!(
            ServeOutcome::Responded {
                action: ResponseAction::MeasurementStarted {
                    service_request_required: false
                }
            }
            .opens_no_break_data_window()
        );
        assert!(
            !ServeOutcome::Responded {
                action: ResponseAction::MeasurementStarted {
                    service_request_required: true
                }
            }
            .opens_no_break_data_window()
        );
        assert!(!ServeOutcome::NoCommand.opens_no_break_data_window());
        assert!(
            ServeOutcome::Responded {
                action: ResponseAction::Responded
            }
            .keeps_awake_window()
        );
        assert!(ServeOutcome::InvalidCommand(ProtocolError::FramingError).keeps_awake_window());
        assert!(!ServeOutcome::NoBreak.keeps_awake_window());
    }

    impl SensorHandler for MockSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            self.address
        }

        fn set_address(
            &mut self,
            new_address: Address,
        ) -> core::result::Result<Address, Self::Error> {
            self.address = new_address;
            Ok(new_address)
        }

        fn address_change_quiet_period(&self, _address: Address) -> Option<Duration> {
            self.address_change_quiet_period
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "MOCK01",
                sensor_version: "0.1",
                extra: "SN1",
            }
        }

        fn identify_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(match kind {
                MeasurementKind::HighVolumeAscii => MeasurementPlan {
                    seconds: 0,
                    count: 2,
                },
                MeasurementKind::HighVolumeBinary => MeasurementPlan {
                    seconds: 5,
                    count: 4,
                },
                MeasurementKind::Concurrent { .. } => MeasurementPlan {
                    seconds: 10,
                    count: 99,
                },
                _ => MeasurementPlan {
                    seconds: self.measurement_seconds,
                    count: 1,
                },
            })
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            let values: &[&str] = match (request.kind, request.index) {
                (
                    Some(
                        MeasurementKind::Concurrent { .. }
                        | MeasurementKind::Continuous { .. }
                        | MeasurementKind::HighVolumeAscii,
                    ),
                    0,
                ) => &["+3.14", "+2.718"],
                (
                    Some(
                        MeasurementKind::Concurrent { .. }
                        | MeasurementKind::Continuous { .. }
                        | MeasurementKind::HighVolumeAscii,
                    ),
                    _,
                ) => &["+1.414", "+0"],
                (_, 0) => &["+3.14"],
                _ => &["+1.414"],
            };
            for value in values {
                out.push(AsciiValue::new(value).unwrap()).ok();
            }
            Ok(())
        }

        fn read_binary_data<const N: usize>(
            &mut self,
            _request: BinaryDataRequest,
            out: &mut Vec<u8, N>,
        ) -> core::result::Result<BinaryDataInfo, Self::Error> {
            out.extend_from_slice(&(-1_i16).to_le_bytes()).ok();
            out.extend_from_slice(&1_i16.to_le_bytes()).ok();
            Ok(BinaryDataInfo {
                data_type: BinaryDataType::I16,
            })
        }

        fn metadata_fields<'a, const N: usize>(
            &'a mut self,
            _kind: MeasurementKind,
            parameter: u16,
            out: &mut Vec<&'a str, N>,
        ) -> core::result::Result<(), Self::Error> {
            if parameter == 1 {
                out.push("PR").ok();
                out.push("mm").ok();
                out.push("precipitation rate per day").ok();
            }
            Ok(())
        }

        fn extended_text_lines<'a, const N: usize>(
            &'a mut self,
            body: &str,
            out: &mut Vec<&'a str, N>,
        ) -> core::result::Result<bool, Self::Error> {
            if body != "XHELP" {
                return Ok(false);
            }
            out.push("This is the first line of text.").ok();
            out.push("This is the second line of text.").ok();
            out.push("This is the third and final line of text.").ok();
            Ok(true)
        }
    }

    struct UnsupportedSensor;

    impl SensorHandler for UnsupportedSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "UNSUPP",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan::unavailable())
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            _out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct ZeroCountSensor {
        data_calls: u8,
    }

    impl SensorHandler for ZeroCountSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "ZEROCT",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan::unavailable())
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            _out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            self.data_calls = self.data_calls.saturating_add(1);
            Ok(())
        }
    }

    #[derive(Default)]
    struct InvalidStatusSensor {
        data_calls: u8,
    }

    impl SensorHandler for InvalidStatusSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "BADSTS",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan {
                seconds: 0,
                count: 10,
            })
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            _out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            self.data_calls = self.data_calls.saturating_add(1);
            Ok(())
        }
    }

    struct ReadyLaterSensor {
        ready_calls: u8,
        ready_after: u8,
    }

    impl SensorHandler for ReadyLaterSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "READY1",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan {
                seconds: 1,
                count: 1,
            })
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn measurement_ready(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<bool, Self::Error> {
            self.ready_calls += 1;
            Ok(self.ready_calls >= self.ready_after)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            out.push(AsciiValue::new("+1").unwrap()).ok();
            Ok(())
        }
    }

    #[derive(Default)]
    struct KindAwareSensor {
        started: Option<MeasurementKind>,
        identify_calls: u8,
        start_calls: u8,
    }

    impl SensorHandler for KindAwareSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "KIND01",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_calls += 1;
            Ok(MeasurementPlan {
                seconds: 0,
                count: match kind {
                    MeasurementKind::Concurrent { .. } => 2,
                    _ => 1,
                },
            })
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.start_calls += 1;
            self.started = Some(kind);
            Ok(MeasurementPlan {
                seconds: 0,
                count: match kind {
                    MeasurementKind::Concurrent { .. } => 2,
                    _ => 1,
                },
            })
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            let value = match request.kind {
                Some(MeasurementKind::Measurement { .. }) => "+1",
                Some(MeasurementKind::Concurrent { .. }) => "+2",
                Some(MeasurementKind::Verification) => "+3",
                _ => "+0",
            };
            out.push(AsciiValue::new(value).unwrap()).ok();
            Ok(())
        }
    }

    struct WholeAsciiSensor;

    impl SensorHandler for WholeAsciiSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "WHOLE1",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan {
                seconds: 0,
                count: 5,
            })
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            _out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            Ok(())
        }

        fn read_all_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<bool, Self::Error> {
            for value in ["+1000000", "+2000000", "+3000000", "+4000000", "+5000000"] {
                out.push(AsciiValue::new(value).unwrap()).ok();
            }
            Ok(true)
        }
    }

    struct LargeWholeAsciiSensor;

    impl SensorHandler for LargeWholeAsciiSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "WHOLE2",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan {
                seconds: 0,
                count: 100,
            })
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            _out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            Ok(())
        }

        fn read_all_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<bool, Self::Error> {
            for _ in 0..100 {
                out.push(AsciiValue::new("+1000000").unwrap()).unwrap();
            }
            Ok(true)
        }
    }

    struct OverrunAsciiSensor {
        retained: bool,
    }

    impl SensorHandler for OverrunAsciiSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "OVRUN1",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan {
                seconds: 0,
                count: 1,
            })
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            out.push(AsciiValue::new("+1").unwrap()).unwrap();
            out.push(AsciiValue::new("+2").unwrap()).unwrap();
            Ok(())
        }

        fn read_all_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<bool, Self::Error> {
            if !self.retained {
                return Ok(false);
            }
            out.push(AsciiValue::new("+1").unwrap()).unwrap();
            out.push(AsciiValue::new("+2").unwrap()).unwrap();
            Ok(true)
        }
    }

    struct OverrunBinarySensor;

    impl SensorHandler for OverrunBinarySensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "OVRUN2",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan {
                seconds: 0,
                count: 1,
            })
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            _out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            Ok(())
        }

        fn read_binary_data<const N: usize>(
            &mut self,
            request: BinaryDataRequest,
            out: &mut Vec<u8, N>,
        ) -> core::result::Result<BinaryDataInfo, Self::Error> {
            assert_eq!(request.kind, Some(MeasurementKind::HighVolumeBinary));
            assert_eq!(request.index, 0);
            assert_eq!(request.advertised_count, Some(1));
            out.extend_from_slice(&1_i16.to_le_bytes()).ok();
            out.extend_from_slice(&2_i16.to_le_bytes()).ok();
            Ok(BinaryDataInfo {
                data_type: BinaryDataType::I16,
            })
        }
    }

    struct ReservedExtendedSensor;

    impl SensorHandler for ReservedExtendedSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "RSVEXT",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan::unavailable())
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            _out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            Ok(())
        }

        fn allow_reserved_extended_command(&self, body: &str) -> bool {
            body == "MEASURE"
        }

        fn extended_command<const N: usize>(
            &mut self,
            body: &str,
            out: &mut String<N>,
        ) -> core::result::Result<bool, Self::Error> {
            if body != "MEASURE" {
                return Ok(false);
            }
            out.push_str("0OK\r\n").unwrap();
            Ok(true)
        }
    }

    #[derive(Default)]
    struct RetainedSensor {
        generation: u8,
        start_calls: u8,
    }

    impl SensorHandler for RetainedSensor {
        type Error = core::convert::Infallible;

        fn address(&self) -> Address {
            Address::zero()
        }

        fn identification(&self) -> IdentificationParts<'_> {
            IdentificationParts {
                compatibility: Version::new(1, 4),
                vendor: "RUSTSDI ",
                model: "RETAIN",
                sensor_version: "0.1",
                extra: "",
            }
        }

        fn identify_measurement(
            &mut self,
            _kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            Ok(MeasurementPlan::immediate(1))
        }

        fn start_measurement(
            &mut self,
            kind: MeasurementKind,
        ) -> core::result::Result<MeasurementPlan, Self::Error> {
            self.start_calls += 1;
            self.generation = self.generation.saturating_add(1);
            self.identify_measurement(kind)
        }

        fn read_ascii_data<const N: usize>(
            &mut self,
            _request: DataRequest,
            out: &mut Vec<AsciiValue, N>,
        ) -> core::result::Result<(), Self::Error> {
            let value = match self.generation {
                0 => "+0",
                1 => "+1",
                2 => "+2",
                _ => "+9",
            };
            out.push(AsciiValue::new(value).unwrap()).ok();
            Ok(())
        }
    }

    #[test]
    fn responds_to_basic_commands() {
        let mut responder = Responder::new(MockSensor::new());
        let (_, response) = responder.handle_command::<64, 64>(b"0!").unwrap();
        assert_eq!(response.as_ascii(), Some("0\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0A1!").unwrap();
        assert_eq!(response.as_ascii(), Some("1\r\n"));
        assert!(
            responder
                .handle_command::<64, 64>(b"0!")
                .unwrap()
                .1
                .is_none()
        );
        assert_eq!(
            responder
                .handle_command::<64, 64>(b"1!")
                .unwrap()
                .1
                .as_ascii(),
            Some("1\r\n")
        );
    }

    #[test]
    fn responds_to_identification() {
        let mut responder = Responder::new(MockSensor::new());
        let (_, response) = responder.handle_command::<64, 64>(b"0I!").unwrap();
        assert_eq!(response.as_ascii(), Some("014RUSTSDI MOCK010.1SN1\r\n"));
    }

    #[test]
    fn starts_measurement_and_returns_data_with_crc() {
        let mut responder = Responder::new(MockSensor::new());
        let (action, response) = responder.handle_command::<64, 64>(b"0MC!").unwrap();
        assert_eq!(
            action,
            ResponseAction::MeasurementStarted {
                service_request_required: false
            }
        );
        assert_eq!(response.as_ascii(), Some("00001\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        let line = response.as_ascii().unwrap();
        let parsed = sdi12_core::parse_data_response::<8>(line.as_bytes(), true).unwrap();
        assert_eq!(parsed.values[0].as_str(), "+3.14");
    }

    #[test]
    fn identify_measurement_reports_status_without_replacing_pending_data() {
        let mut responder = Responder::new(KindAwareSensor::default());

        let (_, response) = responder.handle_command::<64, 64>(b"0M!").unwrap();
        assert_eq!(response.as_ascii(), Some("00001\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0IC!").unwrap();
        assert_eq!(response.as_ascii(), Some("000002\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        let parsed =
            sdi12_core::parse_data_response::<4>(response.as_ascii().unwrap().as_bytes(), false)
                .unwrap();
        assert_eq!(parsed.values[0].as_str(), "+1");

        let sensor = responder.into_inner();
        assert_eq!(sensor.start_calls, 1);
        assert_eq!(sensor.identify_calls, 1);
        assert_eq!(
            sensor.started,
            Some(MeasurementKind::Measurement {
                index: 0,
                crc: false
            })
        );
    }

    #[test]
    fn identify_measurement_without_pending_data_does_not_start_data_transfer() {
        let mut responder = Responder::new(KindAwareSensor::default());

        let (_, response) = responder.handle_command::<64, 64>(b"0IM!").unwrap();
        assert_eq!(response.as_ascii(), Some("00001\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        assert_eq!(response.as_ascii(), Some("0\r\n"));

        let sensor = responder.into_inner();
        assert_eq!(sensor.start_calls, 0);
        assert_eq!(sensor.identify_calls, 1);
        assert_eq!(sensor.started, None);
    }

    #[test]
    fn verification_starts_diagnostic_transfer() {
        let mut responder = Responder::new(KindAwareSensor::default());

        let (_, response) = responder.handle_command::<64, 64>(b"0V!").unwrap();
        assert_eq!(response.as_ascii(), Some("00001\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        let parsed =
            sdi12_core::parse_data_response::<4>(response.as_ascii().unwrap().as_bytes(), false)
                .unwrap();
        assert_eq!(parsed.values[0].as_str(), "+3");

        let sensor = responder.into_inner();
        assert_eq!(sensor.start_calls, 1);
        assert_eq!(sensor.started, Some(MeasurementKind::Verification));
    }

    #[test]
    fn responder_fragments_retained_ascii_values_without_splitting_values() {
        let mut responder = Responder::new(WholeAsciiSensor);
        let (_, response) = responder.handle_command::<64, 64>(b"0M!").unwrap();
        assert_eq!(response.as_ascii(), Some("00005\r\n"));

        let (_, response) = responder.handle_command::<96, 64>(b"0D0!").unwrap();
        let first =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), false)
                .unwrap();
        assert_eq!(first.values.len(), 4);
        assert_eq!(first.raw_values_len, 32);

        let (_, response) = responder.handle_command::<32, 64>(b"0D1!").unwrap();
        let second =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), false)
                .unwrap();
        assert_eq!(second.values.len(), 1);
        assert_eq!(second.values[0].as_str(), "+5000000");

        let (_, response) = responder.handle_command::<8, 64>(b"0D2!").unwrap();
        assert_eq!(response.as_ascii(), Some("0\r\n"));
    }

    #[test]
    fn responder_managed_high_volume_ascii_fragments_above_d9_with_explicit_capacity() {
        let mut responder = Responder::new(LargeWholeAsciiSensor);
        let (_, response) = responder
            .handle_command_with_value_capacity::<96, 64, 128>(b"0HA!")
            .unwrap();
        assert_eq!(response.as_ascii(), Some("0000100\r\n"));

        let (_, response) = responder
            .handle_command_with_value_capacity::<96, 64, 128>(b"0D10!")
            .unwrap();
        let parsed = sdi12_core::parse_data_response_limited::<16>(
            response.as_ascii().unwrap().as_bytes(),
            true,
            sdi12_core::ValuesFieldLimit::Large,
        )
        .unwrap();

        assert_eq!(parsed.values.len(), 9);
        assert_eq!(parsed.raw_values_len, 72);
        assert!(
            parsed
                .values
                .iter()
                .all(|value| value.as_str() == "+1000000")
        );
    }

    #[test]
    fn responder_rejects_ascii_fragment_exceeding_advertised_count() {
        let mut responder = Responder::new(OverrunAsciiSensor { retained: false });
        let (_, response) = responder.handle_command::<64, 64>(b"0M!").unwrap();
        assert_eq!(response.as_ascii(), Some("00001\r\n"));

        let error = responder.handle_command::<64, 64>(b"0D0!").unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::TooManyValues));
    }

    #[test]
    fn responder_rejects_retained_ascii_values_exceeding_advertised_count() {
        let mut responder = Responder::new(OverrunAsciiSensor { retained: true });
        let (_, response) = responder.handle_command::<64, 64>(b"0M!").unwrap();
        assert_eq!(response.as_ascii(), Some("00001\r\n"));

        let error = responder
            .handle_command_with_value_capacity::<64, 64, 4>(b"0D0!")
            .unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::TooManyValues));
    }

    #[test]
    fn repeated_d_commands_return_retained_data_until_next_measurement() {
        let mut responder = Responder::new(RetainedSensor::default());

        responder.handle_command::<64, 64>(b"0M!").unwrap();
        let (_, first) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        let (_, repeated) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        responder.handle_command::<64, 64>(b"0M!").unwrap();
        let (_, replaced) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(first.as_ascii(), Some("0+1\r\n"));
        assert_eq!(repeated.as_ascii(), Some("0+1\r\n"));
        assert_eq!(replaced.as_ascii(), Some("0+2\r\n"));
        let sensor = responder.into_inner();
        assert_eq!(sensor.start_calls, 2);
    }

    #[test]
    fn ordinary_measurements_reject_d_indices_above_nine() {
        let mut responder = Responder::new(RetainedSensor::default());

        responder.handle_command::<64, 64>(b"0M!").unwrap();
        let (_, out_of_range) = responder.handle_command::<64, 64>(b"0D10!").unwrap();
        let (_, valid) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(out_of_range.as_ascii(), Some("0\r\n"));
        assert_eq!(valid.as_ascii(), Some("0+1\r\n"));
    }

    #[test]
    fn crc_measurement_returns_same_values_as_non_crc_variant() {
        let mut plain = Responder::new(MockSensor::new());
        plain.handle_command::<64, 64>(b"0M!").unwrap();
        let (_, response) = plain.handle_command::<64, 64>(b"0D0!").unwrap();
        let plain_data =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), false)
                .unwrap();

        let mut crc = Responder::new(MockSensor::new());
        crc.handle_command::<64, 64>(b"0MC!").unwrap();
        let (_, response) = crc.handle_command::<64, 64>(b"0D0!").unwrap();
        let crc_data =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), true)
                .unwrap();

        assert_eq!(plain_data.values, crc_data.values);
    }

    #[test]
    fn service_request_is_one_shot_only_when_required() {
        let mut delayed = Responder::new(MockSensor::delayed());
        let (action, response) = delayed.handle_command::<64, 64>(b"0M!").unwrap();
        assert_eq!(
            action,
            ResponseAction::MeasurementStarted {
                service_request_required: true
            }
        );
        assert_eq!(response.as_ascii(), Some("00011\r\n"));
        assert_eq!(
            delayed.service_request::<8>().unwrap().as_deref(),
            Some("0\r\n")
        );
        assert!(delayed.service_request::<8>().unwrap().is_none());

        let mut immediate = Responder::new(MockSensor::new());
        let (action, _) = immediate.handle_command::<64, 64>(b"0M!").unwrap();
        assert_eq!(
            action,
            ResponseAction::MeasurementStarted {
                service_request_required: false
            }
        );
        assert!(immediate.service_request::<8>().unwrap().is_none());

        let mut concurrent = Responder::new(MockSensor::new());
        let (action, _) = concurrent.handle_command::<64, 64>(b"0C!").unwrap();
        assert_eq!(
            action,
            ResponseAction::MeasurementStarted {
                service_request_required: false
            }
        );
        assert!(concurrent.service_request::<8>().unwrap().is_none());
    }

    #[test]
    fn pending_transfer_accessor_reports_service_request_timing_inputs() {
        let mut responder = Responder::new(MockSensor::delayed());
        let (action, _) = responder.handle_command::<64, 64>(b"0M!").unwrap();
        assert_eq!(
            action,
            ResponseAction::MeasurementStarted {
                service_request_required: true
            }
        );

        let pending = responder.pending_transfer().unwrap();
        assert_eq!(
            pending.kind,
            MeasurementKind::Measurement {
                index: 0,
                crc: false
            }
        );
        assert_eq!(pending.count, 1);
        assert_eq!(pending.processing_time, Duration::from_millis(1_000));
        assert_eq!(pending.started_at, None);
        assert!(pending.service_request_required);
        assert!(!pending.service_request_closed);
        assert!(!pending.aborted);
    }

    #[test]
    fn service_request_waits_until_measurement_ready() {
        let mut responder = Responder::new(ReadyLaterSensor {
            ready_calls: 0,
            ready_after: 2,
        });
        let (action, response) = responder.handle_command::<64, 64>(b"0M!").unwrap();
        assert_eq!(
            action,
            ResponseAction::MeasurementStarted {
                service_request_required: true
            }
        );
        assert_eq!(response.as_ascii(), Some("00011\r\n"));

        assert!(responder.service_request::<8>().unwrap().is_none());
        assert_eq!(
            responder.service_request::<8>().unwrap().as_deref(),
            Some("0\r\n")
        );
        assert!(responder.service_request::<8>().unwrap().is_none());

        let sensor = responder.into_inner();
        assert_eq!(sensor.ready_calls, 2);
    }

    #[test]
    fn timed_service_request_reports_pending_then_ready_before_ttt() {
        let mut responder = Responder::new(ReadyLaterSensor {
            ready_calls: 0,
            ready_after: 2,
        });
        responder.handle_command::<64, 64>(b"0M!").unwrap();

        assert_eq!(
            responder
                .service_request_after_elapsed::<8>(Duration::from_millis(250))
                .unwrap(),
            ServiceRequestOutcome::Pending
        );

        let outcome = responder
            .service_request_after_elapsed::<8>(Duration::from_millis(975))
            .unwrap();
        match outcome {
            ServiceRequestOutcome::Ready(response) => assert_eq!(response.as_str(), "0\r\n"),
            other => panic!("unexpected service request outcome: {other:?}"),
        }
        assert_eq!(
            responder
                .service_request_after_elapsed::<8>(Duration::from_millis(975))
                .unwrap(),
            ServiceRequestOutcome::NotRequired
        );

        let sensor = responder.into_inner();
        assert_eq!(sensor.ready_calls, 2);
    }

    #[test]
    fn timed_service_request_expires_at_ttt_boundary() {
        let mut responder = Responder::new(MockSensor::delayed());
        responder.handle_command::<64, 64>(b"0M!").unwrap();

        assert_eq!(
            responder
                .service_request_after_elapsed::<8>(Duration::from_millis(1_000))
                .unwrap(),
            ServiceRequestOutcome::Expired
        );
        assert!(responder.service_request::<8>().unwrap().is_none());
    }

    #[test]
    fn timed_service_request_expires_when_response_cannot_finish_before_ttt() {
        let mut responder = Responder::new(MockSensor::delayed());
        responder.handle_command::<64, 64>(b"0M!").unwrap();

        assert_eq!(
            responder
                .service_request_after_elapsed::<8>(Duration::from_millis(976))
                .unwrap(),
            ServiceRequestOutcome::Expired
        );
        assert!(responder.service_request::<8>().unwrap().is_none());
    }

    #[test]
    fn service_request_encode_failure_does_not_consume_one_shot() {
        let mut responder = Responder::new(MockSensor::delayed());
        responder.handle_command::<64, 64>(b"0M!").unwrap();

        let error = responder.service_request::<1>().unwrap_err();
        assert_eq!(error, Error::Protocol(ProtocolError::TooLong));
        assert_eq!(
            responder.service_request::<8>().unwrap().as_deref(),
            Some("0\r\n")
        );
        assert!(responder.service_request::<8>().unwrap().is_none());
    }

    #[test]
    fn crc_concurrent_and_continuous_commands_append_crc() {
        let mut responder = Responder::new(MockSensor::new());

        responder.handle_command::<64, 64>(b"0CC!").unwrap();
        let (_, response) = responder.handle_command::<96, 64>(b"0D0!").unwrap();
        let parsed =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), true)
                .unwrap();
        assert_eq!(parsed.values[0].as_str(), "+3.14");

        responder.handle_command::<64, 64>(b"0CC9!").unwrap();
        let (_, response) = responder.handle_command::<96, 64>(b"0D0!").unwrap();
        let parsed =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), true)
                .unwrap();
        assert_eq!(parsed.values[0].as_str(), "+3.14");

        let (_, response) = responder.handle_command::<96, 64>(b"0RC0!").unwrap();
        let parsed =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), true)
                .unwrap();
        assert_eq!(parsed.values[1].as_str(), "+2.718");

        let (_, response) = responder.handle_command::<96, 64>(b"0RC9!").unwrap();
        let parsed =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), true)
                .unwrap();
        assert_eq!(parsed.values[1].as_str(), "+2.718");
    }

    #[test]
    fn metadata_command_returns_csv_response() {
        let mut responder = Responder::new(MockSensor::new());
        let (_, response) = responder.handle_command::<96, 64>(b"0IM_001!").unwrap();
        assert_eq!(
            response.as_ascii(),
            Some("0,PR,mm,precipitation rate per day;\r\n")
        );
    }

    #[test]
    fn metadata_invalid_parameter_uses_crc_when_command_requires_it() {
        let mut responder = Responder::new(MockSensor::new());

        let (_, response) = responder.handle_command::<16, 64>(b"0IM_002!").unwrap();
        assert_eq!(response.as_ascii(), Some("0\r\n"));

        let (_, response) = responder.handle_command::<16, 64>(b"0IMC_002!").unwrap();
        let line = response.as_ascii().unwrap();
        let parsed = sdi12_core::parse_metadata_response::<4>(line.as_bytes(), true).unwrap();
        assert!(parsed.fields.is_empty());
        assert_eq!(parsed.crc, Some(sdi12_core::crc16(b"0")));
    }

    #[test]
    fn extended_command_returns_multi_line_text() {
        let mut responder = Responder::new(MockSensor::new());
        let (_, response) = responder.handle_command::<192, 64>(b"0XHELP!").unwrap();
        let parsed =
            sdi12_core::parse_extended_text_response::<4>(response.as_ascii().unwrap().as_bytes())
                .unwrap();
        assert_eq!(parsed.address, Address::zero());
        assert_eq!(parsed.lines.len(), 3);
        assert_eq!(parsed.lines[2], "This is the third and final line of text.");
    }

    #[test]
    fn reserved_letter_extended_commands_are_strict_by_default() {
        let mut responder = Responder::new(MockSensor::new());

        let error = responder
            .handle_command::<64, 64>(b"0MEASURE!")
            .unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::InvalidCommand));
    }

    #[test]
    fn reserved_letter_extended_commands_route_with_handler_opt_in() {
        let mut responder = Responder::new(ReservedExtendedSensor);

        let (_, response) = responder.handle_command::<64, 64>(b"0MEASURE!").unwrap();

        assert_eq!(response.as_ascii(), Some("0OK\r\n"));
    }

    #[test]
    fn binary_high_volume_packet_round_trip() {
        let mut responder = Responder::new(MockSensor::new());
        responder.handle_command::<64, 64>(b"0HB!").unwrap();
        let (_, response) = responder.handle_command::<64, 64>(b"0DB0!").unwrap();
        let packet = sdi12_core::parse_binary_packet(response.as_binary().unwrap()).unwrap();
        let values = packet.decode_values::<4>().unwrap();
        assert_eq!(values[0], BinaryValue::I16(-1));
        assert_eq!(values[1], BinaryValue::I16(1));
    }

    #[test]
    fn responder_rejects_binary_packet_exceeding_advertised_count() {
        let mut responder = Responder::new(OverrunBinarySensor);
        let (_, response) = responder.handle_command::<64, 64>(b"0HB!").unwrap();
        assert_eq!(response.as_ascii(), Some("0000001\r\n"));

        let error = responder.handle_command::<64, 64>(b"0DB0!").unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::TooManyValues));
    }

    #[test]
    fn high_volume_ascii_returns_three_digit_status_and_crc_data() {
        let mut responder = Responder::new(MockSensor::new());
        let (_, response) = responder.handle_command::<64, 64>(b"0HA!").unwrap();
        assert_eq!(response.as_ascii(), Some("0000002\r\n"));

        let (_, response) = responder.handle_command::<96, 64>(b"0D0!").unwrap();
        let parsed = sdi12_core::parse_data_response_limited::<4>(
            response.as_ascii().unwrap().as_bytes(),
            true,
            sdi12_core::ValuesFieldLimit::Large,
        )
        .unwrap();
        assert_eq!(parsed.values.len(), 2);
        assert_eq!(parsed.values[0].as_str(), "+3.14");
    }

    #[test]
    fn identify_high_volume_reports_status_without_starting_transfer() {
        let mut responder = Responder::new(MockSensor::new());

        let (_, response) = responder.handle_command::<64, 64>(b"0IHA!").unwrap();
        assert_eq!(response.as_ascii(), Some("0000002\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0IHB!").unwrap();
        assert_eq!(response.as_ascii(), Some("0005004\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        assert_eq!(response.as_ascii(), Some("0\r\n"));
    }

    #[test]
    fn unsupported_high_volume_commands_return_zero_count_status() {
        let mut responder = Responder::new(UnsupportedSensor);

        let (_, response) = responder.handle_command::<64, 64>(b"0HA!").unwrap();
        assert_eq!(response.as_ascii(), Some("0000000\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0HB!").unwrap();
        assert_eq!(response.as_ascii(), Some("0000000\r\n"));
    }

    #[test]
    fn zero_count_start_does_not_create_data_transfer() {
        let mut responder = Responder::new(ZeroCountSensor::default());

        let (_, response) = responder.handle_command::<64, 64>(b"0HA!").unwrap();
        assert_eq!(response.as_ascii(), Some("0000000\r\n"));
        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(response.as_ascii(), Some("0\r\n"));
        assert_eq!(responder.into_inner().data_calls, 0);
    }

    #[test]
    fn base_measurement_zero_count_is_invalid_and_does_not_create_data_transfer() {
        let mut responder = Responder::new(ZeroCountSensor::default());

        let error = responder.handle_command::<64, 64>(b"0M!").unwrap_err();
        assert_eq!(error, Error::Protocol(ProtocolError::InvalidNumber));

        let error = responder.handle_command::<64, 64>(b"0C!").unwrap_err();
        assert_eq!(error, Error::Protocol(ProtocolError::InvalidNumber));

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(response.as_ascii(), Some("0\r\n"));
        assert_eq!(responder.into_inner().data_calls, 0);
    }

    #[test]
    fn invalid_measurement_status_does_not_create_data_transfer() {
        let mut responder = Responder::new(InvalidStatusSensor::default());

        let error = responder.handle_command::<64, 64>(b"0M!").unwrap_err();
        assert_eq!(error, Error::Protocol(ProtocolError::InvalidNumber));

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(response.as_ascii(), Some("0\r\n"));
        assert_eq!(responder.into_inner().data_calls, 0);
    }

    #[test]
    fn unsupported_indexed_measurement_commands_return_zero_count_status() {
        let mut responder = Responder::new(UnsupportedSensor);

        let (_, response) = responder.handle_command::<64, 64>(b"0M1!").unwrap();
        assert_eq!(response.as_ascii(), Some("00000\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0MC9!").unwrap();
        assert_eq!(response.as_ascii(), Some("00000\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0C1!").unwrap();
        assert_eq!(response.as_ascii(), Some("000000\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0CC9!").unwrap();
        assert_eq!(response.as_ascii(), Some("000000\r\n"));
    }

    #[test]
    fn unsupported_continuous_measurement_returns_address_only_response() {
        let mut responder = Responder::new(UnsupportedSensor);

        let (_, response) = responder.handle_command::<64, 64>(b"0R0!").unwrap();
        assert_eq!(response.as_ascii(), Some("0\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0RC0!").unwrap();
        let parsed =
            sdi12_core::parse_data_response::<4>(response.as_ascii().unwrap().as_bytes(), true)
                .unwrap();
        assert!(parsed.values.is_empty());
        assert_eq!(parsed.crc, Some(sdi12_core::crc16(b"0")));
    }

    #[test]
    fn break_does_not_abort_immediate_non_concurrent_measurement() {
        let mut responder = Responder::new(MockSensor::new());
        responder.handle_command::<64, 64>(b"0M!").unwrap();
        responder.on_break().unwrap();
        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        assert_eq!(response.as_ascii(), Some("0+3.14\r\n"));
    }

    #[test]
    fn break_aborts_processing_non_concurrent_measurement() {
        let mut responder = Responder::new(ReadyLaterSensor {
            ready_calls: 0,
            ready_after: 10,
        });
        responder.handle_command::<64, 64>(b"0M!").unwrap();
        responder.on_break().unwrap();
        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        assert_eq!(response.as_ascii(), Some("0\r\n"));
    }

    #[test]
    fn break_before_service_request_aborts_ready_unannounced_measurement() {
        let mut responder = Responder::new(ReadyLaterSensor {
            ready_calls: 0,
            ready_after: 1,
        });
        responder.handle_command::<64, 64>(b"0M!").unwrap();

        responder
            .on_break_after_elapsed(Duration::from_millis(100))
            .unwrap();
        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(response.as_ascii(), Some("0\r\n"));
    }

    #[test]
    fn same_address_command_aborts_concurrent_measurement() {
        let mut responder = Responder::new(ReadyLaterSensor {
            ready_calls: 0,
            ready_after: 10,
        });
        responder.handle_command::<64, 64>(b"0C!").unwrap();

        let (action, response) = responder.handle_command::<64, 64>(b"0!").unwrap();
        assert_eq!(action, ResponseAction::Responded);
        assert_eq!(response.as_ascii(), Some("0\r\n"));

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        assert_eq!(response.as_ascii(), Some("0\r\n"));
    }

    #[test]
    fn early_d_command_aborts_concurrent_measurement() {
        let mut responder = Responder::new(ReadyLaterSensor {
            ready_calls: 0,
            ready_after: 10,
        });
        responder.handle_command::<64, 64>(b"0C!").unwrap();

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(response.as_ascii(), Some("0\r\n"));
    }

    #[test]
    fn d_command_after_concurrent_processing_preserves_data() {
        let mut responder = Responder::new(ReadyLaterSensor {
            ready_calls: 0,
            ready_after: 1,
        });
        responder.handle_command::<64, 64>(b"0C!").unwrap();

        let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(response.as_ascii(), Some("0+1\r\n"));
    }

    #[test]
    fn ready_concurrent_data_survives_non_data_same_address_commands() {
        let mut responder = Responder::new(MockSensor::new());
        responder.handle_command::<64, 64>(b"0C!").unwrap();

        let (_, ack) = responder.handle_command::<64, 64>(b"0!").unwrap();
        let (_, metadata) = responder.handle_command::<128, 64>(b"0IM_001!").unwrap();
        let (_, extended) = responder.handle_command::<256, 64>(b"0XHELP!").unwrap();
        let (_, data) = responder.handle_command::<64, 64>(b"0D0!").unwrap();

        assert_eq!(ack.as_ascii(), Some("0\r\n"));
        assert!(
            metadata
                .as_ascii()
                .is_some_and(|line| line.starts_with("0,PR,"))
        );
        assert!(
            extended
                .as_ascii()
                .is_some_and(|line| line.contains("This is the first"))
        );
        assert_eq!(data.as_ascii(), Some("0+3.14+2.718\r\n"));
    }

    #[test]
    fn ascii_d_command_does_not_consume_high_volume_binary_transfer() {
        let mut responder = Responder::new(MockSensor::new());
        responder.handle_command::<64, 64>(b"0HB!").unwrap();

        let (_, ascii_response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
        let (_, binary_response) = responder.handle_command::<64, 64>(b"0DB0!").unwrap();

        let parsed = sdi12_core::parse_data_response::<1>(
            ascii_response.as_ascii().unwrap().as_bytes(),
            true,
        )
        .unwrap();
        assert!(parsed.values.is_empty());
        let packet = sdi12_core::parse_binary_packet(binary_response.as_binary().unwrap()).unwrap();
        let values = packet.decode_values::<4>().unwrap();
        assert_eq!(values[0], BinaryValue::I16(-1));
    }

    #[cfg(feature = "std")]
    mod runtime_tests {
        use super::*;
        use sdi12_bus::{
            BREAK_MIN, FrameMode, INTER_CHARACTER_MAX, LOW_POWER_IDLE, MARK_BEFORE_COMMAND,
            MARK_BEFORE_RESPONSE, SENSOR_WAKE_MAX, SetFrameMode,
            fake::{FakeBus, ReadOp, WriteOp},
        };

        fn assert_ascii_frame_mode_before_first_read(bus: &FakeBus) {
            let first_read = bus
                .writes()
                .iter()
                .position(|op| matches!(op, WriteOp::Read(_)))
                .expect("expected command read");
            let ascii_mode = bus.writes()[..first_read]
                .iter()
                .rposition(|op| matches!(op, WriteOp::SetFrameMode(FrameMode::Ascii7E1)))
                .expect("expected ASCII frame mode before command read");
            assert!(ascii_mode < first_read);
        }

        fn assert_ascii_frame_mode_after_binary_response_before_next_read(bus: &FakeBus) {
            let binary_response = bus
                .writes()
                .iter()
                .position(|op| matches!(op, WriteOp::Byte(FrameMode::Binary8N1, _)))
                .expect("expected binary response byte");
            let next_read = bus.writes()[binary_response + 1..]
                .iter()
                .position(|op| matches!(op, WriteOp::Read(_)))
                .map(|offset| binary_response + 1 + offset)
                .expect("expected awake-window read after binary response");
            let ascii_mode = bus.writes()[binary_response + 1..next_read]
                .iter()
                .rposition(|op| matches!(op, WriteOp::SetFrameMode(FrameMode::Ascii7E1)))
                .expect("expected ASCII frame mode before post-binary awake-window read");
            assert!(binary_response + 1 + ascii_mode < next_read);
        }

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

        #[cfg(feature = "async")]
        struct AsyncMockSensor {
            address: Address,
            measurement_seconds: u16,
            ready_calls: u8,
            ready_after: u8,
            start_calls: u8,
        }

        #[cfg(feature = "async")]
        impl AsyncMockSensor {
            fn immediate() -> Self {
                Self {
                    address: Address::zero(),
                    measurement_seconds: 0,
                    ready_calls: 0,
                    ready_after: 1,
                    start_calls: 0,
                }
            }

            fn delayed() -> Self {
                Self {
                    address: Address::zero(),
                    measurement_seconds: 1,
                    ready_calls: 0,
                    ready_after: 2,
                    start_calls: 0,
                }
            }
        }

        #[cfg(feature = "async")]
        impl AsyncSensorHandler for AsyncMockSensor {
            type Error = core::convert::Infallible;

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
                    vendor: "RUSTSDI ",
                    model: "ASYNC1",
                    sensor_version: "0.1",
                    extra: "",
                }
            }

            async fn identify_measurement(
                &mut self,
                _kind: MeasurementKind,
            ) -> core::result::Result<MeasurementPlan, Self::Error> {
                Ok(MeasurementPlan {
                    seconds: self.measurement_seconds,
                    count: 1,
                })
            }

            async fn start_measurement(
                &mut self,
                kind: MeasurementKind,
            ) -> core::result::Result<MeasurementPlan, Self::Error> {
                self.start_calls += 1;
                self.identify_measurement(kind).await
            }

            async fn measurement_ready(
                &mut self,
                _kind: MeasurementKind,
            ) -> core::result::Result<bool, Self::Error> {
                self.ready_calls += 1;
                Ok(self.ready_calls >= self.ready_after)
            }

            async fn read_ascii_data<const N: usize>(
                &mut self,
                _request: DataRequest,
                out: &mut Vec<AsciiValue, N>,
            ) -> core::result::Result<(), Self::Error> {
                out.push(AsciiValue::new("+42").unwrap()).ok();
                Ok(())
            }

            async fn metadata_fields<'a, const N: usize>(
                &'a mut self,
                _kind: MeasurementKind,
                parameter: u16,
                out: &mut Vec<&'a str, N>,
            ) -> core::result::Result<(), Self::Error> {
                if parameter == 1 {
                    out.push("TEMP").ok();
                    out.push("degC").ok();
                }
                Ok(())
            }

            fn allow_reserved_extended_command(&self, body: &str) -> bool {
                body == "MEASURE"
            }

            async fn extended_command<const N: usize>(
                &mut self,
                body: &str,
                out: &mut String<N>,
            ) -> core::result::Result<bool, Self::Error> {
                if body == "MEASURE" {
                    out.push_str("0AOK\r\n").ok();
                    return Ok(true);
                }
                if body != "XASYNC" {
                    return Ok(false);
                }
                out.push_str("0ASYNC\r\n").ok();
                Ok(true)
            }
        }

        #[cfg(feature = "async")]
        struct AsyncOverrunSensor;

        #[cfg(feature = "async")]
        impl AsyncSensorHandler for AsyncOverrunSensor {
            type Error = core::convert::Infallible;

            fn address(&self) -> Address {
                Address::zero()
            }

            async fn identification(&self) -> IdentificationParts<'_> {
                IdentificationParts {
                    compatibility: Version::new(1, 4),
                    vendor: "RUSTSDI ",
                    model: "AOVRUN",
                    sensor_version: "0.1",
                    extra: "",
                }
            }

            async fn identify_measurement(
                &mut self,
                _kind: MeasurementKind,
            ) -> core::result::Result<MeasurementPlan, Self::Error> {
                Ok(MeasurementPlan {
                    seconds: 0,
                    count: 1,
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
                _request: DataRequest,
                out: &mut Vec<AsciiValue, N>,
            ) -> core::result::Result<(), Self::Error> {
                out.push(AsciiValue::new("+1").unwrap()).unwrap();
                out.push(AsciiValue::new("+2").unwrap()).unwrap();
                Ok(())
            }
        }

        #[cfg(feature = "async")]
        struct AsyncOverrunBinarySensor;

        #[cfg(feature = "async")]
        impl AsyncSensorHandler for AsyncOverrunBinarySensor {
            type Error = core::convert::Infallible;

            fn address(&self) -> Address {
                Address::zero()
            }

            async fn identification(&self) -> IdentificationParts<'_> {
                IdentificationParts {
                    compatibility: Version::new(1, 4),
                    vendor: "RUSTSDI ",
                    model: "ABOVRN",
                    sensor_version: "0.1",
                    extra: "",
                }
            }

            async fn identify_measurement(
                &mut self,
                _kind: MeasurementKind,
            ) -> core::result::Result<MeasurementPlan, Self::Error> {
                Ok(MeasurementPlan {
                    seconds: 0,
                    count: 1,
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
                _request: DataRequest,
                _out: &mut Vec<AsciiValue, N>,
            ) -> core::result::Result<(), Self::Error> {
                Ok(())
            }

            async fn read_binary_data<const N: usize>(
                &mut self,
                request: BinaryDataRequest,
                out: &mut Vec<u8, N>,
            ) -> core::result::Result<BinaryDataInfo, Self::Error> {
                assert_eq!(request.kind, Some(MeasurementKind::HighVolumeBinary));
                assert_eq!(request.index, 0);
                assert_eq!(request.advertised_count, Some(1));
                out.extend_from_slice(&1_i16.to_le_bytes()).ok();
                out.extend_from_slice(&2_i16.to_le_bytes()).ok();
                Ok(BinaryDataInfo {
                    data_type: BinaryDataType::I16,
                })
            }
        }

        #[cfg(feature = "async")]
        #[derive(Default)]
        struct AsyncInvalidStatusSensor {
            data_calls: u8,
        }

        #[cfg(feature = "async")]
        impl AsyncSensorHandler for AsyncInvalidStatusSensor {
            type Error = core::convert::Infallible;

            fn address(&self) -> Address {
                Address::zero()
            }

            async fn identification(&self) -> IdentificationParts<'_> {
                IdentificationParts {
                    compatibility: Version::new(1, 4),
                    vendor: "RUSTSDI ",
                    model: "ABADST",
                    sensor_version: "0.1",
                    extra: "",
                }
            }

            async fn identify_measurement(
                &mut self,
                _kind: MeasurementKind,
            ) -> core::result::Result<MeasurementPlan, Self::Error> {
                Ok(MeasurementPlan {
                    seconds: 0,
                    count: 10,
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
                _request: DataRequest,
                _out: &mut Vec<AsciiValue, N>,
            ) -> core::result::Result<(), Self::Error> {
                self.data_calls = self.data_calls.saturating_add(1);
                Ok(())
            }
        }

        #[test]
        fn serve_one_ignores_short_breaks() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(Duration::from_micros(6_000)));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::IgnoredBreak {
                    duration: Duration::from_micros(6_000)
                }
            );
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_accepts_minimum_break_with_spec_tolerance() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(sdi12_bus::BREAK_RECOGNIZE_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"0\r\n");
        }

        #[test]
        fn serve_one_requires_mark_before_command() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(Duration::from_micros(4_000)));
            bus.push_bytes(b"0!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::MissingMark {
                    duration: Some(Duration::from_micros(4_000))
                }
            );
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_returns_to_standby_after_low_power_idle() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(LOW_POWER_IDLE));
            bus.push_bytes(b"0!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::LowPowerIdle {
                    duration: LOW_POWER_IDLE
                }
            );
            assert!(bus.writes().is_empty());
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_counts_marking_against_command_start_window() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            let mark_duration = Duration::from_millis(90);
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(mark_duration));

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(outcome, ServeOutcome::NoCommand);
            assert!(bus.writes().contains(&WriteOp::Read(
                SENSOR_WAKE_MAX.saturating_sub(mark_duration)
            )));
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_times_out_when_command_start_is_missing() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(outcome, ServeOutcome::NoCommand);
            assert!(bus.writes().contains(&WriteOp::Read(
                SENSOR_WAKE_MAX.saturating_sub(MARK_BEFORE_COMMAND)
            )));
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_times_out_between_command_characters() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(outcome, ServeOutcome::CommandTimeout);
            assert!(bus.writes().contains(&WriteOp::Read(INTER_CHARACTER_MAX)));
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_reports_wire_corruption_as_invalid_command() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_read(ReadOp::ParityError);

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::InvalidCommand(ProtocolError::ParityError)
            );
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_writes_response_after_valid_break_and_mark() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"0\r\n");
            assert!(
                bus.writes()
                    .contains(&WriteOp::Drive(sdi12_bus::LineState::Marking))
            );
            assert!(bus.writes().contains(&WriteOp::Delay(MARK_BEFORE_RESPONSE)));
            assert!(bus.writes().contains(&WriteOp::Release));
        }

        #[test]
        fn serve_one_sets_ascii_frame_mode_before_command_read() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            SetFrameMode::set_frame_mode(&mut bus, FrameMode::Binary8N1).unwrap();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_ascii_frame_mode_before_first_read(&bus);
        }

        #[test]
        fn serve_one_without_break_reads_d0_after_immediate_measurement() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0M!");

            responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0D0!");

            let outcome = responder
                .serve_one_without_break::<_, 8, 64, 64>(&mut bus)
                .unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"00001\r\n0+3.14\r\n");
            assert!(
                bus.writes()
                    .contains(&WriteOp::Read(IDLE_BEFORE_BREAK_REQUIRED))
            );
        }

        #[test]
        fn serve_one_with_awake_window_accepts_breakless_retries_after_any_response() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = responder
                .serve_one_with_awake_window::<_, 8, 64, 64>(&mut bus)
                .unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"0\r\n0\r\n");
            assert!(
                bus.writes()
                    .contains(&WriteOp::Read(IDLE_BEFORE_BREAK_REQUIRED))
            );
        }

        #[test]
        fn serve_one_with_awake_window_accepts_fresh_break_after_response() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = responder
                .serve_one_with_awake_window::<_, 8, 64, 64>(&mut bus)
                .unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"0\r\n0\r\n");
        }

        #[test]
        fn awake_window_sets_ascii_before_breakless_command_after_binary_response() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0HB!");
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0DB0!");
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0DB0!");

            let outcome = responder
                .serve_one_with_awake_window::<_, 8, 64, 64>(&mut bus)
                .unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::MeasurementStarted {
                        service_request_required: false
                    }
                }
            );
            assert_ascii_frame_mode_after_binary_response_before_next_read(&bus);
        }

        #[test]
        fn serve_one_without_break_reads_d0_after_service_request() {
            let mut responder = Responder::new(MockSensor::delayed());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0M!");

            responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();
            assert!(responder.serve_service_request::<_, 8>(&mut bus).unwrap());
            bus.push_bytes(b"0D0!");

            let outcome = responder
                .serve_one_without_break::<_, 8, 64, 64>(&mut bus)
                .unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"00011\r\n0\r\n0+3.14\r\n");
        }

        #[test]
        fn serve_one_without_break_times_out_without_command() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();

            let outcome = responder
                .serve_one_without_break::<_, 8, 64, 64>(&mut bus)
                .unwrap();

            assert_eq!(outcome, ServeOutcome::NoCommand);
            assert!(
                bus.writes()
                    .contains(&WriteOp::Read(IDLE_BEFORE_BREAK_REQUIRED))
            );
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_honors_address_change_quiet_period() {
            let mut responder = Responder::new(MockSensor::quiet_after_address_change());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0A1!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::AddressChanged {
                        quiet_period: Some(ADDRESS_CHANGE_QUIET_PERIOD)
                    }
                }
            );
            assert_eq!(bus.written_bytes(), b"1\r\n");
            let quiet_until = responder.address_change_quiet_until().unwrap();

            let mut quiet_bus = FakeBus::new();
            quiet_bus.advance_time(quiet_until.saturating_sub(Duration::from_micros(1)));
            quiet_bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            quiet_bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            quiet_bus.push_bytes(b"1!");

            let quiet_outcome = responder.serve_one::<_, 8, 64, 64>(&mut quiet_bus).unwrap();

            assert_eq!(
                quiet_outcome,
                ServeOutcome::AddressChangeQuiet { until: quiet_until }
            );
            assert!(quiet_bus.written_bytes().is_empty());
            assert!(quiet_bus.writes().is_empty());

            let mut after_bus = FakeBus::new();
            after_bus.advance_time(quiet_until);
            after_bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            after_bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            after_bus.push_bytes(b"1!");

            let after_outcome = responder.serve_one::<_, 8, 64, 64>(&mut after_bus).unwrap();

            assert_eq!(
                after_outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(after_bus.written_bytes(), b"1\r\n");
            assert_eq!(responder.address_change_quiet_until(), None);
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_one_async_writes_response_after_valid_break_and_mark() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"0\r\n");
            assert!(
                bus.writes()
                    .contains(&WriteOp::Drive(sdi12_bus::LineState::Marking))
            );
            assert!(bus.writes().contains(&WriteOp::Delay(MARK_BEFORE_RESPONSE)));
            assert!(bus.writes().contains(&WriteOp::Release));
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_one_async_sets_ascii_frame_mode_before_command_read() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            SetFrameMode::set_frame_mode(&mut bus, FrameMode::Binary8N1).unwrap();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_ascii_frame_mode_before_first_read(&bus);
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_one_without_break_async_reads_d0_after_immediate_measurement() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0M!");

            block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut bus)).unwrap();
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0D0!");

            let outcome =
                block_on(responder.serve_one_without_break_async::<_, 8, 64, 64>(&mut bus))
                    .unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"00001\r\n0+3.14\r\n");
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_one_with_awake_window_async_accepts_breakless_retries() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");
            bus.push_bytes(b"0!");

            let outcome =
                block_on(responder.serve_one_with_awake_window_async::<_, 8, 64, 64>(&mut bus))
                    .unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"0\r\n0\r\n");
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_one_async_returns_to_standby_after_low_power_idle() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(LOW_POWER_IDLE));
            bus.push_bytes(b"0!");

            let outcome = block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::LowPowerIdle {
                    duration: LOW_POWER_IDLE
                }
            );
            assert!(bus.writes().is_empty());
            assert!(bus.written_bytes().is_empty());
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_one_async_times_out_between_command_characters() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0");

            let outcome = block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(outcome, ServeOutcome::CommandTimeout);
            assert!(bus.writes().contains(&WriteOp::Read(INTER_CHARACTER_MAX)));
            assert!(bus.written_bytes().is_empty());
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_one_async_reports_wire_corruption_as_invalid_command() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_read(ReadOp::FramingError);

            let outcome = block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::InvalidCommand(ProtocolError::FramingError)
            );
            assert!(bus.written_bytes().is_empty());
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_one_async_honors_address_change_quiet_period() {
            let mut responder = Responder::new(MockSensor::quiet_after_address_change());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0A1!");

            let outcome = block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::AddressChanged {
                        quiet_period: Some(ADDRESS_CHANGE_QUIET_PERIOD)
                    }
                }
            );
            assert_eq!(bus.written_bytes(), b"1\r\n");
            let quiet_until = responder.address_change_quiet_until().unwrap();

            let mut quiet_bus = FakeBus::new();
            quiet_bus.advance_time(quiet_until.saturating_sub(Duration::from_micros(1)));
            quiet_bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            quiet_bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            quiet_bus.push_bytes(b"1!");

            let quiet_outcome =
                block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut quiet_bus)).unwrap();

            assert_eq!(
                quiet_outcome,
                ServeOutcome::AddressChangeQuiet { until: quiet_until }
            );
            assert!(quiet_bus.written_bytes().is_empty());
            assert!(quiet_bus.writes().is_empty());
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_routes_async_handler_callbacks() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());

            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0I!")).unwrap();
            assert_eq!(response.as_ascii(), Some("014RUSTSDI ASYNC10.1\r\n"));

            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0M!")).unwrap();
            assert_eq!(response.as_ascii(), Some("00001\r\n"));

            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0D0!")).unwrap();
            assert_eq!(response.as_ascii(), Some("0+42\r\n"));

            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0IM_001!")).unwrap();
            assert_eq!(response.as_ascii(), Some("0,TEMP,degC;\r\n"));

            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0XASYNC!")).unwrap();
            assert_eq!(response.as_ascii(), Some("0ASYNC\r\n"));
            assert_eq!(responder.handler_mut().start_calls, 1);
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_reserved_letter_extended_commands_route_with_handler_opt_in() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());

            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0MEASURE!")).unwrap();

            assert_eq!(response.as_ascii(), Some("0AOK\r\n"));
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_rejects_ascii_fragment_exceeding_advertised_count() {
            let mut responder = AsyncResponder::new(AsyncOverrunSensor);
            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0M!")).unwrap();
            assert_eq!(response.as_ascii(), Some("00001\r\n"));

            let error = block_on(responder.handle_command::<64, 64>(b"0D0!")).unwrap_err();

            assert_eq!(error, Error::Protocol(ProtocolError::TooManyValues));
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_rejects_binary_packet_exceeding_advertised_count() {
            let mut responder = AsyncResponder::new(AsyncOverrunBinarySensor);
            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0HB!")).unwrap();
            assert_eq!(response.as_ascii(), Some("0000001\r\n"));

            let error = block_on(responder.handle_command::<64, 64>(b"0DB0!")).unwrap_err();

            assert_eq!(error, Error::Protocol(ProtocolError::TooManyValues));
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_invalid_measurement_status_does_not_create_data_transfer() {
            let mut responder = AsyncResponder::new(AsyncInvalidStatusSensor::default());

            let error = block_on(responder.handle_command::<64, 64>(b"0M!")).unwrap_err();
            assert_eq!(error, Error::Protocol(ProtocolError::InvalidNumber));

            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0D0!")).unwrap();

            assert_eq!(response.as_ascii(), Some("0\r\n"));
            assert_eq!(responder.handler_mut().data_calls, 0);
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_ready_concurrent_data_survives_non_data_same_address_commands() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());
            block_on(responder.handle_command::<64, 64>(b"0C!")).unwrap();

            let (_, ack) = block_on(responder.handle_command::<64, 64>(b"0!")).unwrap();
            let (_, metadata) = block_on(responder.handle_command::<64, 64>(b"0IM_001!")).unwrap();
            let (_, extended) = block_on(responder.handle_command::<64, 64>(b"0XASYNC!")).unwrap();
            let (_, data) = block_on(responder.handle_command::<64, 64>(b"0D0!")).unwrap();

            assert_eq!(ack.as_ascii(), Some("0\r\n"));
            assert_eq!(metadata.as_ascii(), Some("0,TEMP,degC;\r\n"));
            assert_eq!(extended.as_ascii(), Some("0ASYNC\r\n"));
            assert_eq!(data.as_ascii(), Some("0+42\r\n"));
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_service_request_uses_async_readiness() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::delayed());
            block_on(responder.handle_command::<64, 64>(b"0M!")).unwrap();

            assert_eq!(
                block_on(responder.service_request_after_elapsed::<8>(Duration::from_millis(250)))
                    .unwrap(),
                ServiceRequestOutcome::Pending
            );
            match block_on(responder.service_request_after_elapsed::<8>(Duration::from_millis(500)))
                .unwrap()
            {
                ServiceRequestOutcome::Ready(response) => assert_eq!(response.as_str(), "0\r\n"),
                outcome => panic!("unexpected service request outcome: {outcome:?}"),
            }
            assert_eq!(responder.handler_mut().ready_calls, 2);
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_service_request_expires_when_response_cannot_finish_before_ttt() {
            let mut responder = AsyncResponder::new(AsyncMockSensor {
                address: Address::zero(),
                measurement_seconds: 1,
                ready_calls: 0,
                ready_after: 1,
                start_calls: 0,
            });
            block_on(responder.handle_command::<64, 64>(b"0M!")).unwrap();

            assert_eq!(
                block_on(responder.service_request_after_elapsed::<8>(Duration::from_millis(976)))
                    .unwrap(),
                ServiceRequestOutcome::Expired
            );
            assert!(
                block_on(responder.service_request::<8>())
                    .unwrap()
                    .is_none()
            );
            assert_eq!(responder.handler_mut().ready_calls, 0);
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_break_before_service_request_aborts_ready_unannounced_measurement() {
            let mut responder = AsyncResponder::new(AsyncMockSensor {
                address: Address::zero(),
                measurement_seconds: 1,
                ready_calls: 0,
                ready_after: 1,
                start_calls: 0,
            });
            block_on(responder.handle_command::<64, 64>(b"0M!")).unwrap();

            block_on(responder.on_break_after_elapsed(Duration::from_millis(100))).unwrap();
            let (_, response) = block_on(responder.handle_command::<64, 64>(b"0D0!")).unwrap();

            assert_eq!(response.as_ascii(), Some("0\r\n"));
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_serve_one_uses_async_handler_and_bus() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0M!");

            let outcome = block_on(responder.serve_one::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::MeasurementStarted {
                        service_request_required: false
                    }
                }
            );
            assert_eq!(bus.written_bytes(), b"00001\r\n");
            assert_eq!(responder.handler_mut().start_calls, 1);
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_serve_one_sets_ascii_frame_mode_before_command_read() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());
            let mut bus = FakeBus::new();
            SetFrameMode::set_frame_mode(&mut bus, FrameMode::Binary8N1).unwrap();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome = block_on(responder.serve_one::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_ascii_frame_mode_before_first_read(&bus);
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_serve_one_reports_wire_corruption_as_invalid_command() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_read(ReadOp::BusContention);

            let outcome = block_on(responder.serve_one::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::InvalidCommand(ProtocolError::BusContention)
            );
            assert!(bus.written_bytes().is_empty());
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_serve_one_without_break_reads_d0() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0M!");

            block_on(responder.serve_one::<_, 8, 64, 64>(&mut bus)).unwrap();
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0D0!");

            let outcome =
                block_on(responder.serve_one_without_break::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"00001\r\n0+42\r\n");
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_serve_one_with_awake_window_accepts_breakless_retries() {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0!");

            let outcome =
                block_on(responder.serve_one_with_awake_window::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"0\r\n0\r\n");
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_awake_window_sets_ascii_before_breakless_command_after_binary_response()
        {
            let mut responder = AsyncResponder::new(AsyncMockSensor::immediate());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0HB!");
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0DB0!");
            bus.push_read(ReadOp::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0DB0!");

            let outcome =
                block_on(responder.serve_one_with_awake_window::<_, 8, 64, 64>(&mut bus)).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::MeasurementStarted {
                        service_request_required: false
                    }
                }
            );
            assert_ascii_frame_mode_after_binary_response_before_next_read(&bus);
        }

        #[test]
        fn serve_one_returns_to_quiet_for_wrong_address() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"1!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(outcome, ServeOutcome::IgnoredCommand);
            assert!(bus.written_bytes().is_empty());
        }

        #[test]
        fn serve_one_break_during_nonconcurrent_processing_aborts_data() {
            let mut responder = Responder::new(ReadyLaterSensor {
                ready_calls: 0,
                ready_after: 10,
            });
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0M!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();
            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::MeasurementStarted {
                        service_request_required: true
                    }
                }
            );

            bus.advance_time(Duration::from_millis(100));
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0D0!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"00011\r\n0\r\n");
        }

        #[test]
        fn serve_one_break_after_processing_time_preserves_data() {
            let mut responder = Responder::new(ReadyLaterSensor {
                ready_calls: 0,
                ready_after: 10,
            });
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0M!");
            responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            bus.advance_time(Duration::from_millis(1_000));
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0D0!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();

            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::Responded
                }
            );
            assert_eq!(bus.written_bytes(), b"00011\r\n0+1\r\n");
        }

        #[test]
        fn serve_service_request_writes_one_shot_request_when_due() {
            let mut responder = Responder::new(MockSensor::delayed());
            let mut bus = FakeBus::new();
            bus.push_event(sdi12_bus::BusEvent::Break(BREAK_MIN));
            bus.push_event(sdi12_bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
            bus.push_bytes(b"0M!");

            let outcome = responder.serve_one::<_, 8, 64, 64>(&mut bus).unwrap();
            assert_eq!(
                outcome,
                ServeOutcome::Responded {
                    action: ResponseAction::MeasurementStarted {
                        service_request_required: true
                    }
                }
            );

            assert!(responder.serve_service_request::<_, 8>(&mut bus).unwrap());
            assert!(!responder.serve_service_request::<_, 8>(&mut bus).unwrap());
            assert_eq!(bus.written_bytes(), b"00011\r\n0\r\n");
        }

        #[test]
        fn serve_service_request_since_uses_fake_time_deadline() {
            let mut responder = Responder::new(ReadyLaterSensor {
                ready_calls: 0,
                ready_after: 2,
            });
            let mut bus = FakeBus::new();
            responder.handle_command::<64, 64>(b"0M!").unwrap();
            let started_at = bus.current_time();

            bus.advance_time(Duration::from_millis(250));
            assert_eq!(
                responder
                    .serve_service_request_since::<_, 8>(&mut bus, started_at)
                    .unwrap(),
                ServiceRequestRuntimeOutcome::Pending
            );
            assert!(bus.written_bytes().is_empty());

            bus.advance_time(Duration::from_millis(500));
            assert_eq!(
                responder
                    .serve_service_request_since::<_, 8>(&mut bus, started_at)
                    .unwrap(),
                ServiceRequestRuntimeOutcome::Sent
            );
            assert_eq!(bus.written_bytes(), b"0\r\n");
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_service_request_since_async_uses_fake_time_deadline() {
            let mut responder = Responder::new(ReadyLaterSensor {
                ready_calls: 0,
                ready_after: 2,
            });
            let mut bus = FakeBus::new();
            responder.handle_command::<64, 64>(b"0M!").unwrap();
            let started_at = bus.current_time();

            bus.advance_time(Duration::from_millis(250));
            assert_eq!(
                block_on(responder.serve_service_request_since_async::<_, 8>(&mut bus, started_at))
                    .unwrap(),
                ServiceRequestRuntimeOutcome::Pending
            );
            assert!(bus.written_bytes().is_empty());

            bus.advance_time(Duration::from_millis(500));
            assert_eq!(
                block_on(responder.serve_service_request_since_async::<_, 8>(&mut bus, started_at))
                    .unwrap(),
                ServiceRequestRuntimeOutcome::Sent
            );
            assert_eq!(bus.written_bytes(), b"0\r\n");
        }

        #[cfg(feature = "async")]
        #[test]
        fn serve_service_request_since_async_expires_when_response_cannot_finish_before_ttt() {
            let mut responder = Responder::new(MockSensor::delayed());
            let mut bus = FakeBus::new();
            responder.handle_command::<64, 64>(b"0M!").unwrap();
            let started_at = bus.current_time();
            bus.advance_time(Duration::from_millis(967));

            assert_eq!(
                block_on(responder.serve_service_request_since_async::<_, 8>(&mut bus, started_at))
                    .unwrap(),
                ServiceRequestRuntimeOutcome::Expired
            );
            assert!(bus.written_bytes().is_empty());
            assert!(!responder.serve_service_request::<_, 8>(&mut bus).unwrap());
        }

        #[test]
        fn serve_service_request_since_expires_when_runtime_response_cannot_finish_before_ttt() {
            let mut responder = Responder::new(MockSensor::delayed());
            let mut bus = FakeBus::new();
            responder.handle_command::<64, 64>(b"0M!").unwrap();
            let started_at = bus.current_time();
            bus.advance_time(Duration::from_millis(967));

            assert_eq!(
                responder
                    .serve_service_request_since::<_, 8>(&mut bus, started_at)
                    .unwrap(),
                ServiceRequestRuntimeOutcome::Expired
            );
            assert!(bus.written_bytes().is_empty());
            assert!(!responder.serve_service_request::<_, 8>(&mut bus).unwrap());
        }

        #[cfg(feature = "async")]
        #[test]
        fn async_responder_service_request_since_expires_when_runtime_response_cannot_finish() {
            let mut responder = AsyncResponder::new(AsyncMockSensor {
                address: Address::zero(),
                measurement_seconds: 1,
                ready_calls: 0,
                ready_after: 1,
                start_calls: 0,
            });
            let mut bus = FakeBus::new();
            block_on(responder.handle_command::<64, 64>(b"0M!")).unwrap();
            let started_at = bus.current_time();
            bus.advance_time(Duration::from_millis(967));

            assert_eq!(
                block_on(responder.serve_service_request_since::<_, 8>(&mut bus, started_at))
                    .unwrap(),
                ServiceRequestRuntimeOutcome::Expired
            );
            assert!(bus.written_bytes().is_empty());
            assert_eq!(responder.handler_mut().ready_calls, 0);
        }

        #[test]
        fn serve_service_request_since_expires_without_writing_at_ttt() {
            let mut responder = Responder::new(MockSensor::delayed());
            let mut bus = FakeBus::new();
            responder.handle_command::<64, 64>(b"0M!").unwrap();
            let started_at = bus.current_time();
            bus.advance_time(Duration::from_millis(1_000));

            assert_eq!(
                responder
                    .serve_service_request_since::<_, 8>(&mut bus, started_at)
                    .unwrap(),
                ServiceRequestRuntimeOutcome::Expired
            );
            assert!(bus.written_bytes().is_empty());
            assert!(!responder.serve_service_request::<_, 8>(&mut bus).unwrap());
        }

        #[test]
        fn serve_service_request_is_quiet_when_not_due() {
            let mut responder = Responder::new(MockSensor::new());
            let mut bus = FakeBus::new();
            responder.handle_command::<64, 64>(b"0M!").unwrap();

            assert!(!responder.serve_service_request::<_, 8>(&mut bus).unwrap());
            assert!(bus.written_bytes().is_empty());
        }
    }
}
