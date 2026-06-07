use core::convert::Infallible;
use heapless::Vec as HVec;
use sdi12_core::{Address, AsciiValue, BinaryDataType, MeasurementKind, Version};
use sdi12_sensor::{
    AsyncSensorHandler, BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts,
    MeasurementPlan, SensorHandler,
};
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{Fault, FaultPlan, SemanticFault, SemanticTraceEvent, SimError, Simulation, Trace};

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
}

#[test]
fn public_api_records_deterministic_faults() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_from(1, 3, Fault::ParityError))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, 3, SemanticFault::ParityError)
    )));
}
