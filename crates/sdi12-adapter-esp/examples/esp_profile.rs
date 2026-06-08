use sdi12_adapter_esp::{EspBoard, EspProfile, Role};

fn main() {
    let recorder = EspProfile::esp32_s3_wroom1_recorder("GPIO4", "RMT0");
    assert_eq!(recorder.board, EspBoard::Esp32S3Wroom1);
    assert_eq!(recorder.role, Role::Recorder);

    let sensor = EspProfile::esp32_s3_wroom1_sensor("GPIO5", "RMT1");
    assert_eq!(sensor.role, Role::Sensor);
}
