//! Reusable hardware bring-up flows for SDI-12 boards.
//!
//! This crate contains protocol workloads that board binaries can run once a
//! real bus adapter is wired in. The code is hardware agnostic: it drives the
//! public recorder/responder APIs over `sdi12-bus` traits, so RP, STM32, ESP,
//! Linux, and host serial bring-up can share the same smoke sequence.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

use core::convert::Infallible;

use heapless::{String, Vec};
#[cfg(feature = "async")]
use sdi12_bus::{AsyncBus, AsyncMonotonicClock};
use sdi12_bus::{BlockingBus, MonotonicClock};
use sdi12_core::{
    Address, AsciiValue, BinaryDataType, Command, DataResponse, Identification, MeasurementKind,
    MeasurementStatus, MetadataResponse, Version,
};
#[cfg(feature = "async")]
use sdi12_recorder::AsyncRecorder;
use sdi12_recorder::{CollectedBinaryData, CollectedData, Recorder};
use sdi12_sensor::{
    BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts, MeasurementPlan,
    SensorHandler,
};

pub use sdi12_bus as bus;
pub use sdi12_core as protocol;
pub use sdi12_recorder as recorder;
pub use sdi12_sensor as sensor;

pub mod evidence;

const SMOKE_ASCII_TOTAL: usize = 32;
const SMOKE_ASCII_FRAGMENT_VALUES: usize = 8;
const SMOKE_BINARY_TOTAL: usize = 32;
const SMOKE_BINARY_PACKET_VALUES: usize = 16;
const SMOKE_METADATA_FIELDS: usize = 8;
const SMOKE_CONTINUOUS_VALUES: usize = 16;
pub const RECORDER_SMOKE_STEP_COUNT: u8 = 9;
pub const RECORDER_SMOKE_MAX_COMMANDS_PER_STEP: usize = 2;
pub const RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY: usize = 96;
pub const BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY: usize =
    RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RecorderSmokeStep {
    AddressQuery,
    Acknowledge,
    Identify,
    Measurement,
    CrcMeasurement,
    Continuous,
    Metadata,
    HighVolumeAscii,
    HighVolumeBinary,
}

pub const RECORDER_SMOKE_STEP_ORDER: [RecorderSmokeStep; RECORDER_SMOKE_STEP_COUNT as usize] = [
    RecorderSmokeStep::AddressQuery,
    RecorderSmokeStep::Acknowledge,
    RecorderSmokeStep::Identify,
    RecorderSmokeStep::Measurement,
    RecorderSmokeStep::CrcMeasurement,
    RecorderSmokeStep::Continuous,
    RecorderSmokeStep::Metadata,
    RecorderSmokeStep::HighVolumeAscii,
    RecorderSmokeStep::HighVolumeBinary,
];

