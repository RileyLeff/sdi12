mod support;

use sdi12_bus::{FrameMode, INTER_CHARACTER_RECEIVE_MAX};
use sdi12_core::{Address, BinaryDataType, BinaryValue, MeasurementKind, ValuesFieldLimit};
use sdi12_sim::scaffold::{HighVolumeSensor, StaticSensor};
use sdi12_sim::{
    Fault, FaultPlan, SemanticFault, SemanticFrameMode, SemanticTraceEvent,
    ServiceRequestReadiness, SimError, Simulation, Trace,
};

use support::assertions::{
    assert_endpoint_bytes_absent, assert_endpoint_completed_byte_with_mode,
    assert_recorder_command_bytes, assert_recorder_command_bytes_with_mode,
    assert_sensor_command_response_crc, count_endpoint_byte_sequence,
    count_endpoint_response_lines,
};
use support::sensors::{
    HighVolumeAsciiBoundarySensor, HighVolumeAsciiFragmentSensor, MaxBinaryPayloadSensor,
    MixedBinaryTypeSensor, NeverReadySensor,
};
use support::traces::assert_recorder_break_between_command_starts;

#[test]
fn spec_5_1_high_volume_ascii_fragments_use_unpadded_d_indices_and_crc() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeAsciiFragmentSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let collected: Result<(u16, Vec<String>), SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 1, 128>(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .await?;
        Ok::<_, SimError>((
            data.fragments,
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        ))
    });

    assert_eq!(
        collected.unwrap(),
        (
            4,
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
    assert_recorder_command_bytes(&trace, b"0D0!");
    assert_recorder_command_bytes(&trace, b"0D1!");
    assert_recorder_command_bytes(&trace, b"0D2!");
    assert_recorder_command_bytes(&trace, b"0D3!");
    assert_recorder_break_between_command_starts(&trace, b"0D0!", b"0D1!");
    assert_endpoint_bytes_absent(&trace, 0, b"0D00");
    assert_eq!(count_endpoint_response_lines(&trace, 1, b"0"), 0);
    for prefix in [b"0+1.0", b"0+2.0", b"0+3.0", b"0+4.0"] {
        assert_sensor_command_response_crc(&trace, 1, prefix);
    }
}

#[test]
fn spec_5_1_high_volume_ascii_d998_and_d999_are_unpadded_boundary_requests() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeAsciiBoundarySensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(Vec<String>, usize, bool), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut buf)
            .await?;
        let data = recorder
            .read_data_fragment::<1, 128>(address, 998, true, ValuesFieldLimit::Large, &mut buf)
            .await?;
        let values = data
            .values
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect();
        let empty = recorder
            .read_data_fragment::<1, 128>(address, 999, true, ValuesFieldLimit::Large, &mut buf)
            .await?;
        Ok::<_, SimError>((values, empty.values.len(), empty.crc.is_some()))
    });

    assert_eq!(report.unwrap(), (vec!["+998".to_owned()], 0, true));
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0D998!");
    assert_recorder_command_bytes(&trace, b"0D999!");
    assert_endpoint_bytes_absent(&trace, 0, b"0D099");
}

#[test]
fn spec_5_1_unsupported_high_volume_ascii_zero_count_does_not_request_data() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let collected: Result<(usize, u16), SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 1, 96>(address, MeasurementKind::HighVolumeAscii, &mut buf)
            .await?;
        Ok::<_, SimError>((data.values.len(), data.fragments))
    });

    assert_eq!(collected.unwrap(), (0, 0));
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0HA!");
    assert_endpoint_bytes_absent(&trace, 0, b"0D0!");
}

#[test]
fn spec_5_3_high_volume_ascii_allows_other_sensor_traffic_without_service_request() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut ident_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeAsciiFragmentSensor::delayed(zero, 1))
        .sensor(StaticSensor::minimal(one))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(String, Vec<String>), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(zero, MeasurementKind::HighVolumeAscii, &mut status_buf)
            .await?;
        let identification = recorder.identify(one, &mut ident_buf).await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        let data = recorder
            .collect_ascii_from_session::<4, 1, 128>(&session, &mut data_buf)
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
        (
            "SDI12SIM".to_owned(),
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
    assert_recorder_command_bytes(&trace, b"1I!");
    assert_recorder_command_bytes(&trace, b"0D0!");
    assert_eq!(count_endpoint_response_lines(&trace, 1, b"0"), 0);
}

