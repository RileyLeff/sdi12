use sdi12_adapter_embassy_rp::{PioInstance, Role, RpBoard, RpPioProfile};

fn main() {
    let recorder = RpPioProfile::recorder(RpBoard::Pico, 2);
    assert_eq!(recorder.pio, PioInstance::Pio0);
    assert_eq!(recorder.role, Role::Recorder);

    let sensor = RpPioProfile::sensor(RpBoard::Pico2W, 3);
    assert_eq!(sensor.board, RpBoard::Pico2W);
    assert_eq!(sensor.role, Role::Sensor);
}
