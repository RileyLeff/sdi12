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
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeOptions,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, TimingLimitIssue,
            write_evidence_report,
        },
    };
    use sdi12_core::Address;

    const DATA_PIN: &str = "GPIO4";
    const RMT_TX_CHANNEL: &str = "RMT0";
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
        let rmt_command_pulses = esp_hal_rmt::encode_recorder_command_pulse_codes(
            RmtLineLevels::ACTIVE_HIGH_SPACING,
            b"?!",
            &mut rmt_symbols,
            &mut pulse_codes,
        )
        .unwrap_or(0);
        let address = Address::zero();
        let profile = EspProfile::esp32_s3_wroom1_recorder(DATA_PIN, RMT_TX_CHANNEL);
        let recorder_case = profile.recorder_hil_case(
            "esp32-s3 recorder preflight",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            RecorderSmokeOptions::full(address),
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut missing = heapless::Vec::<EvidenceField, 32>::new();
        let mut timing = heapless::Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = heapless::Vec::<ElectricalLimitIssue, 8>::new();
        let mut evidence_report = String::<EVIDENCE_REPORT_BYTES>::new();

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            println!(
                "ESP32-S3 recorder command sequence: {}",
                command_sequence.as_str()
            );
        } else {
            println!("ESP32-S3 recorder command sequence did not fit log buffer");
        }

        let evidence = BringupEvidence::new(recorder_case.profile);
        let report = recorder_case.check_evidence_report(
            &evidence,
            &mut missing,
            &mut timing,
            &mut electrical,
        );
        let missing_count = report.summary.missing_required_fields;

        if write_evidence_report(&mut evidence_report, &report).is_ok() {
            println!(
                "ESP32-S3 recorder evidence report:\n{}",
                evidence_report.as_str()
            );
        } else {
            println!("ESP32-S3 recorder evidence report did not fit log buffer");
        }

        println!(
            "ESP32-S3 recorder preflight: data_pin={} rmt_tx={} missing_evidence={}",
            DATA_PIN, RMT_TX_CHANNEL, missing_count
        );
        println!(
            "UART 1200-baud ASCII 7E1/binary 8N1 and RMT break/config/command pulse helpers compiled; ?! pulse_codes={}",
            rmt_command_pulses
        );
        println!(
            "real SDI-12 bus binding, release timing, and electrical evidence still require bench hardware"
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
