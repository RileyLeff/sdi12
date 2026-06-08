use sdi12_adapter_embassy_rp::{Role, RpBoard, RpPioProfile, VALIDATION_STEPS};
use sdi12_bringup::{BringupDemoSensor, RecorderSmokeOptions};
use sdi12_core::Address;

fn main() {
    let address = Address::zero();
    let recorder_profile = RpPioProfile::recorder(RpBoard::Pico, 16);
    let sensor_profile = RpPioProfile::sensor(RpBoard::Pico, 16);
    let recorder_smoke = RecorderSmokeOptions::standard(address);
    let demo_sensor = BringupDemoSensor::new(address);

    assert_eq!(recorder_profile.role, Role::Recorder);
    assert_eq!(sensor_profile.role, Role::Sensor);
    assert_eq!(recorder_smoke.address, address);
    assert!(VALIDATION_STEPS.iter().any(|step| step.contains("break")));

    let _ = (demo_sensor, recorder_profile, sensor_profile);
}
