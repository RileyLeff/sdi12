mod support;

use sdi12_bus::{AsyncDelay, MARK_BEFORE_RESPONSE};
use sdi12_core::Address;
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{
    SelfEchoMode, SemanticBusEvent, SemanticTraceEvent, SimError, Simulation, Trace, TraceEvent,
};

use support::assertions::{
    assert_endpoint_read_byte, assert_endpoint_silent, assert_recorder_command_bytes,
    bytes_from_endpoint,
};
use support::sensors::{QuietAddressSensor, RefusingAddressSensor};

#[test]
fn spec_4_4_1_acknowledge_active_returns_address_only_response() {
    let address = Address::zero();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        recorder.acknowledge(address).await?;
        Ok::<_, SimError>(())
    });

    result.unwrap();
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0!");
    assert_eq!(bytes_from_endpoint(&trace, 1), b"0\r\n");
    assert_mark_before_first_sensor_response(&trace, 1);
}

#[test]
fn spec_4_4_3_address_query_returns_single_sensor_address() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 16>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let queried: Result<Address, SimError> =
        sim.run(async |recorder| Ok::<_, SimError>(recorder.query_address(&mut buf).await?));

    assert_eq!(queried.unwrap(), address);
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"?!");
    assert_eq!(bytes_from_endpoint(&trace, 1), b"0\r\n");
}

#[test]
fn spec_4_4_3_duplicate_address_query_produces_recorder_visible_contention() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 16>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let queried: Result<Address, SimError> =
        sim.run(async |recorder| Ok::<_, SimError>(recorder.query_address(&mut buf).await?));

    assert!(matches!(
        queried,
        Err(SimError::RecorderNoResponse | SimError::RecorderBusContention)
    ));
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Read(0, SemanticBusEvent::BusContention)
    )));
}

#[test]
fn spec_4_4_3_duplicate_addressed_command_produces_recorder_visible_contention() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert!(matches!(
        vendor,
        Err(SimError::RecorderNoResponse | SimError::RecorderBusContention)
    ));
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Read(0, SemanticBusEvent::BusContention)
    )));
}

#[test]
fn spec_4_4_3_non_addressed_sensor_hears_command_but_remains_silent() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(zero))
        .sensor(StaticSensor::minimal(one))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(zero, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(
        vendor.unwrap_or_else(|error| panic!("{error:?}\n{}", sim.trace().pretty())),
        "SDI12SIM"
    );
    let trace = sim.trace();
    assert_endpoint_read_byte(&trace, 2, b'0');
    assert_endpoint_silent(&trace, 2);
}

#[test]
fn spec_4_4_4_change_address_refusal_keeps_old_address_reachable() {
    let old = Address::zero();
    let requested = Address::new(b'1').unwrap();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(RefusingAddressSensor::new(old))
        .trace(Trace::in_memory())
        .build();

    let changed: Result<Address, SimError> = sim.run(async |recorder| {
        Ok::<_, SimError>(recorder.change_address(old, requested, &mut buf).await?)
    });
    assert_eq!(changed.unwrap(), old);

    buf.clear();
    let old_vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(old, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    assert_eq!(old_vendor.unwrap(), "ADDRREFU");

    buf.clear();
    let requested_vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(requested, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    assert!(matches!(
        requested_vendor,
        Err(SimError::RecorderNoResponse)
    ));
}

#[test]
fn spec_4_4_4_change_address_quiet_period_ignores_immediate_traffic_then_recovers() {
    let old = Address::zero();
    let new = Address::new(b'1').unwrap();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(QuietAddressSensor::new(old))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(Address, Result<String, SimError>, String), SimError> =
        sim.run(async |recorder| {
            let changed = recorder.change_address(old, new, &mut buf).await?;

            buf.clear();
            let immediate = match recorder.identify(new, &mut buf).await {
                Ok(identification) => Ok(identification.vendor.to_owned()),
                Err(error) => Err(SimError::from(error)),
            };

            AsyncDelay::delay(
                recorder.bus_mut(),
                sdi12_sensor::ADDRESS_CHANGE_QUIET_PERIOD,
            )
            .await?;

            buf.clear();
            let after_quiet = recorder.identify(new, &mut buf).await?.vendor.to_owned();
            Ok::<_, SimError>((changed, immediate, after_quiet))
        });

    let (changed, immediate, after_quiet) = report.unwrap();
    assert_eq!(changed, new);
    assert!(matches!(
        immediate,
        Err(SimError::RecorderNoResponse | SimError::RecorderBusContention)
    ));
    assert_eq!(after_quiet, "ADDRQUIE");
}

#[test]
fn spec_4_3_extended_addresses_work_in_real_recorder_responder_conversations() {
    let upper = Address::new(b'A').unwrap();
    let lower = Address::new(b'a').unwrap();
    let mut upper_buf = heapless::Vec::<u8, 64>::new();
    let mut lower_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(upper))
        .sensor(StaticSensor::minimal(lower))
        .trace(Trace::in_memory())
        .build();

    let vendors: Result<(String, String), SimError> = sim.run(async |recorder| {
        let upper = recorder.identify(upper, &mut upper_buf).await?;
        let lower = recorder.identify(lower, &mut lower_buf).await?;
        Ok::<_, SimError>((upper.vendor.to_owned(), lower.vendor.to_owned()))
    });

    assert_eq!(
        vendors.unwrap(),
        ("SDI12SIM".to_owned(), "SDI12SIM".to_owned())
    );
}

fn assert_mark_before_first_sensor_response(trace: &Trace, endpoint: usize) {
    let first_response = trace
        .events()
        .iter()
        .position(
            |event| matches!(event, TraceEvent::ByteStarted { from, .. } if *from == endpoint),
        )
        .unwrap_or_else(|| {
            panic!(
                "endpoint {endpoint} should start a response byte\n{}",
                trace.pretty()
            )
        });

    assert!(
        trace.events()[..first_response]
            .iter()
            .any(|event| matches!(
                event,
                TraceEvent::IdleDelivered { from, duration, .. }
                    if *from == endpoint && *duration >= MARK_BEFORE_RESPONSE
            )),
        "endpoint {endpoint} should mark before its response\n{}",
        trace.pretty()
    );
}

#[test]
fn simulator_default_self_echo_suppression_does_not_feed_local_break_or_command_to_recorder() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(
        vendor.unwrap_or_else(|error| panic!("{error:?}\n{}", sim.trace().pretty())),
        "SDI12SIM"
    );
    assert!(
        !sim.trace().semantic().events.iter().any(|event| matches!(
            event,
            SemanticTraceEvent::Read(0, SemanticBusEvent::Break(_))
                | SemanticTraceEvent::Read(0, SemanticBusEvent::Byte(b'!'))
        )),
        "default logical bus mode should suppress recorder-local echo\n{}",
        sim.trace().pretty()
    );
}

#[test]
fn simulator_self_echo_mode_exposes_local_echo_as_adapter_boundary() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .self_echo(SelfEchoMode::Echo)
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert!(matches!(
        vendor,
        Err(SimError::RecorderNoResponse | SimError::RecorderBusContention)
    ));
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Read(0, SemanticBusEvent::Break(_))
    )));
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Read(0, SemanticBusEvent::Byte(b'0'))
    )));
}