#[test]
fn spec_5_3_high_volume_ascii_same_sensor_valid_command_aborts_pending_work() {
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
            .start_measurement_session(address, MeasurementKind::HighVolumeAscii, &mut status_buf)
            .await?;
        recorder.acknowledge(address).await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        recorder
            .collect_ascii_from_session::<4, 1, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::RecorderMeasurementAborted)));
}

#[test]
fn spec_5_3_high_volume_ready_ascii_data_survives_same_sensor_non_data_command() {
    let address = Address::zero();
    let mut status_buf = heapless::Vec::<u8, 96>::new();
    let mut data_buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeAsciiFragmentSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let session = recorder
            .start_measurement_session(address, MeasurementKind::HighVolumeAscii, &mut status_buf)
            .await?;
        recorder.acknowledge(address).await?;
        let data = recorder
            .collect_ascii_from_session::<4, 1, 128>(&session, &mut data_buf)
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
            "+4.0".to_owned()
        ]
    );
}

#[test]
fn spec_5_2_high_volume_binary_switches_to_8n1_and_decodes_all_supported_types() {
    let address = Address::zero();
    let mut binary_buf = heapless::Vec::<u8, 128>::new();
    let mut ident_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(MixedBinaryTypeSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(u16, Option<BinaryDataType>, Vec<BinaryValue>, String), SimError> = sim
        .run(async |recorder| {
            let data = recorder
                .collect_binary::<10, 1, 128>(address, &mut binary_buf)
                .await?;
            let identification = recorder.identify(address, &mut ident_buf).await?;
            Ok::<_, SimError>((
                data.packets,
                data.data_type,
                data.values.into_iter().collect(),
                identification.vendor.to_owned(),
            ))
        });

    let (packets, data_type, values, vendor) = report.unwrap();
    assert_eq!(packets, 10);
    assert_eq!(data_type, None);
    assert_eq!(
        values,
        vec![
            BinaryValue::I8(-2),
            BinaryValue::U8(250),
            BinaryValue::I16(-300),
            BinaryValue::U16(65000),
            BinaryValue::I32(-70_000),
            BinaryValue::U32(70_000),
            BinaryValue::I64(-5_000_000_000),
            BinaryValue::U64(5_000_000_000),
            BinaryValue::F32(1.25),
            BinaryValue::F64(-2.5),
        ]
    );
    assert_eq!(vendor, "HVBINARY");

    let trace = sim.trace();
    assert_recorder_command_bytes_with_mode(&trace, b"0HB!", FrameMode::Ascii7E1);
    assert_recorder_command_bytes_with_mode(&trace, b"0DB0!", FrameMode::Ascii7E1);
    assert_recorder_command_bytes_with_mode(&trace, b"0DB1!", FrameMode::Ascii7E1);
    assert_recorder_command_bytes_with_mode(&trace, b"0I!", FrameMode::Ascii7E1);
    assert_recorder_break_between_command_starts(&trace, b"0DB0!", b"0DB1!");
    assert_endpoint_completed_byte_with_mode(&trace, 1, FrameMode::Binary8N1);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Mode(0, SemanticFrameMode::Binary8N1)
    )));
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Mode(1, SemanticFrameMode::Binary8N1)
    )));
}

