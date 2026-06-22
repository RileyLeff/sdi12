//! Recorder/logger workflows for talking to SDI-12 sensors over a
//! hardware-agnostic bus.
//!
//! The recorder APIs build commands with `sdi12-core`, drive a `sdi12-bus`
//! transport, parse responses, validate addresses and CRCs, and provide
//! convenience flows for measurement collection, metadata polling, high-volume
//! ASCII, high-volume binary, and transparent extended commands.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub use sdi12_bus as bus;
pub use sdi12_core as protocol;

use core::fmt;
use heapless::{String, Vec};
use sdi12_bus::{
    BYTE_TIME_7E1_US, BlockingRecorderBus, BusEvent, Duration, EXTENDED_TEXT_INTERLINE_MAX,
    FrameMode, IDLE_BEFORE_BREAK_REQUIRED, INTER_CHARACTER_RECEIVE_MAX,
    RECORDER_FLOWCHART_RETRY_WINDOW, RESPONSE_START_RECEIVE_MAX, RETRY_RESPONSE_WAIT_MIN,
};
use sdi12_core::{
    Address, AsciiValue, BinaryDataType, BinaryPacket, BinaryValue, Command, DataResponse,
    Error as ProtocolError, ExtendedTextResponse, Identification, MeasurementKind,
    MeasurementStatus, MetadataResponse, Result as ProtocolResult, ValuesFieldLimit,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RetryPolicy {
    pub outer_attempts: u8,
    pub inner_attempts: u8,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            outer_attempts: 3,
            inner_attempts: 3,
        }
    }
}

const FRESH_BREAK_GUARD: Duration = Duration::from_micros(BYTE_TIME_7E1_US);

fn fresh_break_delay() -> Duration {
    IDLE_BEFORE_BREAK_REQUIRED.saturating_add(FRESH_BREAK_GUARD)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error<E> {
    Bus(E),
    Protocol(ProtocolError),
    NoResponse,
    RetryExhausted { attempts: u16, last: RetryCause },
    Timeout,
    ResponseStartTimeout,
    InterCharacterTimeout,
    ParityError,
    FramingError,
    BusContention,
    UnexpectedAddress { expected: Address, actual: Address },
    IncompleteData { expected: u16, actual: u16 },
    MeasurementAborted,
    MeasurementNotReady,
    TooManyValues,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RetryCause {
    NoResponse,
    Timeout,
    ResponseStartTimeout,
    InterCharacterTimeout,
    ParityError,
    FramingError,
    BusContention,
    RejectedResponse,
    Protocol(ProtocolError),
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
            Self::Bus(error) => write!(f, "bus error: {error}"),
            Self::Protocol(error) => write!(f, "protocol error: {error}"),
            Self::NoResponse => f.write_str("sensor did not respond"),
            Self::RetryExhausted { attempts, last } => {
                write!(
                    f,
                    "sensor did not provide an acceptable response after {attempts} retries; last retryable cause: {last:?}"
                )
            }
            Self::Timeout => f.write_str("operation timed out"),
            Self::ResponseStartTimeout => f.write_str("response did not start before the deadline"),
            Self::InterCharacterTimeout => f.write_str("response inter-character deadline expired"),
            Self::ParityError => f.write_str("parity error"),
            Self::FramingError => f.write_str("framing error"),
            Self::BusContention => f.write_str("bus contention"),
            Self::UnexpectedAddress { expected, actual } => {
                write!(f, "unexpected address: expected {expected}, got {actual}")
            }
            Self::IncompleteData { expected, actual } => {
                write!(
                    f,
                    "incomplete data: expected {expected} values, got {actual}"
                )
            }
            Self::MeasurementAborted => f.write_str("measurement was aborted"),
            Self::MeasurementNotReady => f.write_str("measurement is not ready"),
            Self::TooManyValues => f.write_str("too many values"),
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
            Self::Bus(error) => Some(error),
            Self::Protocol(error) => Some(error),
            _ => None,
        }
    }
}

pub type Result<T, E> = core::result::Result<T, Error<E>>;
const SERVICE_REQUEST_RESPONSE_BYTES: usize = 3;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct RetryAttempt {
    command_stop: Duration,
    cause: RetryCause,
}

impl RetryAttempt {
    const fn new(command_stop: Duration, cause: RetryCause) -> Self {
        Self {
            command_stop,
            cause,
        }
    }
}

fn ascii_wire_time(bytes_len: usize) -> Duration {
    Duration::from_micros(BYTE_TIME_7E1_US.saturating_mul(bytes_len as u64))
}

fn min_duration(left: Duration, right: Duration) -> Duration {
    if left <= right { left } else { right }
}

fn max_duration(left: Duration, right: Duration) -> Duration {
    if left >= right { left } else { right }
}

fn response_byte_timeout_error<E>(bytes_read: usize) -> Error<E> {
    if bytes_read == 0 {
        Error::ResponseStartTimeout
    } else {
        Error::InterCharacterTimeout
    }
}

fn service_request_byte_start_timeout(
    now: Duration,
    deadline: Duration,
    bytes_to_complete: usize,
) -> Option<Duration> {
    let remaining = deadline.saturating_sub(now);
    let wire_time_after_start = ascii_wire_time(bytes_to_complete);
    if remaining <= wire_time_after_start {
        return None;
    }
    Some(
        remaining
            .saturating_sub(wire_time_after_start)
            .saturating_sub(Duration::from_micros(1)),
    )
}

