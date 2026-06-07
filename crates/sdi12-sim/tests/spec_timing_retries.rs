mod support;

use sdi12_bus::{
    AsyncBus, AsyncDelay, AsyncDetectBreak, AsyncDetectIdle, AsyncMonotonicClock, Duration,
    IDLE_BEFORE_BREAK_REQUIRED, MARK_BEFORE_COMMAND, RETRY_RESPONSE_WAIT_MIN,
};
use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{
    Fault, FaultPlan, SemanticFault, SemanticTraceEvent, ServiceRequestReadiness, SimError,
    Simulation, Trace, TraceEvent,
};

use support::assertions::assert_recorder_command_bytes;
use support::traces::{
    byte_completed_time, count_breaks_from, find_service_request_lf_index_where,
    recorder_command_start_indices, service_request_lf_index_where,
};

#[test]
fn spec_7_0_break_and_idle_waits_are_timeout_bounded_by_virtual_time() {
    let mut sim = Simulation::builder().trace(Trace::in_memory()).build();

    let elapsed: Result<(Duration, Duration, Duration), SimError> = sim.run(async |recorder| {
        let before = AsyncMonotonicClock::now(recorder.bus_mut()).await?;
        let break_result =
            AsyncDetectBreak::wait_for_break(recorder.bus_mut(), Duration::from_millis(12)).await?;
        let after_break = AsyncMonotonicClock::now(recorder.bus_mut()).await?;
        let idle_result =
            AsyncDetectIdle::wait_for_idle(recorder.bus_mut(), Duration::from_millis(7)).await?;
        let after_idle = AsyncMonotonicClock::now(recorder.bus_mut()).await?;

        assert_eq!(break_result, None);
        assert_eq!(idle_result, None);
        Ok::<_, SimError>((
            before,
            after_break.saturating_sub(before),
            after_idle.saturating_sub(after_break),
        ))
    });

    assert_eq!(
        elapsed.unwrap(),
        (
            Duration::zero(),
            Duration::from_millis(12),
            Duration::from_millis(7)
        )
    );
}

#[test]
fn spec_4_4_5_delayed_measurement_waits_for_service_request_then_uses_no_break_d0() {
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

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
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

    assert_eq!(values.unwrap(), vec!["+9.99".to_owned()]);
    let trace = sim.trace();
    let status_lf = first_sensor_lf_index(&trace, 1);
    let service_request_lf = service_request_lf_index_where(
        &trace,
        1,
        address,
        |at| at.as_micros() > 500_000,
        "delayed measurement should emit a service request frame",
    );
    let status_lf_at = byte_completed_time(&trace, status_lf);
    let service_request_lf_at = byte_completed_time(&trace, service_request_lf);
    assert!(service_request_lf_at <= status_lf_at.saturating_add(Duration::from_millis(1_000)));

    let d0_start = recorder_command_start_indices(&trace, b"0D0!")
        .into_iter()
        .find(|index| *index > service_request_lf)
        .expect("recorder should issue D0 after service request");
    assert_no_recorder_break_between(&trace, service_request_lf, d0_start);
}

#[test]
fn spec_4_4_5_delayed_measurement_without_service_request_waits_ttt_then_breaks_for_d0() {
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

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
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

    assert_eq!(values.unwrap(), vec!["+9.99".to_owned()]);
    let trace = sim.trace();
    assert!(find_service_request_lf_index_where(&trace, 1, address, |_| true).is_none());
    let status_lf_at = byte_completed_time(&trace, first_sensor_lf_index(&trace, 1));
    let d0_start = recorder_command_start_indices(&trace, b"0D0!")
        .into_iter()
        .next()
        .expect("recorder should issue D0 after waiting ttt");
    let d0_start_at = byte_completed_time(&trace, d0_start);
    assert!(d0_start_at >= status_lf_at.saturating_add(Duration::from_millis(1_000)));
    assert!(trace.events().iter().any(|event| matches!(
        event,
        TraceEvent::BreakDelivered { from: 0, at, .. }
            if *at >= status_lf_at.saturating_add(Duration::from_millis(1_000))
    )));
}

