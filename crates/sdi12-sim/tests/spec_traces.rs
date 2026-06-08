mod support;

#[cfg(feature = "serde")]
use sdi12_core::{Address, MeasurementKind};
#[cfg(feature = "serde")]
use sdi12_sim::scaffold::StaticSensor;
#[cfg(feature = "serde")]
use sdi12_sim::{Fault, FaultPlan, ServiceRequestReadiness, SimError, Simulation, Trace};

#[cfg(feature = "serde")]
use support::sensors::{
    ExtendedTextSensor, HighVolumeAsciiFragmentSensor, MixedBinaryTypeSensor, NeverReadySensor,
};

#[cfg(feature = "serde")]
type Scenario = (&'static str, fn() -> sdi12_sim::TraceProjection);

#[cfg(feature = "serde")]
const GOLDEN_SCENARIOS: &[Scenario] = &[
    (
        "identify_static.v2.json",
        support::traces::semantic_json_identify_projection,
    ),
    (
        "address_query_single.v2.json",
        address_query_single_projection,
    ),
    (
        "duplicate_address_query_contention.v2.json",
        duplicate_address_query_contention_projection,
    ),
    (
        "immediate_measurement_no_break.v2.json",
        immediate_measurement_no_break_projection,
    ),
    (
        "delayed_measurement_service_request.v2.json",
        delayed_measurement_service_request_projection,
    ),
    (
        "delayed_measurement_no_service_request.v2.json",
        delayed_measurement_no_service_request_projection,
    ),
    (
        "concurrent_poll_other_sensor.v2.json",
        concurrent_poll_other_sensor_projection,
    ),
    (
        "same_sensor_concurrent_abort.v2.json",
        same_sensor_concurrent_abort_projection,
    ),
    (
        "metadata_polling_invalid_parameter.v2.json",
        metadata_polling_invalid_parameter_projection,
    ),
    (
        "transparent_extended_text.v2.json",
        transparent_extended_text_projection,
    ),
    (
        "high_volume_ascii_fragmented.v2.json",
        high_volume_ascii_fragmented_projection,
    ),
    (
        "high_volume_binary_typed.v2.json",
        high_volume_binary_typed_projection,
    ),
    (
        "retry_crc_corruption.v2.json",
        retry_crc_corruption_projection,
    ),
    ("retry_no_response.v2.json", retry_no_response_projection),
    (
        "stalled_future_no_hang.v2.json",
        stalled_future_no_hang_projection,
    ),
];

#[cfg(feature = "serde")]
#[test]
fn golden_trace_projections_match_committed_fixtures() {
    for (fixture, build_projection) in GOLDEN_SCENARIOS {
        let projection = build_projection();
        assert_eq!(projection.format_version(), 2, "{fixture}");

        let actual = serde_json::to_string_pretty(&projection).unwrap();
        let expected = std::fs::read_to_string(golden_fixture_path(fixture)).unwrap();
        let expected = expected.trim_end();
        assert_eq!(actual, expected, "\nfixture: {fixture}\nactual:\n{actual}");
    }
}

#[cfg(feature = "serde")]
#[test]
fn corrupted_golden_projection_fails_closed() {
    let mut projection = support::traces::semantic_json_identify_projection();
    projection.format_version = projection.format_version().saturating_add(1);

    let actual = serde_json::to_string_pretty(&projection).unwrap();
    let expected = std::fs::read_to_string(golden_fixture_path("identify_static.v2.json")).unwrap();
    let expected = expected.trim_end();
    assert_ne!(actual, expected);
}

#[cfg(feature = "serde")]
#[test]
#[ignore = "bless golden fixtures intentionally with: cargo test -p sdi12-sim --all-features --test spec_traces -- --ignored --nocapture"]
fn bless_golden_trace_fixtures() {
    for (fixture, build_projection) in GOLDEN_SCENARIOS {
        let projection = build_projection();
        let json = serde_json::to_string_pretty(&projection).unwrap();
        if std::env::var_os("SDI12_SIM_BLESS_GOLDENS").is_some() {
            std::fs::write(golden_fixture_path(fixture), format!("{json}\n")).unwrap();
        } else {
            println!("== {fixture} ==\n{json}");
        }
    }
}

#[cfg(feature = "serde")]
fn golden_fixture_path(fixture: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(fixture)
}

#[cfg(feature = "serde")]
fn address_query_single_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 16>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let queried: Result<Address, SimError> =
        sim.run(async |recorder| Ok::<_, SimError>(recorder.query_address(&mut buf).await?));
    assert_eq!(queried.unwrap(), address);

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn duplicate_address_query_contention_projection() -> sdi12_sim::TraceProjection {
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

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn immediate_measurement_no_break_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23", "-4"])
        .unwrap();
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
    assert_eq!(values.unwrap(), vec!["+1.23".to_owned(), "-4".to_owned()]);

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn delayed_measurement_service_request_projection() -> sdi12_sim::TraceProjection {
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

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn delayed_measurement_no_service_request_projection() -> sdi12_sim::TraceProjection {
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

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn concurrent_poll_other_sensor_projection() -> sdi12_sim::TraceProjection {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let sensor = StaticSensor::minimal(zero)
        .with_ascii_values(["+2.5"])
        .unwrap()
        .with_measurement_delay(1);
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut ident_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .sensor(StaticSensor::minimal(one))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(String, Vec<String>), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(
                zero,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut status_buf,
            )
            .await?;
        let identification = recorder.identify(one, &mut ident_buf).await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        let data = recorder
            .collect_ascii_from_session::<4, 4, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>((
            identification.vendor.to_owned(),
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        ))
    });
    assert_eq!(
        report.unwrap(),
        ("SDI12SIM".to_owned(), vec!["+2.5".to_owned()])
    );

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn metadata_polling_invalid_parameter_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(support::sensors::ContinuousMetadataSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let count: Result<u16, SimError> = sim.run(async |recorder| {
        let count = recorder
            .poll_metadata_parameters::<4, 128, _>(
                address,
                MeasurementKind::Continuous {
                    index: 0,
                    crc: false,
                },
                &mut buf,
                |_parameter, _response| {},
            )
            .await?;
        Ok::<_, SimError>(count)
    });
    assert_eq!(count.unwrap(), 2);

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn same_sensor_concurrent_abort_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor_with_service_request_readiness(
            NeverReadySensor::new(address),
            ServiceRequestReadiness::Disabled,
        )
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(
                address,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut status_buf,
            )
            .await?;
        recorder.acknowledge(address).await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        recorder
            .collect_ascii_from_session::<4, 4, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>(())
    });
    assert!(matches!(result, Err(SimError::RecorderMeasurementAborted)));

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn transparent_extended_text_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 160>::new();
    let mut sim = Simulation::builder()
        .sensor(ExtendedTextSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let lines: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let response = recorder
            .transparent_extended_text::<4, 160>(b"0XHELP!", &mut buf)
            .await?;
        Ok::<_, SimError>(
            response
                .lines
                .iter()
                .map(|line| (*line).to_owned())
                .collect(),
        )
    });
    assert_eq!(
        lines.unwrap(),
        vec![
            "first line".to_owned(),
            "second line".to_owned(),
            "third and final line".to_owned(),
        ]
    );

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn high_volume_ascii_fragmented_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeAsciiFragmentSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 1, 128>(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });
    assert_eq!(
        values.unwrap(),
        vec![
            "+1.0".to_owned(),
            "+2.0".to_owned(),
            "+3.0".to_owned(),
            "+4.0".to_owned(),
        ]
    );

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn high_volume_binary_typed_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(MixedBinaryTypeSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let packets: Result<u16, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_binary::<10, 1, 128>(address, &mut buf)
            .await?;
        Ok::<_, SimError>(data.packets)
    });
    assert_eq!(packets.unwrap(), 10);

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn retry_crc_corruption_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .faults(FaultPlan::new().on_byte_value_from(1, b'+', Fault::ReplaceByte { byte: b'-' }))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: true,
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

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn stalled_future_no_hang_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> =
        sim.run(async |_recorder| std::future::pending::<Result<(), SimError>>().await);
    assert_eq!(result, Err(SimError::Stalled));

    sim.trace().semantic()
}

#[cfg(feature = "serde")]
fn retry_no_response_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults((3..=24).fold(FaultPlan::new(), |faults, ordinal| {
            faults.on_byte_from(1, ordinal, Fault::ForceTimeout)
        }))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    assert_eq!(vendor.unwrap(), "SDI12SIM");

    sim.trace().semantic()
}
