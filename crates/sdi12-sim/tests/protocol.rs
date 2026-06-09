use core::convert::Infallible;
use heapless::Vec as HVec;
use sdi12_bus::{AsyncBus, AsyncDelay, FrameMode};
use sdi12_core::{Address, AsciiValue, BinaryDataType, BinaryValue, MeasurementKind, Version};
use sdi12_sensor::{
    AsyncSensorHandler, BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts,
    MeasurementPlan, SensorHandler,
};
#[cfg(feature = "conformance")]
use sdi12_sim::conformance::{CheckStatus, SensorConformancePlan, check_sensor};
use sdi12_sim::scaffold::{
    ContinuousSensor, FlakySensor, HighVolumeSensor, MemoryLogger, SlowSensor, StaticSensor,
    WeatherStation,
};
use sdi12_sim::{
    Fault, FaultPlan, SelfEchoMode, SemanticBusEvent, SemanticFault, SemanticTraceEvent,
    ServiceRequestReadiness, SimError, Simulation, Trace, TraceEvent,
};

struct OtherSensor {
    address: Address,
}

impl AsyncSensorHandler for OtherSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "OTHERDEV",
            model: "OTH001",
            sensor_version: "002",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        _request: BinaryDataRequest,
        _out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::InvalidRequest,
        })
    }
}

struct ExtendedTextSensor {
    address: Address,
}

impl AsyncSensorHandler for ExtendedTextSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "TEXTDEV ",
            model: "TXT001",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        _request: BinaryDataRequest,
        _out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::InvalidRequest,
        })
    }

    async fn extended_text_lines<'a, const N: usize>(
        &'a mut self,
        body: &str,
        out: &mut HVec<&'a str, N>,
    ) -> Result<bool, Self::Error> {
        if body != "XHELP" {
            return Ok(false);
        }
        out.clear();
        out.push("first").ok();
        out.push("second").ok();
        Ok(true)
    }
}

struct LongExtendedTextSensor {
    address: Address,
}

impl AsyncSensorHandler for LongExtendedTextSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "LONGTEXT",
            model: "TXT070",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        _request: BinaryDataRequest,
        _out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::InvalidRequest,
        })
    }

    async fn extended_text_lines<'a, const N: usize>(
        &'a mut self,
        body: &str,
        out: &mut HVec<&'a str, N>,
    ) -> Result<bool, Self::Error> {
        if body != "XLONG" {
            return Ok(false);
        }
        const FIRST: &str =
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const SECOND: &str =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        out.clear();
        out.push(FIRST).ok();
        out.push(SECOND).ok();
        Ok(true)
    }
}

struct MaxBinarySensor {
    address: Address,
}

impl AsyncSensorHandler for MaxBinarySensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "MAXBINARY",
            model: "BINMAX",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(match kind {
            MeasurementKind::HighVolumeBinary => MeasurementPlan::immediate(500),
            _ => MeasurementPlan::unavailable(),
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }

    async fn read_binary_data<const N: usize>(
        &mut self,
        request: BinaryDataRequest,
        out: &mut HVec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        out.clear();
        if !matches!(request.kind, Some(MeasurementKind::HighVolumeBinary)) {
            return Ok(BinaryDataInfo {
                data_type: BinaryDataType::InvalidRequest,
            });
        }
        for value in 0i16..500 {
            out.extend_from_slice(&value.to_le_bytes()).ok();
        }
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::I16,
        })
    }
}

struct NeverReadySensor {
    address: Address,
}

impl AsyncSensorHandler for NeverReadySensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "NOTREADY",
            model: "WAIT01",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan {
            seconds: 1,
            count: 1,
        })
    }

    async fn start_measurement(
        &mut self,
        kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind).await
    }

    async fn measurement_ready(&mut self, _kind: MeasurementKind) -> Result<bool, Self::Error> {
        Ok(false)
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        out.push(AsciiValue::new("+1").unwrap()).ok();
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
struct AppSensorError;

struct FailingSensor {
    address: Address,
}

impl AsyncSensorHandler for FailingSensor {
    type Error = AppSensorError;

    fn address(&self) -> Address {
        self.address
    }

    async fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "FAILDEV ",
            model: "FAIL01",
            sensor_version: "001",
            extra: "",
        }
    }

    async fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Err(AppSensorError)
    }

    async fn start_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Err(AppSensorError)
    }

    async fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }
}

