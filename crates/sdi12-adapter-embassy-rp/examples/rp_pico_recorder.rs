#![cfg_attr(
    all(
        target_arch = "arm",
        any(
            feature = "firmware-rp2040-recorder",
            feature = "firmware-rp235x-recorder"
        )
    ),
    no_std
)]
#![cfg_attr(
    all(
        target_arch = "arm",
        any(
            feature = "firmware-rp2040-recorder",
            feature = "firmware-rp235x-recorder"
        )
    ),
    no_main
)]

#[cfg(all(
    target_arch = "arm",
    any(
        feature = "firmware-rp2040-recorder",
        feature = "firmware-rp235x-recorder"
    )
))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info, warn};
    use embassy_executor::Spawner;
    use embassy_rp::{
        bind_interrupts, peripherals,
        pio::{InterruptHandler, Pio},
    };
    use embassy_time::Timer;
    use heapless::{String, Vec};
    use sdi12_adapter_embassy_rp::pio_programs::{
        PioTimingPlan,
        embassy::{AsyncRpPioRecorderBus, load_recorder_programs},
    };
    use sdi12_bringup::{
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeObserver, RecorderSmokeOptions,
        RecorderSmokeStep, SmokeSkipReason, run_async_recorder_smoke,
    };
    use sdi12_core::{Address, DataResponse, Identification, MeasurementKind, MeasurementStatus};
    use sdi12_recorder::{AsyncRecorder, CollectedBinaryData, CollectedData};

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => InterruptHandler<peripherals::PIO0>;
    });

    const SYSTEM_CLOCK_HZ: u32 = 125_000_000;
    const SDI12_DATA_PIN: &str = "GP16";
    const SMOKE_BUFFER_BYTES: usize = 256;

    #[embassy_executor::main]
    async fn main(_spawner: Spawner) {
        let p = embassy_rp::init(Default::default());
        let mut pio = Pio::new(p.PIO0, Irqs);
        let timing = PioTimingPlan::new(SYSTEM_CLOCK_HZ);
        let programs = load_recorder_programs(&mut pio.common);
        let data_pin = pio.common.make_pio_pin(p.PIN_16);
        let bus = AsyncRpPioRecorderBus::new(
            pio.sm0,
            pio.sm1,
            pio.sm2,
            data_pin,
            pio.irq_flags,
            pio.irq0,
            &programs,
            timing,
        );
        let address = Address::zero();
        let options = RecorderSmokeOptions::standard(address);
        let mut command_sequence = String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();
        let mut buffer = Vec::<u8, SMOKE_BUFFER_BYTES>::new();
        let mut recorder = AsyncRecorder::new(bus);
        let mut observer = RttSmokeObserver;

        if options
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            info!(
                "SDI-12 recorder smoke command sequence: {=str}",
                command_sequence.as_str()
            );
        } else {
            warn!("SDI-12 recorder smoke command sequence did not fit log buffer");
        }

        info!(
            "starting RP2040 SDI-12 recorder smoke on {=str} with PIO0 SM0/SM1/SM2",
            SDI12_DATA_PIN
        );

        match run_async_recorder_smoke(&mut recorder, options, &mut buffer, &mut observer).await {
            Ok(summary) => {
                info!(
                    "recorder smoke passed: attempted={} succeeded={} skipped={}",
                    summary.attempted, summary.succeeded, summary.skipped
                );
            }
            Err(_error) => {
                error!("recorder smoke failed; correlate the last step log with scope capture");
            }
        }

        loop {
            Timer::after_secs(5).await;
        }
    }

    struct RttSmokeObserver;

    impl RecorderSmokeObserver for RttSmokeObserver {
        fn step_started(&mut self, step: RecorderSmokeStep) {
            info!("smoke step started: {=str}", step.label());
        }

        fn step_skipped(&mut self, step: RecorderSmokeStep, _reason: SmokeSkipReason) {
            info!("smoke step skipped: {=str}", step.label());
        }

        fn address_query(&mut self, actual: Address) {
            info!("address query response: {=u8}", actual.as_byte());
        }

        fn acknowledged(&mut self, address: Address) {
            info!("acknowledged address: {=u8}", address.as_byte());
        }

        fn identification(&mut self, identification: &Identification<'_>) {
            info!(
                "identification: address={=u8} version={}.{}",
                identification.address.as_byte(),
                identification.compatibility.major,
                identification.compatibility.minor
            );
        }

        fn measurement_status(&mut self, kind: MeasurementKind, status: &MeasurementStatus) {
            log_kind("measurement status", kind);
            info!(
                "status: address={=u8} seconds={} count={}",
                status.address.as_byte(),
                status.seconds,
                status.count
            );
        }

        fn ascii_collection<const N: usize>(
            &mut self,
            kind: MeasurementKind,
            data: &CollectedData<N>,
        ) {
            log_kind("ASCII collection", kind);
            info!(
                "ASCII values={} fragments={}",
                data.values.len(),
                data.fragments
            );
        }

        fn continuous_data<const N: usize>(&mut self, crc: bool, response: &DataResponse<N>) {
            info!(
                "continuous data: crc={} address={=u8} values={}",
                crc,
                response.address.as_byte(),
                response.values.len()
            );
        }

        fn binary_collection<const N: usize>(&mut self, data: &CollectedBinaryData<N>) {
            info!(
                "binary values={} packets={}",
                data.values.len(),
                data.packets
            );
        }
    }

    fn log_kind(prefix: &'static str, kind: MeasurementKind) {
        match kind {
            MeasurementKind::Measurement { index, crc } => {
                info!("{=str}: M index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::Concurrent { index, crc } => {
                info!("{=str}: C index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::Continuous { index, crc } => {
                info!("{=str}: R index={} crc={}", prefix, index, crc);
            }
            MeasurementKind::HighVolumeAscii => info!("{=str}: HA", prefix),
            MeasurementKind::HighVolumeBinary => info!("{=str}: HB", prefix),
            MeasurementKind::Verification => info!("{=str}: V", prefix),
        }
    }
}

#[cfg(not(all(
    target_arch = "arm",
    any(
        feature = "firmware-rp2040-recorder",
        feature = "firmware-rp235x-recorder"
    )
)))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features firmware-rp2040-recorder or \
         --target thumbv8m.main-none-eabihf --features firmware-rp235x-recorder"
    );
}
