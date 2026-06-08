use sdi12_adapter_esp::{EspProfile, Role, VALIDATION_STEPS};
use sdi12_bringup::{BringupDemoSensor, RecorderSmokeOptions};
use sdi12_core::Address;

fn main() {
    let address = Address::zero();
    let recorder_profile = EspProfile::esp32_s3_wroom1_recorder("UART1", "GPIO4", Some("RMT0"));
    let sensor_profile = EspProfile::esp32_s3_wroom1_sensor("UART1", "GPIO4", Some("RMT0"));
    let recorder_smoke = RecorderSmokeOptions::standard(address);
    let demo_sensor = BringupDemoSensor::new(address);

    assert_eq!(recorder_profile.role, Role::Recorder);
    assert_eq!(sensor_profile.role, Role::Sensor);
    assert_eq!(recorder_smoke.address, address);
    assert!(VALIDATION_STEPS.iter().any(|step| step.contains("RMT")));

    let _ = (demo_sensor, recorder_profile, sensor_profile);
}