struct BlockingOtherSensor {
    address: Address,
}

impl SensorHandler for BlockingOtherSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        self.address
    }

    fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "BLOCKDEV",
            model: "BLK001",
            sensor_version: "003",
            extra: "",
        }
    }

    fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::unavailable())
    }

    fn start_measurement(&mut self, kind: MeasurementKind) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind)
    }

    fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }
}

struct BlockingFailingSensor {
    address: Address,
}

impl SensorHandler for BlockingFailingSensor {
    type Error = AppSensorError;

    fn address(&self) -> Address {
        self.address
    }

    fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "BFAILDEV",
            model: "BFAIL1",
            sensor_version: "001",
            extra: "",
        }
    }

    fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Err(AppSensorError)
    }

    fn start_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Err(AppSensorError)
    }

    fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut HVec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.clear();
        Ok(())
    }
}

fn find_service_request_lf_index_where(
    trace: &Trace,
    accepts_time: impl Fn(sdi12_bus::Duration) -> bool,
) -> Option<usize> {
    let events = trace.events();
    events.iter().enumerate().find_map(|(index, event)| {
        if index < 2 {
            return None;
        }
        let TraceEvent::ByteCompleted {
            at,
            from: 1,
            byte: b'\n',
            ..
        } = event
        else {
            return None;
        };
        let mut previous_sensor_bytes =
            events[..index]
                .iter()
                .rev()
                .filter_map(|event| match event {
                    TraceEvent::ByteCompleted { from: 1, byte, .. } => Some(*byte),
                    _ => None,
                });
        let previous_cr = previous_sensor_bytes.next() == Some(b'\r');
        let previous_address = previous_sensor_bytes.next() == Some(b'0');
        (previous_address && previous_cr && accepts_time(*at)).then_some(index)
    })
}

fn service_request_lf_index_where(
    trace: &Trace,
    accepts_time: impl Fn(sdi12_bus::Duration) -> bool,
    message: &str,
) -> usize {
    find_service_request_lf_index_where(trace, accepts_time)
        .unwrap_or_else(|| panic!("{message}\n{}", trace.pretty()))
}

fn late_service_request_lf_index(trace: &Trace) -> usize {
    service_request_lf_index_where(
        trace,
        |at| at.as_micros() > 500_000,
        "delayed measurement should emit a late service request frame",
    )
}

fn force_first_sensor_response_timeout_faults() -> FaultPlan {
    (3..=24).fold(FaultPlan::new(), |faults, ordinal| {
        faults.on_byte_from(1, ordinal, Fault::ForceTimeout)
    })
}

#[test]
fn public_api_identifies_multiple_sensors() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let mut first_buf = heapless::Vec::<u8, 64>::new();
    let mut second_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(zero))
        .sensor(StaticSensor::minimal(one))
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
fn duplicate_address_sensors_create_bus_contention() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let result: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert!(matches!(
        result,
        Err(SimError::RecorderNoResponse | SimError::RecorderBusContention)
    ));
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Read(0, SemanticBusEvent::BusContention)
    )));
}

#[test]
fn public_api_queries_single_sensor_address() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 16>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let queried: Result<Address, SimError> =
        sim.run(async |recorder| Ok::<_, SimError>(recorder.query_address(&mut buf).await?));

    assert_eq!(queried.unwrap(), address);
}

#[test]
fn public_api_changed_address_ignores_old_address() {
    let old = Address::zero();
    let new = Address::new(b'1').unwrap();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(old))
        .trace(Trace::in_memory())
        .build();

    let changed: Result<Address, SimError> = sim.run(async |recorder| {
        let changed = recorder.change_address(old, new, &mut buf).await?;
        Ok::<_, SimError>(changed)
    });
    assert_eq!(changed.unwrap(), new);

    buf.clear();
    let old_identification: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(old, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    assert!(matches!(
        old_identification,
        Err(SimError::RecorderNoResponse)
    ));

    buf.clear();
    let new_identification: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(new, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    assert_eq!(new_identification.unwrap(), "SDI12SIM");
}

#[test]
fn public_api_accepts_heterogeneous_sensor_handlers() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let mut first_buf = heapless::Vec::<u8, 64>::new();
    let mut second_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(zero))
        .sensor(OtherSensor { address: one })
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
        ("SDI12SIM".to_owned(), "OTHERDEV".to_owned())
    );
}

