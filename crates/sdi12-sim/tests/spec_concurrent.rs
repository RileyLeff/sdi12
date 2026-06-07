mod support;

use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{ServiceRequestReadiness, SimError, Simulation, Trace};

use support::assertions::{assert_recorder_command_bytes, count_endpoint_response_lines};
use support::sensors::NeverReadySensor;

#[test]
fn spec_4_4_7_concurrent_measurement_allows_other_sensor_traffic_without_service_request() {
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
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0C!");
    assert_recorder_command_bytes(&trace, b"1I!");
    assert_recorder_command_bytes(&trace, b"0D0!");
    assert_eq!(count_endpoint_response_lines(&trace, 1, b"0"), 0);
}

#[test]
fn spec_4_4_7_1_same_sensor_valid_command_aborts_active_concurrent_measurement() {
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
}

#[test]
fn spec_4_4_7_1_same_sensor_invalid_command_does_not_abort_active_concurrent_measurement() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+6.6"])
        .unwrap()
        .with_measurement_delay(1);
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut invalid_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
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
        let invalid = recorder.transparent_command(b"0Z!", &mut invalid_buf).await;
        assert!(matches!(invalid, Err(sdi12_recorder::Error::NoResponse)));
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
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

    assert_eq!(values.unwrap(), vec!["+6.6".to_owned()]);
}

#[test]
fn spec_4_4_7_additional_c9_and_cc9_collect_supported_data() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.9"])
        .unwrap();
    let mut plain_status_buf = heapless::Vec::<u8, 96>::new();
    let mut plain_data_buf = heapless::Vec::<u8, 96>::new();
    let mut crc_status_buf = heapless::Vec::<u8, 96>::new();
    let mut crc_data_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let report: Result<(Vec<String>, Vec<String>), SimError> = sim.run(async |recorder| {
        let plain = {
            let session = recorder
                .start_measurement_session(
                    address,
                    MeasurementKind::Concurrent {
                        index: 9,
                        crc: false,
                    },
                    &mut plain_status_buf,
                )
                .await?;
            let data = recorder
                .collect_ascii_from_session::<4, 4, 96>(&session, &mut plain_data_buf)
                .await?;
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect()
        };
        let crc = {
            let session = recorder
                .start_measurement_session(
                    address,
                    MeasurementKind::Concurrent {
                        index: 9,
                        crc: true,
                    },
                    &mut crc_status_buf,
                )
                .await?;
            let data = recorder
                .collect_ascii_from_session::<4, 4, 96>(&session, &mut crc_data_buf)
                .await?;
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect()
        };
        Ok::<_, SimError>((plain, crc))
    });

    let (plain, crc) = report.unwrap();
    assert_eq!(plain, vec!["+9.9".to_owned()]);
    assert_eq!(crc, plain);
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0C9!");
    assert_recorder_command_bytes(&trace, b"0CC9!");
    assert_eq!(count_endpoint_response_lines(&trace, 1, b"0"), 0);
}
