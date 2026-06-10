#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        gpio::{DriveMode, DriveStrength, Level, Output, OutputConfig, Pull},
        main,
        rmt::{Rmt, TxChannelCreator},
        time::Rate,
    };
    use esp_println::println;
    use heapless::String;
    use sdi12_adapter_esp::{
        EspProfile, LevelMapping, RmtLineLevels,
        esp_hal_gpio::{ReleaseMode, gpio_bitbang_bus},
        esp_hal_rmt::{self, EspRmtTxBus},
    };
    use sdi12_bringup::{
        BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, BringupDemoSensor,
        evidence::Counterpart,
        sensor::{Responder, ResponseAction, ServeOutcome},
    };
    use sdi12_core::Address;

    const TX_PIN: &str = "GPIO4";
    const RX_TAP_PIN: &str = "GPIO5";
    const RMT_TX_CHANNEL: &str = "RMT0";
    const TIMER_LABEL: &str = "esp-hal Delay";
    const INTERFACE_CIRCUIT: &str = "bench interface rev B, open-drain RMT TX plus split RX tap";
    const COMMAND_BUFFER_BYTES: usize = 16;
    const ASCII_RESPONSE_BYTES: usize = 128;
    const BINARY_RESPONSE_BYTES: usize = 128;
    const RMT_SYMBOLS: usize = 512;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let peripherals = esp_hal::init(config);
        let address = Address::zero();
        let profile = EspProfile::esp32_s3_wroom1_sensor(TX_PIN, RMT_TX_CHANNEL);
        let sensor_case = profile.demo_sensor_hil_case(
            "esp32-s3 rmt-tx demo sensor",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

        let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(ESP_RMT_TICK_MHZ)).unwrap();
        let tx_output_config = OutputConfig::default()
            .with_drive_mode(DriveMode::OpenDrain)
            .with_drive_strength(DriveStrength::_5mA);
        let tx_pin = Output::new(peripherals.GPIO4, Level::High, tx_output_config);
        let tx = rmt
            .channel0
            .configure_tx(&esp_hal_rmt::tx_open_drain_channel_config())
            .unwrap()
            .with_pin(tx_pin.into_peripheral_output());
        let output_config = OutputConfig::default().with_drive_strength(DriveStrength::_5mA);
        let mut rx_tap = gpio_bitbang_bus(
            peripherals.GPIO5,
            LevelMapping::ACTIVE_HIGH_MARKING,
            Level::High,
            output_config,
            ReleaseMode::Input { pull: Pull::None },
        );
        rx_tap.set_poll_interval(sdi12_bus::Duration::from_micros(
            sdi12_bus::BIT_TIME_US / 16,
        ));
        let mut bus = EspRmtTxBus::<_, RMT_SYMBOLS>::try_new_released(
            tx,
            rx_tap,
            RmtLineLevels::ACTIVE_HIGH_MARKING,
        )
        .unwrap();
        let sensor = BringupDemoSensor::new(address);
        let mut responder = Responder::new(sensor);

        if sensor_case
            .write_demo_command_sequence(address, &mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 RMT-TX demo sensor command sequence: {}",
                command_sequence.as_str()
            );
        }
        println!(
            "starting ESP32-S3 RMT-TX demo sensor: tx={} rx_tap={} channel={} timer={}",
            TX_PIN, RX_TAP_PIN, RMT_TX_CHANNEL, TIMER_LABEL
        );
        println!(
            "wire {} through 1k to the shared node; wire {} as a receive tap to the same node; bias shared node to 3V3 with 4.7k; common ground; {}",
            TX_PIN, RX_TAP_PIN, INTERFACE_CIRCUIT
        );

        loop {
            match responder
                .serve_one_with_awake_window::<
                    _,
                    COMMAND_BUFFER_BYTES,
                    ASCII_RESPONSE_BYTES,
                    BINARY_RESPONSE_BYTES,
                >(&mut bus)
            {
                Ok(outcome) => log_outcome("rmt-tx sensor", outcome),
                Err(_error) => println!("ESP32-S3 RMT-TX sensor serve failed"),
            }
        }
    }

    const ESP_RMT_TICK_MHZ: u32 = 1;

    fn log_outcome(prefix: &'static str, outcome: ServeOutcome) {
        match outcome {
            ServeOutcome::NoBreak => {}
            ServeOutcome::IgnoredBreak { duration } => {
                println!(
                    "{}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                );
            }
            ServeOutcome::MissingMark { duration: Some(d) } => {
                println!("{}: missing mark, saw {} us", prefix, d.as_micros());
            }
            ServeOutcome::MissingMark { duration: None } => println!("{}: missing mark", prefix),
            ServeOutcome::NoCommand => println!("{}: no command", prefix),
            ServeOutcome::CommandTimeout => println!("{}: command timeout", prefix),
            ServeOutcome::InvalidCommand(_error) => println!("{}: invalid command", prefix),
            ServeOutcome::IgnoredCommand => println!("{}: ignored command", prefix),
            ServeOutcome::AddressChangeQuiet { until } => {
                println!(
                    "{}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                );
            }
            ServeOutcome::LowPowerIdle { duration } => {
                println!("{}: low-power idle {} us", prefix, duration.as_micros());
            }
            ServeOutcome::Responded { action } => log_response_action(prefix, action),
        }
    }

    fn log_response_action(prefix: &'static str, action: ResponseAction) {
        match action {
            ResponseAction::Ignored => println!("{}: no response for command", prefix),
            ResponseAction::Responded => println!("{}: responded", prefix),
            ResponseAction::MeasurementStarted {
                service_request_required,
            } => println!(
                "{}: measurement started, service_request_required={}",
                prefix, service_request_required
            ),
            ResponseAction::AddressChanged { quiet_period } => {
                if let Some(period) = quiet_period {
                    println!(
                        "{}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    );
                } else {
                    println!("{}: address changed", prefix);
                }
            }
        }
    }
}

#[cfg(not(all(target_arch = "xtensa", feature = "esp32s3")))]
fn main() {
    println!(
        "Build this example for ESP32-S3 with \
         --target xtensa-esp32s3-none-elf --features esp32s3"
    );
}