impl RecorderSmokeStep {
    pub const fn label(self) -> &'static str {
        match self {
            Self::AddressQuery => "address query",
            Self::Acknowledge => "acknowledge active",
            Self::Identify => "identify",
            Self::Measurement => "measurement",
            Self::CrcMeasurement => "CRC measurement",
            Self::Continuous => "continuous data",
            Self::Metadata => "metadata",
            Self::HighVolumeAscii => "high-volume ASCII",
            Self::HighVolumeBinary => "high-volume binary",
        }
    }

    pub const fn command_count(self) -> u8 {
        match self {
            Self::Measurement
            | Self::CrcMeasurement
            | Self::HighVolumeAscii
            | Self::HighVolumeBinary => 2,
            Self::AddressQuery
            | Self::Acknowledge
            | Self::Identify
            | Self::Continuous
            | Self::Metadata => 1,
        }
    }

    pub const fn commands(self, address: Address) -> RecorderSmokeStepCommands {
        let placeholder = Command::address_query();
        match self {
            Self::AddressQuery => RecorderSmokeStepCommands::new(
                self,
                [Command::address_query(), placeholder],
                self.command_count(),
            ),
            Self::Acknowledge => RecorderSmokeStepCommands::new(
                self,
                [Command::acknowledge(address), placeholder],
                self.command_count(),
            ),
            Self::Identify => RecorderSmokeStepCommands::new(
                self,
                [Command::send_identification(address), placeholder],
                self.command_count(),
            ),
            Self::Measurement => RecorderSmokeStepCommands::new(
                self,
                [
                    Command::start_measurement(
                        address,
                        MeasurementKind::Measurement {
                            index: 0,
                            crc: false,
                        },
                    ),
                    Command::send_data(address, 0),
                ],
                self.command_count(),
            ),
            Self::CrcMeasurement => RecorderSmokeStepCommands::new(
                self,
                [
                    Command::start_measurement(
                        address,
                        MeasurementKind::Measurement {
                            index: 0,
                            crc: true,
                        },
                    ),
                    Command::send_data(address, 0),
                ],
                self.command_count(),
            ),
            Self::Continuous => RecorderSmokeStepCommands::new(
                self,
                [
                    Command::start_measurement(
                        address,
                        MeasurementKind::Continuous {
                            index: 0,
                            crc: false,
                        },
                    ),
                    placeholder,
                ],
                self.command_count(),
            ),
            Self::Metadata => RecorderSmokeStepCommands::new(
                self,
                [
                    Command::metadata_parameter(
                        address,
                        MeasurementKind::Measurement {
                            index: 0,
                            crc: false,
                        },
                        1,
                    ),
                    placeholder,
                ],
                self.command_count(),
            ),
            Self::HighVolumeAscii => RecorderSmokeStepCommands::new(
                self,
                [
                    Command::start_measurement(address, MeasurementKind::HighVolumeAscii),
                    Command::send_data(address, 0),
                ],
                self.command_count(),
            ),
            Self::HighVolumeBinary => RecorderSmokeStepCommands::new(
                self,
                [
                    Command::start_measurement(address, MeasurementKind::HighVolumeBinary),
                    Command::send_binary_data(address, 0),
                ],
                self.command_count(),
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RecorderSmokeStepCommands {
    pub step: RecorderSmokeStep,
    commands: [Command<'static>; RECORDER_SMOKE_MAX_COMMANDS_PER_STEP],
    len: u8,
}

impl RecorderSmokeStepCommands {
    const fn new(
        step: RecorderSmokeStep,
        commands: [Command<'static>; RECORDER_SMOKE_MAX_COMMANDS_PER_STEP],
        len: u8,
    ) -> Self {
        Self {
            step,
            commands,
            len,
        }
    }

    pub fn commands(&self) -> &[Command<'static>] {
        &self.commands[..usize::from(self.len)]
    }

    pub const fn len(&self) -> u8 {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn write_to<const N: usize>(&self, out: &mut String<N>) -> sdi12_core::Result<()> {
        write_commands_to(self.commands(), out)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SmokeSkipReason {
    Disabled,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct RecorderSmokeSummary {
    pub attempted: u8,
    pub succeeded: u8,
    pub skipped: u8,
}

impl RecorderSmokeSummary {
    const fn new() -> Self {
        Self {
            attempted: 0,
            succeeded: 0,
            skipped: 0,
        }
    }

    fn start(&mut self) {
        self.attempted += 1;
    }

    fn succeed(&mut self) {
        self.succeeded += 1;
    }

    fn skip(&mut self) {
        self.skipped += 1;
    }

    pub const fn total_steps(self) -> u8 {
        RECORDER_SMOKE_STEP_COUNT
    }

    pub const fn matches_options(self, options: RecorderSmokeOptions) -> bool {
        let expected_attempted = options.attempted_steps();
        self.attempted == expected_attempted
            && self.succeeded == expected_attempted
            && self.skipped == self.total_steps().saturating_sub(expected_attempted)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RecorderSmokeOptions {
    pub address: Address,
    pub require_address_query_match: bool,
    pub address_query: bool,
    pub acknowledge: bool,
    pub identify: bool,
    pub measurement: bool,
    pub crc_measurement: bool,
    pub continuous: bool,
    pub metadata: bool,
    pub high_volume_ascii: bool,
    pub high_volume_binary: bool,
}

impl RecorderSmokeOptions {
    pub const fn minimal(address: Address) -> Self {
        Self {
            address,
            require_address_query_match: true,
            address_query: false,
            acknowledge: true,
            identify: true,
            measurement: true,
            crc_measurement: false,
            continuous: false,
            metadata: false,
            high_volume_ascii: false,
            high_volume_binary: false,
        }
    }

    pub const fn standard(address: Address) -> Self {
        Self {
            address,
            require_address_query_match: true,
            address_query: true,
            acknowledge: true,
            identify: true,
            measurement: true,
            crc_measurement: true,
            continuous: true,
            metadata: false,
            high_volume_ascii: false,
            high_volume_binary: false,
        }
    }

    pub const fn full(address: Address) -> Self {
        Self {
            address,
            require_address_query_match: true,
            address_query: true,
            acknowledge: true,
            identify: true,
            measurement: true,
            crc_measurement: true,
            continuous: true,
            metadata: true,
            high_volume_ascii: true,
            high_volume_binary: true,
        }
    }

    pub const fn step_enabled(self, step: RecorderSmokeStep) -> bool {
        match step {
            RecorderSmokeStep::AddressQuery => self.address_query,
            RecorderSmokeStep::Acknowledge => self.acknowledge,
            RecorderSmokeStep::Identify => self.identify,
            RecorderSmokeStep::Measurement => self.measurement,
            RecorderSmokeStep::CrcMeasurement => self.crc_measurement,
            RecorderSmokeStep::Continuous => self.continuous,
            RecorderSmokeStep::Metadata => self.metadata,
            RecorderSmokeStep::HighVolumeAscii => self.high_volume_ascii,
            RecorderSmokeStep::HighVolumeBinary => self.high_volume_binary,
        }
    }

    pub const fn attempted_steps(self) -> u8 {
        let mut attempted = 0;
        let mut index = 0;
        while index < RECORDER_SMOKE_STEP_ORDER.len() {
            if self.step_enabled(RECORDER_SMOKE_STEP_ORDER[index]) {
                attempted += 1;
            }
            index += 1;
        }
        attempted
    }

    pub const fn skipped_steps(self) -> u8 {
        RECORDER_SMOKE_STEP_COUNT.saturating_sub(self.attempted_steps())
    }

    pub fn write_command_sequence<const N: usize>(
        self,
        out: &mut String<N>,
    ) -> sdi12_core::Result<()> {
        let mut wrote_command = false;
        for step in RECORDER_SMOKE_STEP_ORDER {
            if !self.step_enabled(step) {
                continue;
            }
            let commands = step.commands(self.address);
            for command in commands.commands() {
                if wrote_command {
                    out.push_str(", ").map_err(|_| sdi12_core::Error::TooLong)?;
                }
                command.write_to(out)?;
                wrote_command = true;
            }
        }
        Ok(())
    }
}

pub fn write_bringup_demo_sensor_command_sequence<const N: usize>(
    address: Address,
    out: &mut String<N>,
) -> sdi12_core::Result<()> {
    RecorderSmokeOptions::full(address).write_command_sequence(out)
}

fn write_commands_to<const N: usize>(
    commands: &[Command<'static>],
    out: &mut String<N>,
) -> sdi12_core::Result<()> {
    let mut wrote_command = false;
    for command in commands {
        if wrote_command {
            out.push_str(", ").map_err(|_| sdi12_core::Error::TooLong)?;
        }
        command.write_to(out)?;
        wrote_command = true;
    }
    Ok(())
}

pub trait RecorderSmokeObserver {
    fn step_started(&mut self, _step: RecorderSmokeStep) {}

    fn step_skipped(&mut self, _step: RecorderSmokeStep, _reason: SmokeSkipReason) {}

    fn address_query(&mut self, _actual: Address) {}

    fn acknowledged(&mut self, _address: Address) {}

    fn identification(&mut self, _identification: &Identification<'_>) {}

    fn measurement_status(&mut self, _kind: MeasurementKind, _status: &MeasurementStatus) {}

    fn ascii_collection<const N: usize>(
        &mut self,
        _kind: MeasurementKind,
        _data: &CollectedData<N>,
    ) {
    }

    fn continuous_data<const N: usize>(&mut self, _crc: bool, _response: &DataResponse<N>) {}

    fn metadata<const N: usize>(
        &mut self,
        _kind: MeasurementKind,
        _parameter: u16,
        _response: &MetadataResponse<'_, N>,
    ) {
    }

    fn binary_collection<const N: usize>(&mut self, _data: &CollectedBinaryData<N>) {}
}

#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub struct NoopObserver;

impl RecorderSmokeObserver for NoopObserver {}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RecorderSmokeEvent {
    StepStarted {
        step: RecorderSmokeStep,
    },
    StepSkipped {
        step: RecorderSmokeStep,
        reason: SmokeSkipReason,
    },
    AddressQuery {
        actual: Address,
    },
    Acknowledged {
        address: Address,
    },
    Identification {
        address: Address,
        compatibility: Version,
    },
    MeasurementStatus {
        kind: MeasurementKind,
        address: Address,
        seconds: u16,
        count: u16,
    },
    AsciiCollection {
        kind: MeasurementKind,
        values: usize,
        fragments: u16,
    },
    ContinuousData {
        crc: bool,
        address: Address,
        values: usize,
    },
    Metadata {
        kind: MeasurementKind,
        parameter: u16,
        address: Address,
        fields: usize,
    },
    BinaryCollection {
        values: usize,
        packets: u16,
        data_type: Option<BinaryDataType>,
    },
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct RecorderSmokeLog<const N: usize> {
    events: Vec<RecorderSmokeEvent, N>,
    dropped: usize,
}

impl<const N: usize> Default for RecorderSmokeLog<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> RecorderSmokeLog<N> {
    pub fn new() -> Self {
        Self {
            events: Vec::new(),
            dropped: 0,
        }
    }

    pub fn events(&self) -> &[RecorderSmokeEvent] {
        self.events.as_slice()
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub const fn dropped(&self) -> usize {
        self.dropped
    }

    pub fn clear(&mut self) {
        self.events.clear();
        self.dropped = 0;
    }

    fn push(&mut self, event: RecorderSmokeEvent) {
        if self.events.push(event).is_err() {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
}

impl<const N: usize> RecorderSmokeObserver for RecorderSmokeLog<N> {
    fn step_started(&mut self, step: RecorderSmokeStep) {
        self.push(RecorderSmokeEvent::StepStarted { step });
    }

    fn step_skipped(&mut self, step: RecorderSmokeStep, reason: SmokeSkipReason) {
        self.push(RecorderSmokeEvent::StepSkipped { step, reason });
    }

    fn address_query(&mut self, actual: Address) {
        self.push(RecorderSmokeEvent::AddressQuery { actual });
    }

    fn acknowledged(&mut self, address: Address) {
        self.push(RecorderSmokeEvent::Acknowledged { address });
    }

    fn identification(&mut self, identification: &Identification<'_>) {
        self.push(RecorderSmokeEvent::Identification {
            address: identification.address,
            compatibility: identification.compatibility,
        });
    }

    fn measurement_status(&mut self, kind: MeasurementKind, status: &MeasurementStatus) {
        self.push(RecorderSmokeEvent::MeasurementStatus {
            kind,
            address: status.address,
            seconds: status.seconds,
            count: status.count,
        });
    }

    fn ascii_collection<const VALUES: usize>(
        &mut self,
        kind: MeasurementKind,
        data: &CollectedData<VALUES>,
    ) {
        self.push(RecorderSmokeEvent::AsciiCollection {
            kind,
            values: data.values.len(),
            fragments: data.fragments,
        });
    }

    fn continuous_data<const VALUES: usize>(&mut self, crc: bool, response: &DataResponse<VALUES>) {
        self.push(RecorderSmokeEvent::ContinuousData {
            crc,
            address: response.address,
            values: response.values.len(),
        });
    }

    fn metadata<const FIELDS: usize>(
        &mut self,
        kind: MeasurementKind,
        parameter: u16,
        response: &MetadataResponse<'_, FIELDS>,
    ) {
        self.push(RecorderSmokeEvent::Metadata {
            kind,
            parameter,
            address: response.address,
            fields: response.fields.len(),
        });
    }

    fn binary_collection<const VALUES: usize>(&mut self, data: &CollectedBinaryData<VALUES>) {
        self.push(RecorderSmokeEvent::BinaryCollection {
            values: data.values.len(),
            packets: data.packets,
            data_type: data.data_type,
        });
    }
}

pub fn run_recorder_smoke<B, O, const BUF: usize>(
    recorder: &mut Recorder<B>,
    options: RecorderSmokeOptions,
    buf: &mut Vec<u8, BUF>,
    observer: &mut O,
) -> sdi12_recorder::Result<RecorderSmokeSummary, B::Error>
where
    B: BlockingBus + MonotonicClock,
    O: RecorderSmokeObserver,
{
    let mut summary = RecorderSmokeSummary::new();
    let address = options.address;

    if options.address_query {
        start_step(RecorderSmokeStep::AddressQuery, &mut summary, observer);
        let actual = recorder.query_address(buf)?;
        if options.require_address_query_match && actual != address {
            return Err(sdi12_recorder::Error::UnexpectedAddress {
                expected: address,
                actual,
            });
        }
        observer.address_query(actual);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::AddressQuery, &mut summary, observer);
    }

    if options.acknowledge {
        start_step(RecorderSmokeStep::Acknowledge, &mut summary, observer);
        recorder.acknowledge(address)?;
        observer.acknowledged(address);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Acknowledge, &mut summary, observer);
    }

    if options.identify {
        start_step(RecorderSmokeStep::Identify, &mut summary, observer);
        let identification = recorder.identify(address, buf)?;
        observer.identification(&identification);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Identify, &mut summary, observer);
    }

    if options.measurement {
        let kind = MeasurementKind::Measurement {
            index: 0,
            crc: false,
        };
        start_step(RecorderSmokeStep::Measurement, &mut summary, observer);
        let mut session = recorder.start_measurement_session(address, kind, buf)?;
        observer.measurement_status(kind, &session.status);
        recorder.wait_for_measurement_ready(&mut session, buf)?;
        let data = recorder
            .collect_ascii_from_session::<SMOKE_ASCII_TOTAL, SMOKE_ASCII_FRAGMENT_VALUES, BUF>(
                &session, buf,
            )?;
        observer.ascii_collection(kind, &data);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Measurement, &mut summary, observer);
    }

    if options.crc_measurement {
        let kind = MeasurementKind::Measurement {
            index: 0,
            crc: true,
        };
        start_step(RecorderSmokeStep::CrcMeasurement, &mut summary, observer);
        let mut session = recorder.start_measurement_session(address, kind, buf)?;
        observer.measurement_status(kind, &session.status);
        recorder.wait_for_measurement_ready(&mut session, buf)?;
        let data = recorder
            .collect_ascii_from_session::<SMOKE_ASCII_TOTAL, SMOKE_ASCII_FRAGMENT_VALUES, BUF>(
                &session, buf,
            )?;
        observer.ascii_collection(kind, &data);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::CrcMeasurement, &mut summary, observer);
    }

    if options.continuous {
        start_step(RecorderSmokeStep::Continuous, &mut summary, observer);
        let response =
            recorder.continuous::<SMOKE_CONTINUOUS_VALUES, BUF>(address, 0, false, buf)?;
        observer.continuous_data(false, &response);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Continuous, &mut summary, observer);
    }

    if options.metadata {
        let kind = MeasurementKind::Measurement {
            index: 0,
            crc: false,
        };
        start_step(RecorderSmokeStep::Metadata, &mut summary, observer);
        let response =
            recorder.metadata_parameter::<SMOKE_METADATA_FIELDS, BUF>(address, kind, 1, buf)?;
        observer.metadata(kind, 1, &response);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Metadata, &mut summary, observer);
    }

    if options.high_volume_ascii {
        let kind = MeasurementKind::HighVolumeAscii;
        start_step(RecorderSmokeStep::HighVolumeAscii, &mut summary, observer);
        let data = recorder.collect_ascii::<SMOKE_ASCII_TOTAL, SMOKE_ASCII_FRAGMENT_VALUES, BUF>(
            address, kind, buf,
        )?;
        observer.ascii_collection(kind, &data);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::HighVolumeAscii, &mut summary, observer);
    }

    if options.high_volume_binary {
        let kind = MeasurementKind::HighVolumeBinary;
        start_step(RecorderSmokeStep::HighVolumeBinary, &mut summary, observer);
        let mut session = recorder.start_measurement_session(address, kind, buf)?;
        observer.measurement_status(kind, &session.status);
        recorder.wait_for_measurement_ready(&mut session, buf)?;
        let data = recorder
            .collect_binary_from_session::<SMOKE_BINARY_TOTAL, SMOKE_BINARY_PACKET_VALUES, BUF>(
                &session, buf,
            )?;
        observer.binary_collection(&data);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::HighVolumeBinary, &mut summary, observer);
    }

    Ok(summary)
}

#[cfg(feature = "async")]
pub async fn run_async_recorder_smoke<B, O, const BUF: usize>(
    recorder: &mut AsyncRecorder<B>,
    options: RecorderSmokeOptions,
    buf: &mut Vec<u8, BUF>,
    observer: &mut O,
) -> sdi12_recorder::Result<RecorderSmokeSummary, B::Error>
where
    B: AsyncBus + AsyncMonotonicClock,
    O: RecorderSmokeObserver,
{
    let mut summary = RecorderSmokeSummary::new();
    let address = options.address;

    if options.address_query {
        start_step(RecorderSmokeStep::AddressQuery, &mut summary, observer);
        let actual = recorder.query_address(buf).await?;
        if options.require_address_query_match && actual != address {
            return Err(sdi12_recorder::Error::UnexpectedAddress {
                expected: address,
                actual,
            });
        }
        observer.address_query(actual);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::AddressQuery, &mut summary, observer);
    }

    if options.acknowledge {
        start_step(RecorderSmokeStep::Acknowledge, &mut summary, observer);
        recorder.acknowledge(address).await?;
        observer.acknowledged(address);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Acknowledge, &mut summary, observer);
    }

    if options.identify {
        start_step(RecorderSmokeStep::Identify, &mut summary, observer);
        let identification = recorder.identify(address, buf).await?;
        observer.identification(&identification);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Identify, &mut summary, observer);
    }

    if options.measurement {
        let kind = MeasurementKind::Measurement {
            index: 0,
            crc: false,
        };
        start_step(RecorderSmokeStep::Measurement, &mut summary, observer);
        let mut session = recorder
            .start_measurement_session(address, kind, buf)
            .await?;
        observer.measurement_status(kind, &session.status);
        recorder
            .wait_for_measurement_ready(&mut session, buf)
            .await?;
        let data = recorder
            .collect_ascii_from_session::<SMOKE_ASCII_TOTAL, SMOKE_ASCII_FRAGMENT_VALUES, BUF>(
                &session, buf,
            )
            .await?;
        observer.ascii_collection(kind, &data);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Measurement, &mut summary, observer);
    }

    if options.crc_measurement {
        let kind = MeasurementKind::Measurement {
            index: 0,
            crc: true,
        };
        start_step(RecorderSmokeStep::CrcMeasurement, &mut summary, observer);
        let mut session = recorder
            .start_measurement_session(address, kind, buf)
            .await?;
        observer.measurement_status(kind, &session.status);
        recorder
            .wait_for_measurement_ready(&mut session, buf)
            .await?;
        let data = recorder
            .collect_ascii_from_session::<SMOKE_ASCII_TOTAL, SMOKE_ASCII_FRAGMENT_VALUES, BUF>(
                &session, buf,
            )
            .await?;
        observer.ascii_collection(kind, &data);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::CrcMeasurement, &mut summary, observer);
    }

    if options.continuous {
        start_step(RecorderSmokeStep::Continuous, &mut summary, observer);
        let response = recorder
            .continuous::<SMOKE_CONTINUOUS_VALUES, BUF>(address, 0, false, buf)
            .await?;
        observer.continuous_data(false, &response);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Continuous, &mut summary, observer);
    }

    if options.metadata {
        let kind = MeasurementKind::Measurement {
            index: 0,
            crc: false,
        };
        start_step(RecorderSmokeStep::Metadata, &mut summary, observer);
        let response = recorder
            .metadata_parameter::<SMOKE_METADATA_FIELDS, BUF>(address, kind, 1, buf)
            .await?;
        observer.metadata(kind, 1, &response);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::Metadata, &mut summary, observer);
    }

    if options.high_volume_ascii {
        let kind = MeasurementKind::HighVolumeAscii;
        start_step(RecorderSmokeStep::HighVolumeAscii, &mut summary, observer);
        let data = recorder
            .collect_ascii::<SMOKE_ASCII_TOTAL, SMOKE_ASCII_FRAGMENT_VALUES, BUF>(
                address, kind, buf,
            )
            .await?;
        observer.ascii_collection(kind, &data);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::HighVolumeAscii, &mut summary, observer);
    }

    if options.high_volume_binary {
        let kind = MeasurementKind::HighVolumeBinary;
        start_step(RecorderSmokeStep::HighVolumeBinary, &mut summary, observer);
        let mut session = recorder
            .start_measurement_session(address, kind, buf)
            .await?;
        observer.measurement_status(kind, &session.status);
        recorder
            .wait_for_measurement_ready(&mut session, buf)
            .await?;
        let data = recorder
            .collect_binary_from_session::<SMOKE_BINARY_TOTAL, SMOKE_BINARY_PACKET_VALUES, BUF>(
                &session, buf,
            )
            .await?;
        observer.binary_collection(&data);
        summary.succeed();
    } else {
        skip_step(RecorderSmokeStep::HighVolumeBinary, &mut summary, observer);
    }

    Ok(summary)
}

