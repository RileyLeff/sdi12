#![cfg(feature = "conformance")]

use sdi12_core::Address;
use sdi12_sim::conformance::{SensorConformancePlan, check_sensor};
use sdi12_sim::scaffold::StaticSensor;

#[test]
fn conformance_report_exposes_software_only_scope() {
    let address = Address::zero();
    let report = check_sensor(
        || StaticSensor::minimal(address),
        SensorConformancePlan::new(address),
    );

    let disclaimer = report.scope_disclaimer();
    assert!(disclaimer.contains("software protocol"));
    assert!(disclaimer.contains("do not prove electrical"));
    assert!(disclaimer.contains("physical SDI-12 compliance"));
}
