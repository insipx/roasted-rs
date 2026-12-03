#![no_std]
#![no_main]
#![feature(allocator_api)]

mod actions;
mod audio;
mod configuration;
mod db;
mod error;
mod eventbus;
mod net;
mod psa;
mod serial;

use alloc::vec::Vec;

use anyhow::Result;
use crypto_common::rand_core::Rng;
use embassy_executor::Spawner;
use embassy_net::Config;
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, zerocopy_channel,
};
use embassy_time::Timer;
use esp_alloc::EspHeap;
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    peripherals::{
        DMA_CH0, FROM_CPU_INTR0, GPIO10, GPIO11, GPIO12, GPIO13, GPIO14, GPIO15, GPIO16, HMAC,
        I2C0, I2S0, TIMG0, WIFI,
    },
    psram::{Psram, PsramConfig},
    rng::{Trng, TrngSource},
    timer::timg::TimerGroup,
};
use esp_radio::wifi::ControllerConfig;
use esp_storage::FlashStorage;
use static_cell::StaticCell;

use crate::{
    audio::{AudioChunk, MicrophoneGpio},
    db::{Database, EncryptionKey},
    eventbus::{INGEST, OUTPUT},
};

extern crate alloc;

esp_bootloader_esp_idf::esp_app_desc!();

// NOTE: DHCP and DNS need one socket slot if enabled. This is why we're provisioning space for 3
// sockets here: one for DHCP, one for DNS, and one for your code (e.g. TCP). If you use more
// sockets you must increase this. If you don't enable DHCP or DNS you can decrease it. https://docs.rs/embassy-net/latest/embassy_net/struct.Stack.html#example
// DHCP, DNS, the TCP control channel, and the UDP audio channel each need a slot.
static NET_RESOURCES: StaticCell<embassy_net::StackResources<4>> = StaticCell::new();

static PSRAM_HEAP: EspHeap = EspHeap::empty();

#[esp_rtos::main]
async fn main(spawner: Spawner) -> () {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    esp_alloc::heap_allocator!(
        #[esp_hal::ram(reclaimed)]
        size: 64 * 1024
    );
    esp_alloc::heap_allocator!(size: 36 * 1024);
    // PSRAM for audio network channels
    let psram = Psram::new(peripherals.PSRAM, PsramConfig::default());
    let (start, size) = psram.raw_parts();
    assert!(size > 0, "PSRAM init failed");
    unsafe {
        PSRAM_HEAP.add_region(esp_alloc::HeapRegion::new(
            start,
            size,
            esp_alloc::MemoryCapability::External.into(),
        ));
    }

    esp_println::logger::init_logger(log::LevelFilter::Debug);
    tracing::info!(firmware_version = env!("CARGO_PKG_VERSION"), "starting Zippy");

    let uart = esp_hal::uart::Uart::new(peripherals.UART0, Default::default())
        .expect("UART init failed")
        .with_rx(peripherals.GPIO5)
        .with_tx(peripherals.GPIO6)
        .into_async();

    let db = FlashStorage::new(peripherals.FLASH);
    // need to register a TrngSource and keep it alive during execution.
    let _entropy = TrngSource::new(peripherals.RNG, peripherals.ADC1);

    if let Err(e) = run()
        .spawner(spawner)
        .timer(peripherals.TIMG0)
        .cpu(peripherals.FROM_CPU_INTR0)
        .rw(uart)
        .db(db)
        .hmac(peripherals.HMAC)
        .wifi(peripherals.WIFI)
        .i2s(peripherals.I2S0)
        .i2c(peripherals.I2C0)
        .gpio10(peripherals.GPIO10)
        .gpio11(peripherals.GPIO11)
        .gpio12(peripherals.GPIO12)
        .gpio13(peripherals.GPIO13)
        .gpio14(peripherals.GPIO14)
        .gpio15(peripherals.GPIO15)
        .gpio16(peripherals.GPIO16)
        .dma(peripherals.DMA_CH0)
        .call()
        .await
    {
        panic!("Zippy failed: {e:?}");
    }

    let mut subscriber =
        crate::eventbus::subscriber().expect("must be enough subscribers allocated");
    loop {
        let _ = match subscriber.next_message_pure().await {
            eventbus::Events::Die => {
                tracing::info!("shutting down in 1 second..");
                Timer::after_millis(1_000).await;
                tracing::info!("bye! Have a good one.");
                break;
            }
            _ => continue,
        };
    }
}