fn start_step<O: RecorderSmokeObserver>(
    step: RecorderSmokeStep,
    summary: &mut RecorderSmokeSummary,
    observer: &mut O,
) {
    summary.start();
    observer.step_started(step);
}

fn skip_step<O: RecorderSmokeObserver>(
    step: RecorderSmokeStep,
    summary: &mut RecorderSmokeSummary,
    observer: &mut O,
) {
    summary.skip();
    observer.step_skipped(step, SmokeSkipReason::Disabled);
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct BringupDemoSensor {
    address: Address,
    measurement_delay_seconds: u16,
}

impl BringupDemoSensor {
    pub const fn new(address: Address) -> Self {
        Self {
            address,
            measurement_delay_seconds: 0,
        }
    }

    pub const fn with_measurement_delay(mut self, seconds: u16) -> Self {
        self.measurement_delay_seconds = seconds;
        self
    }

    pub fn write_command_sequence<const N: usize>(
        &self,
        out: &mut String<N>,
    ) -> sdi12_core::Result<()> {
        write_bringup_demo_sensor_command_sequence(self.address, out)
    }

    fn identification_parts(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "RUSTSDI ",
            model: "BRING1",
            sensor_version: "001",
            extra: "HIL",
        }
    }

    fn plan_for_kind(&self, kind: MeasurementKind) -> MeasurementPlan {
        match kind {
            MeasurementKind::Measurement { index: 0, .. }
            | MeasurementKind::Concurrent { index: 0, .. } => MeasurementPlan {
                seconds: self.measurement_delay_seconds,
                count: 3,
            },
            MeasurementKind::Continuous { index: 0, .. } => MeasurementPlan::immediate(3),
            MeasurementKind::Verification => MeasurementPlan::immediate(1),
            MeasurementKind::HighVolumeAscii => MeasurementPlan::immediate(4),
            MeasurementKind::HighVolumeBinary => MeasurementPlan::immediate(4),
            _ => MeasurementPlan::unavailable(),
        }
    }

    fn push_ascii<const N: usize>(out: &mut Vec<AsciiValue, N>, values: &[&str]) {
        for value in values {
            if let Ok(value) = AsciiValue::new(value) {
                out.push(value).ok();
            }
        }
    }

    fn fill_ascii<const N: usize>(&self, request: DataRequest, out: &mut Vec<AsciiValue, N>) {
        out.clear();
        match (request.kind, request.index) {
            (
                Some(
                    MeasurementKind::Measurement { index: 0, .. }
                    | MeasurementKind::Concurrent { index: 0, .. }
                    | MeasurementKind::Continuous { index: 0, .. },
                ),
                0,
            ) => Self::push_ascii(out, &["+21.5", "+48.0", "+101.3"]),
            (Some(MeasurementKind::Verification), 0) => Self::push_ascii(out, &["+0"]),
            (Some(MeasurementKind::HighVolumeAscii), 0) => {
                Self::push_ascii(out, &["+1.0", "+2.0", "+3.0", "+4.0"]);
            }
            _ => {}
        }
    }

    fn fill_binary<const N: usize>(
        &self,
        request: BinaryDataRequest,
        out: &mut Vec<u8, N>,
    ) -> BinaryDataInfo {
        out.clear();
        if matches!(request.kind, Some(MeasurementKind::HighVolumeBinary)) && request.index == 0 {
            for value in [-1_i16, 1, 2, 3] {
                out.extend_from_slice(&value.to_le_bytes()).ok();
            }
            BinaryDataInfo {
                data_type: BinaryDataType::I16,
            }
        } else {
            BinaryDataInfo {
                data_type: BinaryDataType::InvalidRequest,
            }
        }
    }

    fn fill_metadata<'a, const N: usize>(&'a self, parameter: u16, out: &mut Vec<&'a str, N>) {
        out.clear();
        match parameter {
            1 => {
                out.push("TA").ok();
                out.push("C").ok();
                out.push("air temperature").ok();
            }
            2 => {
                out.push("RH").ok();
                out.push("%").ok();
                out.push("relative humidity").ok();
            }
            3 => {
                out.push("BP").ok();
                out.push("kPa").ok();
                out.push("barometric pressure").ok();
            }
            _ => {}
        }
    }
}

