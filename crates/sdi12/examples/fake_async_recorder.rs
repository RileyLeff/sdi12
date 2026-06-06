use heapless::Vec;
use sdi12::{
    AsyncRecorder,
    bus::fake::FakeBus,
    protocol::{Address, MeasurementKind},
};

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
    let address = Address::zero();
    let mut bus = FakeBus::new();
    bus.push_bytes(b"00021\r\n");
    bus.push_bytes(b"0\r\n");
    bus.push_bytes(b"0+12.3\r\n");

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

    assert_eq!(data.values.len(), 1);
    assert_eq!(data.values[0].as_str(), "+12.3");
}
