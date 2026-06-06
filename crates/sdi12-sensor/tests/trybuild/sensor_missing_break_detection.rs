use core::convert::Infallible;
use sdi12_bus::{
    Delay, DriveLine, Duration, ErrorType, Flush, FrameMode, LineState, MonotonicClock, ReadByte,
    ReleaseLine, SetFrameMode, WriteByte,
};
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

struct ByteOnly;

impl ErrorType for ByteOnly {
    type Error = Infallible;
}

impl SetFrameMode for ByteOnly {
    fn set_frame_mode(&mut self, _mode: FrameMode) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl DriveLine for ByteOnly {
    fn drive_line(&mut self, _state: LineState) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl ReleaseLine for ByteOnly {
    fn release_line(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl Delay for ByteOnly {
    fn delay(&mut self, _duration: Duration) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl ReadByte for ByteOnly {
    fn read_byte(&mut self, _timeout: Duration) -> Result<Option<u8>, Self::Error> {
        Ok(None)
    }
}

impl WriteByte for ByteOnly {
    fn write_byte(&mut self, _byte: u8) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl Flush for ByteOnly {
    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl MonotonicClock for ByteOnly {
    fn now(&mut self) -> Result<Duration, Self::Error> {
        Ok(Duration::zero())
    }
}

fn main() {
    let mut responder = Responder::new(MinimalSensor);
    let mut bus = ByteOnly;
    let _ = responder.serve_one::<_, 8, 64, 64>(&mut bus);
}