impl SensorHandler for BringupDemoSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    fn set_address(&mut self, new_address: Address) -> Result<Address, Self::Error> {
        self.address = new_address;
        Ok(new_address)
    }

    fn identification(&self) -> IdentificationParts<'_> {
        self.identification_parts()
    }

    fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(self.plan_for_kind(kind))
    }

    fn start_measurement(&mut self, kind: MeasurementKind) -> Result<MeasurementPlan, Self::Error> {
        Ok(self.plan_for_kind(kind))
    }

    fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut Vec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        self.fill_ascii(request, out);
        Ok(())
    }

    fn read_all_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut Vec<AsciiValue, N>,
    ) -> Result<bool, Self::Error> {
        if matches!(request.kind, Some(MeasurementKind::HighVolumeAscii)) {
            self.fill_ascii(request, out);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn read_binary_data<const N: usize>(
        &mut self,
        request: BinaryDataRequest,
        out: &mut Vec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        Ok(self.fill_binary(request, out))
    }

    fn metadata_fields<'a, const N: usize>(
        &'a mut self,
        _kind: MeasurementKind,
        parameter: u16,
        out: &mut Vec<&'a str, N>,
    ) -> Result<(), Self::Error> {
        self.fill_metadata(parameter, out);
        Ok(())
    }
}