#[test]
fn public_api_maps_arbitrary_sensor_errors() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor_with_error_map(FailingSensor { address }, |_error| SimError::SensorTooLong)
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        recorder
            .start_measurement(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::SensorTooLong)));
}

#[test]
fn public_api_accepts_blocking_sensor_handlers() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .blocking_sensor(BlockingOtherSensor { address })
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "BLOCKDEV");
}

#[test]
fn public_api_maps_blocking_sensor_errors() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .blocking_sensor_with_error_map(BlockingFailingSensor { address }, |_error| {
            SimError::SensorTooLong
        })
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        recorder
            .start_measurement(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::SensorTooLong)));
}

#[test]
fn public_api_collects_immediate_measurement() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23", "-4"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let collected: Result<(u16, Vec<String>), SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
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
fn public_self_echo_mode_exposes_local_transmission_to_recorder() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .self_echo(SelfEchoMode::Echo)
        .trace(Trace::in_memory())
        .build();

    let _result: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Read(0, SemanticBusEvent::Byte(b'0'))
    )));
}

#[test]
fn public_api_collects_verification_data() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+3"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(address, MeasurementKind::Verification, &mut buf)
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(values.unwrap(), vec!["+3".to_owned()]);
}

#[test]
fn public_api_collects_delayed_measurement_after_service_request() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.99"])
        .unwrap()
        .with_measurement_delay(1);
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let collected: Result<(u16, Vec<String>), SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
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

    assert_eq!(collected.unwrap(), (1, vec!["+9.99".to_owned()]));

    let trace = sim.trace();
    let events = trace.events();
    let service_request_lf = late_service_request_lf_index(&trace);

    let next_recorder_command = events
        .iter()
        .enumerate()
        .skip(service_request_lf + 1)
        .find_map(|(index, event)| {
            matches!(
                event,
                TraceEvent::ByteStarted {
                    from: 0,
                    byte: b'0',
                    ..
                }
            )
            .then_some(index)
        })
        .expect("recorder should send D0 after the service request");
    assert!(
        !events[service_request_lf + 1..next_recorder_command]
            .iter()
            .any(|event| matches!(event, TraceEvent::BreakDelivered { from: 0, .. })),
        "service-request D0 retrieval should use the no-break window"
    );
}

#[test]
fn public_api_service_request_readiness_can_emit_before_latest_safe_deadline() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.99"])
        .unwrap()
        .with_measurement_delay(1);
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor_with_service_request_readiness(
            sensor,
            ServiceRequestReadiness::ReadyAfter(sdi12_bus::Duration::from_millis(250)),
        )
        .trace(Trace::in_memory())
        .build();

    let collected: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(collected.unwrap(), vec!["+9.99".to_owned()]);

    let trace = sim.trace();
    let events = trace.events();
    let service_request_lf = service_request_lf_index_where(
        &trace,
        |at| at.as_micros() < 500_000,
        "explicit readiness should emit a service request before the latest-safe fallback",
    );
    let TraceEvent::ByteCompleted { at, .. } = events[service_request_lf] else {
        unreachable!("helper returns a completed service-request LF");
    };
    assert!(at.as_micros() >= 250_000);
}

#[test]
fn public_api_delayed_measurement_can_wait_ttt_without_service_request() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.99"])
        .unwrap()
        .with_measurement_delay(1);
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor_with_service_request_readiness(sensor, ServiceRequestReadiness::Disabled)
        .trace(Trace::in_memory())
        .build();

    let collected: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(collected.unwrap(), vec!["+9.99".to_owned()]);

    let trace = sim.trace();
    assert!(
        find_service_request_lf_index_where(&trace, |_| true).is_none(),
        "service requests should be disabled for this virtual sensor\n{}",
        trace.pretty()
    );
    assert!(
        trace.events().iter().any(|event| matches!(
            event,
            TraceEvent::BreakDelivered {
                from: 0,
                at,
                ..
            } if at.as_micros() > 1_000_000
        )),
        "recorder should collect after ttt with a break-delimited D command\n{}",
        trace.pretty()
    );
}

