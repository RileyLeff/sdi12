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
    #[cfg(feature = "firmware-usb-supervision")]
    use core::fmt::Write as _;

    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info, warn};
    use embassy_executor::Spawner;
    use embassy_rp::{
        bind_interrupts, peripherals,
        pio::{InterruptHandler as PioInterruptHandler, Pio},
    };
    use embassy_time::Timer;
    use heapless::{String, Vec};
    use sdi12_adapter_embassy_rp::pio_programs::{
        PioTimingPlan,
        embassy::{AsyncRpPioRecorderBus, load_recorder_programs},
    };
    use sdi12_bringup::{
        RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RecorderSmokeEvent, RecorderSmokeObserver,
        RecorderSmokeOptions, RecorderSmokeStep, SmokeSkipReason, run_async_recorder_smoke,
    };
    #[cfg(feature = "firmware-usb-supervision")]
    use sdi12_core::BinaryDataType;
    use sdi12_core::{
        Address, DataResponse, Identification, MeasurementKind, MeasurementStatus, MetadataResponse,
    };
    use sdi12_recorder::{AsyncRecorder, CollectedBinaryData, CollectedData};

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => PioInterruptHandler<peripherals::PIO0>;
        #[cfg(feature = "firmware-usb-supervision")]
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const SYSTEM_CLOCK_HZ: u32 = 125_000_000;
    const SDI12_DATA_PIN: &str = "GP16";
    const SMOKE_BUFFER_BYTES: usize = 256;

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        #[cfg(not(feature = "firmware-usb-supervision"))]
        let _ = &spawner;
        let p = embassy_rp::init(Default::default());
        #[cfg(feature = "firmware-usb-supervision")]
        let usb_supervision_started = spawn_usb_supervision(&spawner, p.USB);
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

        #[cfg(feature = "firmware-usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting recorder smoke");
            wait_usb_supervision_host().await;
            info!("USB CDC recorder supervision connected");
        }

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
            supervise_event(RecorderSmokeEvent::StepStarted { step });
        }

        fn step_skipped(&mut self, step: RecorderSmokeStep, reason: SmokeSkipReason) {
            info!("smoke step skipped: {=str}", step.label());
            supervise_event(RecorderSmokeEvent::StepSkipped { step, reason });
        }

        fn address_query(&mut self, actual: Address) {
            info!("address query response: {=u8}", actual.as_byte());
            supervise_event(RecorderSmokeEvent::AddressQuery { actual });
        }

        fn acknowledged(&mut self, address: Address) {
            info!("acknowledged address: {=u8}", address.as_byte());
            supervise_event(RecorderSmokeEvent::Acknowledged { address });
        }

        fn identification(&mut self, identification: &Identification<'_>) {
            info!(
                "identification: address={=u8} version={}.{}",
                identification.address.as_byte(),
                identification.compatibility.major,
                identification.compatibility.minor
            );
            supervise_event(RecorderSmokeEvent::Identification {
                address: identification.address,
                compatibility: identification.compatibility,
            });
        }

        fn measurement_status(&mut self, kind: MeasurementKind, status: &MeasurementStatus) {
            log_kind("measurement status", kind);
            info!(
                "status: address={=u8} seconds={} count={}",
                status.address.as_byte(),
                status.seconds,
                status.count
            );
            supervise_event(RecorderSmokeEvent::MeasurementStatus {
                kind,
                address: status.address,
                seconds: status.seconds,
                count: status.count,
            });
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
            supervise_event(RecorderSmokeEvent::AsciiCollection {
                kind,
                values: data.values.len(),
                fragments: data.fragments,
            });
        }

        fn continuous_data<const N: usize>(&mut self, crc: bool, response: &DataResponse<N>) {
            info!(
                "continuous data: crc={} address={=u8} values={}",
                crc,
                response.address.as_byte(),
                response.values.len()
            );
            supervise_event(RecorderSmokeEvent::ContinuousData {
                crc,
                address: response.address,
                values: response.values.len(),
            });
        }

        fn metadata<const N: usize>(
            &mut self,
            kind: MeasurementKind,
            parameter: u16,
            response: &MetadataResponse<'_, N>,
        ) {
            log_kind("metadata", kind);
            info!(
                "metadata: parameter={} address={=u8} fields={}",
                parameter,
                response.address.as_byte(),
                response.fields.len()
            );
            supervise_event(RecorderSmokeEvent::Metadata {
                kind,
                parameter,
                address: response.address,
                fields: response.fields.len(),
            });
        }

        fn binary_collection<const N: usize>(&mut self, data: &CollectedBinaryData<N>) {
            info!(
                "binary values={} packets={}",
                data.values.len(),
                data.packets
            );
            supervise_event(RecorderSmokeEvent::BinaryCollection {
                values: data.values.len(),
                packets: data.packets,
                data_type: data.data_type,
            });
        }
    }

    fn supervise_event(_event: RecorderSmokeEvent) {
        #[cfg(feature = "firmware-usb-supervision")]
        {
            let _ = USB_LOG_CHANNEL.try_send(_event);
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

    #[cfg(feature = "firmware-usb-supervision")]
    type UsbDriver = embassy_rp::usb::Driver<'static, peripherals::USB>;
    #[cfg(feature = "firmware-usb-supervision")]
    type UsbDevice = embassy_usb::UsbDevice<'static, UsbDriver>;
    #[cfg(feature = "firmware-usb-supervision")]
    type UsbCdc = embassy_usb::class::cdc_acm::CdcAcmClass<'static, UsbDriver>;

    #[cfg(feature = "firmware-usb-supervision")]
    static USB_LOG_CHANNEL: embassy_sync::channel::Channel<
        embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
        RecorderSmokeEvent,
        32,
    > = embassy_sync::channel::Channel::new();
    #[cfg(feature = "firmware-usb-supervision")]
    static USB_HOST_CONNECTED: embassy_sync::signal::Signal<
        embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
        (),
    > = embassy_sync::signal::Signal::new();

    #[cfg(feature = "firmware-usb-supervision")]
    fn spawn_usb_supervision(
        spawner: &Spawner,
        usb: embassy_rp::Peri<'static, peripherals::USB>,
    ) -> bool {
        use embassy_usb::{Builder, Config};
        use static_cell::StaticCell;

        static CONFIG_DESCRIPTOR: StaticCell<[u8; 256]> = StaticCell::new();
        static BOS_DESCRIPTOR: StaticCell<[u8; 256]> = StaticCell::new();
        static MSOS_DESCRIPTOR: StaticCell<[u8; 256]> = StaticCell::new();
        static CONTROL_BUF: StaticCell<[u8; 64]> = StaticCell::new();
        static CDC_STATE: StaticCell<embassy_usb::class::cdc_acm::State<'static>> =
            StaticCell::new();

        let driver = embassy_rp::usb::Driver::new(usb, Irqs);
        let mut config = Config::new(0xc0de, 0x0012);
        config.manufacturer = Some("sdi12-rs");
        config.product = Some("SDI-12 Pico recorder");
        config.serial_number = Some("sdi12-pico-recorder");

        let mut builder = Builder::new(
            driver,
            config,
            CONFIG_DESCRIPTOR.init([0; 256]),
            BOS_DESCRIPTOR.init([0; 256]),
            MSOS_DESCRIPTOR.init([0; 256]),
            CONTROL_BUF.init([0; 64]),
        );
        let cdc_state = CDC_STATE.init(embassy_usb::class::cdc_acm::State::new());
        let class = embassy_usb::class::cdc_acm::CdcAcmClass::new(&mut builder, cdc_state, 64);
        let usb = builder.build();

        let device_spawned = match usb_device_task(usb) {
            Ok(token) => {
                spawner.spawn(token);
                true
            }
            Err(_) => false,
        };
        let logger_spawned = match usb_log_task(class) {
            Ok(token) => {
                spawner.spawn(token);
                true
            }
            Err(_) => false,
        };
        if !device_spawned {
            error!("failed to spawn USB device task");
        }
        if !logger_spawned {
            error!("failed to spawn USB CDC log task");
        }
        device_spawned && logger_spawned
    }

    #[cfg(feature = "firmware-usb-supervision")]
    async fn wait_usb_supervision_host() {
        USB_HOST_CONNECTED.wait().await;
    }

    #[cfg(feature = "firmware-usb-supervision")]
    #[embassy_executor::task]
    async fn usb_device_task(mut usb: UsbDevice) {
        usb.run().await;
    }

    #[cfg(feature = "firmware-usb-supervision")]
    #[embassy_executor::task]
    async fn usb_log_task(mut class: UsbCdc) {
        loop {
            class.wait_connection().await;
            USB_HOST_CONNECTED.signal(());
            let _ = write_usb_line(&mut class, b"sdi12 recorder supervision connected\r\n").await;
            loop {
                let event = USB_LOG_CHANNEL.receive().await;
                if write_usb_event(&mut class, event).await.is_err() {
                    break;
                }
            }
        }
    }

    #[cfg(feature = "firmware-usb-supervision")]
    async fn write_usb_event(class: &mut UsbCdc, event: RecorderSmokeEvent) -> Result<(), ()> {
        let mut line = String::<128>::new();
        format_usb_event(event, &mut line);
        write_usb_line(class, line.as_bytes()).await
    }

    #[cfg(feature = "firmware-usb-supervision")]
    async fn write_usb_line(class: &mut UsbCdc, bytes: &[u8]) -> Result<(), ()> {
        for chunk in bytes.chunks(64) {
            class.write_packet(chunk).await.map_err(|_| ())?;
        }
        if bytes.len() % 64 == 0 {
            class.write_packet(&[]).await.map_err(|_| ())?;
        }
        Ok(())
    }

    #[cfg(feature = "firmware-usb-supervision")]
    fn format_usb_event(event: RecorderSmokeEvent, out: &mut String<128>) {
        out.clear();
        match event {
            RecorderSmokeEvent::StepStarted { step } => {
                let _ = writeln!(out, "step started: {}", step.label());
            }
            RecorderSmokeEvent::StepSkipped { step, reason: _ } => {
                let _ = writeln!(out, "step skipped: {}", step.label());
            }
            RecorderSmokeEvent::AddressQuery { actual } => {
                let _ = writeln!(out, "address query: {}", char::from(actual.as_byte()));
            }
            RecorderSmokeEvent::Acknowledged { address } => {
                let _ = writeln!(out, "acknowledged: {}", char::from(address.as_byte()));
            }
            RecorderSmokeEvent::Identification {
                address,
                compatibility,
            } => {
                let _ = writeln!(
                    out,
                    "identification: address={} version={}.{}",
                    char::from(address.as_byte()),
                    compatibility.major,
                    compatibility.minor
                );
            }
            RecorderSmokeEvent::MeasurementStatus {
                kind,
                address,
                seconds,
                count,
            } => {
                let _ = write!(out, "measurement status: ");
                write_measurement_kind(out, kind);
                let _ = writeln!(
                    out,
                    " address={} seconds={} count={}",
                    char::from(address.as_byte()),
                    seconds,
                    count
                );
            }
            RecorderSmokeEvent::AsciiCollection {
                kind,
                values,
                fragments,
            } => {
                let _ = write!(out, "ASCII collection: ");
                write_measurement_kind(out, kind);
                let _ = writeln!(out, " values={} fragments={}", values, fragments);
            }
            RecorderSmokeEvent::ContinuousData {
                crc,
                address,
                values,
            } => {
                let _ = writeln!(
                    out,
                    "continuous data: crc={} address={} values={}",
                    crc,
                    char::from(address.as_byte()),
                    values
                );
            }
            RecorderSmokeEvent::Metadata {
                kind,
                parameter,
                address,
                fields,
            } => {
                let _ = write!(out, "metadata: ");
                write_measurement_kind(out, kind);
                let _ = writeln!(
                    out,
                    " parameter={} address={} fields={}",
                    parameter,
                    char::from(address.as_byte()),
                    fields
                );
            }
            RecorderSmokeEvent::BinaryCollection {
                values,
                packets,
                data_type,
            } => {
                let _ = write!(
                    out,
                    "binary collection: values={} packets={} type=",
                    values, packets
                );
                write_binary_type(out, data_type);
                let _ = writeln!(out);
            }
        }
    }

    #[cfg(feature = "firmware-usb-supervision")]
    fn write_measurement_kind(out: &mut String<128>, kind: MeasurementKind) {
        match kind {
            MeasurementKind::Measurement { index, crc } => {
                let _ = write!(out, "M{} crc={}", index, crc);
            }
            MeasurementKind::Concurrent { index, crc } => {
                let _ = write!(out, "C{} crc={}", index, crc);
            }
            MeasurementKind::Continuous { index, crc } => {
                let _ = write!(out, "R{} crc={}", index, crc);
            }
            MeasurementKind::HighVolumeAscii => {
                let _ = write!(out, "HA");
            }
            MeasurementKind::HighVolumeBinary => {
                let _ = write!(out, "HB");
            }
            MeasurementKind::Verification => {
                let _ = write!(out, "V");
            }
        }
    }

    #[cfg(feature = "firmware-usb-supervision")]
    fn write_binary_type(out: &mut String<128>, data_type: Option<BinaryDataType>) {
        let label = match data_type {
            Some(BinaryDataType::I8) => "i8",
            Some(BinaryDataType::I16) => "i16",
            Some(BinaryDataType::I32) => "i32",
            Some(BinaryDataType::F32) => "f32",
            Some(BinaryDataType::F64) => "f64",
            Some(BinaryDataType::InvalidRequest) => "invalid-request",
            Some(BinaryDataType::U8) => "u8",
            Some(BinaryDataType::U16) => "u16",
            Some(BinaryDataType::U32) => "u32",
            Some(BinaryDataType::I64) => "i64",
            Some(BinaryDataType::U64) => "u64",
            None => "mixed-or-none",
        };
        let _ = write!(out, "{label}");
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