#[test]
fn receive_boundary_preserves_7e1_command_and_8n1_binary_response_modes() {
    let address = Address::zero();
    let mut binary_buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(MixedBinaryTypeSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(), SimError> = sim.run(async |recorder| {
        let _data = recorder
            .collect_binary::<10, 1, 128>(address, &mut binary_buf)
            .await?;
        Ok::<_, SimError>(())
    });

    report.unwrap();
    let trace = sim.trace();
    assert_recorder_command_bytes_with_mode(&trace, b"0HB!", FrameMode::Ascii7E1);
    assert_recorder_command_bytes_with_mode(&trace, b"0DB0!", FrameMode::Ascii7E1);
    assert_endpoint_completed_byte_with_mode(&trace, 1, FrameMode::Binary8N1);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Mode(0, SemanticFrameMode::Binary8N1)
    )));
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Mode(1, SemanticFrameMode::Binary8N1)
    )));
}

#[test]
fn spec_5_2_high_volume_binary_max_payload_collects_1000_byte_packet() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 1024>::new();
    let mut sim = Simulation::builder()
        .sensor(MaxBinaryPayloadSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(u16, Option<BinaryDataType>, usize, BinaryValue, BinaryValue), SimError> =
        sim.run(async |recorder| {
            let data = recorder
                .collect_binary::<500, 500, 1024>(address, &mut buf)
                .await?;
            Ok::<_, SimError>((
                data.packets,
                data.data_type,
                data.values.len(),
                data.values[0].clone(),
                data.values[499].clone(),
            ))
        });

    assert_eq!(
        report.unwrap(),
        (
            1,
            Some(BinaryDataType::I16),
            500,
            BinaryValue::I16(0),
            BinaryValue::I16(499)
        )
    );
    assert_recorder_command_bytes(&sim.trace(), b"0DB0!");
}

#[test]
fn spec_5_2_high_volume_binary_invalid_db999_returns_empty_invalid_packet() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(MixedBinaryTypeSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let packet: Result<(u16, BinaryDataType, usize), SimError> = sim.run(async |recorder| {
        let mut session = recorder
            .start_measurement_session(address, MeasurementKind::HighVolumeBinary, &mut buf)
            .await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut buf)
            .await?;
        let packet = recorder.read_binary_packet(address, 999, &mut buf).await?;
        Ok::<_, SimError>((packet.packet_size, packet.data_type, packet.payload.len()))
    });

    assert_eq!(packet.unwrap(), (0, BinaryDataType::InvalidRequest, 0));
    let trace = sim.trace();
    assert_recorder_command_bytes_with_mode(&trace, b"0DB999!", FrameMode::Ascii7E1);
    assert_endpoint_completed_byte_with_mode(&trace, 1, FrameMode::Binary8N1);
}

#[test]
fn spec_5_2_unsupported_high_volume_binary_zero_count_does_not_request_db_data() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let collected: Result<(usize, u16, Option<BinaryDataType>), SimError> =
        sim.run(async |recorder| {
            let data = recorder
                .collect_binary::<4, 1, 96>(address, &mut buf)
                .await?;
            Ok::<_, SimError>((data.values.len(), data.packets, data.data_type))
        });

    assert_eq!(collected.unwrap(), (0, 0, None));
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0HB!");
    assert_endpoint_bytes_absent(&trace, 0, b"0DB0!");
}

#[test]
fn spec_5_2_high_volume_binary_retries_wrong_address_packet() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeSensor::new(address))
        .faults(FaultPlan::new().on_frame_mode_from(
            1,
            FrameMode::Binary8N1,
            Fault::ReplaceByte { byte: b'1' },
        ))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<BinaryValue>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_binary::<8, 8, 128>(address, &mut buf)
            .await?;
        Ok::<_, SimError>(data.values.into_iter().collect())
    });

    assert_eq!(
        values.unwrap(),
        vec![
            BinaryValue::I16(-1),
            BinaryValue::I16(1),
            BinaryValue::I16(2),
            BinaryValue::I16(3)
        ]
    );
    let trace = sim.trace();
    assert!(count_endpoint_byte_sequence(&trace, 0, b"0DB0!") >= 2);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ReplaceByte(b'1'))
    )));
}