#[bon::builder]
async fn run(
    spawner: Spawner,
    timer: TIMG0<'static>,
    cpu: FROM_CPU_INTR0<'static>,
    rw: esp_hal::uart::Uart<'static, esp_hal::Async>,
    db: FlashStorage<'static>,
    hmac: HMAC<'static>,
    wifi: WIFI<'static>,
    i2s: I2S0<'static>,
    i2c: I2C0<'static>,
    gpio10: GPIO10<'static>,
    gpio11: GPIO11<'static>,
    gpio12: GPIO12<'static>,
    gpio13: GPIO13<'static>,
    gpio14: GPIO14<'static>,
    gpio15: GPIO15<'static>,
    gpio16: GPIO16<'static>,
    dma: DMA_CH0<'static>,
) -> Result<()> {
    let timg0 = TimerGroup::new(timer);
    esp_rtos::start(timg0.timer0, cpu);
    psa::init()?;

    // init serial connection
    tracing::info!("spawning tasks");
    static COMMANDS: Channel<CriticalSectionRawMutex, roasted_types::zippy::ZippyAction, 8> =
        Channel::new();
    let (uart_rx, uart_tx) = rw.split();
    let uart = serial::UartCli::builder().uart_rx(uart_rx).tx(COMMANDS.dyn_sender()).build();
    spawner.spawn(serial::cli_driver(uart)?);

    // init the actions runner
    let key = EncryptionKey::hmac(hmac)?;
    let db = Database::new(db, key)?;
    let read_db = db.reader();
    let cmds = actions::CommandExecutor::builder()
        .db(db)
        .uart_tx(uart_tx)
        .rx(COMMANDS.dyn_receiver())
        .build()?;
    spawner.spawn(actions::run(cmds)?);

    // init wifi
    let wifi_config = ControllerConfig::default().with_tx_queue_size(12).with_rx_queue_size(12);
    let mut controller = esp_radio::wifi::WifiController::new(wifi, wifi_config)?;
    controller.set_max_tx_power(60)?;
    spawner.spawn(net::wifi(controller, read_db.clone())?);
    let driver = esp_radio::wifi::Interface::station();
    let mut dhcp = embassy_net::DhcpConfig::default();
    let hostname = heapless::String::try_from(crate::configuration::net::HOSTNAME).expect("static");
    dhcp.hostname = Some(hostname);
    let config = Config::dhcpv4(dhcp);
    let mut rng = Trng::try_new().expect("enabled source in main()");
    let seed = rng.next_u64();
    let (stack, runner) = embassy_net::new(
        driver,
        config,
        NET_RESOURCES.init(embassy_net::StackResources::new()),
        seed,
    );
    spawner.spawn(net::bg_runner(runner)?);

    // init audio ingest task
    static INGEST_BUF: StaticCell<Vec<AudioChunk, &'static EspHeap>> = StaticCell::new();
    let mut ingest_buf: Vec<AudioChunk, &'static EspHeap> = Vec::with_capacity_in(10, &PSRAM_HEAP);
    ingest_buf.resize(10, AudioChunk::new(0));
    let ingest_buf = INGEST_BUF.init(ingest_buf);
    let ingest = INGEST.init(zerocopy_channel::Channel::new(ingest_buf));
    let (ingest_tx, ingest_rx) = ingest.split();

    static OUTPUT_BUF: StaticCell<Vec<AudioChunk, &'static EspHeap>> = StaticCell::new();
    let mut output_buf: Vec<AudioChunk, &'static EspHeap> = Vec::with_capacity_in(10, &PSRAM_HEAP);
    output_buf.resize(10, AudioChunk::new(0));
    let output_buf = OUTPUT_BUF.init(output_buf);
    let output = OUTPUT.init(zerocopy_channel::Channel::new(output_buf));
    let (output_tx, output_rx) = output.split();

    // setup audio and network pairs
    spawner.spawn(net::net(stack, read_db, ingest_rx, output_tx, COMMANDS.dyn_sender())?);
    let mic_gpio = MicrophoneGpio::builder()
        .gpio10(gpio10)
        .gpio11(gpio11)
        .gpio12(gpio12)
        .gpio13(gpio13)
        .gpio14(gpio14)
        .gpio15(gpio15)
        .gpio16(gpio16)
        .build();
    spawner.spawn(audio::audio(i2s, i2c, mic_gpio, dma, ingest_tx, output_rx)?);
    Ok(())
}
