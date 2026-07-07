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
    #[cfg(feature = "usb-supervision")]
    use embassy_rp::peripherals;
    use embassy_time::Timer;
    use heapless::{String, Vec};
    #[cfg(feature = "usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;
    use sdi12_adapter_embassy_rp::{RpBoard, RpGpioProfile, embassy_gpio::phy_data_dir_bus};
    use sdi12_bringup::{
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeObserver, RecorderSmokeOptions,
        RecorderSmokeStep, RecorderSmokeSummary, SmokeSkipReason,
        evidence::{
            BringupEvidence, Counterpart, ElectricalLimitIssue, EvidenceField, RecorderHilCase,
            TimingLimitIssue, write_evidence_report,
        },
        recorder::Recorder,
        run_recorder_smoke,
    };
    use sdi12_bus::{BIT_TIME_US, Duration};
    use sdi12_core::Address;

    #[cfg(feature = "usb-supervision")]
    bind_interrupts!(struct Irqs {
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DIR_PIN: &str = "GP17";
    const SDI12_DATA_PIN_NUMBER: u8 = 16;
    const TIMER_LABEL: &str = "Embassy time";
    const INTERFACE_CIRCUIT: &str = "sdi12-phy Rev A DATA+DIR adapter";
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
            "SDI-12 Pico GPIO PHY recorder",
            "sdi12-pico-gpio-recorder",
            Irqs,
        );

        let options = RecorderSmokeOptions::full(Address::zero());
        let profile = RpGpioProfile::recorder(rp_board(), SDI12_DATA_PIN_NUMBER, TIMER_LABEL);
        let recorder_case = profile.recorder_hil_case(
            "rp pico gpio phy recorder smoke",
            INTERFACE_CIRCUIT,
            Counterpart::Unknown,
            options,
        );
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
        let mut bus = phy_data_dir_bus(p.PIN_16, p.PIN_17)
            .expect("RP DATA+DIR PHY line uses input-release DATA");
        bus.set_poll_interval(Duration::from_micros(BIT_TIME_US / 8));
        let mut recorder = Recorder::new(bus);
        let mut observer = UsbSmokeObserver;

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting GPIO PHY recorder smoke");
            usb_supervision::wait_host().await;
            info!("USB CDC GPIO PHY recorder supervision connected");
        }
        #[cfg(feature = "usb-supervision")]
        if !usb_supervision_started {
            error!("USB CDC GPIO PHY recorder supervision did not start; using RTT logs only");
        }

        if recorder_case
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            info!(
                "SDI-12 GPIO PHY recorder smoke command sequence: {=str}",
                command_sequence.as_str()
            );
            supervise(format_args!(
                "GPIO PHY recorder command sequence: {}",
                command_sequence.as_str()
            ));
        } else {
            warn!("SDI-12 GPIO PHY recorder smoke command sequence did not fit log buffer");
        }

        info!(
            "starting {=str} SDI-12 GPIO PHY recorder on {=str} DATA, {=str} DIR; sdi12-phy DATA+DIR",
            RP_CHIP, SDI12_DATA_PIN, SDI12_DIR_PIN
        );
        supervise(format_args!(
            "starting {RP_CHIP} GPIO PHY recorder on {SDI12_DATA_PIN} DATA, {SDI12_DIR_PIN} DIR; sdi12-phy DATA+DIR"
        ));

        let mut attempt = 0u32;
        loop {
            attempt = attempt.wrapping_add(1);
            buffer.clear();
            supervise(format_args!(
                "GPIO PHY recorder smoke attempt {attempt} starting"
            ));

            match run_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer) {
                Ok(summary) => {
                    info!(
                        "GPIO PHY recorder smoke attempt {} passed: attempted={} succeeded={} skipped={}",
                        attempt, summary.attempted, summary.succeeded, summary.skipped
                    );
                    supervise(format_args!(
                        "GPIO PHY recorder smoke attempt {attempt} passed attempted={} succeeded={} skipped={}",
                        summary.attempted, summary.succeeded, summary.skipped
                    ));
                    log_evidence_report(&recorder_case, command_sequence.as_str(), Some(summary));
                }
                Err(error) => {
                    error!(
                        "GPIO PHY recorder smoke attempt {} failed; retrying",
                        attempt
                    );
                    supervise(format_args!(
                        "GPIO PHY recorder smoke attempt {attempt} failed: {error:?}; retrying"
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
            .with_firmware_binary("recorder-gpio-phy")
            .with_hal_or_runtime("embassy-rp GPIO + Embassy time")
            .with_pinout("GP16 DATA, GP17 DIR to sdi12-phy J2")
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
                "RP GPIO PHY recorder evidence report:\n{=str}",
                report_text.as_str()
            );
        } else {
            warn!("RP GPIO PHY recorder evidence report did not fit log buffer");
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

    struct UsbSmokeObserver;

    impl RecorderSmokeObserver for UsbSmokeObserver {
        fn step_started(&mut self, step: RecorderSmokeStep) {
            supervise(format_args!(
                "GPIO PHY recorder step started: {}",
                step.label()
            ));
        }

        fn step_skipped(&mut self, step: RecorderSmokeStep, reason: SmokeSkipReason) {
            supervise(format_args!(
                "GPIO PHY recorder step skipped: {} ({reason:?})",
                step.label()
            ));
        }

        fn address_query(&mut self, actual: Address) {
            supervise(format_args!("GPIO PHY recorder address query got {actual}"));
        }

        fn acknowledged(&mut self, address: Address) {
            supervise(format_args!("GPIO PHY recorder acknowledged {address}"));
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
