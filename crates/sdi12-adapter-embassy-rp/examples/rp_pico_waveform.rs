#![cfg_attr(
    all(
        target_arch = "arm",
        any(
            feature = "firmware-rp2040-waveform",
            feature = "firmware-rp235x-waveform"
        )
    ),
    no_std
)]
#![cfg_attr(
    all(
        target_arch = "arm",
        any(
            feature = "firmware-rp2040-waveform",
            feature = "firmware-rp235x-waveform"
        )
    ),
    no_main
)]

#[cfg(all(
    target_arch = "arm",
    any(
        feature = "firmware-rp2040-waveform",
        feature = "firmware-rp235x-waveform"
    )
))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info};
    use embassy_executor::Spawner;
    use embassy_rp::{
        bind_interrupts, peripherals,
        pio::{InterruptHandler, Pio},
    };
    use embassy_time::Timer;
    use sdi12_adapter_embassy_rp::pio_programs::{
        PioTimingPlan,
        embassy::{AsyncRpPioRecorderBus, Error, load_recorder_programs},
    };
    use sdi12_bus::{AsyncBus, AsyncReleaseLine, FrameMode};

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => InterruptHandler<peripherals::PIO0>;
    });

    const SYSTEM_CLOCK_HZ: u32 = 125_000_000;
    const SDI12_DATA_PIN: &str = "GP16";
    const ASCII_PATTERN: &[u8] = b"0I!\r\n";
    const BINARY_PATTERN: &[u8] = &[0x00, 0x55, 0xaa, 0xff];
    #[cfg(all(
        feature = "firmware-rp2040-waveform",
        not(feature = "firmware-rp235x-waveform")
    ))]
    const RP_CHIP: &str = "RP2040";
    #[cfg(all(
        feature = "firmware-rp235x-waveform",
        not(feature = "firmware-rp2040-waveform")
    ))]
    const RP_CHIP: &str = "RP235x";
    #[cfg(all(
        feature = "firmware-rp2040-waveform",
        feature = "firmware-rp235x-waveform"
    ))]
    const RP_CHIP: &str = "RP";

    #[embassy_executor::main]
    async fn main(_spawner: Spawner) {
        let p = embassy_rp::init(Default::default());
        let mut pio = Pio::new(p.PIO0, Irqs);
        let timing = PioTimingPlan::new(SYSTEM_CLOCK_HZ);
        let programs = load_recorder_programs(&mut pio.common);
        let data_pin = pio.common.make_pio_pin(p.PIN_16);
        let mut bus = AsyncRpPioRecorderBus::new(
            pio.sm0,
            pio.sm1,
            pio.sm2,
            data_pin,
            pio.irq_flags,
            pio.irq0,
            &programs,
            timing,
        );

        info!(
            "starting {=str} SDI-12 waveform diagnostic on {=str} with PIO0 SM0/SM1/SM2",
            RP_CHIP, SDI12_DATA_PIN
        );
        info!("ASCII pattern is 0I! followed by CR LF");
        info!("binary pattern is 00 55 aa ff");

        loop {
            if let Err(_error) = emit_waveform_cycle(&mut bus).await {
                error!("waveform diagnostic failed");
            }
            Timer::after_secs(2).await;
        }
    }

    async fn emit_waveform_cycle<
        PIO,
        const TX_SM: usize,
        const RX_SM: usize,
        const LINE_SM: usize,
    >(
        bus: &mut AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>,
    ) -> Result<(), Error>
    where
        PIO: embassy_rp::pio::Instance,
    {
        info!("waveform cycle: break, mark, ASCII 7E1 bytes, release");
        bus.send_break().await?;
        bus.mark_before_command().await?;
        bus.write_all(FrameMode::Ascii7E1, ASCII_PATTERN).await?;
        AsyncReleaseLine::release_line(bus).await?;

        Timer::after_millis(500).await;

        info!("waveform cycle: break, mark, binary 8N1 bytes, release");
        bus.send_break().await?;
        bus.mark_before_command().await?;
        bus.write_all(FrameMode::Binary8N1, BINARY_PATTERN).await?;
        AsyncReleaseLine::release_line(bus).await
    }
}

#[cfg(not(all(
    target_arch = "arm",
    any(
        feature = "firmware-rp2040-waveform",
        feature = "firmware-rp235x-waveform"
    )
)))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features firmware-rp2040-waveform or \
         --target thumbv8m.main-none-eabihf --features firmware-rp235x-waveform"
    );
}
