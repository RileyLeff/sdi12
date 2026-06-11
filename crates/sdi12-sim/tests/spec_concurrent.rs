mod support;

use sdi12_core::{Address, BinaryValue, MeasurementKind};
use sdi12_sim::scaffold::{HighVolumeSensor, StaticSensor};
use sdi12_sim::{ServiceRequestReadiness, SimError, Simulation, Trace};

use support::assertions::{assert_recorder_command_bytes, count_endpoint_response_lines};
use support::sensors::{HighVolumeAsciiFragmentSensor, IndexedContinuousSensor, NeverReadySensor};

type CrossFamilyReport = (Vec<String>, Vec<BinaryValue>, Vec<String>);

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
fn spec_4_4_7_multi_sensor_concurrent_sweep_keeps_sessions_isolated() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let two = Address::new(b'2').unwrap();
    let zero_sensor = StaticSensor::minimal(zero)
        .with_ascii_values(["+0.1"])
        .unwrap()
        .with_measurement_delay(1);
    let one_sensor = StaticSensor::minimal(one)
        .with_ascii_values(["+1.2"])
        .unwrap()
        .with_measurement_delay(1);
    let mut zero_status = heapless::Vec::<u8, 96>::new();
    let mut zero_data = heapless::Vec::<u8, 96>::new();
    let mut one_status = heapless::Vec::<u8, 96>::new();
    let mut one_data = heapless::Vec::<u8, 96>::new();
    let mut ident_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(zero_sensor)
        .sensor(one_sensor)
        .sensor(StaticSensor::minimal(two))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(String, Vec<String>, Vec<String>), SimError> = sim.run(async |recorder| {
        let mut zero_session = recorder
            .start_measurement_session(
                zero,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: false,
                },
                &mut zero_status,
            )
            .await?;
        let mut one_session = recorder
            .start_measurement_session(
                one,
                MeasurementKind::Concurrent {
                    index: 0,
                    crc: true,
                },
                &mut one_status,
            )
            .await?;
        let identification = recorder.identify(two, &mut ident_buf).await?;

        recorder
            .wait_for_measurement_ready(&mut zero_session, &mut zero_status)
            .await?;
        recorder
            .wait_for_measurement_ready(&mut one_session, &mut one_status)
            .await?;
        let zero_values = recorder
            .collect_ascii_from_session::<4, 4, 96>(&zero_session, &mut zero_data)
            .await?
            .values
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect();
        let one_values = recorder
            .collect_ascii_from_session::<4, 4, 96>(&one_session, &mut one_data)
            .await?
            .values
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect();
        Ok::<_, SimError>((identification.vendor.to_owned(), zero_values, one_values))
    });

    assert_eq!(
        report.unwrap(),
        (
            "SDI12SIM".to_owned(),
            vec!["+0.1".to_owned()],
            vec!["+1.2".to_owned()]
        )
    );
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0C!");
    assert_recorder_command_bytes(&trace, b"1CC!");
    assert_recorder_command_bytes(&trace, b"2I!");
    assert_recorder_command_bytes(&trace, b"0D0!");
    assert_recorder_command_bytes(&trace, b"1D0!");
    assert_eq!(count_endpoint_response_lines(&trace, 1, b"0"), 0);
    assert_eq!(count_endpoint_response_lines(&trace, 2, b"1"), 0);
}

#[test]
fn spec_4_4_7_cross_family_scheduler_stress_keeps_pending_high_volume_isolated() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let two = Address::new(b'2').unwrap();
    let mut hv_status = heapless::Vec::<u8, 96>::new();
    let mut hv_data = heapless::Vec::<u8, 128>::new();
    let mut continuous_buf = heapless::Vec::<u8, 96>::new();
    let mut binary_buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeAsciiFragmentSensor::delayed(zero, 1))
        .sensor(IndexedContinuousSensor::new(one))
        .sensor(HighVolumeSensor::new(two))
        .trace(Trace::in_memory())
        .build();

    let report: Result<CrossFamilyReport, SimError> = sim.run(async |recorder| {
        let mut hv_session = recorder
            .start_measurement_session(zero, MeasurementKind::HighVolumeAscii, &mut hv_status)
            .await?;
        let continuous = recorder
            .continuous::<4, 96>(one, 5, false, &mut continuous_buf)
            .await?
            .values
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect();
        let binary = recorder
            .collect_binary::<8, 8, 128>(two, &mut binary_buf)
            .await?
            .values
            .into_iter()
            .collect();
        recorder
            .wait_for_measurement_ready(&mut hv_session, &mut hv_status)
            .await?;
        let high_volume = recorder
            .collect_ascii_from_session::<4, 1, 128>(&hv_session, &mut hv_data)
            .await?
            .values
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect();
        Ok::<_, SimError>((continuous, binary, high_volume))
    });

    assert_eq!(
        report.unwrap(),
        (
            vec!["+5.5".to_owned()],
            vec![
                BinaryValue::I16(-1),
                BinaryValue::I16(1),
                BinaryValue::I16(2),
                BinaryValue::I16(3)
            ],
            vec![
                "+1.0".to_owned(),
                "+2.0".to_owned(),
                "+3.0".to_owned(),
                "+4.0".to_owned()
            ]
        )
    );
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0HA!");
    assert_recorder_command_bytes(&trace, b"1R5!");
    assert_recorder_command_bytes(&trace, b"2HB!");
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
        assert!(matches!(
            invalid,
            Err(sdi12_recorder::Error::RetryExhausted {
                last: sdi12_recorder::RetryCause::ResponseStartTimeout,
                ..
            })
        ));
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