#[cfg(feature = "async")]
impl sdi12_sensor::AsyncSensorHandler for BringupDemoSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn set_address(&mut self, new_address: Address) -> Result<Address, Self::Error> {
        self.address = new_address;
        Ok(new_address)
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        self.identification_parts()
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(self.plan_for_kind(kind))
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(self.plan_for_kind(kind))
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut Vec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        self.fill_ascii(request, out);
        Ok(())
    }

    async fn read_all_ascii_data<const N: usize>(
        &mut self,
        request: DataRequest,
        out: &mut Vec<AsciiValue, N>,
    ) -> Result<bool, Self::Error> {
        if matches!(request.kind, Some(MeasurementKind::HighVolumeAscii)) {
            self.fill_ascii(request, out);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        request: BinaryDataRequest,
        out: &mut Vec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        Ok(self.fill_binary(request, out))
    }

    async fn metadata_fields<'a, const N: usize>(
        &'a mut self,
        _kind: MeasurementKind,
        parameter: u16,
        out: &mut Vec<&'a str, N>,
    ) -> Result<(), Self::Error> {
        self.fill_metadata(parameter, out);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use heapless::String;
    use sdi12_bus::fake::FakeBus;
    use sdi12_core::{BinaryValue, ValuesFieldLimit};
    use sdi12_sensor::{Responder, WireResponse};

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

    #[derive(Default)]
    struct CountingObserver {
        starts: u8,
        skips: u8,
        ascii_collections: u8,
        binary_collections: u8,
        metadata: u8,
    }

    impl RecorderSmokeObserver for CountingObserver {
        fn step_started(&mut self, _step: RecorderSmokeStep) {
            self.starts += 1;
        }

        fn step_skipped(&mut self, _step: RecorderSmokeStep, _reason: SmokeSkipReason) {
            self.skips += 1;
        }

        fn ascii_collection<const N: usize>(
            &mut self,
            _kind: MeasurementKind,
            data: &CollectedData<N>,
        ) {
            assert!(!data.values.is_empty());
            self.ascii_collections += 1;
        }

        fn metadata<const N: usize>(
            &mut self,
            _kind: MeasurementKind,
            _parameter: u16,
            response: &MetadataResponse<'_, N>,
        ) {
            assert!(!response.fields.is_empty());
            self.metadata += 1;
        }

        fn binary_collection<const N: usize>(&mut self, data: &CollectedBinaryData<N>) {
            assert_eq!(data.values.len(), 4);
            self.binary_collections += 1;
        }
    }

    #[test]
    fn recorder_smoke_options_expose_canonical_step_plan() {
        let address = Address::zero();
        let minimal = RecorderSmokeOptions::minimal(address);
        let standard = RecorderSmokeOptions::standard(address);
        let full = RecorderSmokeOptions::full(address);

        assert_eq!(
            RECORDER_SMOKE_STEP_ORDER.len(),
            usize::from(RECORDER_SMOKE_STEP_COUNT)
        );
        assert_eq!(minimal.attempted_steps(), 3);
        assert_eq!(minimal.skipped_steps(), 6);
        assert_eq!(standard.attempted_steps(), 6);
        assert_eq!(standard.skipped_steps(), 3);
        assert_eq!(full.attempted_steps(), RECORDER_SMOKE_STEP_COUNT);
        assert_eq!(full.skipped_steps(), 0);

        assert!(!minimal.step_enabled(RecorderSmokeStep::AddressQuery));
        assert!(minimal.step_enabled(RecorderSmokeStep::Acknowledge));
        assert!(standard.step_enabled(RecorderSmokeStep::CrcMeasurement));
        assert!(!standard.step_enabled(RecorderSmokeStep::Metadata));
        assert!(full.step_enabled(RecorderSmokeStep::HighVolumeBinary));
        assert_eq!(
            RecorderSmokeStep::HighVolumeBinary.label(),
            "high-volume binary"
        );
    }

    #[test]
    fn recorder_smoke_steps_expose_canonical_commands() {
        let address = Address::zero();
        let measurement = RecorderSmokeStep::Measurement.commands(address);
        let binary = RecorderSmokeStep::HighVolumeBinary.commands(address);
        let mut sequence = String::<32>::new();

        assert_eq!(measurement.len(), 2);
        assert_eq!(
            measurement.commands()[0],
            Command::start_measurement(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                }
            )
        );
        assert_eq!(measurement.commands()[1], Command::send_data(address, 0));

        binary.write_to(&mut sequence).unwrap();

        assert_eq!(sequence.as_str(), "0HB!, 0DB0!");
    }

    #[test]
    fn recorder_smoke_options_write_canonical_command_sequence() {
        let address = Address::zero();
        let minimal = RecorderSmokeOptions::minimal(address);
        let full = RecorderSmokeOptions::full(address);
        let mut sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();

        minimal.write_command_sequence(&mut sequence).unwrap();
        assert_eq!(sequence.as_str(), "0!, 0I!, 0M!, 0D0!");

        sequence.clear();
        full.write_command_sequence(&mut sequence).unwrap();
        assert_eq!(
            sequence.as_str(),
            "?!, 0!, 0I!, 0M!, 0D0!, 0MC!, 0D0!, 0R0!, 0IM_001!, 0HA!, 0D0!, 0HB!, 0DB0!"
        );

        let mut short_sequence = String::<8>::new();
        assert_eq!(
            full.write_command_sequence(&mut short_sequence),
            Err(sdi12_core::Error::TooLong)
        );
    }

    #[test]
    fn bringup_demo_sensor_writes_canonical_command_sequence() {
        let address = Address::zero();
        let sensor = BringupDemoSensor::new(address);
        let mut sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

        sensor.write_command_sequence(&mut sequence).unwrap();

        assert_eq!(
            sequence.as_str(),
            "?!, 0!, 0I!, 0M!, 0D0!, 0MC!, 0D0!, 0R0!, 0IM_001!, 0HA!, 0D0!, 0HB!, 0DB0!"
        );

        sequence.clear();
        write_bringup_demo_sensor_command_sequence(address, &mut sequence).unwrap();
        assert_eq!(
            sequence.as_str(),
            "?!, 0!, 0I!, 0M!, 0D0!, 0MC!, 0D0!, 0R0!, 0IM_001!, 0HA!, 0D0!, 0HB!, 0DB0!"
        );
    }

    #[test]
    fn recorder_smoke_runs_full_sequence_over_fake_bus() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        push_full_smoke_responses(&mut bus, address);

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 128> = Vec::new();
        let mut observer = CountingObserver::default();

        let summary = run_recorder_smoke(
            &mut recorder,
            RecorderSmokeOptions::full(address),
            &mut buf,
            &mut observer,
        )
        .unwrap();

        assert_eq!(summary.attempted, summary.total_steps());
        assert_eq!(summary.succeeded, summary.total_steps());
        assert_eq!(summary.skipped, 0);
        assert_eq!(observer.starts, summary.total_steps());
        assert_eq!(observer.skips, 0);
        assert_eq!(observer.ascii_collections, 3);
        assert_eq!(observer.metadata, 1);
        assert_eq!(observer.binary_collections, 1);

        let bus = recorder.into_inner();
        let written = bus.written_bytes();
        assert!(written.windows(2).any(|window| window == b"?!"));
        assert!(written.windows(4).any(|window| window == b"0HB!"));
    }

    #[test]
    fn recorder_smoke_log_records_full_sequence_events() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        push_full_smoke_responses(&mut bus, address);

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 128> = Vec::new();
        let mut log = RecorderSmokeLog::<24>::new();

        let summary = run_recorder_smoke(
            &mut recorder,
            RecorderSmokeOptions::full(address),
            &mut buf,
            &mut log,
        )
        .unwrap();

        assert_eq!(summary.succeeded, summary.total_steps());
        assert_eq!(log.dropped(), 0);
        assert_eq!(log.len(), 21);
        assert_eq!(
            log.events()[0],
            RecorderSmokeEvent::StepStarted {
                step: RecorderSmokeStep::AddressQuery
            }
        );
        assert!(
            log.events()
                .contains(&RecorderSmokeEvent::AddressQuery { actual: address })
        );
        assert!(log.events().contains(&RecorderSmokeEvent::Identification {
            address,
            compatibility: Version::new(1, 4),
        }));
        assert!(
            log.events()
                .contains(&RecorderSmokeEvent::MeasurementStatus {
                    kind: MeasurementKind::Measurement {
                        index: 0,
                        crc: false,
                    },
                    address,
                    seconds: 0,
                    count: 3,
                })
        );
        assert!(log.events().contains(&RecorderSmokeEvent::ContinuousData {
            crc: false,
            address,
            values: 3,
        }));
        assert!(log.events().contains(&RecorderSmokeEvent::Metadata {
            kind: MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            parameter: 1,
            address,
            fields: 3,
        }));
        assert!(
            log.events()
                .contains(&RecorderSmokeEvent::BinaryCollection {
                    values: 4,
                    packets: 1,
                    data_type: Some(BinaryDataType::I16),
                })
        );
        assert!(
            log.events()
                .contains(&RecorderSmokeEvent::MeasurementStatus {
                    kind: MeasurementKind::HighVolumeBinary,
                    address,
                    seconds: 0,
                    count: 4,
                })
        );
    }

    #[test]
    fn recorder_smoke_log_counts_dropped_events_when_full() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        push_full_smoke_responses(&mut bus, address);

        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 128> = Vec::new();
        let mut log = RecorderSmokeLog::<1>::new();

        run_recorder_smoke(
            &mut recorder,
            RecorderSmokeOptions::full(address),
            &mut buf,
            &mut log,
        )
        .unwrap();

        assert_eq!(log.len(), 1);
        assert_eq!(log.dropped(), 20);
        assert_eq!(
            log.events()[0],
            RecorderSmokeEvent::StepStarted {
                step: RecorderSmokeStep::AddressQuery
            }
        );

        log.clear();
        assert!(log.is_empty());
        assert_eq!(log.dropped(), 0);
    }

    #[cfg(feature = "async")]
    #[test]
    fn async_recorder_smoke_runs_full_sequence_over_fake_bus() {
        let address = Address::zero();
        let mut bus = FakeBus::new();
        push_full_smoke_responses(&mut bus, address);

        let mut recorder = AsyncRecorder::new(bus);
        let mut buf: Vec<u8, 128> = Vec::new();
        let mut observer = CountingObserver::default();

        let summary = block_on(run_async_recorder_smoke(
            &mut recorder,
            RecorderSmokeOptions::full(address),
            &mut buf,
            &mut observer,
        ))
        .unwrap();

        assert_eq!(summary.attempted, summary.total_steps());
        assert_eq!(summary.succeeded, summary.total_steps());
        assert_eq!(summary.skipped, 0);
        assert_eq!(observer.starts, summary.total_steps());
        assert_eq!(observer.skips, 0);
        assert_eq!(observer.ascii_collections, 3);
        assert_eq!(observer.metadata, 1);
        assert_eq!(observer.binary_collections, 1);

        let bus = recorder.into_inner();
        let written = bus.written_bytes();
        assert!(written.windows(2).any(|window| window == b"?!"));
        assert!(written.windows(4).any(|window| window == b"0HB!"));
    }

    #[test]
    fn recorder_smoke_reports_query_address_mismatch() {
        let mut bus = FakeBus::new();
        push_ack(&mut bus, Address::new(b'1').unwrap());
        let mut recorder = Recorder::new(bus);
        let mut buf: Vec<u8, 16> = Vec::new();
        let mut observer = NoopObserver;

        let err = run_recorder_smoke(
            &mut recorder,
            RecorderSmokeOptions::standard(Address::zero()),
            &mut buf,
            &mut observer,
        )
        .unwrap_err();

        assert!(matches!(
            err,
            sdi12_recorder::Error::UnexpectedAddress { expected, actual }
                if expected == Address::zero() && actual == Address::new(b'1').unwrap()
        ));
    }

    #[test]
    fn demo_sensor_handles_bringup_command_families() {
        let address = Address::zero();
        let mut responder = Responder::new(BringupDemoSensor::new(address));

        let (_, response) = responder.handle_command::<96, 96>(b"0I!").unwrap();
        assert!(matches!(response, WireResponse::Ascii(_)));

        let (_, response) = responder.handle_command::<96, 96>(b"0M!").unwrap();
        assert_eq!(response.as_ascii(), Some("00003\r\n"));

        let (_, response) = responder.handle_command::<96, 96>(b"0D0!").unwrap();
        let parsed =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), false)
                .unwrap();
        assert_eq!(parsed.values.len(), 3);
        assert_eq!(parsed.values[0].as_str(), "+21.5");

        let (_, response) = responder.handle_command::<96, 96>(b"0MC!").unwrap();
        assert_eq!(response.as_ascii(), Some("00003\r\n"));
        let (_, response) = responder.handle_command::<96, 96>(b"0D0!").unwrap();
        sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), true)
            .unwrap();

        let (_, response) = responder.handle_command::<128, 96>(b"0IM_001!").unwrap();
        let metadata = sdi12_core::parse_metadata_response::<8>(
            response.as_ascii().unwrap().as_bytes(),
            false,
        )
        .unwrap();
        assert_eq!(metadata.fields[0], "TA");

        let (_, response) = responder.handle_command::<128, 96>(b"0HA!").unwrap();
        assert_eq!(response.as_ascii(), Some("0000004\r\n"));
        let (_, response) = responder.handle_command::<128, 96>(b"0D0!").unwrap();
        let high_volume =
            sdi12_core::parse_data_response::<8>(response.as_ascii().unwrap().as_bytes(), true)
                .unwrap();
        assert_eq!(high_volume.values.len(), 4);

        let (_, response) = responder.handle_command::<128, 96>(b"0HB!").unwrap();
        assert_eq!(response.as_ascii(), Some("0000004\r\n"));
        let (_, response) = responder.handle_command::<128, 96>(b"0DB0!").unwrap();
        let packet = sdi12_core::parse_binary_packet(response.as_binary().unwrap()).unwrap();
        assert_eq!(packet.data_type, BinaryDataType::I16);
    }

    fn push_full_smoke_responses(bus: &mut FakeBus, address: Address) {
        push_ack(bus, address);
        push_ack(bus, address);
        push_identification(bus, address);
        push_status(
            bus,
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            0,
            3,
        );
        push_data(
            bus,
            address,
            &["+21.5", "+48.0", "+101.3"],
            false,
            ValuesFieldLimit::Standard,
        );
        push_status(
            bus,
            address,
            MeasurementKind::Measurement {
                index: 0,
                crc: true,
            },
            0,
            3,
        );
        push_data(
            bus,
            address,
            &["+21.5", "+48.0", "+101.3"],
            true,
            ValuesFieldLimit::Standard,
        );
        push_data(
            bus,
            address,
            &["+21.5", "+48.0", "+101.3"],
            false,
            ValuesFieldLimit::Large,
        );
        push_metadata(bus, address);
        push_status(bus, address, MeasurementKind::HighVolumeAscii, 0, 4);
        push_data(
            bus,
            address,
            &["+1.0", "+2.0", "+3.0", "+4.0"],
            true,
            ValuesFieldLimit::Large,
        );
        push_status(bus, address, MeasurementKind::HighVolumeBinary, 0, 4);
        push_binary(bus, address);
    }

    fn push_ack(bus: &mut FakeBus, address: Address) {
        let mut line: String<8> = String::new();
        sdi12_core::write_ack_response(address, &mut line).unwrap();
        bus.push_bytes(line.as_bytes());
    }

    fn push_identification(bus: &mut FakeBus, address: Address) {
        let mut line: String<64> = String::new();
        sdi12_core::write_identification_response(
            address,
            Version::new(1, 4),
            "RUSTSDI ",
            "BRING1",
            "001",
            "HIL",
            &mut line,
        )
        .unwrap();
        bus.push_bytes(line.as_bytes());
    }

    fn push_status(
        bus: &mut FakeBus,
        address: Address,
        kind: MeasurementKind,
        seconds: u16,
        count: u16,
    ) {
        let mut line: String<16> = String::new();
        sdi12_core::write_measurement_status_response(
            address,
            seconds,
            count,
            kind.count_width(),
            &mut line,
        )
        .unwrap();
        bus.push_bytes(line.as_bytes());
    }

    fn push_data(
        bus: &mut FakeBus,
        address: Address,
        values: &[&str],
        crc: bool,
        limit: ValuesFieldLimit,
    ) {
        let mut parsed: Vec<AsciiValue, 8> = Vec::new();
        for value in values {
            parsed.push(AsciiValue::new(value).unwrap()).ok();
        }
        let mut line: String<96> = String::new();
        sdi12_core::write_data_response_limited(address, parsed.as_slice(), crc, limit, &mut line)
            .unwrap();
        bus.push_bytes(line.as_bytes());
    }

    fn push_metadata(bus: &mut FakeBus, address: Address) {
        let mut line: String<96> = String::new();
        sdi12_core::write_metadata_response(
            address,
            &["TA", "C", "air temperature"],
            false,
            &mut line,
        )
        .unwrap();
        bus.push_bytes(line.as_bytes());
    }

    fn push_binary(bus: &mut FakeBus, address: Address) {
        let mut packet: Vec<u8, 64> = Vec::new();
        sdi12_core::write_binary_values_packet(
            address,
            &[
                BinaryValue::I16(-1),
                BinaryValue::I16(1),
                BinaryValue::I16(2),
                BinaryValue::I16(3),
            ],
            &mut packet,
        )
        .unwrap();
        bus.push_bytes(packet.as_slice());
    }
}
