use heapless::Vec;
use sdi12_bringup::evidence::{
    BackendDetail, BoardFamily, Counterpart, HardwareProfile, HardwareRole, RecorderHilCase,
    SensorHilCase,
};
#[cfg(feature = "async")]
use sdi12_bringup::run_async_recorder_smoke;
use sdi12_bringup::{BringupDemoSensor, RecorderSmokeOptions, run_recorder_smoke};
use sdi12_bus::fake::{FakeBus, WriteOp};
use sdi12_bus::{BREAK_MIN, BusEvent, MARK_BEFORE_COMMAND, SENSOR_FLOWCHART_MARK_BEFORE_RESPONSE};
use sdi12_core::{Address, AsciiValue, MeasurementKind, ValuesFieldLimit};
#[cfg(feature = "async")]
use sdi12_recorder::AsyncRecorder;
use sdi12_recorder::Recorder;
#[cfg(feature = "async")]
use sdi12_sensor::AsyncResponder;
use sdi12_sensor::{Responder, ServeOutcome};

#[cfg(feature = "async")]
struct NoopWaker;

#[cfg(feature = "async")]
impl std::task::Wake for NoopWaker {
    fn wake(self: std::sync::Arc<Self>) {}
}

#[cfg(feature = "async")]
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

#[test]
#[ignore = "template for a real recorder adapter wired to a known-good SDI-12 sensor"]
fn recorder_known_good_sensor_hil_entrypoint() {
    let address = Address::zero();
    let profile = HardwareProfile::new(
        "rp pico recorder smoke",
        BoardFamily::RpPico,
        HardwareRole::Recorder,
        "sdi12-adapter-embassy-rp",
    )
    .with_backend("PIO0 SM0")
    .with_backend_detail(BackendDetail::RpPio { pio: "PIO0 SM0" })
    .with_target_triple("thumbv6m-none-eabi")
    .with_data_pin("GP16")
    .with_interface_circuit("bench interface rev A")
    .with_counterpart(Counterpart::KnownGoodSensor(
        "replace with sensor make/model",
    ));
    let case = RecorderHilCase::new(profile, RecorderSmokeOptions::minimal(address));

    let mut recorder = Recorder::new(fake_known_good_sensor(address));
    let mut buf = Vec::<u8, 96>::new();

    let summary = case.run(&mut recorder, &mut buf).unwrap();

    assert_eq!(summary.succeeded, 3);
    assert_eq!(summary.skipped, summary.total_steps() - summary.succeeded);
}

#[test]
#[ignore = "template for replacing the fake bus with a board-specific recorder adapter"]
fn recorder_hil_case_matches_plain_smoke_runner() {
    let address = Address::zero();
    let options = RecorderSmokeOptions::minimal(address);
    let profile = HardwareProfile::new(
        "host template recorder smoke",
        BoardFamily::Other("template"),
        HardwareRole::Recorder,
        "board-adapter-under-test",
    );
    let case = RecorderHilCase::new(profile, options);

    let mut case_recorder = Recorder::new(fake_known_good_sensor(address));
    let mut direct_recorder = Recorder::new(fake_known_good_sensor(address));
    let mut case_buf = Vec::<u8, 96>::new();
    let mut direct_buf = Vec::<u8, 96>::new();

    let case_summary = case.run(&mut case_recorder, &mut case_buf).unwrap();
    let direct_summary = run_recorder_smoke(
        &mut direct_recorder,
        options,
        &mut direct_buf,
        &mut sdi12_bringup::NoopObserver,
    )
    .unwrap();

    assert_eq!(case_summary, direct_summary);
}

