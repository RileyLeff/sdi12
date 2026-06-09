use core::convert::Infallible;

use heapless::Vec;
use sdi12::{
    Responder,
    bus::{
        BREAK_MIN, MARK_BEFORE_COMMAND,
        fake::{FakeBus, WriteOp},
    },
    protocol::{Address, AsciiValue, BinaryDataType, MeasurementKind, Version},
    sensor::{
        BinaryDataInfo, BinaryDataRequest, DataRequest, IdentificationParts, MeasurementPlan,
        SensorHandler,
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
            model: "ADEMO1",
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
        out.push(AsciiValue::new("+9.9").unwrap())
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

struct NoopWaker;

impl std::task::Wake for NoopWaker {
    fn wake(self: std::sync::Arc<Self>) {}
}

fn block_on<F>(future: F) -> F::Output
where
    F: std::future::Future,
{
    let waker = std::task::Waker::from(std::sync::Arc::new(NoopWaker));
    let mut context = std::task::Context::from_waker(&waker);
    let mut future = std::boxed::Box::pin(future);
    loop {
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(output) => return output,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn main() {
    let mut responder = Responder::new(DemoSensor);
    let mut bus = FakeBus::new();
    bus.push_event(sdi12::bus::BusEvent::Break(BREAK_MIN));
    bus.push_event(sdi12::bus::BusEvent::Idle(MARK_BEFORE_COMMAND));
    bus.push_bytes(b"0M!");

    let outcome = block_on(responder.serve_one_async::<_, 8, 64, 64>(&mut bus)).unwrap();

    assert!(matches!(
        outcome,
        sdi12::sensor::ServeOutcome::Responded { .. }
    ));
    assert_eq!(bus.written_bytes(), b"00001\r\n");
    assert!(bus.writes().contains(&WriteOp::Release));
}