#[test]
fn public_api_disabled_service_request_break_before_ttt_aborts_after_latest_safe_deadline() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.99"])
        .unwrap()
        .with_measurement_delay(1);
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor_with_service_request_readiness(sensor, ServiceRequestReadiness::Disabled)
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut status_buf,
            )
            .await?;
        AsyncDelay::delay(recorder.bus_mut(), sdi12_bus::Duration::from_millis(980)).await?;
        AsyncBus::send_break(recorder.bus_mut()).await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        recorder
            .collect_ascii_from_session::<4, 4, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(
        matches!(result, Err(SimError::RecorderMeasurementAborted)),
        "pre-ttt break after latest-safe service-request time should abort retained data\n{result:?}\n{}",
        sim.trace().pretty()
    );
}

#[test]
fn public_api_late_readiness_does_not_emit_service_request_before_ready() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.99"])
        .unwrap()
        .with_measurement_delay(1);
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor_with_service_request_readiness(
            sensor,
            ServiceRequestReadiness::ReadyAfter(sdi12_bus::Duration::from_millis(990)),
        )
        .trace(Trace::in_memory())
        .build();

    let collected: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(collected.unwrap(), vec!["+9.99".to_owned()]);

    let trace = sim.trace();
    assert!(
        find_service_request_lf_index_where(&trace, |at| at.as_micros() < 990_000).is_none(),
        "readiness must not be clamped earlier than ReadyAfter\n{}",
        trace.pretty()
    );
}

#[test]
fn public_api_preserves_service_request_no_break_window_across_runs() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.99"])
        .unwrap()
        .with_measurement_delay(1);
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let session = sim
        .run(async |recorder| {
            let mut session = recorder
                .start_measurement_session(
                    address,
                    MeasurementKind::Measurement {
                        index: 0,
                        crc: false,
                    },
                    &mut status_buf,
                )
                .await?;
            recorder
                .wait_for_measurement_ready(&mut session, &mut status_buf)
                .await?;
            Ok::<_, SimError>(session)
        })
        .unwrap();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii_from_session::<4, 4, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(values.unwrap(), vec!["+9.99".to_owned()]);

    let trace = sim.trace();
    let events = trace.events();
    let service_request_lf = late_service_request_lf_index(&trace);
    let data_response_start = events
        .iter()
        .enumerate()
        .skip(service_request_lf + 1)
        .find_map(|(index, event)| {
            matches!(
                event,
                TraceEvent::ByteCompleted {
                    from: 1,
                    byte: b'+',
                    ..
                }
            )
            .then_some(index)
        })
        .expect("split-run D0 should produce a data response");
    assert!(
        !events[service_request_lf + 1..data_response_start]
            .iter()
            .any(|event| matches!(event, TraceEvent::BreakDelivered { from: 0, .. })),
        "split-run service-request D0 should preserve the no-break window\n{}",
        trace.pretty()
    );
}

#[test]
fn public_api_reports_unobservable_service_request_readiness() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(NeverReadySensor { address })
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(
        result,
        Err(SimError::SensorServiceRequestNotReady { .. })
    ));
}

#[test]
fn public_api_collects_delayed_concurrent_measurement_without_service_request() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+8.8"])
        .unwrap()
        .with_measurement_delay(1);
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(values.unwrap(), vec!["+8.8".to_owned()]);
}

#[test]
fn public_api_queries_other_sensor_during_concurrent_measurement() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let sensor = StaticSensor::minimal(zero)
        .with_ascii_values(["+2.5"])
        .unwrap()
        .with_measurement_delay(1);
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut ident_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .sensor(StaticSensor::minimal(one))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(String, Vec<String>), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(
                zero,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut status_buf,
            )
            .await?;
        let identification = recorder.identify(one, &mut ident_buf).await?;
        let vendor = identification.vendor.to_owned();
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        let data = recorder
            .collect_ascii_from_session::<4, 4, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>((
            vendor,
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        ))
    });

    assert_eq!(
        report.unwrap(),
        ("SDI12SIM".to_owned(), vec!["+2.5".to_owned()])
    );
}