#[cfg(feature = "async")]
#[test]
fn async_recorder_hil_case_matches_plain_smoke_runner() {
    let address = Address::zero();
    let options = RecorderSmokeOptions::minimal(address);
    let profile = HardwareProfile::new(
        "host template async recorder smoke",
        BoardFamily::Other("template"),
        HardwareRole::Recorder,
        "board-adapter-under-test",
    );
    let case = RecorderHilCase::new(profile, options);

    let mut case_recorder = AsyncRecorder::new(fake_known_good_sensor(address));
    let mut direct_recorder = AsyncRecorder::new(fake_known_good_sensor(address));
    let mut case_buf = Vec::<u8, 96>::new();
    let mut direct_buf = Vec::<u8, 96>::new();

    let case_summary = block_on(case.run_async(&mut case_recorder, &mut case_buf)).unwrap();
    let direct_summary = block_on(run_async_recorder_smoke(
        &mut direct_recorder,
        options,
        &mut direct_buf,
        &mut sdi12_bringup::NoopObserver,
    ))
    .unwrap();

    assert_eq!(case_summary, direct_summary);
}

#[test]
fn sensor_hil_case_serves_demo_sensor_command_over_fake_bus() {
    let address = Address::zero();
    let profile = HardwareProfile::new(
        "host template sensor smoke",
        BoardFamily::Other("template"),
        HardwareRole::Sensor,
        "board-adapter-under-test",
    );
    let case = SensorHilCase::new(profile);
    let mut responder = Responder::new(BringupDemoSensor::new(address));
    let mut bus = fake_known_good_recorder_command(b"0I!");

    let outcome = case
        .serve_one::<_, _, 8, 96, 96>(&mut responder, &mut bus)
        .unwrap();

    assert!(matches!(outcome, ServeOutcome::Responded { .. }));
    assert!(bus.written_bytes().starts_with(b"014RUSTSDI "));
    assert!(
        bus.writes()
            .contains(&WriteOp::Delay(SENSOR_FLOWCHART_MARK_BEFORE_RESPONSE))
    );
    assert!(bus.writes().contains(&WriteOp::Release));
}

#[cfg(feature = "async")]
#[test]
fn async_sensor_hil_case_serves_demo_sensor_command_over_fake_bus() {
    let address = Address::zero();
    let profile = HardwareProfile::new(
        "host template async sensor smoke",
        BoardFamily::Other("template"),
        HardwareRole::Sensor,
        "board-adapter-under-test",
    );
    let case = SensorHilCase::new(profile);
    let mut responder = AsyncResponder::new(BringupDemoSensor::new(address));
    let mut bus = fake_known_good_recorder_command(b"0I!");

    let outcome =
        block_on(case.serve_one_async::<_, _, 8, 96, 96>(&mut responder, &mut bus)).unwrap();

    assert!(matches!(outcome, ServeOutcome::Responded { .. }));
    assert!(bus.written_bytes().starts_with(b"014RUSTSDI "));
    assert!(
        bus.writes()
            .contains(&WriteOp::Delay(SENSOR_FLOWCHART_MARK_BEFORE_RESPONSE))
    );
    assert!(bus.writes().contains(&WriteOp::Release));
}

fn fake_known_good_sensor(address: Address) -> FakeBus {
    let mut bus = FakeBus::new();
    let mut line: heapless::String<64> = heapless::String::new();

    sdi12_core::write_ack_response(address, &mut line).unwrap();
    bus.push_bytes(line.as_bytes());

    line.clear();
    sdi12_core::write_identification_response(
        address,
        sdi12_core::Version::new(1, 4),
        "RUSTSDI ",
        "BRING1",
        "001",
        "HIL",
        &mut line,
    )
    .unwrap();
    bus.push_bytes(line.as_bytes());

    line.clear();
    sdi12_core::write_measurement_status_response(
        address,
        0,
        1,
        MeasurementKind::Measurement {
            index: 0,
            crc: false,
        }
        .count_width(),
        &mut line,
    )
    .unwrap();
    bus.push_bytes(line.as_bytes());

    line.clear();
    let value = [AsciiValue::new("+12.3").unwrap()];
    sdi12_core::write_data_response_limited(
        address,
        &value,
        false,
        ValuesFieldLimit::Standard,
        &mut line,
    )
    .unwrap();
    bus.push_bytes(line.as_bytes());

    bus
}

fn fake_known_good_recorder_command(command: &[u8]) -> FakeBus {
    let mut bus = FakeBus::new();
    bus.push_event(BusEvent::Break(BREAK_MIN));
    bus.push_event(BusEvent::Idle(MARK_BEFORE_COMMAND));
    bus.push_bytes(command);
    bus
}
