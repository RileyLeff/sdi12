use sdi12_adapter_embassy_stm32::{Role, Stm32Board, Stm32Profile};

fn main() {
    let recorder = Stm32Profile::nucleo_h7s3l8_recorder(
        "USART1",
        "PB14 line control / PA10 USART1_RX tap",
        "TIM2",
    );
    assert_eq!(recorder.board, Stm32Board::NucleoH7s3l8);
    assert_eq!(recorder.role, Role::Recorder);

    let sensor = Stm32Profile::nucleo_h7s3l8_sensor(
        "USART1",
        "PB14 line control / PA10 USART1_RX tap",
        "TIM2",
    );
    assert_eq!(sensor.role, Role::Sensor);
}