#[test]
fn public_api_same_sensor_command_aborts_active_concurrent_measurement() {
    let address = Address::zero();
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(NeverReadySensor { address })
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut status_buf,
            )
            .await?;
        recorder.acknowledge(address).await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        recorder
            .collect_ascii_from_session::<4, 4, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(
        matches!(result, Err(SimError::RecorderMeasurementAborted)),
        "same-sensor command should abort active concurrent data\n{result:?}\n{}",
        sim.trace().pretty()
    );
}

#[test]
fn public_api_break_aborts_pending_non_concurrent_measurement() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+5.0"])
        .unwrap()
        .with_measurement_delay(1);
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut status_buf,
            )
            .await?;
        assert!(recorder.abort_measurement(&mut session).await?);
        recorder
            .collect_ascii_from_session::<4, 4, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::RecorderMeasurementAborted)));
}

#[test]
fn public_scaffold_slow_sensor_collects_after_service_request() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(SlowSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let collected: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(collected.unwrap(), vec!["+9.99".to_owned()]);
}

#[test]
fn public_scaffold_static_sensor_reports_value_capacity_errors() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1"; sdi12_sensor::DEFAULT_RETAINED_ASCII_VALUES + 1])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 256>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        recorder
            .collect_ascii::<64, 64, 256>(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::SensorTooLong)));
}

#[test]
fn public_scaffold_continuous_sensor_reads_values() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(ContinuousSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .continuous::<4, 96>(address, 0, false, &mut buf)
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(values.unwrap(), vec!["+1.0".to_owned(), "+2.0".to_owned()]);
}

#[test]
fn public_scaffold_continuous_sensor_reads_crc_values() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(ContinuousSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .continuous::<4, 96>(address, 0, true, &mut buf)
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(values.unwrap(), vec!["+1.0".to_owned(), "+2.0".to_owned()]);
}

#[test]
fn public_api_reads_transparent_extended_text() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(ExtendedTextSensor { address })
        .trace(Trace::in_memory())
        .build();

    let lines: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let response = recorder
            .transparent_extended_text::<4, 128>(b"0XHELP!", &mut buf)
            .await?;
        Ok::<_, SimError>(
            response
                .lines
                .iter()
                .map(|line| (*line).to_owned())
                .collect(),
        )
    });

    assert_eq!(
        lines.unwrap(),
        vec!["first".to_owned(), "second".to_owned()]
    );
}

#[test]
fn public_api_reads_extended_text_larger_than_small_fixture_buffers() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 192>::new();
    let mut sim = Simulation::builder()
        .sensor(LongExtendedTextSensor { address })
        .trace(Trace::in_memory())
        .build();

    let lengths: Result<Vec<usize>, SimError> = sim.run(async |recorder| {
        let response = recorder
            .transparent_extended_text::<4, 192>(b"0XLONG!", &mut buf)
            .await?;
        Ok::<_, SimError>(response.lines.iter().map(|line| line.len()).collect())
    });

    assert_eq!(lengths.unwrap(), vec![70, 70]);
}

#[test]
fn public_scaffold_weather_station_reports_metadata() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(WeatherStation::new(address))
        .trace(Trace::in_memory())
        .build();

    let fields: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let metadata = recorder
            .metadata_parameter::<4, 128>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                1,
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            metadata
                .fields
                .iter()
                .map(|field| (*field).to_owned())
                .collect(),
        )
    });

    assert_eq!(
        fields.unwrap(),
        vec![
            "TA".to_owned(),
            "C".to_owned(),
            "air temperature".to_owned()
        ]
    );
}

#[test]
fn public_scaffold_weather_station_reports_invalid_metadata_parameter() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(WeatherStation::new(address))
        .trace(Trace::in_memory())
        .build();

    let fields: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let metadata = recorder
            .metadata_parameter::<4, 128>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                99,
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            metadata
                .fields
                .iter()
                .map(|field| (*field).to_owned())
                .collect(),
        )
    });

    assert!(fields.unwrap().is_empty());
}

