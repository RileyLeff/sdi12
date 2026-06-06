use core::convert::Infallible;
use sdi12_bus::fake::FakeBus;
use sdi12_sensor::protocol::{Address, AsciiValue, MeasurementKind, Version};
use sdi12_sensor::{
    DataRequest, IdentificationParts, MeasurementPlan, Responder, SensorHandler,
};

struct MinimalSensor;

impl SensorHandler for MinimalSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        Address::new(b'0').unwrap()
    }

    fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "ACME",
            model: "TEST",
            sensor_version: "001",
            extra: "",
        }
    }

    fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::immediate(0))
    }

    fn start_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::immediate(0))
    }

    fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        _out: &mut heapless::Vec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn main() {
    let mut responder = Responder::new(MinimalSensor);
    let mut bus = FakeBus::new();
    let _ = responder.serve_one::<_, 8, 64, 64>(&mut bus);
}
