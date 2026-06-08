use sdi12_adapter_embassy_stm32::{Role, Stm32Profile, VALIDATION_STEPS};
#[cfg(feature = "evidence")]
use sdi12_bringup::evidence::{
    BringupEvidence, Counterpart, EvidenceField, RecorderHilCase, SensorHilCase,
};
use sdi12_bringup::{
    BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, BringupDemoSensor,
    RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeOptions,
};
use sdi12_core::Address;

fn main() {
    let address = Address::zero();
    let recorder_profile = Stm32Profile::nucleo_h7s3l8_recorder("USART1", "PA9", "TIM2");
    let sensor_profile = Stm32Profile::nucleo_h7s3l8_sensor("USART1", "PA9", "TIM2");
    let recorder_smoke = RecorderSmokeOptions::standard(address);
    let demo_sensor = BringupDemoSensor::new(address);
    let mut demo_command_sequence =
        heapless::String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

    demo_sensor
        .write_command_sequence(&mut demo_command_sequence)
        .unwrap();

    assert_eq!(recorder_profile.role, Role::Recorder);
    assert_eq!(sensor_profile.role, Role::Sensor);
    assert_eq!(recorder_smoke.address, address);
    assert!(VALIDATION_STEPS.iter().any(|step| step.contains("USART")));
    assert!(demo_command_sequence.as_str().contains("0HB!"));

    #[cfg(feature = "evidence")]
    {
        let recorder_hardware = recorder_profile.evidence_profile(
            "nucleo h7s3l8 recorder smoke",
            "bench interface rev A",
            Counterpart::Unknown,
        );
        let sensor_hardware = sensor_profile.evidence_profile(
            "nucleo h7s3l8 sensor smoke",
            "bench interface rev A",
            Counterpart::Unknown,
        );
        let recorder_case = RecorderHilCase::new(recorder_hardware, recorder_smoke);
        let sensor_case = SensorHilCase::new(sensor_hardware);
        let recorder_evidence = BringupEvidence::new(recorder_hardware);
        let mut recorder_command_sequence =
            heapless::String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut sensor_command_sequence =
            heapless::String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut missing = heapless::Vec::<EvidenceField, 32>::new();

        recorder_case
            .write_command_sequence(&mut recorder_command_sequence)
            .unwrap();
        sensor_case
            .write_demo_command_sequence(address, &mut sensor_command_sequence)
            .unwrap();
        assert!(recorder_command_sequence.as_str().contains("0R0!"));
        assert_eq!(
            sensor_command_sequence.as_str(),
            demo_command_sequence.as_str()
        );

        let missing_count =
            recorder_case.missing_required_evidence_fields(&recorder_evidence, &mut missing);

        assert!(missing_count > 0);
        assert!(missing.contains(&EvidenceField::Counterpart));
        assert!(missing.contains(&EvidenceField::GitCommit));
        assert!(missing.contains(&EvidenceField::DataLineMarkingVoltage));
        assert!(missing.contains(&EvidenceField::DataLineSpacingVoltage));

        let sensor_evidence = BringupEvidence::new(sensor_hardware);
        missing.clear();
        let sensor_missing_count = sensor_case.missing_required_demo_sensor_evidence_fields(
            address,
            &sensor_evidence,
            &mut missing,
        );

        assert!(sensor_missing_count > 0);
        assert!(missing.contains(&EvidenceField::CommandSequence));
        assert!(missing.contains(&EvidenceField::DetectedBreakTiming));
        assert!(missing.contains(&EvidenceField::DetectedIdleTiming));
        assert!(missing.contains(&EvidenceField::ResponseStartLatency));
    }

    let _ = (demo_sensor, recorder_profile, sensor_profile);
}