#[test]
fn public_scaffold_high_volume_sensor_covers_ascii_and_binary() {
    let address = Address::zero();
    let mut ascii_buf = heapless::Vec::<u8, 128>::new();
    let mut binary_buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(Vec<String>, Vec<BinaryValue>), SimError> = sim.run(async |recorder| {
        let ascii = recorder
            .collect_ascii::<8, 8, 128>(address, MeasurementKind::HighVolumeAscii, &mut ascii_buf)
            .await?;
        let binary = recorder
            .collect_binary::<8, 8, 128>(address, &mut binary_buf)
            .await?;
        Ok::<_, SimError>((
            ascii
                .values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
            binary.values.into_iter().collect(),
        ))
    });

    let (ascii, binary) = report.unwrap();
    assert_eq!(
        ascii,
        vec![
            "+1.0".to_owned(),
            "+2.0".to_owned(),
            "+3.0".to_owned(),
            "+4.0".to_owned()
        ]
    );
    assert_eq!(
        binary,
        vec![
            BinaryValue::I16(-1),
            BinaryValue::I16(1),
            BinaryValue::I16(2),
            BinaryValue::I16(3)
        ]
    );
}

#[test]
fn public_scaffold_flaky_sensor_recovers_after_dropped_data() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(FlakySensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let first: Result<(), SimError> = sim.run(async |recorder| {
        recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(())
    });
    assert!(matches!(first, Err(SimError::RecorderMeasurementAborted)));

    buf.clear();
    let second: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });
    assert_eq!(second.unwrap(), vec!["+7.0".to_owned()]);
}

#[test]
fn public_api_collects_max_high_volume_binary_payload() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 1024>::new();
    let mut sim = Simulation::builder()
        .sensor(MaxBinarySensor { address })
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<BinaryValue>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_binary::<500, 500, 1024>(address, &mut buf)
            .await?;
        Ok::<_, SimError>(data.values.into_iter().collect())
    });

    let values = values.unwrap();
    assert_eq!(values.len(), 500);
    assert_eq!(values.first(), Some(&BinaryValue::I16(0)));
    assert_eq!(values.last(), Some(&BinaryValue::I16(499)));
}

#[test]
fn public_scaffold_memory_logger_records_observations() {
    let address = Address::zero();
    let mut logger = MemoryLogger::new();
    logger.record_ascii(address, ["+1.0", "+2.0"]);

    assert_eq!(logger.observations().len(), 1);
    assert_eq!(logger.observations()[0].address, address);
    assert_eq!(
        logger.observations()[0].values,
        vec!["+1.0".to_owned(), "+2.0".to_owned()]
    );
}

#[test]
fn public_api_records_deterministic_faults() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    const IDENTIFICATION_LF_ORDINAL: u64 = 24;
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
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
fn public_api_retries_after_virtual_no_response_fault() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(force_first_sensor_response_timeout_faults())
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(
        vendor.unwrap_or_else(|error| panic!("{error:?}\n{}", sim.trace().pretty())),
        "SDI12SIM"
    );
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ForceTimeout)
    )));
}

#[test]
fn public_api_retries_after_virtual_framing_fault() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', Fault::FramingError))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::FramingError)
    )));
}

#[test]
fn public_api_retries_after_virtual_contention_fault() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', Fault::BusContention))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::BusContention)
    )));
}

#[test]
fn public_fault_plan_matches_byte_predicates() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', Fault::ParityError))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ParityError)
    )));
}

#[test]
fn public_fault_plan_delays_byte_delivery() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', Fault::DelayByte { micros: 100 }))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::DelayByte(100))
    )));
}

#[test]
fn public_api_retries_after_virtual_crc_corruption() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .faults(FaultPlan::new().on_byte_value_from(1, b'+', Fault::ReplaceByte { byte: b'-' }))
        .trace(Trace::in_memory())
        .build();

    let collected: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: true,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(collected.unwrap(), vec!["+1.23".to_owned()]);
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ReplaceByte(b'-'))
    )));
}

#[test]
fn public_api_retries_after_virtual_wrong_address_binary_packet() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeSensor::new(address))
        .faults(FaultPlan::new().on_frame_mode_from(
            1,
            FrameMode::Binary8N1,
            Fault::ReplaceByte { byte: b'1' },
        ))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<BinaryValue>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_binary::<8, 8, 128>(address, &mut buf)
            .await?;
        Ok::<_, SimError>(data.values.into_iter().collect())
    });

    assert_eq!(
        values.unwrap(),
        vec![
            BinaryValue::I16(-1),
            BinaryValue::I16(1),
            BinaryValue::I16(2),
            BinaryValue::I16(3)
        ]
    );
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ReplaceByte(b'1'))
    )));
}

