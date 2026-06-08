use sdi12_adapter_embassy_stm32::{Role, Stm32Profile, VALIDATION_STEPS};
#[cfg(feature = "evidence")]
use sdi12_bringup::evidence::{
    BringupEvidence, Counterpart, EvidenceField, RecorderHilCase, SensorHilCase,
};
use sdi12_bringup::{BringupDemoSensor, RecorderSmokeOptions};
use sdi12_core::Address;

fn main() {
    let address = Address::zero();
    let recorder_profile = Stm32Profile::nucleo_h7s3l8_recorder("USART1", "PA9", "TIM2");
    let sensor_profile = Stm32Profile::nucleo_h7s3l8_sensor("USART1", "PA9", "TIM2");
    let recorder_smoke = RecorderSmokeOptions::standard(address);
    let demo_sensor = BringupDemoSensor::new(address);

    assert_eq!(recorder_profile.role, Role::Recorder);
    assert_eq!(sensor_profile.role, Role::Sensor);
    assert_eq!(recorder_smoke.address, address);
    assert!(VALIDATION_STEPS.iter().any(|step| step.contains("USART")));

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
        let mut missing = heapless::Vec::<EvidenceField, 32>::new();

        let missing_count =
            recorder_case.missing_required_evidence_fields(&recorder_evidence, &mut missing);

        assert!(missing_count > 0);
        assert!(missing.contains(&EvidenceField::Counterpart));
        assert!(missing.contains(&EvidenceField::GitCommit));
        assert!(missing.contains(&EvidenceField::DataLineMarkingVoltage));
        assert!(missing.contains(&EvidenceField::DataLineSpacingVoltage));

        let sensor_evidence = BringupEvidence::new(sensor_hardware);
        missing.clear();
        let sensor_missing_count =
            sensor_case.missing_required_evidence_fields(&sensor_evidence, &mut missing);

        assert!(sensor_missing_count > 0);
        assert!(missing.contains(&EvidenceField::DetectedBreakTiming));
        assert!(missing.contains(&EvidenceField::DetectedIdleTiming));
        assert!(missing.contains(&EvidenceField::ResponseStartLatency));
    }

    let _ = (demo_sensor, recorder_profile, sensor_profile);
}
