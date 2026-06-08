#![cfg_attr(
    all(target_arch = "arm", feature = "firmware-h7s3l8-sensor-preflight"),
    no_std
)]
#![cfg_attr(
    all(target_arch = "arm", feature = "firmware-h7s3l8-sensor-preflight"),
    no_main
)]

#[cfg(all(target_arch = "arm", feature = "firmware-h7s3l8-sensor-preflight"))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{info, warn};
    use embassy_executor::Spawner;
    use embassy_time::Timer;
    use heapless::String;
    use sdi12_adapter_embassy_stm32::{Stm32Profile, embassy_usart};
    use sdi12_bringup::{
        BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY,
        evidence::{Counterpart, EvidenceField},
    };
    use sdi12_core::Address;

    const USART: &str = "USART1";
    const DATA_PIN: &str = "PA9";
    const TIMER: &str = "TIM2";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";

    #[embassy_executor::main]
    async fn main(_spawner: Spawner) {
        let _p = embassy_stm32::init(Default::default());
        let _ascii_config = embassy_usart::ascii_7e1_config();
        let _binary_config = embassy_usart::binary_8n1_config();
        let address = Address::zero();
        let profile = Stm32Profile::nucleo_h7s3l8_sensor(USART, DATA_PIN, TIMER);
        let sensor_case = profile.demo_sensor_hil_case(
            "nucleo h7s3l8 demo sensor preflight",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut missing = heapless::Vec::<EvidenceField, 32>::new();

        if sensor_case
            .write_demo_command_sequence(address, &mut command_sequence)
            .is_ok()
        {
            info!(
                "STM32 demo sensor command sequence: {=str}",
                command_sequence.as_str()
            );
        } else {
            warn!("STM32 demo sensor command sequence did not fit log buffer");
        }

        let missing_count = sensor_case.missing_required_demo_sensor_evidence_fields(
            address,
            &sdi12_bringup::evidence::BringupEvidence::new(sensor_case.profile),
            &mut missing,
        );

        info!(
            "STM32 demo sensor preflight: USART={=str} data_pin={=str} timer={=str} missing_evidence={}",
            USART, DATA_PIN, TIMER, missing_count
        );
        info!("USART 1200-baud ASCII 7E1 and binary 8N1 configs compiled for target");
        warn!(
            "real SDI-12 bus binding, break/idle detection, and first-byte latency evidence still require bench hardware"
        );

        loop {
            Timer::after_secs(5).await;
        }
    }
}

#[cfg(not(all(target_arch = "arm", feature = "firmware-h7s3l8-sensor-preflight")))]
fn main() {
    println!(
        "Build this example for STM32 NUCLEO-H7S3L8 with \
         --target thumbv7em-none-eabihf --features firmware-h7s3l8-sensor-preflight"
    );
}