#[test]
fn public_fault_plan_seeded_generation_is_stable() {
    let plan = FaultPlan::seeded_from(1, 0x0005_D112, 4, 32, Fault::FramingError);
    let ordinals: Vec<u64> = plan
        .scheduled()
        .iter()
        .map(|scheduled| scheduled.ordinal.unwrap())
        .collect();

    assert_eq!(ordinals, vec![2, 6, 10, 28]);
    assert!(plan.scheduled().iter().all(|scheduled| {
        scheduled.endpoint == Some(1) && scheduled.fault == Fault::FramingError
    }));
    assert_eq!(
        plan,
        FaultPlan::seeded_from(1, 0x0005_D112, 4, 32, Fault::FramingError)
    );
}

#[test]
fn public_fault_plan_matches_frame_modes() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeSensor::new(address))
        .faults(FaultPlan::new().on_frame_mode_from(1, FrameMode::Binary8N1, Fault::ParityError))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<BinaryValue>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_binary::<8, 8, 128>(address, &mut buf)
            .await?;
        Ok::<_, SimError>(data.values.into_iter().collect())
    });

    match values {
        Ok(values) => assert_eq!(
            values,
            vec![
                BinaryValue::I16(-1),
                BinaryValue::I16(1),
                BinaryValue::I16(2),
                BinaryValue::I16(3)
            ]
        ),
        Err(
            SimError::RecorderNoResponse
            | SimError::RecorderParityError
            | SimError::RecorderBusContention,
        ) => {}
        Err(error) => panic!("unexpected simulator error: {error:?}"),
    }
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ParityError)
    )));
}

#[cfg(feature = "serde")]
#[test]
fn serde_trace_projection_is_byte_stable_across_runs() {
    fn projection() -> sdi12_sim::TraceProjection {
        let address = Address::zero();
        let mut ident_buf = heapless::Vec::<u8, 64>::new();
        let mut sim = Simulation::builder()
            .sensor(StaticSensor::minimal(address))
            .trace(Trace::in_memory())
            .build();

        let _: Result<String, SimError> = sim.run(async |recorder| {
            let identification = recorder.identify(address, &mut ident_buf).await?;
            Ok::<_, SimError>(identification.vendor.to_owned())
        });

        sim.trace().semantic()
    }

    let first_projection = projection();
    let first_json = serde_json::to_string(&first_projection).unwrap();
    let second_json = serde_json::to_string(&projection()).unwrap();
    assert_eq!(first_json, second_json);

    let decoded: sdi12_sim::TraceProjection = serde_json::from_str(&first_json).unwrap();
    assert_eq!(decoded, first_projection);

    let plan = FaultPlan::new().on_byte_from(1, 24, Fault::DelayByte { micros: 42 });
    let encoded = serde_json::to_string(&plan).unwrap();
    let decoded: FaultPlan = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, plan);

    #[cfg(feature = "conformance")]
    {
        let address = Address::zero();
        let report = check_sensor(
            || StaticSensor::minimal(address),
            SensorConformancePlan::new(address),
        );
        let encoded = serde_json::to_string(&report).unwrap();
        let decoded: sdi12_sim::conformance::SensorReport = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, report);
    }
}

#[cfg(feature = "conformance")]
#[test]
fn conformance_report_passes_supported_static_sensor() {
    let address = Address::zero();
    let plan =
        SensorConformancePlan::new(address).ascii_measurement(MeasurementKind::Measurement {
            index: 0,
            crc: false,
        });

    let report = check_sensor(
        || {
            StaticSensor::minimal(address)
                .with_ascii_values(["+1.0"])
                .unwrap()
        },
        plan,
    );

    assert!(report.is_clean());
    assert_eq!(report.checks().len(), 2);
}

#[cfg(feature = "conformance")]
#[test]
fn conformance_report_records_software_failures() {
    let address = Address::zero();
    let plan =
        SensorConformancePlan::new(address).ascii_measurement(MeasurementKind::Measurement {
            index: 0,
            crc: false,
        });

    let report = check_sensor(|| StaticSensor::minimal(address), plan);

    assert!(!report.is_clean());
    assert!(
        report
            .checks()
            .iter()
            .any(|check| matches!(check.status, CheckStatus::Failed(_)))
    );
}
