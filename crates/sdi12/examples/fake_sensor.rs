use core::convert::Infallible;

use heapless::Vec;
use sdi12::{
    Responder,
    protocol::{Address, AsciiValue, BinaryDataType, MeasurementKind, Version},
    sensor::{
        BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts, MeasurementPlan,
        SensorHandler, WireResponse,
    },
};

struct DemoSensor;

impl SensorHandler for DemoSensor {
    type Error = Infallible;

    fn address(&self) -> Address {
        Address::zero()
    }

    fn identification(&self) -> IdentificationParts<'_> {
        IdentificationParts {
            compatibility: Version::new(1, 4),
            vendor: "RUSTSDI ",
            model: "DEMO01",
            sensor_version: "0.1",
            extra: "",
        }
    }

    fn identify_measurement(
        &mut self,
        _kind: MeasurementKind,
    ) -> Result<MeasurementPlan, Self::Error> {
        Ok(MeasurementPlan::immediate(1))
    }

    fn start_measurement(&mut self, kind: MeasurementKind) -> Result<MeasurementPlan, Self::Error> {
        self.identify_measurement(kind)
    }

    fn read_ascii_data<const N: usize>(
        &mut self,
        _request: DataRequest,
        out: &mut Vec<AsciiValue, N>,
    ) -> Result<(), Self::Error> {
        out.push(AsciiValue::new("+12.3").unwrap())
            .expect("demo output buffer holds one value");
        Ok(())
    }

    fn read_binary_data<const N: usize>(
        &mut self,
        _request: BinaryDataRequest,
        _out: &mut Vec<u8, N>,
    ) -> Result<BinaryDataInfo, Self::Error> {
        Ok(BinaryDataInfo {
            data_type: BinaryDataType::InvalidRequest,
        })
    }
}

fn main() {
    let mut responder = Responder::new(DemoSensor);
    let (_, response) = responder.handle_command::<64, 64>(b"0I!").unwrap();
    assert!(matches!(response, WireResponse::Ascii(_)));

    let (_, response) = responder.handle_command::<64, 64>(b"0M!").unwrap();
    assert_eq!(response.as_ascii(), Some("00001\r\n"));

    let (_, response) = responder.handle_command::<64, 64>(b"0D0!").unwrap();
    let parsed =
        sdi12::protocol::parse_data_response::<4>(response.as_ascii().unwrap().as_bytes(), false)
            .unwrap();
    assert_eq!(parsed.values[0].as_str(), "+12.3");
}