#[test]
fn spec_4_4_5_break_before_service_request_aborts_non_concurrent_data() {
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
        AsyncDelay::delay(recorder.bus_mut(), Duration::from_millis(980)).await?;
        AsyncBus::send_break(recorder.bus_mut()).await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        recorder
            .collect_ascii_from_session::<4, 4, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::RecorderMeasurementAborted)));
    assert!(count_breaks_from(&sim.trace(), 0) >= 2);
}

#[test]
fn spec_7_1_no_break_window_uses_project_87ms_boundary_convention() {
    let exact_boundary_delay = IDLE_BEFORE_BREAK_REQUIRED.saturating_sub(MARK_BEFORE_COMMAND);
    let before_boundary = exact_boundary_delay.saturating_sub(Duration::from_millis(1));
    let after_boundary = exact_boundary_delay.saturating_add(Duration::from_millis(1));

    assert_eq!(service_request_d0_break_count_after(before_boundary), 1);
    assert_eq!(
        service_request_d0_break_count_after(exact_boundary_delay),
        2
    );
    assert_eq!(service_request_d0_break_count_after(after_boundary), 2);
}

#[test]
fn spec_7_2_retry_after_parity_fault_repeats_command_after_minimum_retry_gap() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', Fault::ParityError))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    let trace = sim.trace();
    let starts = recorder_command_start_indices(&trace, b"0I!");
    assert!(
        starts.len() >= 2,
        "identify should be retried\n{}",
        trace.pretty()
    );
    let first_command_stop = recorder_command_stop_index(&trace, starts[0], b"0I!".len());
    let retry_gap = byte_completed_time(&trace, starts[1])
        .saturating_sub(byte_completed_time(&trace, first_command_stop));
    assert!(retry_gap >= RETRY_RESPONSE_WAIT_MIN);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ParityError)
    )));
}

#[test]
fn spec_7_2_breakless_d0_retry_restarts_data_request_with_break() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .faults(FaultPlan::new().on_byte_value_from(1, b'+', Fault::ForceTimeout))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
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

    assert_eq!(values.unwrap(), vec!["+1.23".to_owned()]);
    let trace = sim.trace();
    let d0_starts = recorder_command_start_indices(&trace, b"0D0!");
    assert!(
        d0_starts.len() >= 2,
        "D0 should be retried after the breakless attempt fails\n{}",
        trace.pretty()
    );
    assert!(
        d0_starts.windows(2).any(|window| {
            trace.events()[window[0] + 1..window[1]]
                .iter()
                .any(|event| matches!(event, TraceEvent::BreakDelivered { from: 0, .. }))
        }),
        "D0 retry sequence should eventually restart with a recorder break\n{}",
        trace.pretty()
    );
    assert_recorder_command_bytes(&trace, b"0M!");
}

fn first_sensor_lf_index(trace: &Trace, endpoint: usize) -> usize {
    trace
        .events()
        .iter()
        .enumerate()
        .find_map(|(index, event)| {
            matches!(event, TraceEvent::ByteCompleted { from, byte: b'\n', .. } if *from == endpoint)
                .then_some(index)
        })
        .unwrap_or_else(|| panic!("sensor endpoint {endpoint} should emit LF\n{}", trace.pretty()))
}

fn assert_no_recorder_break_between(trace: &Trace, start: usize, end: usize) {
    assert!(
        !trace.events()[start + 1..end]
            .iter()
            .any(|event| matches!(event, TraceEvent::BreakDelivered { from: 0, .. })),
        "recorder should not send a break in this no-break window\n{}",
        trace.pretty()
    );
}

fn recorder_command_stop_index(trace: &Trace, start: usize, command_len: usize) -> usize {
    trace
        .events()
        .iter()
        .enumerate()
        .skip(start)
        .filter_map(|(index, event)| {
            matches!(event, TraceEvent::ByteCompleted { from: 0, .. }).then_some(index)
        })
        .nth(command_len - 1)
        .unwrap_or_else(|| {
            panic!(
                "recorder command starting at event {start} should have {command_len} bytes\n{}",
                trace.pretty()
            )
        })
}

fn service_request_d0_break_count_after(delay: Duration) -> usize {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23"])
        .unwrap()
        .with_measurement_delay(1);
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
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
        AsyncDelay::delay(recorder.bus_mut(), delay).await?;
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

    assert_eq!(values.unwrap(), vec!["+1.23".to_owned()]);
    count_breaks_from(&sim.trace(), 0)
}
