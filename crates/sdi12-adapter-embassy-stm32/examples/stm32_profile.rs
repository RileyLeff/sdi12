use sdi12_adapter_embassy_stm32::{Role, Stm32Board, Stm32Profile};

fn main() {
    let recorder = Stm32Profile::nucleo_h7s3l8_recorder("USART1", "PA9", "TIM2");
    assert_eq!(recorder.board, Stm32Board::NucleoH7s3l8);
    assert_eq!(recorder.role, Role::Recorder);

    let sensor = Stm32Profile::nucleo_h7s3l8_sensor("USART1", "PA10", "TIM2");
    assert_eq!(sensor.role, Role::Sensor);
}
