mod support;

use sdi12_bus::{
    BusEvent, Duration, FrameMode, INTER_CHARACTER_MAX, LineState, RECORDER_FLOWCHART_RETRY_WINDOW,
};
use sdi12_core::Address;
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{
    Fault, FaultPlan, SemanticBusEvent, SemanticFault, SemanticTraceEvent, SimError, Simulation,
    Trace,
};

use support::assertions::count_endpoint_byte_sequence;

#[test]
fn sub_byte_faults_exercise_shared_waveform_decoder() {
    let mut runs = [sdi12_waveform::TimedRun::EMPTY; 32];
    let mut encoder = sdi12_waveform::TimedRunEncoder::new(&mut runs);
    let raw_with_bad_parity = sdi12_core::pack_7e1_as_8n1(b'0').unwrap() ^ 0b1000_0000;
    sdi12_waveform::append_8n1_frame(&mut encoder, raw_with_bad_parity).unwrap();
    let parity_events = decode_waveform(encoder.as_slice(), FrameMode::Ascii7E1);
    assert_eq!(parity_events.as_slice(), &[BusEvent::ParityError]);

    let mut runs = [sdi12_waveform::TimedRun::EMPTY; 16];
    let mut encoder = sdi12_waveform::TimedRunEncoder::new(&mut runs);
    sdi12_waveform::append_bit(&mut encoder, false).unwrap();
    for _ in 0..8 {
        sdi12_waveform::append_bit(&mut encoder, false).unwrap();
    }
    sdi12_waveform::append_bit(&mut encoder, false).unwrap();
    let framing_events = decode_waveform(encoder.as_slice(), FrameMode::Binary8N1);
    assert_eq!(framing_events.as_slice(), &[BusEvent::FramingError]);

    let glitch_runs = [
        sdi12_waveform::TimedRun::new(LineState::Marking, Duration::from_millis(1)),
        sdi12_waveform::TimedRun::new(LineState::Spacing, Duration::from_micros(20)),
        sdi12_waveform::TimedRun::new(LineState::Marking, Duration::from_millis(90)),
    ];
    let mut decoder = sdi12_waveform::EdgeDecoder::<16>::new(FrameMode::Ascii7E1);
    decoder.set_glitch_filter(Duration::from_micros(25));
    let mut glitch_events = heapless::Vec::<BusEvent, 4>::new();
    for run in glitch_runs {
        decoder
            .feed_run(run.state, run.duration, |event| {
                glitch_events.push(event).map_err(|_| ())
            })
            .unwrap();
    }
    assert_eq!(
        glitch_events.as_slice(),
        &[BusEvent::Idle(Duration::from_millis(90))]
    );
}

fn decode_waveform(
    runs: &[sdi12_waveform::TimedRun],
    mode: FrameMode,
) -> heapless::Vec<BusEvent, 8> {
    let mut events = heapless::Vec::new();
    sdi12_waveform::EdgeDecoder::<32>::new(mode)
        .decode_runs(runs, |event| events.push(event).map_err(|_| ()))
        .unwrap();
    events
}

fn run_seeded_delay_fault_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::seeded_from(
            1,
            0x0005_D112,
            4,
            32,
            Fault::DelayByte { micros: 100 },
        ))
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

    let projection = sim.trace().semantic();
    assert!(
        projection.events.iter().any(|event| matches!(
            event,
            SemanticTraceEvent::Fault(1, _, SemanticFault::DelayByte(100))
        )),
        "seeded delay fault should fire in representative identify simulation\n{}",
        sim.trace().pretty()
    );
    projection
}

#[test]
fn seeded_fault_plan_is_stable_and_fires_in_representative_simulation() {
    let plan = FaultPlan::seeded_from(1, 0x0005_D112, 4, 32, Fault::DelayByte { micros: 100 });
    let ordinals: Vec<u64> = plan
        .scheduled()
        .iter()
        .map(|scheduled| scheduled.ordinal.unwrap())
        .collect();
    assert_eq!(ordinals, vec![2, 6, 10, 28]);

    let first = run_seeded_delay_fault_projection();
    let second = run_seeded_delay_fault_projection();
    assert_eq!(first, second);
}

#[test]
fn spec_7_2_no_response_fault_retries_without_stalling() {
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
    let trace = sim.trace();
    assert!(count_endpoint_byte_sequence(&trace, 0, b"0I!") >= 2);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ForceTimeout)
    )));
}

#[test]
fn spec_7_2_inter_character_timeout_retries_without_stalling() {
    let address = Address::zero();
    let delay = RECORDER_FLOWCHART_RETRY_WINDOW
        .as_micros()
        .saturating_add(INTER_CHARACTER_MAX.as_micros())
        .saturating_add(1);
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', Fault::DelayByte { micros: delay }))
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
    let trace = sim.trace();
    assert!(count_endpoint_byte_sequence(&trace, 0, b"0I!") >= 2);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::DelayByte(actual)) if *actual == delay
    )));
}

#[test]
fn spec_7_2_framing_fault_retries_through_real_recorder_path() {
    let address = Address::zero();
    let vendor = identify_with_single_lf_fault(Fault::FramingError);
    assert_eq!(vendor, "SDI12SIM");
    assert_identify_fault_event(
        Fault::FramingError,
        |event| {
            matches!(
                event,
                SemanticTraceEvent::Fault(1, _, SemanticFault::FramingError)
            )
        },
        address,
    );
}

#[test]
fn spec_7_2_bus_contention_fault_retries_through_real_recorder_path() {
    let address = Address::zero();
    let vendor = identify_with_single_lf_fault(Fault::BusContention);
    assert_eq!(vendor, "SDI12SIM");
    assert_identify_fault_event(
        Fault::BusContention,
        |event| {
            matches!(
                event,
                SemanticTraceEvent::Fault(1, _, SemanticFault::BusContention)
            )
        },
        address,
    );
    assert_identify_fault_event(
        Fault::BusContention,
        |event| {
            matches!(
                event,
                SemanticTraceEvent::Read(0, SemanticBusEvent::BusContention)
            )
        },
        address,
    );
}

#[test]
fn spec_7_2_terminal_no_response_surfaces_recorder_error_not_simulator_stall() {
    let requested = Address::zero();
    let other = Address::new(b'1').unwrap();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(other))
        .trace(Trace::in_memory())
        .build();

    let result: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(requested, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert!(matches!(result, Err(SimError::RecorderNoResponse)));
    assert!(count_endpoint_byte_sequence(&sim.trace(), 0, b"0I!") >= 2);
}

fn force_first_sensor_response_timeout_faults() -> FaultPlan {
    (3..=24).fold(FaultPlan::new(), |faults, ordinal| {
        faults.on_byte_from(1, ordinal, Fault::ForceTimeout)
    })
}

fn identify_with_single_lf_fault(fault: Fault) -> String {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', fault))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    vendor.unwrap()
}

fn assert_identify_fault_event(
    fault: Fault,
    matches_event: impl Fn(&SemanticTraceEvent) -> bool,
    address: Address,
) {
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', fault))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    assert!(
        sim.trace().semantic().events.iter().any(matches_event),
        "expected semantic fault/read event in trace\n{}",
        sim.trace().pretty()
    );
}
