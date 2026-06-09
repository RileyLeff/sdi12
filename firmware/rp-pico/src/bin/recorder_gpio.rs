#![cfg_attr(
    all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")),
    no_std
)]
#![cfg_attr(
    all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")),
    no_main
)]

#[cfg(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info, warn};
    use embassy_executor::Spawner;
    #[cfg(feature = "usb-supervision")]
    use embassy_rp::bind_interrupts;
    use embassy_rp::{
        gpio::{Level, Pull},
        peripherals,
    };
    use embassy_time::Timer;
    use heapless::{String, Vec};
    #[cfg(feature = "usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;
    use sdi12_adapter_embassy_rp::{
        LevelMapping, RpBoard, RpGpioProfile,
        embassy_gpio::{ReleaseMode, gpio_bitbang_bus},
    };
    use sdi12_bringup::{
        NoopObserver, RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeOptions,
        RecorderSmokeSummary,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, RecorderHilCase,
            TimingLimitIssue, write_evidence_report,
        },
        recorder::Recorder,
        run_recorder_smoke,
    };
    use sdi12_core::Address;

    #[cfg(feature = "usb-supervision")]
    bind_interrupts!(struct Irqs {
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DATA_PIN_NUMBER: u8 = 16;
    const TIMER_LABEL: &str = "Embassy time";
    const INTERFACE_CIRCUIT: &str = "bench interface rev A";
    const EVIDENCE_REPORT_BYTES: usize = 2048;
    const SMOKE_BUFFER_BYTES: usize = 256;
    const SMOKE_RETRY_DELAY_SECS: u64 = 2;
    #[cfg(all(feature = "rp2040", not(feature = "rp235x")))]
    const RP_CHIP: &str = "RP2040";
    #[cfg(all(feature = "rp235x", not(feature = "rp2040")))]
    const RP_CHIP: &str = "RP235x";
    #[cfg(all(feature = "rp2040", feature = "rp235x"))]
    const RP_CHIP: &str = "RP";

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        #[cfg(not(feature = "usb-supervision"))]
        let _ = &spawner;
        let p = embassy_rp::init(Default::default());
        #[cfg(feature = "usb-supervision")]
        let usb_supervision_started = usb_supervision::spawn_text_supervision(
            &spawner,
            p.USB,
            "SDI-12 Pico GPIO recorder",
            "sdi12-pico-gpio-recorder",
            Irqs,
        );

        let options = RecorderSmokeOptions::full(Address::zero());
        let profile = RpGpioProfile::recorder(rp_board(), SDI12_DATA_PIN_NUMBER, TIMER_LABEL);
        let recorder_case = profile.recorder_hil_case(
            "rp pico gpio recorder smoke",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            options,
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
        let bus = gpio_bitbang_bus(
            p.PIN_16,
            LevelMapping::ACTIVE_HIGH_SPACING,
            Level::High,
            ReleaseMode::Input { pull: Pull::None },
        );
        let mut recorder = Recorder::new(bus);
        let mut observer = NoopObserver;

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting GPIO recorder smoke");
            usb_supervision::wait_host().await;
            info!("USB CDC GPIO recorder supervision connected");
        }

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            info!(
                "SDI-12 GPIO recorder smoke command sequence: {=str}",
                command_sequence.as_str()
            );
            supervise(format_args!(
                "GPIO recorder command sequence: {}",
                command_sequence.as_str()
            ));
        } else {
            warn!("SDI-12 GPIO recorder smoke command sequence did not fit log buffer");
        }

        info!(
            "starting {=str} SDI-12 GPIO recorder on {=str}; active-high spacing, input release",
            RP_CHIP, SDI12_DATA_PIN
        );
        supervise(format_args!(
            "starting {RP_CHIP} GPIO recorder on {SDI12_DATA_PIN}; active-high spacing, input release"
        ));

        let mut attempt = 0u32;
        loop {
            attempt = attempt.wrapping_add(1);
            buffer.clear();
            supervise(format_args!(
                "GPIO recorder smoke attempt {attempt} starting"
            ));

            match run_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer) {
                Ok(summary) => {
                    info!(
                        "GPIO recorder smoke attempt {} passed: attempted={} succeeded={} skipped={}",
                        attempt, summary.attempted, summary.succeeded, summary.skipped
                    );
                    supervise(format_args!(
                        "GPIO recorder smoke attempt {attempt} passed attempted={} succeeded={} skipped={}",
                        summary.attempted, summary.succeeded, summary.skipped
                    ));
                    log_evidence_report(&recorder_case, command_sequence.as_str(), Some(summary));
                }
                Err(_error) => {
                    error!("GPIO recorder smoke attempt {} failed; retrying", attempt);
                    supervise(format_args!(
                        "GPIO recorder smoke attempt {attempt} failed; retrying"
                    ));
                    log_evidence_report(&recorder_case, command_sequence.as_str(), None);
                }
            }

            Timer::after_secs(SMOKE_RETRY_DELAY_SECS).await;
        }
    }

    fn log_evidence_report(
        recorder_case: &RecorderHilCase<'static>,
        command_sequence: &str,
        summary: Option<RecorderSmokeSummary>,
    ) {
        let mut evidence = BringupEvidence::new(recorder_case.profile)
            .with_firmware_binary("recorder-gpio")
            .with_hal_or_runtime("embassy-rp GPIO + Embassy time")
            .with_pinout("GP16 SDI-12 data")
            .with_command_sequence(command_sequence);
        if let Some(summary) = summary {
            evidence = evidence.with_recorder_smoke_summary(summary);
        }

        let mut missing = Vec::<EvidenceField, 32>::new();
        let mut timing = Vec::<TimingLimitIssue, 8>::new();
        let mut electrical = Vec::<ElectricalLimitIssue, 8>::new();
        let report = recorder_case.check_evidence_report(
            &evidence,
            &mut missing,
            &mut timing,
            &mut electrical,
        );
        let mut report_text = String::<EVIDENCE_REPORT_BYTES>::new();

        if write_evidence_report(&mut report_text, &report).is_ok() {
            info!(
                "RP GPIO recorder evidence report:\n{=str}",
                report_text.as_str()
            );
        } else {
            warn!("RP GPIO recorder evidence report did not fit log buffer");
        }
    }

    fn rp_board() -> RpBoard {
        #[cfg(feature = "rp235x")]
        {
            RpBoard::Pico2
        }
        #[cfg(not(feature = "rp235x"))]
        {
            RpBoard::Pico
        }
    }

    fn supervise(_args: core::fmt::Arguments<'_>) {
        #[cfg(feature = "usb-supervision")]
        {
            let _ = usb_supervision::try_log_line(_args);
        }
    }
}

#[cfg(not(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x"))))]
fn main() {
    println!(
        "Build this example for a Pico-family target, e.g. \
         --target thumbv6m-none-eabi --features rp2040"
    );
}
