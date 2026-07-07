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
    use defmt::{error, info, warn};
    use defmt_rtt as _;
    use embassy_executor::Spawner;
    #[cfg(feature = "usb-supervision")]
    use embassy_rp::{bind_interrupts, peripherals};
    use embassy_time::Timer;
    use panic_probe as _;
    use sdi12_adapter_embassy_rp::embassy_gpio::phy_data_dir_bus;
    #[cfg(feature = "usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;
    use sdi12_bus::{
        LineState, ReleaseLine,
        line::{DataDirError, SemanticLine},
    };

    #[cfg(feature = "usb-supervision")]
    bind_interrupts!(struct Irqs {
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SDI12_DATA_PIN: &str = "GP16";
    const SDI12_DIR_PIN: &str = "GP17";
    const SAMPLES: u32 = 30;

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
            "SDI12 idle",
            "sdi12-idle",
            Irqs,
        );

        let mut bus = phy_data_dir_bus(p.PIN_16, p.PIN_17)
            .expect("RP DATA+DIR PHY line uses input-release DATA");

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting sap-flux idle probe");
            usb_supervision::wait_host().await;
            info!("USB CDC sap-flux idle supervision connected");
        }
        #[cfg(feature = "usb-supervision")]
        if !usb_supervision_started {
            warn!("USB CDC sap-flux idle supervision did not start; using RTT logs only");
        }

        info!(
            "sap-flux idle probe booted on {=str}; DATA={=str} DIR={=str}",
            RP_CHIP, SDI12_DATA_PIN, SDI12_DIR_PIN
        );
        supervise(format_args!(
            "sap-flux idle probe booted on {RP_CHIP}; DATA={SDI12_DATA_PIN} DIR={SDI12_DIR_PIN}"
        ));
        supervise(format_args!(
            "safe idle-only probe: no SDI-12 commands will be sent"
        ));

        if let Err(_error) = bus.release_line() {
            error!("failed to release line before idle probe");
            supervise(format_args!("failed to release line before idle probe"));
        }

        let mut marking = 0u32;
        let mut spacing = 0u32;
        let mut previous = None;
        for sample in 0..SAMPLES {
            match bus.line_mut().sample() {
                Ok(state) => {
                    match state {
                        LineState::Marking => marking = marking.saturating_add(1),
                        LineState::Spacing => spacing = spacing.saturating_add(1),
                    }
                    let label = state_label(state);
                    if previous != Some(state) {
                        info!("idle sample {} changed to {=str}", sample, label);
                        supervise(format_args!("idle sample {sample}: {label} (transition)"));
                    } else {
                        info!("idle sample {} {=str}", sample, label);
                        supervise(format_args!("idle sample {sample}: {label}"));
                    }
                    previous = Some(state);
                }
                Err(DataDirError::Line(_))
                | Err(DataDirError::Dir(_))
                | Err(DataDirError::InnerLineMustReleaseHighZ) => {
                    error!("failed to sample idle line");
                    supervise(format_args!("failed to sample idle line"));
                }
            }
            Timer::after_secs(1).await;
        }

        supervise(format_args!(
            "idle probe complete: marking={marking} spacing={spacing}"
        ));
        info!(
            "idle probe complete: marking={} spacing={}",
            marking, spacing
        );

        loop {
            Timer::after_secs(60).await;
        }
    }

    fn state_label(state: LineState) -> &'static str {
        match state {
            LineState::Marking => "marking/idle/low",
            LineState::Spacing => "spacing/break/high",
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
    println!("sap-flux idle probe firmware is only available for RP firmware targets");
}
