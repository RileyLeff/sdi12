use sdi12_adapter_embassy_stm32::{Role, Stm32Profile, VALIDATION_STEPS};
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

    let _ = (demo_sensor, recorder_profile, sensor_profile);
}