fn service_request_remaining_bytes_so_far(bytes_read: usize) -> usize {
    SERVICE_REQUEST_RESPONSE_BYTES
        .saturating_sub(bytes_read)
        .max(1)
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct CollectedData<const N: usize> {
    pub values: Vec<AsciiValue, N>,
    pub fragments: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollectedBinaryData<const N: usize> {
    pub values: Vec<BinaryValue, N>,
    pub packets: u16,
    pub data_type: Option<BinaryDataType>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum MeasurementReadiness {
    Immediate,
    WaitingForServiceRequest,
    WaitingForProcessingTime,
    ServiceRequestReceived,
    ProcessingTimeElapsed,
    Aborted,
}

impl MeasurementReadiness {
    pub const fn is_ready(self) -> bool {
        matches!(
            self,
            Self::Immediate | Self::ServiceRequestReceived | Self::ProcessingTimeElapsed
        )
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct MeasurementSession {
    pub address: Address,
    pub kind: MeasurementKind,
    pub status: MeasurementStatus,
    readiness: MeasurementReadiness,
    no_break_until: Option<Duration>,
}

impl MeasurementSession {
    pub const fn readiness(self) -> MeasurementReadiness {
        self.readiness
    }

    pub const fn ready_for_data(self) -> bool {
        self.readiness.is_ready()
    }

    pub const fn aborted(self) -> bool {
        matches!(self.readiness, MeasurementReadiness::Aborted)
    }

    pub const fn service_request_received(self) -> bool {
        matches!(self.readiness, MeasurementReadiness::ServiceRequestReceived)
    }

    pub const fn no_break_until(self) -> Option<Duration> {
        self.no_break_until
    }

    pub const fn requires_recorder_lockout(self) -> bool {
        matches!(
            self.readiness,
            MeasurementReadiness::WaitingForServiceRequest
        )
    }

    pub const fn allows_other_sensor_traffic(self) -> bool {
        !self.requires_recorder_lockout()
    }

    fn abort(&mut self) {
        self.readiness = MeasurementReadiness::Aborted;
        self.no_break_until = None;
    }

    fn mark_no_break_window_from(&mut self, now: Duration) {
        self.no_break_until = Some(now.saturating_add(IDLE_BEFORE_BREAK_REQUIRED));
    }

    fn clear_no_break_window(&mut self) {
        self.no_break_until = None;
    }

    fn no_break_allowed_at(self, now: Duration) -> bool {
        self.no_break_until.is_some_and(|until| now < until)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct ScheduledMeasurement {
    pub session: MeasurementSession,
    pub started_at: Duration,
    pub ready_at: Duration,
}

impl ScheduledMeasurement {
    pub const fn ready_for_data(self) -> bool {
        self.session.ready_for_data()
    }

    pub const fn requires_recorder_lockout(self) -> bool {
        self.session.requires_recorder_lockout()
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SchedulerError {
    Full,
    RecorderLockout { address: Address, until: Duration },
    SameSensorBusy { address: Address },
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RecorderLockout {
    pub address: Address,
    pub until: Duration,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct MeasurementScheduler<const N: usize> {
    sessions: Vec<ScheduledMeasurement, N>,
}

impl<const N: usize> Default for MeasurementScheduler<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> MeasurementScheduler<N> {
    pub const fn new() -> Self {
        Self {
            sessions: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.sessions.clear();
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn sessions(&self) -> &[ScheduledMeasurement] {
        self.sessions.as_slice()
    }

    pub fn session(&self, index: usize) -> Option<&ScheduledMeasurement> {
        self.sessions.get(index)
    }

    pub fn insert(
        &mut self,
        session: MeasurementSession,
        started_at: Duration,
    ) -> core::result::Result<usize, SchedulerError> {
        if let Some(lockout) = self.lockout() {
            return Err(SchedulerError::RecorderLockout {
                address: lockout.address,
                until: lockout.until,
            });
        }
        if self.sessions.iter().any(|scheduled| {
            scheduled.session.address == session.address
                && !scheduled.ready_for_data()
                && !scheduled.session.aborted()
        }) {
            return Err(SchedulerError::SameSensorBusy {
                address: session.address,
            });
        }

        let ready_at = started_at.saturating_add(Duration::from_millis(
            u64::from(session.status.seconds) * 1_000,
        ));
        let index = self.sessions.len();
        self.sessions
            .push(ScheduledMeasurement {
                session,
                started_at,
                ready_at,
            })
            .map_err(|_| SchedulerError::Full)?;
        Ok(index)
    }

    pub fn refresh(&mut self, now: Duration) {
        for scheduled in &mut self.sessions {
            if now >= scheduled.ready_at {
                match scheduled.session.readiness {
                    MeasurementReadiness::WaitingForServiceRequest
                    | MeasurementReadiness::WaitingForProcessingTime => {
                        scheduled.session.readiness = MeasurementReadiness::ProcessingTimeElapsed;
                    }
                    MeasurementReadiness::Immediate
                    | MeasurementReadiness::ServiceRequestReceived
                    | MeasurementReadiness::ProcessingTimeElapsed
                    | MeasurementReadiness::Aborted => {}
                }
            }
        }
    }

    pub fn record_service_request(&mut self, address: Address) -> bool {
        let Some(scheduled) = self.sessions.iter_mut().find(|scheduled| {
            scheduled.session.address == address
                && matches!(
                    scheduled.session.readiness,
                    MeasurementReadiness::WaitingForServiceRequest
                )
        }) else {
            return false;
        };
        scheduled.session.readiness = MeasurementReadiness::ServiceRequestReceived;
        true
    }

    pub fn lockout(&self) -> Option<RecorderLockout> {
        self.sessions
            .iter()
            .find(|scheduled| scheduled.requires_recorder_lockout())
            .map(|scheduled| RecorderLockout {
                address: scheduled.session.address,
                until: scheduled.ready_at,
            })
    }

    pub fn allows_command_to(&self, address: Address) -> bool {
        if self.lockout().is_some() {
            return false;
        }
        !self.sessions.iter().any(|scheduled| {
            scheduled.session.address == address
                && !scheduled.session.ready_for_data()
                && !scheduled.session.aborted()
        })
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        self.sessions
            .iter()
            .filter(|scheduled| !scheduled.session.ready_for_data() && !scheduled.session.aborted())
            .map(|scheduled| scheduled.ready_at)
            .min()
    }

    pub fn next_ready_index(&self) -> Option<usize> {
        self.sessions
            .iter()
            .position(|scheduled| scheduled.session.ready_for_data())
    }

    pub fn remove(&mut self, index: usize) -> Option<ScheduledMeasurement> {
        if index < self.sessions.len() {
            Some(self.sessions.remove(index))
        } else {
            None
        }
    }
}

pub struct Recorder<B> {
    bus: B,
    retries: RetryPolicy,
    fresh_break_allowed_at: Option<Duration>,
}

impl<B> Recorder<B> {
    pub fn new(bus: B) -> Self {
        Self {
            bus,
            retries: RetryPolicy::default(),
            fresh_break_allowed_at: None,
        }
    }

    pub fn with_retries(bus: B, retries: RetryPolicy) -> Self {
        Self {
            bus,
            retries,
            fresh_break_allowed_at: None,
        }
    }

    pub fn into_inner(self) -> B {
        self.bus
    }

    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }
}

impl<B> Recorder<B>
where
    B: BlockingRecorderBus,
{
    pub fn acknowledge(&mut self, address: Address) -> Result<(), B::Error> {
        let mut buf: Vec<u8, 8> = Vec::new();
        self.transact_command(
            Command::Acknowledge {
                target: sdi12_core::Target::Address(address),
            },
            &mut buf,
            |line| sdi12_core::parse_ack_response(line).map(|actual| actual == address),
        )?;
        let actual = sdi12_core::parse_ack_response(buf.as_slice())?;
        self.expect_address(address, actual)
    }

    pub fn query_address<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<Address, B::Error> {
        self.transact_command(Command::AddressQuery, buf, |line| {
            sdi12_core::parse_ack_response(line).map(|_| true)
        })?;
        Ok(sdi12_core::parse_ack_response(buf.as_slice())?)
    }

    /// Sends `aAb!` and accepts either the original or requested new address.
    ///
    /// SDI-12 sensors that persist the new address may ignore additional
    /// commands for up to one second after this response. This method returns
    /// as soon as the address-change response is validated; callers that talk
    /// to the same physical sensor immediately afterward should enforce that
    /// quiet window if their device requires it.
    pub fn change_address<const BUF: usize>(
        &mut self,
        address: Address,
        new_address: Address,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<Address, B::Error> {
        self.transact_command(
            Command::ChangeAddress {
                address,
                new_address,
            },
            buf,
            |line| {
                sdi12_core::parse_ack_response(line)
                    .map(|actual| actual == address || actual == new_address)
            },
        )?;
        Ok(sdi12_core::parse_ack_response(buf.as_slice())?)
    }

    pub fn identify<'a, const BUF: usize>(
        &mut self,
        address: Address,
        buf: &'a mut Vec<u8, BUF>,
    ) -> Result<Identification<'a>, B::Error> {
        self.transact_command(
            Command::SendIdentification {
                target: sdi12_core::Target::Address(address),
            },
            buf,
            |line| {
                sdi12_core::parse_identification_response(line)
                    .map(|identification| identification.address == address)
            },
        )?;
        let identification = sdi12_core::parse_identification_response(buf.as_slice())?;
        self.expect_address(address, identification.address)?;
        Ok(identification)
    }

    pub fn start_measurement<const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementStatus, B::Error> {
        validate_measurement_status_kind(kind)?;
        self.transact_command(
            Command::StartMeasurement {
                address,
                kind,
                identify: false,
                parameter: None,
            },
            buf,
            |line| {
                parse_measurement_status_response_for_kind(line, kind)
                    .map(|status| status.address == address)
            },
        )?;
        let status = parse_measurement_status_response_for_kind(buf.as_slice(), kind)?;
        self.expect_address(address, status.address)?;
        Ok(status)
    }

    pub fn start_measurement_session<const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementSession, B::Error> {
        let status = self.start_measurement(address, kind, buf)?;
        let readiness = if status.seconds == 0 {
            MeasurementReadiness::Immediate
        } else if kind.is_concurrent() {
            MeasurementReadiness::WaitingForProcessingTime
        } else {
            MeasurementReadiness::WaitingForServiceRequest
        };
        let mut session = MeasurementSession {
            address,
            kind,
            status,
            readiness,
            no_break_until: None,
        };
        if matches!(readiness, MeasurementReadiness::Immediate) {
            let now = self.bus.now().map_err(Error::Bus)?;
            session.mark_no_break_window_from(now);
        }
        Ok(session)
    }

    pub fn wait_for_measurement_ready<const BUF: usize>(
        &mut self,
        session: &mut MeasurementSession,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementReadiness, B::Error> {
        match session.readiness {
            MeasurementReadiness::WaitingForServiceRequest => {
                let received =
                    self.wait_for_service_request(session.address, session.status.seconds, buf)?;
                session.readiness = if received {
                    MeasurementReadiness::ServiceRequestReceived
                } else {
                    MeasurementReadiness::ProcessingTimeElapsed
                };
                if received {
                    let now = self.bus.now().map_err(Error::Bus)?;
                    session.mark_no_break_window_from(now);
                } else {
                    session.clear_no_break_window();
                }
            }
            MeasurementReadiness::WaitingForProcessingTime => {
                self.bus
                    .delay(Duration::from_millis(
                        u64::from(session.status.seconds) * 1_000,
                    ))
                    .map_err(Error::Bus)?;
                session.readiness = MeasurementReadiness::ProcessingTimeElapsed;
                session.clear_no_break_window();
            }
            MeasurementReadiness::Immediate
            | MeasurementReadiness::ServiceRequestReceived
            | MeasurementReadiness::ProcessingTimeElapsed
            | MeasurementReadiness::Aborted => {}
        }
        Ok(session.readiness)
    }

    pub fn abort_measurement(
        &mut self,
        session: &mut MeasurementSession,
    ) -> Result<bool, B::Error> {
        if !matches!(
            session.readiness,
            MeasurementReadiness::WaitingForServiceRequest
        ) {
            return Ok(false);
        }
        self.bus.send_break().map_err(Error::Bus)?;
        self.bus.release_line().map_err(Error::Bus)?;
        session.abort();
        Ok(true)
    }

    pub fn identify_measurement<const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementStatus, B::Error> {
        self.transact_command(
            Command::StartMeasurement {
                address,
                kind,
                identify: true,
                parameter: None,
            },
            buf,
            |line| {
                parse_measurement_status_response_for_kind(line, kind)
                    .map(|status| status.address == address)
            },
        )?;
        let status = parse_measurement_status_response_for_kind(buf.as_slice(), kind)?;
        self.expect_address(address, status.address)?;
        Ok(status)
    }

    pub fn metadata_parameter<'a, const FIELDS: usize, const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        parameter: u16,
        buf: &'a mut Vec<u8, BUF>,
    ) -> Result<MetadataResponse<'a, FIELDS>, B::Error> {
        let crc_expected = kind.expects_data_crc();
        self.transact_command(
            Command::StartMeasurement {
                address,
                kind,
                identify: true,
                parameter: Some(parameter),
            },
            buf,
            |line| {
                sdi12_core::parse_metadata_response::<FIELDS>(line, crc_expected)
                    .map(|response| response.address == address)
            },
        )?;
        let response = sdi12_core::parse_metadata_response::<FIELDS>(buf.as_slice(), crc_expected)?;
        self.expect_address(address, response.address)?;
        Ok(response)
    }

    pub fn poll_metadata_parameters<const FIELDS: usize, const BUF: usize, F>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
        on_response: F,
    ) -> Result<u16, B::Error>
    where
        F: for<'response> FnMut(u16, &MetadataResponse<'response, FIELDS>),
    {
        self.poll_metadata_parameters_from(
            address,
            kind,
            sdi12_core::MIN_METADATA_PARAMETER,
            buf,
            on_response,
        )
    }

    pub fn poll_metadata_parameters_from<const FIELDS: usize, const BUF: usize, F>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        start_parameter: u16,
        buf: &mut Vec<u8, BUF>,
        mut on_response: F,
    ) -> Result<u16, B::Error>
    where
        F: for<'response> FnMut(u16, &MetadataResponse<'response, FIELDS>),
    {
        if !(sdi12_core::MIN_METADATA_PARAMETER..=sdi12_core::MAX_METADATA_PARAMETER)
            .contains(&start_parameter)
        {
            return Err(Error::Protocol(ProtocolError::InvalidNumber));
        }

        let mut count = 0u16;
        for parameter in start_parameter..=sdi12_core::MAX_METADATA_PARAMETER {
            let response = self.metadata_parameter::<FIELDS, BUF>(address, kind, parameter, buf)?;
            if response.fields.is_empty() {
                return Ok(count);
            }
            on_response(parameter, &response);
            count += 1;
        }
        Ok(count)
    }

    pub fn read_data_fragment<const VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        crc_expected: bool,
        limit: ValuesFieldLimit,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<DataResponse<VALUES>, B::Error> {
        self.read_data_fragment_inner(address, index, crc_expected, limit, buf, true)
    }

    pub fn read_data_fragment_after_service_request<const VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        crc_expected: bool,
        limit: ValuesFieldLimit,
        elapsed_since_service_request: Duration,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<DataResponse<VALUES>, B::Error> {
        let initial_break =
            index != 0 || elapsed_since_service_request >= IDLE_BEFORE_BREAK_REQUIRED;
        self.read_data_fragment_inner(address, index, crc_expected, limit, buf, initial_break)
    }

    fn session_data_fragment_needs_break(
        &mut self,
        session: &MeasurementSession,
        index: u16,
    ) -> Result<bool, B::Error> {
        if index != 0 {
            return Ok(true);
        }
        let now = self.bus.now().map_err(Error::Bus)?;
        Ok(!session.no_break_allowed_at(now))
    }

    fn wait_until_no_break_follow_up_allowed(
        &mut self,
        session: &MeasurementSession,
        index: u16,
        initial_break: bool,
    ) -> Result<(), B::Error> {
        if index != 0 || initial_break {
            return Ok(());
        }
        let Some(until) = session.no_break_until() else {
            return Ok(());
        };
        let window_started = until.saturating_sub(IDLE_BEFORE_BREAK_REQUIRED);
        let allowed_at = window_started.saturating_add(RETRY_RESPONSE_WAIT_MIN);
        let now = self.bus.now().map_err(Error::Bus)?;
        if now < allowed_at {
            self.bus
                .delay(allowed_at.saturating_sub(now))
                .map_err(Error::Bus)?;
        }
        Ok(())
    }

    fn read_data_fragment_inner<const VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        crc_expected: bool,
        limit: ValuesFieldLimit,
        buf: &mut Vec<u8, BUF>,
        initial_break: bool,
    ) -> Result<DataResponse<VALUES>, B::Error> {
        let command = Command::SendData {
            address,
            index,
            binary: false,
        };
        let mut encoded = String::<32>::new();
        command.write_to(&mut encoded)?;
        self.transact_line_with_initial_break(encoded.as_bytes(), buf, initial_break, |line| {
            sdi12_core::parse_data_response_limited::<VALUES>(line, crc_expected, limit)
                .map(|response| response.address == address)
        })?;
        let response =
            sdi12_core::parse_data_response_limited::<VALUES>(buf.as_slice(), crc_expected, limit)?;
        self.expect_address(address, response.address)?;
        Ok(response)
    }

    pub fn continuous<const VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        index: u8,
        crc: bool,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<DataResponse<VALUES>, B::Error> {
        self.transact_command(
            Command::StartMeasurement {
                address,
                kind: MeasurementKind::Continuous { index, crc },
                identify: false,
                parameter: None,
            },
            buf,
            |line| {
                sdi12_core::parse_data_response_limited::<VALUES>(
                    line,
                    crc,
                    ValuesFieldLimit::Large,
                )
                .map(|response| response.address == address)
            },
        )?;
        let response = sdi12_core::parse_data_response_limited::<VALUES>(
            buf.as_slice(),
            crc,
            ValuesFieldLimit::Large,
        )?;
        self.expect_address(address, response.address)?;
        Ok(response)
    }

    pub fn collect_ascii<const TOTAL: usize, const FRAGMENT_VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<CollectedData<TOTAL>, B::Error> {
        validate_ascii_collection_kind(kind)?;
        let mut session = self.start_measurement_session(address, kind, buf)?;
        self.wait_for_measurement_ready(&mut session, buf)?;
        self.collect_ascii_from_session::<TOTAL, FRAGMENT_VALUES, BUF>(&session, buf)
    }

    pub fn collect_ascii_from_session<
        const TOTAL: usize,
        const FRAGMENT_VALUES: usize,
        const BUF: usize,
    >(
        &mut self,
        session: &MeasurementSession,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<CollectedData<TOTAL>, B::Error> {
        validate_ascii_collection_kind(session.kind)?;
        if !session.ready_for_data() {
            if session.aborted() {
                return Err(Error::MeasurementAborted);
            }
            return Err(Error::MeasurementNotReady);
        }
        let mut values = Vec::new();
        let mut fragments = 0u16;

        if session.status.count == 0 {
            return Ok(CollectedData { values, fragments });
        }

        let max_index = if matches!(session.kind, MeasurementKind::HighVolumeAscii) {
            999
        } else {
            9
        };
        let limit = session.kind.values_field_limit();

        for index in 0..=max_index {
            let initial_break = self.session_data_fragment_needs_break(session, index)?;
            self.wait_until_no_break_follow_up_allowed(session, index, initial_break)?;
            let fragment = self.read_data_fragment_inner::<FRAGMENT_VALUES, BUF>(
                session.address,
                index,
                session.kind.expects_data_crc(),
                limit,
                buf,
                initial_break,
            )?;
            fragments += 1;
            if fragment.values.is_empty() && session.status.count != 0 {
                return Err(Error::MeasurementAborted);
            }
            for value in fragment.values {
                if values.len() == usize::from(session.status.count) {
                    return Err(Error::TooManyValues);
                }
                values.push(value).map_err(|_| Error::TooManyValues)?;
            }
            if values.len() >= usize::from(session.status.count) {
                break;
            }
        }

        if values.len() < usize::from(session.status.count) {
            return Err(Error::IncompleteData {
                expected: session.status.count,
                actual: values.len() as u16,
            });
        }

        Ok(CollectedData { values, fragments })
    }

    pub fn start_high_volume_binary<const BUF: usize>(
        &mut self,
        address: Address,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementStatus, B::Error> {
        self.start_measurement(address, MeasurementKind::HighVolumeBinary, buf)
    }

    pub fn read_binary_packet<'a, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        buf: &'a mut Vec<u8, BUF>,
    ) -> Result<BinaryPacket<'a>, B::Error> {
        self.read_binary_packet_inner(address, index, buf, true)
    }

    fn read_binary_packet_inner<'a, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        buf: &'a mut Vec<u8, BUF>,
        initial_break: bool,
    ) -> Result<BinaryPacket<'a>, B::Error> {
        let mut command = String::<16>::new();
        Command::SendData {
            address,
            index,
            binary: true,
        }
        .write_to(&mut command)?;

        self.retry_command_sequence(initial_break, |recorder| {
            recorder.send_command_bytes(command.as_bytes())?;
            let command_stop = recorder.bus.now().map_err(Error::Bus)?;
            recorder
                .bus
                .set_frame_mode(FrameMode::Binary8N1)
                .map_err(Error::Bus)?;
            match recorder.read_binary_response(buf) {
                Ok(()) => match sdi12_core::parse_binary_packet(buf.as_slice()) {
                    Ok(packet) if packet.address == address => Ok(None),
                    Ok(_) => Ok(Some(RetryAttempt::new(
                        command_stop,
                        RetryCause::RejectedResponse,
                    ))),
                    Err(error) if is_retryable_protocol_error(error) => Ok(Some(
                        RetryAttempt::new(command_stop, RetryCause::Protocol(error)),
                    )),
                    Err(error) => Err(Error::Protocol(error)),
                },
                Err(error) if is_retryable_transaction_error(&error) => Ok(Some(
                    RetryAttempt::new(command_stop, retry_cause_from_error(&error)),
                )),
                Err(error) => Err(error),
            }
        })?;
        let packet = sdi12_core::parse_binary_packet(buf.as_slice())?;
        self.expect_address(address, packet.address)?;
        Ok(packet)
    }

    pub fn collect_binary<const TOTAL: usize, const PACKET_VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<CollectedBinaryData<TOTAL>, B::Error> {
        let mut session =
            self.start_measurement_session(address, MeasurementKind::HighVolumeBinary, buf)?;
        self.wait_for_measurement_ready(&mut session, buf)?;
        self.collect_binary_from_session::<TOTAL, PACKET_VALUES, BUF>(&session, buf)
    }

    pub fn collect_binary_from_session<
        const TOTAL: usize,
        const PACKET_VALUES: usize,
        const BUF: usize,
    >(
        &mut self,
        session: &MeasurementSession,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<CollectedBinaryData<TOTAL>, B::Error> {
        if !session.ready_for_data() {
            if session.aborted() {
                return Err(Error::MeasurementAborted);
            }
            return Err(Error::MeasurementNotReady);
        }
        if !matches!(session.kind, MeasurementKind::HighVolumeBinary) {
            return Err(Error::Protocol(ProtocolError::InvalidCommand));
        }

        let mut values = Vec::new();
        let mut packets = 0u16;
        let mut data_type = None;
        let mut mixed_data_types = false;

        if session.status.count == 0 {
            return Ok(CollectedBinaryData {
                values,
                packets,
                data_type,
            });
        }

        for index in 0..=sdi12_core::MAX_HIGH_VOLUME_ASCII_VALUES {
            let initial_break = self.session_data_fragment_needs_break(session, index)?;
            self.wait_until_no_break_follow_up_allowed(session, index, initial_break)?;
            let packet =
                self.read_binary_packet_inner(session.address, index, buf, initial_break)?;
            packets += 1;
            if packet.data_type == BinaryDataType::InvalidRequest && packet.payload.is_empty() {
                if values.len() < usize::from(session.status.count) {
                    return Err(Error::MeasurementAborted);
                }
                break;
            }
            if let Some(expected) = data_type {
                if packet.data_type != expected {
                    data_type = None;
                    mixed_data_types = true;
                }
            } else if !mixed_data_types {
                data_type = Some(packet.data_type);
            }

            let decoded = packet.decode_values::<PACKET_VALUES>()?;
            for value in decoded {
                if values.len() == usize::from(session.status.count) {
                    return Err(Error::TooManyValues);
                }
                values.push(value).map_err(|_| Error::TooManyValues)?;
            }
            if values.len() >= usize::from(session.status.count) {
                break;
            }
        }

        if values.len() < usize::from(session.status.count) {
            return Err(Error::IncompleteData {
                expected: session.status.count,
                actual: values.len() as u16,
            });
        }

        Ok(CollectedBinaryData {
            values,
            packets,
            data_type,
        })
    }

    pub fn transparent_command<const BUF: usize>(
        &mut self,
        command: &[u8],
        buf: &mut Vec<u8, BUF>,
    ) -> Result<(), B::Error> {
        if !command.ends_with(b"!") {
            return Err(Error::Protocol(ProtocolError::MissingTerminator));
        }
        self.transact_line(command, buf, |_| Ok(true))
    }

    pub fn transparent_extended_text<'a, const LINES: usize, const BUF: usize>(
        &mut self,
        command: &[u8],
        buf: &'a mut Vec<u8, BUF>,
    ) -> Result<ExtendedTextResponse<'a, LINES>, B::Error> {
        if !command.ends_with(b"!") {
            return Err(Error::Protocol(ProtocolError::MissingTerminator));
        }
        self.transact_extended_text(command, buf, |response| {
            sdi12_core::parse_extended_text_response::<LINES>(response).map(|_| true)
        })?;
        Ok(sdi12_core::parse_extended_text_response::<LINES>(
            buf.as_slice(),
        )?)
    }

    fn transact_command<const BUF: usize, F>(
        &mut self,
        command: Command<'_>,
        buf: &mut Vec<u8, BUF>,
        accept: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&[u8]) -> ProtocolResult<bool>,
    {
        let mut encoded = String::<32>::new();
        command.write_to(&mut encoded)?;
        self.transact_line(encoded.as_bytes(), buf, accept)
    }

    fn transact_line<const BUF: usize, F>(
        &mut self,
        command: &[u8],
        buf: &mut Vec<u8, BUF>,
        accept: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&[u8]) -> ProtocolResult<bool>,
    {
        self.transact_line_with_initial_break(command, buf, true, accept)
    }

    fn transact_line_with_initial_break<const BUF: usize, F>(
        &mut self,
        command: &[u8],
        buf: &mut Vec<u8, BUF>,
        initial_break: bool,
        mut accept: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&[u8]) -> ProtocolResult<bool>,
    {
        self.retry_command_sequence(initial_break, |recorder| {
            recorder.send_command_bytes(command)?;
            let command_stop = recorder.bus.now().map_err(Error::Bus)?;
            match recorder.read_line(buf) {
                Ok(()) => match accept(buf.as_slice()) {
                    Ok(true) => Ok(None),
                    Ok(false) => Ok(Some(RetryAttempt::new(
                        command_stop,
                        RetryCause::RejectedResponse,
                    ))),
                    Err(error) if is_retryable_protocol_error(error) => Ok(Some(
                        RetryAttempt::new(command_stop, RetryCause::Protocol(error)),
                    )),
                    Err(error) => Err(Error::Protocol(error)),
                },
                Err(error) if is_retryable_transaction_error(&error) => Ok(Some(
                    RetryAttempt::new(command_stop, retry_cause_from_error(&error)),
                )),
                Err(error) => Err(error),
            }
        })
    }

    fn transact_extended_text<const BUF: usize, F>(
        &mut self,
        command: &[u8],
        buf: &mut Vec<u8, BUF>,
        mut accept: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&[u8]) -> ProtocolResult<bool>,
    {
        self.retry_command_sequence(true, |recorder| {
            recorder.send_command_bytes(command)?;
            let command_stop = recorder.bus.now().map_err(Error::Bus)?;
            match recorder.read_extended_text_response(buf) {
                Ok(()) => match accept(buf.as_slice()) {
                    Ok(true) => Ok(None),
                    Ok(false) => Ok(Some(RetryAttempt::new(
                        command_stop,
                        RetryCause::RejectedResponse,
                    ))),
                    Err(error) if is_retryable_protocol_error(error) => Ok(Some(
                        RetryAttempt::new(command_stop, RetryCause::Protocol(error)),
                    )),
                    Err(error) => Err(Error::Protocol(error)),
                },
                Err(error) if is_retryable_transaction_error(&error) => Ok(Some(
                    RetryAttempt::new(command_stop, retry_cause_from_error(&error)),
                )),
                Err(error) => Err(error),
            }
        })
    }

    fn retry_command_sequence<F>(
        &mut self,
        initial_break: bool,
        mut attempt: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&mut Self) -> Result<Option<RetryAttempt>, B::Error>,
    {
        let mut retry_attempts = 0u16;
        let mut last_cause = None;
        for outer in 0..self.retries.outer_attempts {
            let retry_deadline = if initial_break || outer != 0 {
                Some(self.start_retry_window()?)
            } else {
                None
            };
            let mut inner_remaining = self.retries.inner_attempts;
            while inner_remaining > 0 {
                match attempt(self)? {
                    None => return Ok(()),
                    Some(retry) => {
                        retry_attempts = retry_attempts.saturating_add(1);
                        last_cause = Some(retry.cause);
                        self.wait_until_retry_allowed(retry.command_stop)?;
                        if self.retry_timer_expired(retry_deadline)? {
                            inner_remaining -= 1;
                        }
                    }
                }
            }
        }
        Err(retry_exhausted_error(retry_attempts, last_cause))
    }

    fn start_retry_window(&mut self) -> Result<Duration, B::Error> {
        self.wait_until_fresh_break_allowed()?;
        let started = self.bus.now().map_err(Error::Bus)?;
        self.bus.send_break().map_err(Error::Bus)?;
        Ok(started.saturating_add(RECORDER_FLOWCHART_RETRY_WINDOW))
    }

    fn wait_until_retry_allowed(&mut self, command_stop: Duration) -> Result<(), B::Error> {
        let protocol_retry = command_stop.saturating_add(RETRY_RESPONSE_WAIT_MIN);
        let now = self.bus.now().map_err(Error::Bus)?;
        let bus_quiescent_retry = now.saturating_add(Duration::from_micros(BYTE_TIME_7E1_US));
        let earliest_retry = max_duration(protocol_retry, bus_quiescent_retry);
        if now < earliest_retry {
            self.bus
                .delay(earliest_retry.saturating_sub(now))
                .map_err(Error::Bus)?;
        }
        Ok(())
    }

    fn retry_timer_expired(&mut self, retry_deadline: Option<Duration>) -> Result<bool, B::Error> {
        let Some(deadline) = retry_deadline else {
            return Ok(true);
        };
        Ok(self.bus.now().map_err(Error::Bus)? >= deadline)
    }

    fn mark_response_completed_now(&mut self) -> Result<(), B::Error> {
        let now = self.bus.now().map_err(Error::Bus)?;
        self.fresh_break_allowed_at = Some(now.saturating_add(fresh_break_delay()));
        Ok(())
    }

    fn wait_until_fresh_break_allowed(&mut self) -> Result<(), B::Error> {
        let Some(allowed_at) = self.fresh_break_allowed_at else {
            return Ok(());
        };
        let now = self.bus.now().map_err(Error::Bus)?;
        if now < allowed_at {
            self.bus
                .delay(allowed_at.saturating_sub(now))
                .map_err(Error::Bus)?;
        }
        self.fresh_break_allowed_at = None;
        Ok(())
    }

    fn send_command_bytes(&mut self, command: &[u8]) -> Result<(), B::Error> {
        self.bus.mark_before_command().map_err(Error::Bus)?;
        self.bus
            .write_all(FrameMode::Ascii7E1, command)
            .map_err(Error::Bus)?;
        self.bus.release_line().map_err(Error::Bus)
    }

    fn read_line<const BUF: usize>(&mut self, buf: &mut Vec<u8, BUF>) -> Result<(), B::Error> {
        buf.clear();
        self.read_line_append(buf, RESPONSE_START_RECEIVE_MAX)
    }

    fn read_line_append<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
        first_timeout: Duration,
    ) -> Result<(), B::Error> {
        let mut timeout = first_timeout;
        loop {
            let byte = match self.read_response_byte_filtered(timeout, buf.is_empty()) {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(response_byte_timeout_error(buf.len())),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
            if buf.len() >= 2
                && buf[buf.len() - 2] == sdi12_core::CR
                && buf[buf.len() - 1] == sdi12_core::LF
            {
                self.mark_response_completed_now()?;
                return Ok(());
            }
            timeout = INTER_CHARACTER_RECEIVE_MAX;
        }
    }

    fn read_extended_text_response<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<(), B::Error> {
        buf.clear();
        self.read_line_append(buf, RESPONSE_START_RECEIVE_MAX)?;
        if buf.len() < 4 || buf.get(1) != Some(&sdi12_core::STX) {
            return Err(Error::Protocol(ProtocolError::MissingStx));
        }

        loop {
            let byte = match self.read_response_byte(EXTENDED_TEXT_INTERLINE_MAX) {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(Error::Protocol(ProtocolError::MissingEtx)),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
            if byte == sdi12_core::ETX {
                self.mark_response_completed_now()?;
                return Ok(());
            }
            self.read_line_append(buf, INTER_CHARACTER_RECEIVE_MAX)?;
        }
    }

    fn read_binary_response<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<(), B::Error> {
        buf.clear();
        for index in 0..4 {
            let timeout = if index == 0 {
                RESPONSE_START_RECEIVE_MAX
            } else {
                INTER_CHARACTER_RECEIVE_MAX
            };
            let byte = match self.read_response_byte(timeout) {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(response_byte_timeout_error(buf.len())),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
        }

        let packet_size = u16::from_le_bytes([buf[1], buf[2]]) as usize;
        if packet_size > sdi12_core::MAX_HIGH_VOLUME_BINARY_PAYLOAD {
            return Err(Error::Protocol(ProtocolError::PayloadTooLarge));
        }
        let remaining = packet_size + 2;
        for _ in 0..remaining {
            let byte = match self.read_response_byte(INTER_CHARACTER_RECEIVE_MAX) {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(Error::InterCharacterTimeout),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
        }
        self.mark_response_completed_now()?;
        Ok(())
    }

    fn wait_for_service_request<const BUF: usize>(
        &mut self,
        address: Address,
        seconds: u16,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<bool, B::Error> {
        buf.clear();
        let start = self.bus.now().map_err(Error::Bus)?;
        let deadline = start.saturating_add(Duration::from_millis(u64::from(seconds) * 1_000));
        let Some(first_timeout) =
            service_request_byte_start_timeout(start, deadline, SERVICE_REQUEST_RESPONSE_BYTES)
        else {
            let now = self.bus.now().map_err(Error::Bus)?;
            if now < deadline {
                self.bus
                    .delay(deadline.saturating_sub(now))
                    .map_err(Error::Bus)?;
            }
            return Ok(false);
        };
        let first = match self.read_response_byte(first_timeout) {
            Ok(byte) => byte,
            Err(Error::Timeout) => {
                let now = self.bus.now().map_err(Error::Bus)?;
                if now < deadline {
                    self.bus
                        .delay(deadline.saturating_sub(now))
                        .map_err(Error::Bus)?;
                }
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        buf.push(first)
            .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
        loop {
            let now = self.bus.now().map_err(Error::Bus)?;
            let bytes_to_complete = service_request_remaining_bytes_so_far(buf.len());
            let Some(deadline_timeout) =
                service_request_byte_start_timeout(now, deadline, bytes_to_complete)
            else {
                return Err(Error::NoResponse);
            };
            let timeout = min_duration(INTER_CHARACTER_RECEIVE_MAX, deadline_timeout);
            let byte = match self.read_response_byte(timeout) {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(Error::NoResponse),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
            if buf.len() >= 2
                && buf[buf.len() - 2] == sdi12_core::CR
                && buf[buf.len() - 1] == sdi12_core::LF
            {
                let actual = sdi12_core::parse_ack_response(buf.as_slice())?;
                self.expect_address(address, actual)?;
                return Ok(true);
            }
        }
    }

    fn read_response_byte(&mut self, timeout: Duration) -> Result<u8, B::Error> {
        self.read_response_byte_filtered(timeout, false)
    }

    fn read_response_byte_filtered(
        &mut self,
        timeout: Duration,
        ignore_leading_corruption: bool,
    ) -> Result<u8, B::Error> {
        let deadline = self.bus.now().map_err(Error::Bus)?.saturating_add(timeout);
        loop {
            let now = self.bus.now().map_err(Error::Bus)?;
            if now >= deadline {
                return Err(Error::Timeout);
            }
            match self
                .bus
                .read_event(deadline.saturating_sub(now))
                .map_err(Error::Bus)?
            {
                BusEvent::Byte(byte) => return Ok(byte),
                BusEvent::Timeout => return Err(Error::Timeout),
                BusEvent::Idle(_) => {}
                BusEvent::ParityError if ignore_leading_corruption => {}
                BusEvent::FramingError if ignore_leading_corruption => {}
                BusEvent::ParityError => return Err(Error::ParityError),
                BusEvent::FramingError => return Err(Error::FramingError),
                BusEvent::BusContention | BusEvent::Break(_) => {
                    return Err(Error::BusContention);
                }
            }
        }
    }

    fn expect_address(&self, expected: Address, actual: Address) -> Result<(), B::Error> {
        if expected == actual {
            Ok(())
        } else {
            Err(Error::UnexpectedAddress { expected, actual })
        }
    }
}

#[cfg(feature = "async")]
pub struct AsyncRecorder<B> {
    bus: B,
    retries: RetryPolicy,
    fresh_break_allowed_at: Option<Duration>,
}

#[cfg(feature = "async")]
impl<B> AsyncRecorder<B> {
    pub fn new(bus: B) -> Self {
        Self {
            bus,
            retries: RetryPolicy::default(),
            fresh_break_allowed_at: None,
        }
    }

    pub fn with_retries(bus: B, retries: RetryPolicy) -> Self {
        Self {
            bus,
            retries,
            fresh_break_allowed_at: None,
        }
    }

    pub fn into_inner(self) -> B {
        self.bus
    }

    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }
}

#[cfg(feature = "async")]
impl<B> From<Recorder<B>> for AsyncRecorder<B> {
    fn from(recorder: Recorder<B>) -> Self {
        Self {
            bus: recorder.bus,
            retries: recorder.retries,
            fresh_break_allowed_at: recorder.fresh_break_allowed_at,
        }
    }
}

#[cfg(feature = "async")]
impl<B> AsyncRecorder<B>
where
    B: sdi12_bus::AsyncRecorderBus,
{
    pub async fn acknowledge(&mut self, address: Address) -> Result<(), B::Error> {
        let mut buf: Vec<u8, 8> = Vec::new();
        self.transact_command(
            Command::Acknowledge {
                target: sdi12_core::Target::Address(address),
            },
            &mut buf,
            |line| sdi12_core::parse_ack_response(line).map(|actual| actual == address),
        )
        .await?;
        let actual = sdi12_core::parse_ack_response(buf.as_slice())?;
        self.expect_address(address, actual)
    }

    pub async fn query_address<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<Address, B::Error> {
        self.transact_command(Command::AddressQuery, buf, |line| {
            sdi12_core::parse_ack_response(line).map(|_| true)
        })
        .await?;
        Ok(sdi12_core::parse_ack_response(buf.as_slice())?)
    }

    /// Sends `aAb!` and accepts either the original or requested new address.
    ///
    /// SDI-12 sensors that persist the new address may ignore additional
    /// commands for up to one second after this response. This method returns
    /// as soon as the address-change response is validated; callers that talk
    /// to the same physical sensor immediately afterward should enforce that
    /// quiet window if their device requires it.
    pub async fn change_address<const BUF: usize>(
        &mut self,
        address: Address,
        new_address: Address,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<Address, B::Error> {
        self.transact_command(
            Command::ChangeAddress {
                address,
                new_address,
            },
            buf,
            |line| {
                sdi12_core::parse_ack_response(line)
                    .map(|actual| actual == address || actual == new_address)
            },
        )
        .await?;
        Ok(sdi12_core::parse_ack_response(buf.as_slice())?)
    }

    pub async fn identify<'a, const BUF: usize>(
        &mut self,
        address: Address,
        buf: &'a mut Vec<u8, BUF>,
    ) -> Result<Identification<'a>, B::Error> {
        self.transact_command(
            Command::SendIdentification {
                target: sdi12_core::Target::Address(address),
            },
            buf,
            |line| {
                sdi12_core::parse_identification_response(line)
                    .map(|identification| identification.address == address)
            },
        )
        .await?;
        let identification = sdi12_core::parse_identification_response(buf.as_slice())?;
        self.expect_address(address, identification.address)?;
        Ok(identification)
    }

    pub async fn start_measurement<const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementStatus, B::Error> {
        validate_measurement_status_kind(kind)?;
        self.transact_command(
            Command::StartMeasurement {
                address,
                kind,
                identify: false,
                parameter: None,
            },
            buf,
            |line| {
                parse_measurement_status_response_for_kind(line, kind)
                    .map(|status| status.address == address)
            },
        )
        .await?;
        let status = parse_measurement_status_response_for_kind(buf.as_slice(), kind)?;
        self.expect_address(address, status.address)?;
        Ok(status)
    }

    pub async fn start_measurement_session<const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementSession, B::Error> {
        let status = self.start_measurement(address, kind, buf).await?;
        let readiness = if status.seconds == 0 {
            MeasurementReadiness::Immediate
        } else if kind.is_concurrent() {
            MeasurementReadiness::WaitingForProcessingTime
        } else {
            MeasurementReadiness::WaitingForServiceRequest
        };
        let mut session = MeasurementSession {
            address,
            kind,
            status,
            readiness,
            no_break_until: None,
        };
        if matches!(readiness, MeasurementReadiness::Immediate) {
            let now = self.now().await?;
            session.mark_no_break_window_from(now);
        }
        Ok(session)
    }

    pub async fn wait_for_measurement_ready<const BUF: usize>(
        &mut self,
        session: &mut MeasurementSession,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementReadiness, B::Error> {
        match session.readiness {
            MeasurementReadiness::WaitingForServiceRequest => {
                let received = self
                    .wait_for_service_request(session.address, session.status.seconds, buf)
                    .await?;
                session.readiness = if received {
                    MeasurementReadiness::ServiceRequestReceived
                } else {
                    MeasurementReadiness::ProcessingTimeElapsed
                };
                if received {
                    let now = self.now().await?;
                    session.mark_no_break_window_from(now);
                } else {
                    session.clear_no_break_window();
                }
            }
            MeasurementReadiness::WaitingForProcessingTime => {
                sdi12_bus::AsyncDelay::delay(
                    &mut self.bus,
                    Duration::from_millis(u64::from(session.status.seconds) * 1_000),
                )
                .await
                .map_err(Error::Bus)?;
                session.readiness = MeasurementReadiness::ProcessingTimeElapsed;
                session.clear_no_break_window();
            }
            MeasurementReadiness::Immediate
            | MeasurementReadiness::ServiceRequestReceived
            | MeasurementReadiness::ProcessingTimeElapsed
            | MeasurementReadiness::Aborted => {}
        }
        Ok(session.readiness)
    }

    pub async fn abort_measurement(
        &mut self,
        session: &mut MeasurementSession,
    ) -> Result<bool, B::Error> {
        if !matches!(
            session.readiness,
            MeasurementReadiness::WaitingForServiceRequest
        ) {
            return Ok(false);
        }
        sdi12_bus::AsyncBus::send_break(&mut self.bus)
            .await
            .map_err(Error::Bus)?;
        sdi12_bus::AsyncReleaseLine::release_line(&mut self.bus)
            .await
            .map_err(Error::Bus)?;
        session.abort();
        Ok(true)
    }

    pub async fn identify_measurement<const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementStatus, B::Error> {
        self.transact_command(
            Command::StartMeasurement {
                address,
                kind,
                identify: true,
                parameter: None,
            },
            buf,
            |line| {
                parse_measurement_status_response_for_kind(line, kind)
                    .map(|status| status.address == address)
            },
        )
        .await?;
        let status = parse_measurement_status_response_for_kind(buf.as_slice(), kind)?;
        self.expect_address(address, status.address)?;
        Ok(status)
    }

    pub async fn metadata_parameter<'a, const FIELDS: usize, const BUF: usize>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        parameter: u16,
        buf: &'a mut Vec<u8, BUF>,
    ) -> Result<MetadataResponse<'a, FIELDS>, B::Error> {
        let crc_expected = kind.expects_data_crc();
        self.transact_command(
            Command::StartMeasurement {
                address,
                kind,
                identify: true,
                parameter: Some(parameter),
            },
            buf,
            |line| {
                sdi12_core::parse_metadata_response::<FIELDS>(line, crc_expected)
                    .map(|response| response.address == address)
            },
        )
        .await?;
        let response = sdi12_core::parse_metadata_response::<FIELDS>(buf.as_slice(), crc_expected)?;
        self.expect_address(address, response.address)?;
        Ok(response)
    }

    pub async fn poll_metadata_parameters<const FIELDS: usize, const BUF: usize, F>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
        on_response: F,
    ) -> Result<u16, B::Error>
    where
        F: for<'response> FnMut(u16, &MetadataResponse<'response, FIELDS>),
    {
        self.poll_metadata_parameters_from(
            address,
            kind,
            sdi12_core::MIN_METADATA_PARAMETER,
            buf,
            on_response,
        )
        .await
    }

    pub async fn poll_metadata_parameters_from<const FIELDS: usize, const BUF: usize, F>(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        start_parameter: u16,
        buf: &mut Vec<u8, BUF>,
        mut on_response: F,
    ) -> Result<u16, B::Error>
    where
        F: for<'response> FnMut(u16, &MetadataResponse<'response, FIELDS>),
    {
        if !(sdi12_core::MIN_METADATA_PARAMETER..=sdi12_core::MAX_METADATA_PARAMETER)
            .contains(&start_parameter)
        {
            return Err(Error::Protocol(ProtocolError::InvalidNumber));
        }

        let mut count = 0u16;
        for parameter in start_parameter..=sdi12_core::MAX_METADATA_PARAMETER {
            {
                let response = self
                    .metadata_parameter::<FIELDS, BUF>(address, kind, parameter, buf)
                    .await?;
                if response.fields.is_empty() {
                    return Ok(count);
                }
                on_response(parameter, &response);
            }
            count += 1;
        }
        Ok(count)
    }

    pub async fn read_data_fragment<const VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        crc_expected: bool,
        limit: ValuesFieldLimit,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<DataResponse<VALUES>, B::Error> {
        self.read_data_fragment_inner(address, index, crc_expected, limit, buf, true)
            .await
    }

    pub async fn read_data_fragment_after_service_request<const VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        crc_expected: bool,
        limit: ValuesFieldLimit,
        elapsed_since_service_request: Duration,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<DataResponse<VALUES>, B::Error> {
        let initial_break =
            index != 0 || elapsed_since_service_request >= IDLE_BEFORE_BREAK_REQUIRED;
        self.read_data_fragment_inner(address, index, crc_expected, limit, buf, initial_break)
            .await
    }

    async fn session_data_fragment_needs_break(
        &mut self,
        session: &MeasurementSession,
        index: u16,
    ) -> Result<bool, B::Error> {
        if index != 0 {
            return Ok(true);
        }
        let now = self.now().await?;
        Ok(!session.no_break_allowed_at(now))
    }

    async fn wait_until_no_break_follow_up_allowed(
        &mut self,
        session: &MeasurementSession,
        index: u16,
        initial_break: bool,
    ) -> Result<(), B::Error> {
        if index != 0 || initial_break {
            return Ok(());
        }
        let Some(until) = session.no_break_until() else {
            return Ok(());
        };
        let window_started = until.saturating_sub(IDLE_BEFORE_BREAK_REQUIRED);
        let allowed_at = window_started.saturating_add(RETRY_RESPONSE_WAIT_MIN);
        let now = self.now().await?;
        if now < allowed_at {
            sdi12_bus::AsyncDelay::delay(&mut self.bus, allowed_at.saturating_sub(now))
                .await
                .map_err(Error::Bus)?;
        }
        Ok(())
    }

    async fn read_data_fragment_inner<const VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        crc_expected: bool,
        limit: ValuesFieldLimit,
        buf: &mut Vec<u8, BUF>,
        initial_break: bool,
    ) -> Result<DataResponse<VALUES>, B::Error> {
        let command = Command::SendData {
            address,
            index,
            binary: false,
        };
        let mut encoded = String::<32>::new();
        command.write_to(&mut encoded)?;
        self.transact_line_with_initial_break(encoded.as_bytes(), buf, initial_break, |line| {
            sdi12_core::parse_data_response_limited::<VALUES>(line, crc_expected, limit)
                .map(|response| response.address == address)
        })
        .await?;
        let response =
            sdi12_core::parse_data_response_limited::<VALUES>(buf.as_slice(), crc_expected, limit)?;
        self.expect_address(address, response.address)?;
        Ok(response)
    }

    pub async fn continuous<const VALUES: usize, const BUF: usize>(
        &mut self,
        address: Address,
        index: u8,
        crc: bool,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<DataResponse<VALUES>, B::Error> {
        self.transact_command(
            Command::StartMeasurement {
                address,
                kind: MeasurementKind::Continuous { index, crc },
                identify: false,
                parameter: None,
            },
            buf,
            |line| {
                sdi12_core::parse_data_response_limited::<VALUES>(
                    line,
                    crc,
                    ValuesFieldLimit::Large,
                )
                .map(|response| response.address == address)
            },
        )
        .await?;
        let response = sdi12_core::parse_data_response_limited::<VALUES>(
            buf.as_slice(),
            crc,
            ValuesFieldLimit::Large,
        )?;
        self.expect_address(address, response.address)?;
        Ok(response)
    }

    pub async fn collect_ascii<
        const TOTAL: usize,
        const FRAGMENT_VALUES: usize,
        const BUF: usize,
    >(
        &mut self,
        address: Address,
        kind: MeasurementKind,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<CollectedData<TOTAL>, B::Error> {
        validate_ascii_collection_kind(kind)?;
        let mut session = self.start_measurement_session(address, kind, buf).await?;
        self.wait_for_measurement_ready(&mut session, buf).await?;
        self.collect_ascii_from_session::<TOTAL, FRAGMENT_VALUES, BUF>(&session, buf)
            .await
    }

    pub async fn collect_ascii_from_session<
        const TOTAL: usize,
        const FRAGMENT_VALUES: usize,
        const BUF: usize,
    >(
        &mut self,
        session: &MeasurementSession,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<CollectedData<TOTAL>, B::Error> {
        validate_ascii_collection_kind(session.kind)?;
        if !session.ready_for_data() {
            if session.aborted() {
                return Err(Error::MeasurementAborted);
            }
            return Err(Error::MeasurementNotReady);
        }
        let mut values = Vec::new();
        let mut fragments = 0u16;

        if session.status.count == 0 {
            return Ok(CollectedData { values, fragments });
        }

        let max_index = if matches!(session.kind, MeasurementKind::HighVolumeAscii) {
            999
        } else {
            9
        };
        let limit = session.kind.values_field_limit();

        for index in 0..=max_index {
            let initial_break = self
                .session_data_fragment_needs_break(session, index)
                .await?;
            self.wait_until_no_break_follow_up_allowed(session, index, initial_break)
                .await?;
            let fragment = self
                .read_data_fragment_inner::<FRAGMENT_VALUES, BUF>(
                    session.address,
                    index,
                    session.kind.expects_data_crc(),
                    limit,
                    buf,
                    initial_break,
                )
                .await?;
            fragments += 1;
            if fragment.values.is_empty() && session.status.count != 0 {
                return Err(Error::MeasurementAborted);
            }
            for value in fragment.values {
                if values.len() == usize::from(session.status.count) {
                    return Err(Error::TooManyValues);
                }
                values.push(value).map_err(|_| Error::TooManyValues)?;
            }
            if values.len() >= usize::from(session.status.count) {
                break;
            }
        }

        if values.len() < usize::from(session.status.count) {
            return Err(Error::IncompleteData {
                expected: session.status.count,
                actual: values.len() as u16,
            });
        }

        Ok(CollectedData { values, fragments })
    }

    pub async fn start_high_volume_binary<const BUF: usize>(
        &mut self,
        address: Address,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<MeasurementStatus, B::Error> {
        self.start_measurement(address, MeasurementKind::HighVolumeBinary, buf)
            .await
    }

    pub async fn read_binary_packet<'a, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        buf: &'a mut Vec<u8, BUF>,
    ) -> Result<BinaryPacket<'a>, B::Error> {
        self.read_binary_packet_inner(address, index, buf, true)
            .await
    }

    async fn read_binary_packet_inner<'a, const BUF: usize>(
        &mut self,
        address: Address,
        index: u16,
        buf: &'a mut Vec<u8, BUF>,
        initial_break: bool,
    ) -> Result<BinaryPacket<'a>, B::Error> {
        let mut command = String::<16>::new();
        Command::SendData {
            address,
            index,
            binary: true,
        }
        .write_to(&mut command)?;

        let mut retry_attempts = 0u16;
        let mut last_cause = None;
        for outer in 0..self.retries.outer_attempts {
            let retry_deadline = if initial_break || outer != 0 {
                Some(self.start_retry_window().await?)
            } else {
                None
            };
            let mut inner_remaining = self.retries.inner_attempts;
            while inner_remaining > 0 {
                self.send_command_bytes(command.as_bytes()).await?;
                let command_stop = self.now().await?;
                sdi12_bus::AsyncSetFrameMode::set_frame_mode(&mut self.bus, FrameMode::Binary8N1)
                    .await
                    .map_err(Error::Bus)?;
                let cause = match self.read_binary_response(buf).await {
                    Ok(()) => match sdi12_core::parse_binary_packet(buf.as_slice()) {
                        Ok(packet) if packet.address == address => {
                            let packet = sdi12_core::parse_binary_packet(buf.as_slice())?;
                            self.expect_address(address, packet.address)?;
                            return Ok(packet);
                        }
                        Ok(_) => RetryCause::RejectedResponse,
                        Err(error) if is_retryable_protocol_error(error) => {
                            RetryCause::Protocol(error)
                        }
                        Err(error) => return Err(Error::Protocol(error)),
                    },
                    Err(error) if is_retryable_transaction_error(&error) => {
                        retry_cause_from_error(&error)
                    }
                    Err(error) => return Err(error),
                };

                retry_attempts = retry_attempts.saturating_add(1);
                last_cause = Some(cause);
                if self
                    .wait_until_next_retry(retry_deadline, command_stop)
                    .await?
                {
                    inner_remaining -= 1;
                }
            }
        }
        Err(retry_exhausted_error(retry_attempts, last_cause))
    }

    pub async fn collect_binary<
        const TOTAL: usize,
        const PACKET_VALUES: usize,
        const BUF: usize,
    >(
        &mut self,
        address: Address,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<CollectedBinaryData<TOTAL>, B::Error> {
        let mut session = self
            .start_measurement_session(address, MeasurementKind::HighVolumeBinary, buf)
            .await?;
        self.wait_for_measurement_ready(&mut session, buf).await?;
        self.collect_binary_from_session::<TOTAL, PACKET_VALUES, BUF>(&session, buf)
            .await
    }

    pub async fn collect_binary_from_session<
        const TOTAL: usize,
        const PACKET_VALUES: usize,
        const BUF: usize,
    >(
        &mut self,
        session: &MeasurementSession,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<CollectedBinaryData<TOTAL>, B::Error> {
        if !session.ready_for_data() {
            if session.aborted() {
                return Err(Error::MeasurementAborted);
            }
            return Err(Error::MeasurementNotReady);
        }
        if !matches!(session.kind, MeasurementKind::HighVolumeBinary) {
            return Err(Error::Protocol(ProtocolError::InvalidCommand));
        }

        let mut values = Vec::new();
        let mut packets = 0u16;
        let mut data_type = None;
        let mut mixed_data_types = false;

        if session.status.count == 0 {
            return Ok(CollectedBinaryData {
                values,
                packets,
                data_type,
            });
        }

        for index in 0..=sdi12_core::MAX_HIGH_VOLUME_ASCII_VALUES {
            let initial_break = self
                .session_data_fragment_needs_break(session, index)
                .await?;
            self.wait_until_no_break_follow_up_allowed(session, index, initial_break)
                .await?;
            let packet = self
                .read_binary_packet_inner(session.address, index, buf, initial_break)
                .await?;
            packets += 1;
            if packet.data_type == BinaryDataType::InvalidRequest && packet.payload.is_empty() {
                if values.len() < usize::from(session.status.count) {
                    return Err(Error::MeasurementAborted);
                }
                break;
            }
            if let Some(expected) = data_type {
                if packet.data_type != expected {
                    data_type = None;
                    mixed_data_types = true;
                }
            } else if !mixed_data_types {
                data_type = Some(packet.data_type);
            }

            let decoded = packet.decode_values::<PACKET_VALUES>()?;
            for value in decoded {
                if values.len() == usize::from(session.status.count) {
                    return Err(Error::TooManyValues);
                }
                values.push(value).map_err(|_| Error::TooManyValues)?;
            }
            if values.len() >= usize::from(session.status.count) {
                break;
            }
        }

        if values.len() < usize::from(session.status.count) {
            return Err(Error::IncompleteData {
                expected: session.status.count,
                actual: values.len() as u16,
            });
        }

        Ok(CollectedBinaryData {
            values,
            packets,
            data_type,
        })
    }

    pub async fn transparent_command<const BUF: usize>(
        &mut self,
        command: &[u8],
        buf: &mut Vec<u8, BUF>,
    ) -> Result<(), B::Error> {
        if !command.ends_with(b"!") {
            return Err(Error::Protocol(ProtocolError::MissingTerminator));
        }
        self.transact_line(command, buf, |_| Ok(true)).await
    }

    pub async fn transparent_extended_text<'a, const LINES: usize, const BUF: usize>(
        &mut self,
        command: &[u8],
        buf: &'a mut Vec<u8, BUF>,
    ) -> Result<ExtendedTextResponse<'a, LINES>, B::Error> {
        if !command.ends_with(b"!") {
            return Err(Error::Protocol(ProtocolError::MissingTerminator));
        }
        self.transact_extended_text(command, buf, |response| {
            sdi12_core::parse_extended_text_response::<LINES>(response).map(|_| true)
        })
        .await?;
        Ok(sdi12_core::parse_extended_text_response::<LINES>(
            buf.as_slice(),
        )?)
    }

    async fn transact_command<const BUF: usize, F>(
        &mut self,
        command: Command<'_>,
        buf: &mut Vec<u8, BUF>,
        accept: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&[u8]) -> ProtocolResult<bool>,
    {
        let mut encoded = String::<32>::new();
        command.write_to(&mut encoded)?;
        self.transact_line(encoded.as_bytes(), buf, accept).await
    }

    async fn transact_line<const BUF: usize, F>(
        &mut self,
        command: &[u8],
        buf: &mut Vec<u8, BUF>,
        accept: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&[u8]) -> ProtocolResult<bool>,
    {
        self.transact_line_with_initial_break(command, buf, true, accept)
            .await
    }

    async fn transact_line_with_initial_break<const BUF: usize, F>(
        &mut self,
        command: &[u8],
        buf: &mut Vec<u8, BUF>,
        initial_break: bool,
        mut accept: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&[u8]) -> ProtocolResult<bool>,
    {
        let mut retry_attempts = 0u16;
        let mut last_cause = None;
        for outer in 0..self.retries.outer_attempts {
            let retry_deadline = if initial_break || outer != 0 {
                Some(self.start_retry_window().await?)
            } else {
                None
            };
            let mut inner_remaining = self.retries.inner_attempts;
            while inner_remaining > 0 {
                self.send_command_bytes(command).await?;
                let command_stop = self.now().await?;
                match self.read_line(buf).await {
                    Ok(()) => match accept(buf.as_slice()) {
                        Ok(true) => return Ok(()),
                        Ok(false) => {
                            retry_attempts = retry_attempts.saturating_add(1);
                            last_cause = Some(RetryCause::RejectedResponse);
                        }
                        Err(error) if is_retryable_protocol_error(error) => {
                            retry_attempts = retry_attempts.saturating_add(1);
                            last_cause = Some(RetryCause::Protocol(error));
                        }
                        Err(error) => return Err(Error::Protocol(error)),
                    },
                    Err(error) if is_retryable_transaction_error(&error) => {
                        retry_attempts = retry_attempts.saturating_add(1);
                        last_cause = Some(retry_cause_from_error(&error));
                    }
                    Err(error) => return Err(error),
                }

                if self
                    .wait_until_next_retry(retry_deadline, command_stop)
                    .await?
                {
                    inner_remaining -= 1;
                }
            }
        }
        Err(retry_exhausted_error(retry_attempts, last_cause))
    }

    async fn transact_extended_text<const BUF: usize, F>(
        &mut self,
        command: &[u8],
        buf: &mut Vec<u8, BUF>,
        mut accept: F,
    ) -> Result<(), B::Error>
    where
        F: FnMut(&[u8]) -> ProtocolResult<bool>,
    {
        let mut retry_attempts = 0u16;
        let mut last_cause = None;
        for _ in 0..self.retries.outer_attempts {
            let retry_deadline = Some(self.start_retry_window().await?);
            let mut inner_remaining = self.retries.inner_attempts;
            while inner_remaining > 0 {
                self.send_command_bytes(command).await?;
                let command_stop = self.now().await?;
                match self.read_extended_text_response(buf).await {
                    Ok(()) => match accept(buf.as_slice()) {
                        Ok(true) => return Ok(()),
                        Ok(false) => {
                            retry_attempts = retry_attempts.saturating_add(1);
                            last_cause = Some(RetryCause::RejectedResponse);
                        }
                        Err(error) if is_retryable_protocol_error(error) => {
                            retry_attempts = retry_attempts.saturating_add(1);
                            last_cause = Some(RetryCause::Protocol(error));
                        }
                        Err(error) => return Err(Error::Protocol(error)),
                    },
                    Err(error) if is_retryable_transaction_error(&error) => {
                        retry_attempts = retry_attempts.saturating_add(1);
                        last_cause = Some(retry_cause_from_error(&error));
                    }
                    Err(error) => return Err(error),
                }

                if self
                    .wait_until_next_retry(retry_deadline, command_stop)
                    .await?
                {
                    inner_remaining -= 1;
                }
            }
        }
        Err(retry_exhausted_error(retry_attempts, last_cause))
    }

    async fn start_retry_window(&mut self) -> Result<Duration, B::Error> {
        self.wait_until_fresh_break_allowed().await?;
        let started = self.now().await?;
        sdi12_bus::AsyncBus::send_break(&mut self.bus)
            .await
            .map_err(Error::Bus)?;
        Ok(started.saturating_add(RECORDER_FLOWCHART_RETRY_WINDOW))
    }

    async fn wait_until_next_retry(
        &mut self,
        retry_deadline: Option<Duration>,
        command_stop: Duration,
    ) -> Result<bool, B::Error> {
        let protocol_retry = command_stop.saturating_add(RETRY_RESPONSE_WAIT_MIN);
        let now = self.now().await?;
        let bus_quiescent_retry = now.saturating_add(Duration::from_micros(BYTE_TIME_7E1_US));
        let earliest_retry = max_duration(protocol_retry, bus_quiescent_retry);
        if now < earliest_retry {
            sdi12_bus::AsyncDelay::delay(&mut self.bus, earliest_retry.saturating_sub(now))
                .await
                .map_err(Error::Bus)?;
        }
        let Some(deadline) = retry_deadline else {
            return Ok(true);
        };
        Ok(self.now().await? >= deadline)
    }

    async fn mark_response_completed_now(&mut self) -> Result<(), B::Error> {
        let now = self.now().await?;
        self.fresh_break_allowed_at = Some(now.saturating_add(fresh_break_delay()));
        Ok(())
    }

    async fn wait_until_fresh_break_allowed(&mut self) -> Result<(), B::Error> {
        let Some(allowed_at) = self.fresh_break_allowed_at else {
            return Ok(());
        };
        let now = self.now().await?;
        if now < allowed_at {
            sdi12_bus::AsyncDelay::delay(&mut self.bus, allowed_at.saturating_sub(now))
                .await
                .map_err(Error::Bus)?;
        }
        self.fresh_break_allowed_at = None;
        Ok(())
    }

    async fn send_command_bytes(&mut self, command: &[u8]) -> Result<(), B::Error> {
        sdi12_bus::AsyncBus::mark_before_command(&mut self.bus)
            .await
            .map_err(Error::Bus)?;
        sdi12_bus::AsyncBus::write_all(&mut self.bus, FrameMode::Ascii7E1, command)
            .await
            .map_err(Error::Bus)?;
        sdi12_bus::AsyncReleaseLine::release_line(&mut self.bus)
            .await
            .map_err(Error::Bus)
    }

    async fn read_line<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<(), B::Error> {
        buf.clear();
        self.read_line_append(buf, RESPONSE_START_RECEIVE_MAX).await
    }

    async fn read_line_append<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
        first_timeout: Duration,
    ) -> Result<(), B::Error> {
        let mut timeout = first_timeout;
        loop {
            let byte = match self
                .read_response_byte_filtered(timeout, buf.is_empty())
                .await
            {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(response_byte_timeout_error(buf.len())),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
            if buf.len() >= 2
                && buf[buf.len() - 2] == sdi12_core::CR
                && buf[buf.len() - 1] == sdi12_core::LF
            {
                self.mark_response_completed_now().await?;
                return Ok(());
            }
            timeout = INTER_CHARACTER_RECEIVE_MAX;
        }
    }

    async fn read_extended_text_response<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<(), B::Error> {
        buf.clear();
        self.read_line_append(buf, RESPONSE_START_RECEIVE_MAX)
            .await?;
        if buf.len() < 4 || buf.get(1) != Some(&sdi12_core::STX) {
            return Err(Error::Protocol(ProtocolError::MissingStx));
        }

        loop {
            let byte = match self.read_response_byte(EXTENDED_TEXT_INTERLINE_MAX).await {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(Error::Protocol(ProtocolError::MissingEtx)),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
            if byte == sdi12_core::ETX {
                self.mark_response_completed_now().await?;
                return Ok(());
            }
            self.read_line_append(buf, INTER_CHARACTER_RECEIVE_MAX)
                .await?;
        }
    }

    async fn read_binary_response<const BUF: usize>(
        &mut self,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<(), B::Error> {
        buf.clear();
        for index in 0..4 {
            let timeout = if index == 0 {
                RESPONSE_START_RECEIVE_MAX
            } else {
                INTER_CHARACTER_RECEIVE_MAX
            };
            let byte = match self.read_response_byte(timeout).await {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(response_byte_timeout_error(buf.len())),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
        }

        let packet_size = u16::from_le_bytes([buf[1], buf[2]]) as usize;
        if packet_size > sdi12_core::MAX_HIGH_VOLUME_BINARY_PAYLOAD {
            return Err(Error::Protocol(ProtocolError::PayloadTooLarge));
        }
        let remaining = packet_size + 2;
        for _ in 0..remaining {
            let byte = match self.read_response_byte(INTER_CHARACTER_RECEIVE_MAX).await {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(Error::InterCharacterTimeout),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
        }
        self.mark_response_completed_now().await?;
        Ok(())
    }

    async fn wait_for_service_request<const BUF: usize>(
        &mut self,
        address: Address,
        seconds: u16,
        buf: &mut Vec<u8, BUF>,
    ) -> Result<bool, B::Error> {
        buf.clear();
        let start = self.now().await?;
        let deadline = start.saturating_add(Duration::from_millis(u64::from(seconds) * 1_000));
        let Some(first_timeout) =
            service_request_byte_start_timeout(start, deadline, SERVICE_REQUEST_RESPONSE_BYTES)
        else {
            let now = self.now().await?;
            if now < deadline {
                sdi12_bus::AsyncDelay::delay(&mut self.bus, deadline.saturating_sub(now))
                    .await
                    .map_err(Error::Bus)?;
            }
            return Ok(false);
        };
        let first = match self.read_response_byte(first_timeout).await {
            Ok(byte) => byte,
            Err(Error::Timeout) => {
                let now = self.now().await?;
                if now < deadline {
                    sdi12_bus::AsyncDelay::delay(&mut self.bus, deadline.saturating_sub(now))
                        .await
                        .map_err(Error::Bus)?;
                }
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        buf.push(first)
            .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
        loop {
            let now = self.now().await?;
            let bytes_to_complete = service_request_remaining_bytes_so_far(buf.len());
            let Some(deadline_timeout) =
                service_request_byte_start_timeout(now, deadline, bytes_to_complete)
            else {
                return Err(Error::NoResponse);
            };
            let timeout = min_duration(INTER_CHARACTER_RECEIVE_MAX, deadline_timeout);
            let byte = match self.read_response_byte(timeout).await {
                Ok(byte) => byte,
                Err(Error::Timeout) => return Err(Error::NoResponse),
                Err(error) => return Err(error),
            };
            buf.push(byte)
                .map_err(|_| Error::Protocol(ProtocolError::TooLong))?;
            if buf.len() >= 2
                && buf[buf.len() - 2] == sdi12_core::CR
                && buf[buf.len() - 1] == sdi12_core::LF
            {
                let actual = sdi12_core::parse_ack_response(buf.as_slice())?;
                self.expect_address(address, actual)?;
                return Ok(true);
            }
        }
    }

    async fn read_response_byte(&mut self, timeout: Duration) -> Result<u8, B::Error> {
        self.read_response_byte_filtered(timeout, false).await
    }

    async fn read_response_byte_filtered(
        &mut self,
        timeout: Duration,
        ignore_leading_corruption: bool,
    ) -> Result<u8, B::Error> {
        let deadline = self.now().await?.saturating_add(timeout);
        loop {
            let now = self.now().await?;
            if now >= deadline {
                return Err(Error::Timeout);
            }
            match sdi12_bus::AsyncReadByte::read_event(&mut self.bus, deadline.saturating_sub(now))
                .await
                .map_err(Error::Bus)?
            {
                BusEvent::Byte(byte) => return Ok(byte),
                BusEvent::Timeout => return Err(Error::Timeout),
                BusEvent::Idle(_) => {}
                BusEvent::ParityError if ignore_leading_corruption => {}
                BusEvent::FramingError if ignore_leading_corruption => {}
                BusEvent::ParityError => return Err(Error::ParityError),
                BusEvent::FramingError => return Err(Error::FramingError),
                BusEvent::BusContention | BusEvent::Break(_) => {
                    return Err(Error::BusContention);
                }
            }
        }
    }

    async fn now(&mut self) -> Result<Duration, B::Error> {
        sdi12_bus::AsyncMonotonicClock::now(&mut self.bus)
            .await
            .map_err(Error::Bus)
    }

    fn expect_address(&self, expected: Address, actual: Address) -> Result<(), B::Error> {
        if expected == actual {
            Ok(())
        } else {
            Err(Error::UnexpectedAddress { expected, actual })
        }
    }
}

fn is_retryable_transaction_error<E>(error: &Error<E>) -> bool {
    match error {
        Error::NoResponse
        | Error::RetryExhausted { .. }
        | Error::Timeout
        | Error::ResponseStartTimeout
        | Error::InterCharacterTimeout
        | Error::ParityError
        | Error::FramingError
        | Error::BusContention => true,
        Error::Protocol(error) => is_retryable_protocol_error(*error),
        Error::Bus(_)
        | Error::UnexpectedAddress { .. }
        | Error::IncompleteData { .. }
        | Error::MeasurementAborted
        | Error::MeasurementNotReady
        | Error::TooManyValues => false,
    }
}

fn retry_cause_from_error<E>(error: &Error<E>) -> RetryCause {
    match error {
        Error::NoResponse => RetryCause::NoResponse,
        Error::Timeout => RetryCause::Timeout,
        Error::ResponseStartTimeout => RetryCause::ResponseStartTimeout,
        Error::InterCharacterTimeout => RetryCause::InterCharacterTimeout,
        Error::ParityError => RetryCause::ParityError,
        Error::FramingError => RetryCause::FramingError,
        Error::BusContention => RetryCause::BusContention,
        Error::Protocol(error) => RetryCause::Protocol(*error),
        Error::RetryExhausted { last, .. } => *last,
        Error::Bus(_)
        | Error::UnexpectedAddress { .. }
        | Error::IncompleteData { .. }
        | Error::MeasurementAborted
        | Error::MeasurementNotReady
        | Error::TooManyValues => RetryCause::NoResponse,
    }
}

fn retry_exhausted_error<E>(attempts: u16, last: Option<RetryCause>) -> Error<E> {
    Error::RetryExhausted {
        attempts,
        last: last.unwrap_or(RetryCause::NoResponse),
    }
}

fn validate_measurement_status_kind(kind: MeasurementKind) -> ProtocolResult<()> {
    if matches!(kind, MeasurementKind::Continuous { .. }) {
        Err(ProtocolError::InvalidCommand)
    } else {
        Ok(())
    }
}

fn measurement_status_count_must_be_nonzero(kind: MeasurementKind) -> bool {
    matches!(
        kind,
        MeasurementKind::Measurement { index: 0, .. }
            | MeasurementKind::Concurrent { index: 0, .. }
    )
}

fn validate_measurement_status_count(
    kind: MeasurementKind,
    status: MeasurementStatus,
) -> ProtocolResult<()> {
    if measurement_status_count_must_be_nonzero(kind) && status.count == 0 {
        Err(ProtocolError::InvalidNumber)
    } else {
        Ok(())
    }
}

fn parse_measurement_status_response_for_kind(
    line: &[u8],
    kind: MeasurementKind,
) -> ProtocolResult<MeasurementStatus> {
    let status = sdi12_core::parse_measurement_status_response(line, kind.count_width())?;
    validate_measurement_status_count(kind, status)?;
    Ok(status)
}

fn validate_ascii_collection_kind(kind: MeasurementKind) -> ProtocolResult<()> {
    if matches!(
        kind,
        MeasurementKind::HighVolumeBinary | MeasurementKind::Continuous { .. }
    ) {
        Err(ProtocolError::InvalidCommand)
    } else {
        Ok(())
    }
}

fn is_retryable_protocol_error(error: ProtocolError) -> bool {
    !matches!(
        error,
        ProtocolError::TooLong | ProtocolError::TooManyValues | ProtocolError::TooManyFields
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::convert::Infallible;
    use sdi12_adapter_packed_uart::PackedUartBus;
    use sdi12_bus::fake::{FakeBus, ReadOp, WriteOp};
    use sdi12_bus::{BYTE_TIME_7E1_US, IDLE_BEFORE_BREAK_REQUIRED, LineState, SENSOR_WAKE_MAX};
    use std::vec::Vec as StdVec;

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

    fn has_delay(bus: &FakeBus, duration: Duration) -> bool {
        bus.write_records()
            .iter()
            .any(|record| matches!(record.op, WriteOp::Delay(delay) if delay == duration))
    }

    fn push_packed_ascii(bus: &mut FakeBus, bytes: &[u8]) {
        for &byte in bytes {
            bus.push_read(ReadOp::Byte(sdi12_core::pack_7e1_as_8n1(byte).unwrap()));
        }
    }

    #[test]
    fn response_timeout_errors_distinguish_start_from_inter_character() {
        assert_eq!(
            response_byte_timeout_error::<Infallible>(0),
            Error::ResponseStartTimeout
        );
        assert_eq!(
            response_byte_timeout_error::<Infallible>(1),
            Error::InterCharacterTimeout
        );
    }

    fn unpack_packed_ascii(bytes: &[u8]) -> StdVec<u8> {
        bytes
            .iter()
            .map(|byte| sdi12_core::unpack_7e1_from_8n1(*byte).unwrap())
            .collect()
    }

    #[test]
    fn acknowledge_sends_break_and_command() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);
        recorder.acknowledge(address).unwrap();
        let bus = recorder.into_inner();
        assert!(
            bus.writes()
                .contains(&WriteOp::Drive(sdi12_bus::LineState::Spacing))
        );
        assert_eq!(bus.written_bytes(), b"0!");
    }

    #[test]
    fn change_address_accepts_new_or_original_address_response() {
        let zero = Address::zero();
        let one = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"1\r\n");
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 8> = Vec::new();

        let changed = recorder.change_address(zero, one, &mut buf).unwrap();
        let unchanged = recorder.change_address(zero, one, &mut buf).unwrap();

        assert_eq!(changed, one);
        assert_eq!(unchanged, zero);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0A1!0A1!");
    }

    #[test]
    fn change_address_rejects_unrelated_address_response() {
        let zero = Address::zero();
        let one = Address::new(b'1').unwrap();
        let two = Address::new(b'2').unwrap();
        let mut bus = FakeBus::new();
        bus.push_bytes(&[two.as_byte(), sdi12_core::CR, sdi12_core::LF]);
        let mut recorder = Recorder::with_retries(
            bus,
            RetryPolicy {
                outer_attempts: 1,
                inner_attempts: 1,
            },
        );
        let mut buf: Vec<u8, 8> = Vec::new();

        let error = recorder.change_address(zero, one, &mut buf).unwrap_err();

        assert_eq!(
            error,
            Error::RetryExhausted {
                attempts: 2,
                last: RetryCause::ResponseStartTimeout,
            }
        );
        assert!(recorder.into_inner().written_bytes().starts_with(b"0A1!"));
    }

    #[test]
    fn identify_measurement_supports_indexed_and_high_volume_status_widths() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00003\r\n");
        bus.push_bytes(b"000012\r\n");
        bus.push_bytes(b"0000007\r\n");
        bus.push_bytes(b"0005008\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 16> = Vec::new();

        let indexed = recorder
            .identify_measurement(
                address,
                MeasurementKind::Measurement {
                    index: 1,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        let concurrent = recorder
            .identify_measurement(
                address,
                MeasurementKind::Concurrent {
                    index: 5,
                    crc: true,
                },
                &mut buf,
            )
            .unwrap();
        let high_volume_ascii = recorder
            .identify_measurement(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .unwrap();
        let high_volume_binary = recorder
            .identify_measurement(address, MeasurementKind::HighVolumeBinary, &mut buf)
            .unwrap();

        assert_eq!(indexed.count, 3);
        assert_eq!(concurrent.count, 12);
        assert_eq!(high_volume_ascii.count, 7);
        assert_eq!(high_volume_binary.seconds, 5);
        assert_eq!(high_volume_binary.count, 8);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0IM1!0ICC5!0IHA!0IHB!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_change_address_accepts_new_or_original_address_response() {
        let zero = Address::zero();
        let one = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"1\r\n");
        bus.push_bytes(b"0\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 8> = Vec::new();

        let changed = block_on(recorder.change_address(zero, one, &mut buf)).unwrap();
        let unchanged = block_on(recorder.change_address(zero, one, &mut buf)).unwrap();

        assert_eq!(changed, one);
        assert_eq!(unchanged, zero);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0A1!0A1!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_identify_measurement_supports_high_volume_status_width() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000007\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 16> = Vec::new();

        let status = block_on(recorder.identify_measurement(
            address,
            MeasurementKind::HighVolumeAscii,
            &mut buf,
        ))
        .unwrap();

        assert_eq!(status.count, 7);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0IHA!");
    }

    #[test]
    fn retries_after_no_response() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_read(sdi12_bus::fake::ReadOp::Timeout);
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);
        recorder.acknowledge(address).unwrap();
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0!0!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_recorder_ignores_leading_parity_noise() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_read(ReadOp::ParityError);
        bus.push_bytes(b"0\r\n");
        let mut recorder = AsyncRecorder::new(bus);

        block_on(recorder.acknowledge(address)).unwrap();

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0!");
    }

    #[test]
    fn ignores_leading_parity_noise() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_read(ReadOp::ParityError);
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);

        recorder.acknowledge(address).unwrap();

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0!");
    }

    #[test]
    fn retries_after_parity_error_once_response_has_started() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_read(ReadOp::Byte(b'0'));
        bus.push_read(ReadOp::ParityError);
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);

        recorder.acknowledge(address).unwrap();

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0!0!");
    }

    #[test]
    fn ignores_leading_packed_uart_parity_noise() {
        let address = Address::zero();
        let mut inner = FakeBus::new();
        let bad_parity = sdi12_core::pack_7e1_as_8n1(b'0').unwrap() ^ 0x80;
        inner.push_read(ReadOp::Byte(bad_parity));
        push_packed_ascii(&mut inner, b"0\r\n");
        let mut recorder = Recorder::new(PackedUartBus::new(inner));

        recorder.acknowledge(address).unwrap();

        let inner = recorder.into_inner().into_inner();
        assert_eq!(
            inner.current_frame_mode(),
            Some(FrameMode::PackedAscii7E1Over8N1)
        );
        assert_eq!(unpack_packed_ascii(&inner.written_bytes()), b"0!");
    }

    #[test]
    fn retries_after_invalid_response_format() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b":\r\n");
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);

        recorder.acknowledge(address).unwrap();

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0!0!");
    }

    #[test]
    fn fresh_break_after_response_waits_for_no_break_window_to_expire() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0\r\n");
        let mut identification: String<64> = String::new();
        sdi12_core::write_identification_response(
            address,
            sdi12_core::Version::new(1, 4),
            "RUSTSDI ",
            "BRING1",
            "001",
            "HIL",
            &mut identification,
        )
        .unwrap();
        bus.push_bytes(identification.as_bytes());
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 64> = Vec::new();

        recorder.acknowledge(address).unwrap();
        recorder.identify(address, &mut buf).unwrap();

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0!0I!");
        assert!(bus.writes().contains(&WriteOp::Delay(fresh_break_delay())));
    }

    #[test]
    fn undersized_response_buffer_surfaces_too_long_without_retry() {
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 2> = Vec::new();

        let error = recorder.transparent_command(b"0X!", &mut buf).unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::TooLong));
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0X!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_transparent_command_relays_response() {
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0OK\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 16> = Vec::new();

        block_on(recorder.transparent_command(b"0X!", &mut buf)).unwrap();

        assert_eq!(buf.as_slice(), b"0OK\r\n");
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0X!");
    }

    #[test]
    fn too_many_values_surfaces_without_retry() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0+1+2\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 16> = Vec::new();

        let error = recorder
            .read_data_fragment::<1, 16>(address, 0, false, ValuesFieldLimit::Standard, &mut buf)
            .unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::TooManyValues));
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0D0!");
    }

    #[test]
    fn new_sensor_address_gets_fresh_break() {
        let zero = Address::zero();
        let one = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0\r\n");
        bus.push_bytes(b"1\r\n");
        let mut recorder = Recorder::new(bus);

        recorder.acknowledge(zero).unwrap();
        recorder.acknowledge(one).unwrap();

        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(LineState::Spacing)))
            .count();
        assert_eq!(breaks, 2);
        assert_eq!(bus.written_bytes(), b"0!1!");
    }

    #[test]
    fn standalone_data_command_after_idle_boundary_sends_break() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.advance_time(IDLE_BEFORE_BREAK_REQUIRED.saturating_add(Duration::from_micros(1)));
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let response = recorder
            .read_data_fragment::<4, 32>(address, 0, false, ValuesFieldLimit::Standard, &mut buf)
            .unwrap();

        assert_eq!(response.values[0].as_str(), "+1.23");
        let bus = recorder.into_inner();
        assert!(
            bus.writes()
                .contains(&WriteOp::Drive(sdi12_bus::LineState::Spacing))
        );
        assert_eq!(bus.written_bytes(), b"0D0!");
    }

    #[test]
    fn retry_timing_keeps_retry_gap_bounded_and_late_retry_after_break_edge() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_read(sdi12_bus::fake::ReadOp::Timeout);
        bus.push_read(sdi12_bus::fake::ReadOp::Timeout);
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);

        recorder.acknowledge(address).unwrap();

        let bus = recorder.into_inner();
        let break_start = bus
            .write_records()
            .iter()
            .find_map(|record| match &record.op {
                WriteOp::Drive(LineState::Spacing) => Some(record.at),
                _ => None,
            })
            .unwrap();
        let command_starts: std::vec::Vec<_> = bus
            .write_records()
            .iter()
            .filter_map(|record| match &record.op {
                WriteOp::Byte(_, byte) if *byte == b'0' => Some(record.at),
                _ => None,
            })
            .collect();

        assert_eq!(command_starts.len(), 3);
        assert!(
            command_starts[2].as_micros() - break_start.as_micros() > SENSOR_WAKE_MAX.as_micros()
        );

        let command_wire_time = BYTE_TIME_7E1_US * 2;
        for starts in command_starts.windows(2) {
            let previous_stop = starts[0].as_micros() + command_wire_time;
            let retry_gap = starts[1].as_micros() - previous_stop;
            assert!(retry_gap >= RETRY_RESPONSE_WAIT_MIN.as_micros());
            assert!(retry_gap <= IDLE_BEFORE_BREAK_REQUIRED.as_micros());
        }
    }

    #[test]
    fn retry_window_keeps_trying_until_sensor_wake_window_passes() {
        let address = Address::zero();
        let bus = FakeBus::new();
        let mut recorder = Recorder::with_retries(
            bus,
            RetryPolicy {
                outer_attempts: 1,
                inner_attempts: 1,
            },
        );

        let error = recorder.acknowledge(address).unwrap_err();

        assert_eq!(
            error,
            Error::RetryExhausted {
                attempts: 2,
                last: RetryCause::ResponseStartTimeout,
            }
        );
        let bus = recorder.into_inner();
        let break_start = bus
            .write_records()
            .iter()
            .find_map(|record| match &record.op {
                WriteOp::Drive(LineState::Spacing) => Some(record.at),
                _ => None,
            })
            .unwrap();
        let command_starts: std::vec::Vec<_> = bus
            .write_records()
            .iter()
            .filter_map(|record| match &record.op {
                WriteOp::Byte(_, byte) if *byte == b'0' => Some(record.at),
                _ => None,
            })
            .collect();
        let latest_delay_end = bus
            .write_records()
            .iter()
            .filter_map(|record| match &record.op {
                WriteOp::Delay(duration) => Some(record.at.saturating_add(*duration)),
                _ => None,
            })
            .max()
            .unwrap();

        assert!(!command_starts.is_empty());
        assert!(command_starts.first().unwrap().saturating_sub(break_start) < SENSOR_WAKE_MAX);
        assert!(latest_delay_end.saturating_sub(break_start) > SENSOR_WAKE_MAX);
    }

    #[test]
    fn breakless_d0_retry_repeats_outer_sequence_with_break() {
        let address = Address::zero();
        let bus = FakeBus::new();
        let mut recorder = Recorder::with_retries(
            bus,
            RetryPolicy {
                outer_attempts: 2,
                inner_attempts: 1,
            },
        );
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = recorder
            .read_data_fragment_after_service_request::<4, 32>(
                address,
                0,
                false,
                ValuesFieldLimit::Standard,
                Duration::from_millis(1),
                &mut buf,
            )
            .unwrap_err();

        assert_eq!(
            error,
            Error::RetryExhausted {
                attempts: 3,
                last: RetryCause::ResponseStartTimeout,
            }
        );
        let bus = recorder.into_inner();
        let first_break = bus
            .write_records()
            .iter()
            .find_map(|record| match &record.op {
                WriteOp::Drive(LineState::Spacing) => Some(record.at),
                _ => None,
            })
            .unwrap();
        let first_command = bus
            .write_records()
            .iter()
            .find_map(|record| match &record.op {
                WriteOp::Byte(_, byte) if *byte == b'0' => Some(record.at),
                _ => None,
            })
            .unwrap();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(LineState::Spacing)))
            .count();

        assert!(first_command < first_break);
        assert_eq!(breaks, 1);
    }

    #[test]
    fn collects_fragmented_measurement_from_spec() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00059\r\n");
        bus.push_bytes(b"0\r\n");
        bus.push_bytes(b"0+1.11+2.22+3.33+4.44+5.55+6.66\r\n");
        bus.push_bytes(b"0+7.77+8.88+9.99\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 96> = Vec::new();
        let data = recorder
            .collect_ascii::<16, 16, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        assert_eq!(data.values.len(), 9);
        assert_eq!(data.fragments, 2);
        assert_eq!(data.values[8].as_str(), "+9.99");
    }

    #[test]
    fn ascii_collection_rejects_more_values_than_advertised() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0+1+2\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = recorder
            .collect_ascii::<4, 4, 32>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap_err();

        assert_eq!(error, Error::TooManyValues);
    }

    #[test]
    fn start_measurement_rejects_continuous_without_writing() {
        let address = Address::zero();
        let bus = FakeBus::new();
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = recorder
            .start_measurement(
                address,
                MeasurementKind::Continuous {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::InvalidCommand));
        let bus = recorder.into_inner();
        assert!(bus.written_bytes().is_empty());
    }

    #[test]
    fn start_measurement_retries_base_measurement_zero_count_status() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00000\r\n");
        bus.push_bytes(b"00001\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let status = recorder
            .start_measurement(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        assert_eq!(status.count, 1);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0M!0M!");
    }

    #[test]
    fn start_measurement_retries_base_concurrent_zero_count_status() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"000000\r\n");
        bus.push_bytes(b"000001\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let status = recorder
            .start_measurement(
                address,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        assert_eq!(status.count, 1);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0C!0C!");
    }

    #[test]
    fn collect_ascii_rejects_high_volume_binary_without_writing() {
        let address = Address::zero();
        let bus = FakeBus::new();
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = recorder
            .collect_ascii::<4, 4, 32>(address, MeasurementKind::HighVolumeBinary, &mut buf)
            .unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::InvalidCommand));
        let bus = recorder.into_inner();
        assert!(bus.written_bytes().is_empty());
    }

    #[test]
    fn collect_ascii_from_session_rejects_high_volume_binary_without_writing() {
        let address = Address::zero();
        let bus = FakeBus::new();
        let mut recorder = Recorder::new(bus);
        let session = MeasurementSession {
            address,
            kind: MeasurementKind::HighVolumeBinary,
            status: MeasurementStatus {
                address,
                seconds: 0,
                count: 1,
            },
            readiness: MeasurementReadiness::Immediate,
            no_break_until: None,
        };
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = recorder
            .collect_ascii_from_session::<4, 4, 32>(&session, &mut buf)
            .unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::InvalidCommand));
        let bus = recorder.into_inner();
        assert!(bus.written_bytes().is_empty());
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_recorder_collects_fragmented_measurement_from_spec() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00059\r\n");
        bus.push_bytes(b"0\r\n");
        bus.push_bytes(b"0+1.11+2.22+3.33+4.44+5.55+6.66\r\n");
        bus.push_bytes(b"0+7.77+8.88+9.99\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 96> = Vec::new();

        let data = block_on(recorder.collect_ascii::<16, 16, 96>(
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            &mut buf,
        ))
        .unwrap();

        assert_eq!(data.values.len(), 9);
        assert_eq!(data.fragments, 2);
        assert_eq!(data.values[8].as_str(), "+9.99");
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0M!0D0!0D1!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_ascii_collection_rejects_more_values_than_advertised() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0+1+2\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = block_on(recorder.collect_ascii::<4, 4, 32>(
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            &mut buf,
        ))
        .unwrap_err();

        assert_eq!(error, Error::TooManyValues);
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_start_measurement_rejects_continuous_without_writing() {
        let address = Address::zero();
        let bus = FakeBus::new();
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = block_on(recorder.start_measurement(
            address,
            MeasurementKind::Continuous {
                index: 0,
                crc: false,
            },
            &mut buf,
        ))
        .unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::InvalidCommand));
        let bus = recorder.into_inner();
        assert!(bus.written_bytes().is_empty());
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_start_measurement_retries_base_zero_count_status() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00000\r\n");
        bus.push_bytes(b"00001\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let status = block_on(recorder.start_measurement(
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            &mut buf,
        ))
        .unwrap();

        assert_eq!(status.count, 1);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0M!0M!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_collect_ascii_rejects_high_volume_binary_without_writing() {
        let address = Address::zero();
        let bus = FakeBus::new();
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = block_on(recorder.collect_ascii::<4, 4, 32>(
            address,
            MeasurementKind::HighVolumeBinary,
            &mut buf,
        ))
        .unwrap_err();

        assert_eq!(error, Error::Protocol(ProtocolError::InvalidCommand));
        let bus = recorder.into_inner();
        assert!(bus.written_bytes().is_empty());
    }

    #[test]
    fn empty_data_response_after_nonzero_count_reports_measurement_aborted() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = recorder
            .collect_ascii::<4, 4, 32>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap_err();

        assert_eq!(error, Error::MeasurementAborted);
    }

    #[test]
    fn d0_after_service_request_omits_initial_break() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        bus.push_bytes(b"0\r\n");
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 64> = Vec::new();
        let data = recorder
            .collect_ascii::<4, 4, 64>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        assert_eq!(data.values[0].as_str(), "+1.23");

        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(sdi12_bus::LineState::Spacing)))
            .count();
        assert_eq!(breaks, 1);
        assert_eq!(bus.written_bytes(), b"0M!0D0!");
    }

    #[test]
    fn d0_after_service_request_waits_before_no_break_follow_up() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        bus.push_bytes(b"0\r\n");
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 64> = Vec::new();

        recorder
            .collect_ascii::<4, 4, 64>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        let bus = recorder.into_inner();
        assert!(has_delay(&bus, RETRY_RESPONSE_WAIT_MIN));
        assert_eq!(bus.written_bytes(), b"0M!0D0!");
    }

    #[test]
    fn d0_after_immediate_measurement_omits_initial_break() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let data = recorder
            .collect_ascii::<4, 4, 32>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        assert_eq!(data.values[0].as_str(), "+1.23");
        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(sdi12_bus::LineState::Spacing)))
            .count();
        assert_eq!(breaks, 1);
        assert_eq!(bus.written_bytes(), b"0M!0D0!");
    }

    #[test]
    fn d0_after_immediate_measurement_waits_before_no_break_follow_up() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        recorder
            .collect_ascii::<4, 4, 32>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        let bus = recorder.into_inner();
        assert!(has_delay(&bus, RETRY_RESPONSE_WAIT_MIN));
        assert_eq!(bus.written_bytes(), b"0M!0D0!");
    }

    #[test]
    fn stale_immediate_session_uses_break_for_d0() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        recorder.bus_mut().advance_time(IDLE_BEFORE_BREAK_REQUIRED);
        let data = recorder
            .collect_ascii_from_session::<4, 4, 32>(&session, &mut buf)
            .unwrap();

        assert_eq!(data.values[0].as_str(), "+1.23");
        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(sdi12_bus::LineState::Spacing)))
            .count();
        assert_eq!(breaks, 2);
        assert_eq!(bus.written_bytes(), b"0M!0D0!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_d0_after_immediate_measurement_omits_initial_break() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let data = block_on(recorder.collect_ascii::<4, 4, 32>(
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            &mut buf,
        ))
        .unwrap();

        assert_eq!(data.values[0].as_str(), "+1.23");
        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(sdi12_bus::LineState::Spacing)))
            .count();
        assert_eq!(breaks, 1);
        assert_eq!(bus.written_bytes(), b"0M!0D0!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_d0_after_immediate_measurement_waits_before_no_break_follow_up() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        block_on(recorder.collect_ascii::<4, 4, 32>(
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            &mut buf,
        ))
        .unwrap();

        let bus = recorder.into_inner();
        assert!(has_delay(&bus, RETRY_RESPONSE_WAIT_MIN));
        assert_eq!(bus.written_bytes(), b"0M!0D0!");
    }

    #[test]
    fn stale_service_request_session_uses_break_for_d0() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        bus.push_bytes(b"0\r\n");
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        recorder
            .wait_for_measurement_ready(&mut session, &mut buf)
            .unwrap();

        recorder.bus_mut().advance_time(IDLE_BEFORE_BREAK_REQUIRED);
        let data = recorder
            .collect_ascii_from_session::<4, 4, 32>(&session, &mut buf)
            .unwrap();

        assert_eq!(data.values[0].as_str(), "+1.23");
        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(sdi12_bus::LineState::Spacing)))
            .count();
        assert_eq!(breaks, 2);
        assert_eq!(bus.written_bytes(), b"0M!0D0!");
    }

    #[test]
    fn measurement_session_tracks_lockout_until_service_request_or_ttt() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        bus.push_read(ReadOp::Timeout);
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        let processing_started_at = recorder.bus_mut().current_time();

        assert_eq!(
            session.readiness(),
            MeasurementReadiness::WaitingForServiceRequest
        );
        assert!(session.requires_recorder_lockout());
        assert!(!session.allows_other_sensor_traffic());

        let readiness = recorder
            .wait_for_measurement_ready(&mut session, &mut buf)
            .unwrap();

        assert_eq!(readiness, MeasurementReadiness::ProcessingTimeElapsed);
        assert!(session.ready_for_data());
        assert!(!session.requires_recorder_lockout());
        assert!(session.allows_other_sensor_traffic());

        let bus = recorder.into_inner();
        assert!(
            bus.current_time()
                >= processing_started_at.saturating_add(Duration::from_millis(1_000))
        );
        assert_eq!(bus.written_bytes(), b"0M!");
        assert!(
            bus.writes()
                .contains(&WriteOp::Read(Duration::from_micros(975_000)))
        );
    }

    #[test]
    fn service_request_wait_rejects_first_byte_too_late_for_complete_request() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        bus.push_read(ReadOp::ByteAfter(Duration::from_millis(990), b'0'));
        bus.push_bytes(b"\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        let processing_started_at = recorder.bus_mut().current_time();

        let readiness = recorder
            .wait_for_measurement_ready(&mut session, &mut buf)
            .unwrap();

        assert_eq!(readiness, MeasurementReadiness::ProcessingTimeElapsed);
        assert_eq!(
            session.readiness(),
            MeasurementReadiness::ProcessingTimeElapsed
        );
        assert!(!session.requires_recorder_lockout());
        assert!(buf.is_empty());

        let bus = recorder.into_inner();
        assert!(
            bus.current_time()
                >= processing_started_at.saturating_add(Duration::from_millis(1_000))
        );
        assert!(
            bus.writes()
                .contains(&WriteOp::Read(Duration::from_micros(975_000)))
        );
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_service_request_wait_rejects_first_byte_too_late_for_complete_request() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        bus.push_read(ReadOp::ByteAfter(Duration::from_millis(990), b'0'));
        bus.push_bytes(b"\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let mut session = block_on(recorder.start_measurement_session(
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            &mut buf,
        ))
        .unwrap();
        let processing_started_at = recorder.bus_mut().current_time();

        let readiness =
            block_on(recorder.wait_for_measurement_ready(&mut session, &mut buf)).unwrap();

        assert_eq!(readiness, MeasurementReadiness::ProcessingTimeElapsed);
        assert_eq!(
            session.readiness(),
            MeasurementReadiness::ProcessingTimeElapsed
        );
        assert!(!session.requires_recorder_lockout());
        assert!(buf.is_empty());

        let bus = recorder.into_inner();
        assert!(
            bus.current_time()
                >= processing_started_at.saturating_add(Duration::from_millis(1_000))
        );
        assert!(
            bus.writes()
                .contains(&WriteOp::Read(Duration::from_micros(975_000)))
        );
    }

    #[test]
    fn abort_measurement_sends_break_and_marks_session_aborted() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        assert!(recorder.abort_measurement(&mut session).unwrap());
        assert_eq!(session.readiness(), MeasurementReadiness::Aborted);
        assert!(session.aborted());
        assert!(!session.requires_recorder_lockout());
        assert!(session.allows_other_sensor_traffic());
        assert_eq!(
            recorder
                .wait_for_measurement_ready(&mut session, &mut buf)
                .unwrap(),
            MeasurementReadiness::Aborted
        );
        assert_eq!(
            recorder
                .collect_ascii_from_session::<4, 4, 32>(&session, &mut buf)
                .unwrap_err(),
            Error::MeasurementAborted
        );

        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(LineState::Spacing)))
            .count();
        assert_eq!(breaks, 2);
        assert!(matches!(bus.writes().last(), Some(WriteOp::Release)));
        assert_eq!(bus.written_bytes(), b"0M!");
    }

    #[test]
    fn abort_measurement_does_not_abort_concurrent_waits() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"000501\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        assert!(!recorder.abort_measurement(&mut session).unwrap());
        assert_eq!(
            session.readiness(),
            MeasurementReadiness::WaitingForProcessingTime
        );

        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(LineState::Spacing)))
            .count();
        assert_eq!(breaks, 1);
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_abort_measurement_sends_break_and_marks_session_aborted() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let mut session = block_on(recorder.start_measurement_session(
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            &mut buf,
        ))
        .unwrap();

        assert!(block_on(recorder.abort_measurement(&mut session)).unwrap());
        assert_eq!(session.readiness(), MeasurementReadiness::Aborted);
        assert_eq!(
            block_on(recorder.collect_ascii_from_session::<4, 4, 32>(&session, &mut buf))
                .unwrap_err(),
            Error::MeasurementAborted
        );

        let bus = recorder.into_inner();
        let breaks = bus
            .writes()
            .iter()
            .filter(|op| matches!(op, WriteOp::Drive(LineState::Spacing)))
            .count();
        assert_eq!(breaks, 2);
        assert!(matches!(bus.writes().last(), Some(WriteOp::Release)));
        assert_eq!(bus.written_bytes(), b"0M!");
    }

    #[test]
    fn concurrent_measurement_session_allows_other_sensor_traffic_while_waiting() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"000512\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        assert_eq!(
            session.readiness(),
            MeasurementReadiness::WaitingForProcessingTime
        );
        assert!(session.allows_other_sensor_traffic());

        let readiness = recorder
            .wait_for_measurement_ready(&mut session, &mut buf)
            .unwrap();

        assert_eq!(readiness, MeasurementReadiness::ProcessingTimeElapsed);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0C!");
        assert!(
            bus.writes()
                .contains(&WriteOp::Delay(Duration::from_millis(5_000)))
        );
    }

    #[test]
    fn scheduler_tracks_nonconcurrent_lockout_until_service_request_or_ttt() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00021\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        let started_at = recorder.bus_mut().current_time();

        let mut scheduler = MeasurementScheduler::<4>::new();
        scheduler.insert(session, started_at).unwrap();
        assert_eq!(
            scheduler.lockout(),
            Some(RecorderLockout {
                address,
                until: started_at.saturating_add(Duration::from_millis(2_000)),
            })
        );
        assert!(!scheduler.allows_command_to(Address::new(b'1').unwrap()));

        scheduler.refresh(started_at.saturating_add(Duration::from_millis(1_999)));
        assert!(scheduler.lockout().is_some());

        assert!(scheduler.record_service_request(address));
        assert_eq!(scheduler.lockout(), None);
        assert_eq!(scheduler.next_ready_index(), Some(0));
        assert_eq!(
            scheduler.sessions()[0].session.readiness(),
            MeasurementReadiness::ServiceRequestReceived
        );
    }

    #[test]
    fn scheduler_allows_concurrent_overlap_and_polls_after_processing_time() {
        let first = Address::zero();
        let second = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"000301\r\n");
        bus.push_bytes(b"100501\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let mut scheduler = MeasurementScheduler::<4>::new();

        let first_session = recorder
            .start_measurement_session(
                first,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        let first_started_at = recorder.bus_mut().current_time();
        scheduler.insert(first_session, first_started_at).unwrap();

        assert_eq!(scheduler.lockout(), None);
        assert!(scheduler.allows_command_to(second));
        assert!(!scheduler.allows_command_to(first));

        let second_session = recorder
            .start_measurement_session(
                second,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        let second_started_at = recorder.bus_mut().current_time();
        scheduler.insert(second_session, second_started_at).unwrap();

        scheduler.refresh(first_started_at.saturating_add(Duration::from_millis(2_999)));
        assert_eq!(scheduler.next_ready_index(), None);

        scheduler.refresh(first_started_at.saturating_add(Duration::from_millis(3_000)));
        assert_eq!(scheduler.next_ready_index(), Some(0));
        assert_eq!(
            scheduler.sessions()[0].session.readiness(),
            MeasurementReadiness::ProcessingTimeElapsed
        );
        assert_eq!(
            scheduler.next_deadline(),
            Some(second_started_at.saturating_add(Duration::from_millis(5_000)))
        );
    }

    #[test]
    fn scheduler_rejects_full_and_same_sensor_busy_insertions() {
        let address = Address::zero();
        let session = MeasurementSession {
            address,
            kind: MeasurementKind::HighVolumeAscii,
            status: MeasurementStatus {
                address,
                seconds: 1,
                count: 1,
            },
            readiness: MeasurementReadiness::WaitingForProcessingTime,
            no_break_until: None,
        };

        let mut scheduler = MeasurementScheduler::<1>::new();
        scheduler.insert(session, Duration::zero()).unwrap();
        assert_eq!(
            scheduler
                .insert(session, Duration::from_millis(1))
                .unwrap_err(),
            SchedulerError::SameSensorBusy { address }
        );

        let other = Address::new(b'1').unwrap();
        let other_session = MeasurementSession {
            address: other,
            status: MeasurementStatus {
                address: other,
                seconds: 0,
                count: 0,
            },
            ..session
        };
        assert_eq!(
            scheduler
                .insert(other_session, Duration::zero())
                .unwrap_err(),
            SchedulerError::Full
        );
    }

    #[test]
    fn scheduler_ignores_aborted_sessions_for_busy_and_deadline() {
        let address = Address::zero();
        let aborted = MeasurementSession {
            address,
            kind: MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            status: MeasurementStatus {
                address,
                seconds: 10,
                count: 1,
            },
            readiness: MeasurementReadiness::Aborted,
            no_break_until: None,
        };
        let waiting = MeasurementSession {
            readiness: MeasurementReadiness::WaitingForProcessingTime,
            ..aborted
        };
        let mut scheduler = MeasurementScheduler::<2>::new();

        scheduler.insert(aborted, Duration::zero()).unwrap();
        assert!(scheduler.allows_command_to(address));
        assert_eq!(scheduler.next_deadline(), None);
        scheduler.insert(waiting, Duration::from_millis(1)).unwrap();

        assert!(!scheduler.allows_command_to(address));
        assert_eq!(
            scheduler.next_deadline(),
            Some(Duration::from_millis(10_001))
        );
    }

    #[test]
    fn collect_ascii_from_unready_session_reports_not_ready() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"000501\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();
        let error = recorder
            .collect_ascii_from_session::<4, 4, 32>(&session, &mut buf)
            .unwrap_err();

        assert_eq!(error, Error::MeasurementNotReady);
    }

    #[test]
    fn zero_count_collection_does_not_send_data_command() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00000\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let data = recorder
            .collect_ascii::<4, 4, 32>(
                address,
                MeasurementKind::Measurement {
                    index: 1,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap();

        assert!(data.values.is_empty());
        assert_eq!(data.fragments, 0);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0M1!");
    }

    #[test]
    fn collects_verification_diagnostic_data() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00001\r\n");
        bus.push_bytes(b"0+9.9\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let data = recorder
            .collect_ascii::<4, 4, 32>(address, MeasurementKind::Verification, &mut buf)
            .unwrap();

        assert_eq!(data.values.len(), 1);
        assert_eq!(data.values[0].as_str(), "+9.9");
        assert_eq!(data.fragments, 1);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0V!0D0!");
    }

    #[test]
    fn d0_after_recent_service_request_can_be_read_without_break() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let response = recorder
            .read_data_fragment_after_service_request::<4, 32>(
                address,
                0,
                false,
                ValuesFieldLimit::Standard,
                Duration::from_millis(86),
                &mut buf,
            )
            .unwrap();

        assert_eq!(response.values[0].as_str(), "+1.23");
        let bus = recorder.into_inner();
        assert!(
            !bus.writes()
                .contains(&WriteOp::Drive(sdi12_bus::LineState::Spacing))
        );
        assert_eq!(bus.written_bytes(), b"0D0!");
    }

    #[test]
    fn d0_after_stale_service_request_uses_break() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0+1.23\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let response = recorder
            .read_data_fragment_after_service_request::<4, 32>(
                address,
                0,
                false,
                ValuesFieldLimit::Standard,
                IDLE_BEFORE_BREAK_REQUIRED,
                &mut buf,
            )
            .unwrap();

        assert_eq!(response.values[0].as_str(), "+1.23");
        let bus = recorder.into_inner();
        assert!(
            bus.writes()
                .contains(&WriteOp::Drive(sdi12_bus::LineState::Spacing))
        );
        assert_eq!(bus.written_bytes(), b"0D0!");
    }

    #[test]
    fn polls_continuous_metadata_until_invalid_parameter() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0,PR,mm;\r\n");
        bus.push_bytes(b"0,TA,degrees C;\r\n");
        bus.push_bytes(b"0\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 64> = Vec::new();
        let mut seen: Vec<u16, 4> = Vec::new();
        let count = recorder
            .poll_metadata_parameters::<4, 64, _>(
                address,
                MeasurementKind::Continuous {
                    index: 0,
                    crc: false,
                },
                &mut buf,
                |parameter, response| {
                    seen.push(parameter).unwrap();
                    assert_eq!(response.fields.len(), 2);
                },
            )
            .unwrap();

        assert_eq!(count, 2);
        assert_eq!(seen.as_slice(), &[1, 2]);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0IR0_001!0IR0_002!0IR0_003!");
    }

    #[test]
    fn reads_high_volume_binary_packet() {
        let address = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac]);
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let packet = recorder.read_binary_packet(address, 0, &mut buf).unwrap();
        assert_eq!(packet.data_type, sdi12_core::BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!");
        assert_eq!(bus.current_frame_mode(), Some(FrameMode::Binary8N1));
    }

    #[test]
    fn retries_binary_packet_after_oversized_header() {
        let address = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        let oversized = ((sdi12_core::MAX_HIGH_VOLUME_BINARY_PAYLOAD + 1) as u16).to_le_bytes();
        bus.push_bytes(&[address.as_byte(), oversized[0], oversized[1], 0x03]);
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac]);
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let packet = recorder.read_binary_packet(address, 0, &mut buf).unwrap();

        assert_eq!(packet.data_type, sdi12_core::BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!1DB0!");
    }

    #[test]
    fn retries_binary_packet_after_framing_error() {
        let address = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        bus.push_read(ReadOp::FramingError);
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac]);
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let packet = recorder.read_binary_packet(address, 0, &mut buf).unwrap();

        assert_eq!(packet.data_type, sdi12_core::BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!1DB0!");
    }

    #[test]
    fn retries_binary_packet_after_crc_error() {
        let address = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xad]);
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac]);
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let packet = recorder.read_binary_packet(address, 0, &mut buf).unwrap();

        assert_eq!(packet.data_type, sdi12_core::BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!1DB0!");
    }

    #[test]
    fn retries_binary_packet_after_misaligned_payload() {
        let address = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        let mut malformed: Vec<u8, 16> = Vec::new();
        malformed
            .extend_from_slice(&[address.as_byte(), 0x03, 0x00, 0x03, 0xff, 0xff, 0x01])
            .unwrap();
        let crc = sdi12_core::crc16(malformed.as_slice()).to_le_bytes();
        malformed.extend_from_slice(&crc).unwrap();
        bus.push_bytes(malformed.as_slice());
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac]);
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let packet = recorder.read_binary_packet(address, 0, &mut buf).unwrap();

        assert_eq!(packet.data_type, sdi12_core::BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!1DB0!");
    }

    #[test]
    fn retries_binary_packet_after_wrong_address() {
        let address = Address::new(b'1').unwrap();
        let wrong_address = Address::new(b'2').unwrap();
        let mut bus = FakeBus::new();
        let mut wrong_packet: Vec<u8, 32> = Vec::new();
        let mut good_packet: Vec<u8, 32> = Vec::new();
        sdi12_core::write_binary_packet(
            wrong_address,
            BinaryDataType::I16,
            &[0xff, 0xff, 0x01, 0x00],
            &mut wrong_packet,
        )
        .unwrap();
        sdi12_core::write_binary_packet(
            address,
            BinaryDataType::I16,
            &[0xff, 0xff, 0x01, 0x00],
            &mut good_packet,
        )
        .unwrap();
        bus.push_bytes(wrong_packet.as_slice());
        bus.push_bytes(good_packet.as_slice());
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let packet = recorder.read_binary_packet(address, 0, &mut buf).unwrap();

        assert_eq!(packet.address, address);
        assert_eq!(packet.data_type, BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!1DB0!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_recorder_retries_binary_packet_after_crc_error() {
        let address = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xad]);
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac]);
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let packet = block_on(recorder.read_binary_packet(address, 0, &mut buf)).unwrap();

        assert_eq!(packet.data_type, sdi12_core::BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!1DB0!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_recorder_retries_binary_packet_after_misaligned_payload() {
        let address = Address::new(b'1').unwrap();
        let mut bus = FakeBus::new();
        let mut malformed: Vec<u8, 16> = Vec::new();
        malformed
            .extend_from_slice(&[address.as_byte(), 0x03, 0x00, 0x03, 0xff, 0xff, 0x01])
            .unwrap();
        let crc = sdi12_core::crc16(malformed.as_slice()).to_le_bytes();
        malformed.extend_from_slice(&crc).unwrap();
        bus.push_bytes(malformed.as_slice());
        bus.push_bytes(&[0x31, 0x04, 0x00, 0x03, 0xff, 0xff, 0x01, 0x00, 0xc2, 0xac]);
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let packet = block_on(recorder.read_binary_packet(address, 0, &mut buf)).unwrap();

        assert_eq!(packet.data_type, sdi12_core::BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!1DB0!");
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_recorder_retries_binary_packet_after_wrong_address() {
        let address = Address::new(b'1').unwrap();
        let wrong_address = Address::new(b'2').unwrap();
        let mut bus = FakeBus::new();
        let mut wrong_packet: Vec<u8, 32> = Vec::new();
        let mut good_packet: Vec<u8, 32> = Vec::new();
        sdi12_core::write_binary_packet(
            wrong_address,
            BinaryDataType::I16,
            &[0xff, 0xff, 0x01, 0x00],
            &mut wrong_packet,
        )
        .unwrap();
        sdi12_core::write_binary_packet(
            address,
            BinaryDataType::I16,
            &[0xff, 0xff, 0x01, 0x00],
            &mut good_packet,
        )
        .unwrap();
        bus.push_bytes(wrong_packet.as_slice());
        bus.push_bytes(good_packet.as_slice());
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let packet = block_on(recorder.read_binary_packet(address, 0, &mut buf)).unwrap();

        assert_eq!(packet.address, address);
        assert_eq!(packet.data_type, BinaryDataType::I16);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"1DB0!1DB0!");
    }

    #[test]
    fn service_request_wait_surfaces_bus_contention() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"00011\r\n");
        bus.push_read(ReadOp::BusContention);
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let error = recorder
            .collect_ascii::<4, 4, 32>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .unwrap_err();

        assert_eq!(error, Error::BusContention);
    }

    #[test]
    fn collects_high_volume_binary_values() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000002\r\n");

        let mut packet: Vec<u8, 32> = Vec::new();
        sdi12_core::write_binary_values_packet(
            address,
            &[BinaryValue::I16(-1), BinaryValue::I16(1)],
            &mut packet,
        )
        .unwrap();
        bus.push_bytes(packet.as_slice());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let data = recorder
            .collect_binary::<4, 4, 32>(address, &mut buf)
            .unwrap();
        assert_eq!(
            data.values.as_slice(),
            &[BinaryValue::I16(-1), BinaryValue::I16(1)]
        );
        assert_eq!(data.packets, 1);
        assert_eq!(data.data_type, Some(BinaryDataType::I16));

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0HB!0DB0!");
        assert_eq!(
            bus.writes()
                .iter()
                .filter(|op| matches!(op, WriteOp::Drive(LineState::Spacing)))
                .count(),
            1,
            "immediate high-volume binary DB0 must use the no-break data window"
        );
        assert_eq!(bus.current_frame_mode(), Some(FrameMode::Binary8N1));
    }

    #[test]
    fn binary_collection_rejects_more_values_than_advertised() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000001\r\n");

        let mut packet: Vec<u8, 32> = Vec::new();
        sdi12_core::write_binary_values_packet(
            address,
            &[BinaryValue::I16(-1), BinaryValue::I16(1)],
            &mut packet,
        )
        .unwrap();
        bus.push_bytes(packet.as_slice());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let error = recorder
            .collect_binary::<4, 4, 32>(address, &mut buf)
            .unwrap_err();

        assert_eq!(error, Error::TooManyValues);
    }

    #[test]
    fn binary_collection_reports_measurement_aborted_on_empty_invalid_packet_before_count() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000001\r\n");

        let mut packet: Vec<u8, 32> = Vec::new();
        sdi12_core::write_binary_packet(address, BinaryDataType::InvalidRequest, &[], &mut packet)
            .unwrap();
        bus.push_bytes(packet.as_slice());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let error = recorder
            .collect_binary::<4, 4, 32>(address, &mut buf)
            .unwrap_err();

        assert_eq!(error, Error::MeasurementAborted);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0HB!0DB0!");
    }

    #[test]
    fn db0_after_immediate_binary_waits_before_no_break_follow_up() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000001\r\n");

        let mut packet: Vec<u8, 32> = Vec::new();
        sdi12_core::write_binary_values_packet(address, &[BinaryValue::I16(-1)], &mut packet)
            .unwrap();
        bus.push_bytes(packet.as_slice());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        recorder
            .collect_binary::<4, 4, 32>(address, &mut buf)
            .unwrap();

        let bus = recorder.into_inner();
        assert!(has_delay(&bus, RETRY_RESPONSE_WAIT_MIN));
        assert_eq!(bus.written_bytes(), b"0HB!0DB0!");
    }

    #[test]
    fn collects_high_volume_binary_values_with_mixed_packet_types() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000002\r\n");

        let mut packet0: Vec<u8, 32> = Vec::new();
        sdi12_core::write_binary_values_packet(address, &[BinaryValue::I16(-1)], &mut packet0)
            .unwrap();
        bus.push_bytes(packet0.as_slice());

        let mut packet1: Vec<u8, 32> = Vec::new();
        sdi12_core::write_binary_values_packet(address, &[BinaryValue::F32(1.5)], &mut packet1)
            .unwrap();
        bus.push_bytes(packet1.as_slice());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let data = recorder
            .collect_binary::<4, 4, 32>(address, &mut buf)
            .unwrap();

        assert_eq!(
            data.values.as_slice(),
            &[BinaryValue::I16(-1), BinaryValue::F32(1.5)]
        );
        assert_eq!(data.packets, 2);
        assert_eq!(data.data_type, None);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0HB!0DB0!0DB1!");
        assert_eq!(
            bus.writes()
                .iter()
                .filter(|op| matches!(op, WriteOp::Drive(LineState::Spacing)))
                .count(),
            2,
            "DB0 uses the no-break window; later DBn fragments use a fresh break"
        );
    }

    #[test]
    fn collect_binary_from_unready_session_reports_not_ready() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0005002\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let session = recorder
            .start_measurement_session(address, MeasurementKind::HighVolumeBinary, &mut buf)
            .unwrap();
        let error = recorder
            .collect_binary_from_session::<4, 4, 32>(&session, &mut buf)
            .unwrap_err();

        assert_eq!(error, Error::MeasurementNotReady);
    }

    #[test]
    fn zero_count_binary_collection_does_not_send_data_command() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000000\r\n");
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();

        let data = recorder
            .collect_binary::<4, 4, 32>(address, &mut buf)
            .unwrap();

        assert!(data.values.is_empty());
        assert_eq!(data.packets, 0);
        assert_eq!(data.data_type, None);
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0HB!");
    }

    #[test]
    fn collects_high_volume_ascii_with_crc_fragments() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000002\r\n");

        let first = [AsciiValue::new("+1.23").unwrap()];
        let second = [AsciiValue::new("+4.56").unwrap()];
        let mut line: heapless::String<96> = heapless::String::new();
        sdi12_core::write_data_response_limited(
            address,
            &first,
            true,
            ValuesFieldLimit::Large,
            &mut line,
        )
        .unwrap();
        bus.push_bytes(line.as_bytes());
        line.clear();
        sdi12_core::write_data_response_limited(
            address,
            &second,
            true,
            ValuesFieldLimit::Large,
            &mut line,
        )
        .unwrap();
        bus.push_bytes(line.as_bytes());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 96> = Vec::new();
        let data = recorder
            .collect_ascii::<4, 4, 96>(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .unwrap();
        assert_eq!(data.values.len(), 2);
        assert_eq!(data.fragments, 2);
        assert_eq!(data.values[1].as_str(), "+4.56");

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0HA!0D0!0D1!");
    }

    #[test]
    fn reads_high_volume_ascii_fragment_999_without_padded_index() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        let values = [AsciiValue::new("+9.99").unwrap()];
        let mut line: heapless::String<32> = heapless::String::new();
        sdi12_core::write_data_response_limited(
            address,
            &values,
            true,
            ValuesFieldLimit::Large,
            &mut line,
        )
        .unwrap();
        bus.push_bytes(line.as_bytes());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let response = recorder
            .read_data_fragment::<4, 32>(address, 999, true, ValuesFieldLimit::Large, &mut buf)
            .unwrap();

        assert_eq!(response.values[0].as_str(), "+9.99");
        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0D999!");
    }

    #[test]
    fn collects_999_high_volume_ascii_fragments_without_padded_indices() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0000999\r\n");

        let values = [AsciiValue::new("+1").unwrap()];
        for _ in 0..999 {
            let mut line: heapless::String<16> = heapless::String::new();
            sdi12_core::write_data_response_limited(
                address,
                &values,
                true,
                ValuesFieldLimit::Large,
                &mut line,
            )
            .unwrap();
            bus.push_bytes(line.as_bytes());
        }

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let data = recorder
            .collect_ascii::<999, 1, 32>(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .unwrap();

        assert_eq!(data.values.len(), 999);
        assert_eq!(data.fragments, 999);
        let bus = recorder.into_inner();
        let written = bus.written_bytes();
        let written = core::str::from_utf8(written.as_slice()).unwrap();
        assert!(written.starts_with("0HA!0D0!0D1!0D2!"));
        assert!(written.ends_with("0D998!"));
        assert!(!written.contains("0D099!"));
        assert!(!written.contains("0D999!"));
    }

    #[test]
    fn reads_continuous_crc_response() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        let values = [AsciiValue::new("+7.89").unwrap()];
        let mut line: heapless::String<32> = heapless::String::new();
        sdi12_core::write_data_response_limited(
            address,
            &values,
            true,
            ValuesFieldLimit::Large,
            &mut line,
        )
        .unwrap();
        bus.push_bytes(line.as_bytes());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let data = recorder
            .continuous::<4, 32>(address, 0, true, &mut buf)
            .unwrap();
        assert_eq!(data.values[0].as_str(), "+7.89");

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0RC0!");
    }

    #[test]
    fn reads_indexed_continuous_measurements() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        bus.push_bytes(b"0+1.23\r\n");

        let values = [AsciiValue::new("+9.87").unwrap()];
        let mut line: heapless::String<32> = heapless::String::new();
        sdi12_core::write_data_response_limited(
            address,
            &values,
            true,
            ValuesFieldLimit::Large,
            &mut line,
        )
        .unwrap();
        bus.push_bytes(line.as_bytes());

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 32> = Vec::new();
        let plain = recorder
            .continuous::<4, 32>(address, 9, false, &mut buf)
            .unwrap();
        assert_eq!(plain.values[0].as_str(), "+1.23");

        let crc = recorder
            .continuous::<4, 32>(address, 9, true, &mut buf)
            .unwrap();
        assert_eq!(crc.values[0].as_str(), "+9.87");

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0R9!0RC9!");
    }

    #[test]
    fn transparent_extended_text_reads_until_etx() {
        let mut bus = FakeBus::new();
        bus.push_bytes(
            b"0\x02This is the first line of text.\r\nThis is the second line of text.\r\nthird\r\n\x03",
        );
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 128> = Vec::new();
        let response = recorder
            .transparent_extended_text::<4, 128>(b"0XHELP!", &mut buf)
            .unwrap();
        assert_eq!(response.address, Address::zero());
        assert_eq!(response.lines.len(), 3);
        assert_eq!(response.lines[2], "third");
        drop(response);

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0XHELP!");
        assert!(
            bus.writes()
                .contains(&WriteOp::Read(EXTENDED_TEXT_INTERLINE_MAX))
        );
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_transparent_extended_text_reads_until_etx() {
        let mut bus = FakeBus::new();
        bus.push_bytes(
            b"0\x02This is the first line of text.\r\nThis is the second line of text.\r\nthird\r\n\x03",
        );
        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 128> = Vec::new();
        let response =
            block_on(recorder.transparent_extended_text::<4, 128>(b"0XHELP!", &mut buf)).unwrap();
        assert_eq!(response.address, Address::zero());
        assert_eq!(response.lines.len(), 3);
        assert_eq!(response.lines[2], "third");
        drop(response);

        let bus = recorder.into_inner();
        assert_eq!(bus.written_bytes(), b"0XHELP!");
        assert!(
            bus.writes()
                .contains(&WriteOp::Read(EXTENDED_TEXT_INTERLINE_MAX))
        );
    }
}
