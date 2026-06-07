mod support;

use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::{SimError, Simulation, Trace};

use support::assertions::assert_recorder_command_bytes;
use support::sensors::{ContinuousMetadataSensor, FamilyMetadataSensor};

#[test]
fn spec_6_2_3_continuous_metadata_polling_uses_ir_commands_until_invalid() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut seen = heapless::Vec::<(u16, String, String), 4>::new();
    let mut sim = Simulation::builder()
        .sensor(ContinuousMetadataSensor::new(address))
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
                |parameter, response| {
                    seen.push((
                        parameter,
                        response.fields[0].to_owned(),
                        response.fields[1].to_owned(),
                    ))
                    .unwrap();
                },
            )
            .await?;
        Ok::<_, SimError>(count)
    });

    assert_eq!(count.unwrap(), 2);
    assert_eq!(
        seen.as_slice(),
        &[
            (1, "TA".to_owned(), "C".to_owned()),
            (2, "RH".to_owned(), "%".to_owned())
        ]
    );
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0IR0_001!");
    assert_recorder_command_bytes(&trace, b"0IR0_002!");
    assert_recorder_command_bytes(&trace, b"0IR0_003!");
}

#[test]
fn spec_6_2_3_continuous_crc_metadata_returns_crc_for_valid_and_invalid_parameters() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(ContinuousMetadataSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(Option<u16>, Option<u16>, usize), SimError> = sim.run(async |recorder| {
        let (valid_crc, valid_fields) = {
            let valid = recorder
                .metadata_parameter::<4, 128>(
                    address,
                    MeasurementKind::Continuous {
                        index: 0,
                        crc: true,
                    },
                    1,
                    &mut buf,
                )
                .await?;
            (valid.crc, valid.fields.len())
        };
        let invalid_crc = {
            let invalid = recorder
                .metadata_parameter::<4, 128>(
                    address,
                    MeasurementKind::Continuous {
                        index: 0,
                        crc: true,
                    },
                    99,
                    &mut buf,
                )
                .await?;
            invalid.crc
        };
        Ok::<_, SimError>((valid_crc, invalid_crc, valid_fields))
    });

    let (valid_crc, invalid_crc, valid_fields) = report.unwrap();
    assert!(valid_crc.is_some());
    assert!(invalid_crc.is_some());
    assert_eq!(valid_fields, 3);
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0IRC0_001!");
    assert_recorder_command_bytes(&trace, b"0IRC0_099!");
}

#[test]
fn spec_6_2_3_metadata_parameter_commands_cover_measurement_families_and_crc_variants() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 128>::new();
    let mut sim = Simulation::builder()
        .sensor(FamilyMetadataSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<Vec<(String, bool)>, SimError> = sim.run(async |recorder| {
        let mut seen = Vec::new();
        for kind in [
            MeasurementKind::Measurement {
                index: 0,
                crc: false,
            },
            MeasurementKind::Measurement {
                index: 9,
                crc: true,
            },
            MeasurementKind::Verification,
            MeasurementKind::Concurrent {
                index: 9,
                crc: true,
            },
            MeasurementKind::Continuous {
                index: 9,
                crc: true,
            },
            MeasurementKind::HighVolumeAscii,
            MeasurementKind::HighVolumeBinary,
        ] {
            let response = recorder
                .metadata_parameter::<4, 128>(address, kind, 1, &mut buf)
                .await?;
            seen.push((response.fields[0].to_owned(), response.crc.is_some()));
        }
        Ok::<_, SimError>(seen)
    });

    assert_eq!(
        report.unwrap(),
        vec![
            ("M".to_owned(), false),
            ("M".to_owned(), true),
            ("V".to_owned(), false),
            ("C".to_owned(), true),
            ("R".to_owned(), true),
            ("HA".to_owned(), true),
            ("HB".to_owned(), true),
        ]
    );
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0IM_001!");
    assert_recorder_command_bytes(&trace, b"0IMC9_001!");
    assert_recorder_command_bytes(&trace, b"0IV_001!");
    assert_recorder_command_bytes(&trace, b"0ICC9_001!");
    assert_recorder_command_bytes(&trace, b"0IRC9_001!");
    assert_recorder_command_bytes(&trace, b"0IHA_001!");
    assert_recorder_command_bytes(&trace, b"0IHB_001!");
}