#[test]
fn spec_5_2_high_volume_binary_retries_crc_corrupted_packet() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeSensor::new(address))
        .faults(FaultPlan::new().on_byte_value_from(1, 0xff, Fault::ReplaceByte { byte: 0x00 }))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<BinaryValue>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_binary::<8, 8, 128>(address, &mut buf)
            .await?;
        Ok::<_, SimError>(data.values.into_iter().collect())
    });

    assert_eq!(
        values.unwrap(),
        vec![
            BinaryValue::I16(-1),
            BinaryValue::I16(1),
            BinaryValue::I16(2),
            BinaryValue::I16(3)
        ]
    );
    let trace = sim.trace();
    assert!(count_endpoint_byte_sequence(&trace, 0, b"0DB0!") >= 2);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ReplaceByte(0x00))
    )));
}

#[test]
fn spec_5_2_high_volume_binary_retries_parity_and_framing_faults() {
    let (parity_values, parity_trace) = collect_high_volume_binary_with_faults(
        FaultPlan::new().on_frame_mode_from(1, FrameMode::Binary8N1, Fault::ParityError),
    );
    assert_eq!(parity_values, expected_high_volume_binary_values());
    assert!(count_endpoint_byte_sequence(&parity_trace, 0, b"0DB0!") >= 2);
    assert!(parity_trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ParityError)
    )));

    let (framing_values, framing_trace) = collect_high_volume_binary_with_faults(
        FaultPlan::new().on_frame_mode_from(1, FrameMode::Binary8N1, Fault::FramingError),
    );
    assert_eq!(framing_values, expected_high_volume_binary_values());
    assert!(count_endpoint_byte_sequence(&framing_trace, 0, b"0DB0!") >= 2);
    assert!(framing_trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::FramingError)
    )));
}

#[test]
fn spec_5_2_high_volume_binary_retries_oversized_header_corruption() {
    const FIRST_DB0_PACKET_SIZE_HIGH_ORDINAL: u64 = 18;
    let (values, trace) = collect_high_volume_binary_with_faults(FaultPlan::new().on_byte_from(
        1,
        FIRST_DB0_PACKET_SIZE_HIGH_ORDINAL,
        Fault::ReplaceByte { byte: 0x04 },
    ));

    assert_eq!(values, expected_high_volume_binary_values());
    assert!(count_endpoint_byte_sequence(&trace, 0, b"0DB0!") >= 2);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(
            1,
            FIRST_DB0_PACKET_SIZE_HIGH_ORDINAL,
            SemanticFault::ReplaceByte(0x04)
        )
    )));
}

#[test]
fn spec_5_2_high_volume_binary_retries_misaligned_payload_byte() {
    let delay = INTER_CHARACTER_RECEIVE_MAX.as_micros() + 1;
    let (values, trace) = collect_high_volume_binary_with_faults(
        FaultPlan::new().on_byte_value_from(1, 0x02, Fault::DelayByte { micros: delay }),
    );

    assert_eq!(values, expected_high_volume_binary_values());
    assert!(count_endpoint_byte_sequence(&trace, 0, b"0DB0!") >= 2);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::DelayByte(actual)) if *actual == delay
    )));
}

#[test]
fn spec_5_3_high_volume_binary_same_sensor_valid_command_aborts_pending_work() {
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
            .start_measurement_session(address, MeasurementKind::HighVolumeBinary, &mut status_buf)
            .await?;
        recorder.acknowledge(address).await?;
        recorder
            .wait_for_measurement_ready(&mut session, &mut status_buf)
            .await?;
        recorder
            .collect_binary_from_session::<4, 1, 96>(&session, &mut data_buf)
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::RecorderMeasurementAborted)));
}

fn collect_high_volume_binary_with_faults(faults: FaultPlan) -> (Vec<BinaryValue>, Trace) {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(HighVolumeSensor::new(address))
        .faults(faults)
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<BinaryValue>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_binary::<8, 8, 128>(address, &mut buf)
            .await?;
        Ok::<_, SimError>(data.values.into_iter().collect())
    });

    (values.unwrap(), sim.trace())
}

fn expected_high_volume_binary_values() -> Vec<BinaryValue> {
    vec![
        BinaryValue::I16(-1),
        BinaryValue::I16(1),
        BinaryValue::I16(2),
        BinaryValue::I16(3),
    ]
}
