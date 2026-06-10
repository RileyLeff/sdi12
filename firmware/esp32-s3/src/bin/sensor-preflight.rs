#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_std)]
#![cfg_attr(all(target_arch = "xtensa", feature = "esp32s3"), no_main)]

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(all(target_arch = "xtensa", feature = "esp32s3"))]
mod firmware {
    use esp_backtrace as _;
    use esp_hal::{
        clock::CpuClock,
        gpio::Level,
        main,
        rmt::PulseCode,
        time::{Duration, Instant},
    };
    use esp_println::println;
    use heapless::String;
    use sdi12_adapter_esp::{EspProfile, RmtLineLevels, RmtSymbol, esp_hal_rmt, esp_hal_uart};
    use sdi12_bringup::{
        BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, TimingLimitIssue,
            write_evidence_report,
        },
    };
    use sdi12_bus::FrameMode;
    use sdi12_core::Address;

    const DATA_PIN: &str = "GPIO4";
    const RMT_RX_CHANNEL: &str = "RMT4";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const RMT_SYMBOLS: usize = 64;

    #[main]
    fn main() -> ! {
        let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
        let _peripherals = esp_hal::init(config);
        let _ascii_config = esp_hal_uart::ascii_7e1_config();
        let _binary_config = esp_hal_uart::binary_8n1_config();
        let _rmt_tx_config = esp_hal_rmt::tx_push_pull_probe_channel_config();
        let _rmt_rx_config = esp_hal_rmt::rx_break_detector_config();
        let _break_mark = esp_hal_rmt::recorder_break_and_mark_pulses(Level::High, Level::Low);
        let mut rmt_symbols = [RmtSymbol::END; RMT_SYMBOLS];
        let mut pulse_codes = [PulseCode::end_marker(); RMT_SYMBOLS];
        let rmt_response_pulses = esp_hal_rmt::encode_sensor_response_pulse_codes(
            RmtLineLevels::ACTIVE_HIGH_SPACING,
            FrameMode::Ascii7E1,
            b"0\r\n",
            &mut rmt_symbols,
            &mut pulse_codes,
        )
        .unwrap_or(0);
        let address = Address::zero();
        let profile = EspProfile::esp32_s3_wroom1_sensor(DATA_PIN, RMT_RX_CHANNEL);
        let sensor_case = profile.demo_sensor_hil_case(
            "esp32-s3 demo sensor preflight",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
        );
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut missing = heapless::Vec::<EvidenceField, 32>::new();
        let mut timing = heapless::Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = heapless::Vec::<ElectricalLimitIssue, 8>::new();
        let mut evidence_report = String::<EVIDENCE_REPORT_BYTES>::new();

        if sensor_case
            .write_demo_command_sequence(address, &mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 demo sensor command sequence: {}",
                command_sequence.as_str()
            );
        } else {
            println!("ESP32-S3 demo sensor command sequence did not fit log buffer");
        }

        let evidence = BringupEvidence::new(sensor_case.profile);
        let report = sensor_case.check_demo_sensor_evidence_report(
            address,
            &evidence,
            &mut missing,
            &mut timing,
            &mut electrical,
        );
        let missing_count = report.summary.missing_required_fields;

        if write_evidence_report(&mut evidence_report, &report).is_ok() {
            println!(
                "ESP32-S3 demo sensor evidence report:\n{}",
                evidence_report.as_str()
            );
        } else {
            println!("ESP32-S3 demo sensor evidence report did not fit log buffer");
        }

        println!(
            "ESP32-S3 demo sensor preflight: data_pin={} rmt_rx={} missing_evidence={}",
            DATA_PIN, RMT_RX_CHANNEL, missing_count
        );
        println!(
            "UART 1200-baud ASCII 7E1/binary 8N1 and RMT break/config/response pulse helpers compiled; 0CRLF pulse_codes={}",
            rmt_response_pulses
        );
        println!(
            "real SDI-12 bus binding, break/idle detection, and first-byte latency evidence still require bench hardware"
        );

        loop {
            let delay_start = Instant::now();
            while delay_start.elapsed() < Duration::from_secs(5) {}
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
