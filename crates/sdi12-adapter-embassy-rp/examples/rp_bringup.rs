#[cfg(feature = "pio-programs")]
use sdi12_adapter_embassy_rp::pio_programs::{PioProgramAllocation, PioTimingPlan};
use sdi12_adapter_embassy_rp::{Role, RpBoard, RpPioProfile, VALIDATION_STEPS};
#[cfg(feature = "evidence")]
use sdi12_bringup::RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY;
#[cfg(feature = "evidence")]
use sdi12_bringup::evidence::{
    BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, TimingLimitIssue,
    write_evidence_report,
};
use sdi12_bringup::{
    BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, BringupDemoSensor, RecorderSmokeOptions,
};
use sdi12_core::Address;

fn main() {
    let address = Address::zero();
    let recorder_profile = RpPioProfile::recorder(RpBoard::Pico, 16);
    let sensor_profile = RpPioProfile::sensor(RpBoard::Pico, 16);
    let recorder_smoke = RecorderSmokeOptions::full(address);
    let demo_sensor = BringupDemoSensor::new(address);
    let mut demo_command_sequence =
        heapless::String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

    demo_sensor
        .write_command_sequence(&mut demo_command_sequence)
        .unwrap();

    assert_eq!(recorder_profile.role, Role::Recorder);
    assert_eq!(sensor_profile.role, Role::Sensor);
    assert_eq!(recorder_smoke.address, address);
    assert!(VALIDATION_STEPS.iter().any(|step| step.contains("break")));
    assert!(demo_command_sequence.as_str().contains("0HB!"));

    #[cfg(feature = "pio-programs")]
    {
        let recorder_allocation = PioProgramAllocation::recorder_smoke();
        let detector_allocation = PioProgramAllocation::responder_detector();
        let full_responder_allocation = PioProgramAllocation::responder_full();
        let compact_responder_allocation = PioProgramAllocation::responder_full_compact();
        let timing = PioTimingPlan::new(125_000_000);

        assert!(recorder_allocation.fits_in_one_pio_block());
        assert!(detector_allocation.fits_in_one_pio_block());
        assert!(!full_responder_allocation.fits_in_one_pio_block());
        assert!(compact_responder_allocation.fits_in_one_pio_block());
        assert_eq!(timing.clock_divider_16_8(), (13_020, 213));
        assert_eq!(timing.recorder_break_loop_count, 119);
    }

    #[cfg(feature = "evidence")]
    {
        let recorder_case = recorder_profile.recorder_hil_case(
            "rp pico recorder smoke",
            "bench interface rev A",
            Counterpart::Unknown,
            recorder_smoke,
        );
        let sensor_case = sensor_profile.demo_sensor_hil_case(
            "rp pico sensor smoke",
            "bench interface rev A",
            Counterpart::Unknown,
        );
        let recorder_evidence = BringupEvidence::new(recorder_case.profile);
        let mut recorder_command_sequence =
            heapless::String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut sensor_command_sequence =
            heapless::String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut missing = heapless::Vec::<EvidenceField, 32>::new();
        let mut timing = heapless::Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = heapless::Vec::<ElectricalLimitIssue, 8>::new();
        let mut report_text = heapless::String::<2048>::new();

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

        {
            let report = recorder_case.check_evidence_report(
                &recorder_evidence,
                &mut missing,
                &mut timing,
                &mut electrical,
            );

            write_evidence_report(&mut report_text, &report).unwrap();

            assert!(report.summary.missing_required_fields > 0);
            assert!(
                report
                    .missing_required_fields
                    .contains(&EvidenceField::Counterpart)
            );
            assert!(
                report
                    .missing_required_fields
                    .contains(&EvidenceField::GitCommit)
            );
            assert!(
                report
                    .missing_required_fields
                    .contains(&EvidenceField::DataLineMarkingVoltage)
            );
            assert!(
                report
                    .missing_required_fields
                    .contains(&EvidenceField::DataLineSpacingVoltage)
            );
            assert!(
                report_text
                    .as_str()
                    .contains("hardware evidence: INCOMPLETE")
            );
        }

        let sensor_evidence = BringupEvidence::new(sensor_case.profile);
        missing.clear();
        timing.clear();
        electrical.clear();
        report_text.clear();

        {
            let report = sensor_case.check_demo_sensor_evidence_report(
                address,
                &sensor_evidence,
                &mut missing,
                &mut timing,
                &mut electrical,
            );

            write_evidence_report(&mut report_text, &report).unwrap();

            assert!(report.summary.missing_required_fields > 0);
            assert!(
                report
                    .missing_required_fields
                    .contains(&EvidenceField::CommandSequence)
            );
            assert!(
                report
                    .missing_required_fields
                    .contains(&EvidenceField::DetectedBreakTiming)
            );
            assert!(
                report
                    .missing_required_fields
                    .contains(&EvidenceField::DetectedIdleTiming)
            );
            assert!(
                report
                    .missing_required_fields
                    .contains(&EvidenceField::ResponseStartLatency)
            );
            assert!(
                report_text
                    .as_str()
                    .contains("hardware evidence: INCOMPLETE")
            );
        }
    }

    let _ = (demo_sensor, recorder_profile, sensor_profile);
}
