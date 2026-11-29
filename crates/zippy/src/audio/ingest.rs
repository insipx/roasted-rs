use anyhow::{Result, anyhow, bail};
use backon::{ExponentialBuilder, RetryableWithContext};
use embassy_sync::{
    blocking_mutex::raw::NoopRawMutex,
    zerocopy_channel::{Receiver, Sender},
};
use embassy_time::{Duration, Instant};
use es7210::{CodecConfig, I2sBits, I2sFormat, MicBias, MicGain};
use esp_hal::{
    Async,
    dma::DmaRxStreamBuf,
    i2c::master::{Config, I2c},
    i2s::master::{Channels, DataFormat, I2s, I2sRxDmaTransfer, TdmConfig},
    peripherals::{DMA_CH0, GPIO10, GPIO11, GPIO12, GPIO13, GPIO14, GPIO15, I2C0, I2S0},
    time::Rate,
};

use crate::{configuration::I2C_ADDRESS, eventbus::Events};

#[derive(Copy, Clone)]
pub struct AudioChunk {
    /// Order of this chunk in the audio stream
    pub sequence: u16,
    /// chunk of 16-bit PCM, 10ms of audio at 24 kHz mono
    pub pcm: [u8; 960],
}

impl AudioChunk {
    pub fn new(sequence: u16) -> Self {
        Self { sequence, pcm: [0u8; 960] }
    }
}

pub type IngestReceiver<'a> = Receiver<'a, NoopRawMutex, AudioChunk>;

pub type IngestSender<'a> = Sender<'a, NoopRawMutex, AudioChunk>;

#[derive(bon::Builder)]
pub struct MicrophoneGpio {
    gpio10: GPIO10<'static>,
    gpio11: GPIO11<'static>,
    gpio12: GPIO12<'static>,
    gpio13: GPIO13<'static>,
    gpio14: GPIO14<'static>,
    gpio15: GPIO15<'static>,
}

struct Args<'a> {
    i2s: &'a mut I2S0<'static>,
    i2c: &'a mut I2C0<'static>,
    dma: &'a mut DMA_CH0<'static>,
    gpio: &'a mut MicrophoneGpio,
    /// channel to the network task
    tx: &'a mut IngestSender<'static>,
    dma_buf: Option<DmaRxStreamBuf>,
    attempt: usize,
}

#[embassy_executor::task]
pub async fn ingest(
    mut i2s: I2S0<'static>,
    mut i2c: I2C0<'static>,
    mut gpio: MicrophoneGpio,
    mut dma: DMA_CH0<'static>,
    mut tx: IngestSender<'static>,
) {
    let buf = esp_hal::dma_rx_stream_buffer!(7680, 960);
    tracing::info!("starting Audio ingest");
    let args = Args {
        i2s: &mut i2s,
        i2c: &mut i2c,
        dma: &mut dma,
        gpio: &mut gpio,
        tx: &mut tx,
        dma_buf: Some(buf),
        attempt: 0,
    };

    let (_, task) = {
        async |mut args| {
            let result = run(&mut args).await;
            args.attempt += 1;
            (args, result)
        }
    }
    .retry(ExponentialBuilder::default().without_max_times())
    .sleep(backon::EmbassySleeper)
    .context(args)
    .notify(|err: &anyhow::Error, dur: core::time::Duration| {
        tracing::info!("encountered `{err}` retrying after {dur:?}");
    })
    .await;

    if let Err(e) = task {
        panic!("unrecoverable error occured in net task {e}");
    }
}

async fn run(args: &mut Args<'_>) -> Result<()> {
    let Args { i2s, dma, i2c, gpio, tx, dma_buf, .. } = args;

    // setup the ES7210 chip (for microphone) and i2c bus (at address 0x40, 0x41, 0x43)
    let config = TdmConfig::new_tdm_philips()
        .with_sample_rate(Rate::from_hz(48_000))
        .with_data_format(DataFormat::Data16Channel16)
        .with_channels(Channels::LEFT);
    let mut i2c = I2c::new(i2c.reborrow(), Config::default().with_frequency(Rate::from_khz(100)))?
        .with_scl(gpio.gpio10.reborrow())
        .with_sda(gpio.gpio11.reborrow());
    let codec = es7210::Es7210::new(I2C_ADDRESS);
    let cfg = CodecConfig {
        sample_rate_hz: 48_000,
        mclk_ratio: 256,
        i2s_format: I2sFormat::I2S,
        bit_width: I2sBits::Bits16,
        mic_bias: MicBias::V2_55,
        mic_gain: MicGain::Gain18dB,
        tdm_enable: false,
    };
    codec.config_codec(&mut i2c, &cfg).map_err(|_| anyhow!("codec configuration failed"))?;
    let i2s = I2s::new(i2s.reborrow(), dma.reborrow(), config)?.into_async();
    let mut rx = i2s
        .with_mclk(gpio.gpio12.reborrow())
        .i2s_rx
        .with_bclk(gpio.gpio13.reborrow())
        .with_ws(gpio.gpio14.reborrow())
        .with_din(gpio.gpio15.reborrow())
        .build();

    let mut subscriber = crate::eventbus::subscriber()?;
    let publisher = crate::eventbus::publisher()?;
    loop {
        match subscriber.next_message_pure().await {
            Events::BeginListening => {
                let buf = dma_buf.take().unwrap();
                // if read fails we're left with dangling point for dma_buf.
                // The question is: how can a rx.read(buf) fail here?
                let mut capture = match rx.read(buf) {
                    Err((e, _rx, buf)) => {
                        *dma_buf = Some(buf);
                        bail!("{e:?}");
                    }
                    Ok(c) => c,
                };
                let result = capture_audio_for(Duration::from_secs(10), tx, &mut capture).await;
                let (new_rx, buf) = capture.stop();
                *dma_buf = Some(buf);
                rx = new_rx;
                let last_sequence_id = result?;
                publisher
                    .publish_immediate(Events::EndListening { stream_id: 0, last_sequence_id });
            }
            _ => continue,
        }
        args.attempt = 0;
    }
}

/// Capture 'Duration' of audio
/// returns the last sequence id
async fn capture_audio_for(
    capture_duration: Duration,
    tx: &mut IngestSender<'_>,
    capture: &mut I2sRxDmaTransfer<'_, Async, DmaRxStreamBuf>,
) -> Result<u16> {
    tracing::info!(capture_duration_ms = capture_duration.as_millis(), "listening for audio");
    // | Size                            | Capture time           |
    // |---------------------------------|------------------------|
    // | 960 bytes per DMA block         | 5 ms                   |
    // | 1,920 bytes in the audio array  | 10 ms                  |
    // | 7,680 bytes in the DMA ring     | 40 ms                  |
    let mut audio = [0u8; 960];
    let mut now = Instant::now();
    let until = now + capture_duration;
    let mut sequence = 0;
    let mut failed_sends = 0;
    while now <= until {
        let mut filled = 0;
        while filled < audio.len() {
            if capture.available_bytes() == 0 {
                capture
                    .wait_for_available_async()
                    .await
                    .map_err(|e| anyhow!("failed to wait for available bytes from ES7210 {e:?}"))?;
            }
            // I2sRxDmaTransfer derefs to DmaRxStreamBufView as DmaRxStreamBufView is the
            // DmaRxBuffer implementation for 'Buf' generic on I2sRxDmaTransfer.
            // https://docs.espressif.com/projects/rust/esp-hal/1.2.0/esp32s3/esp_hal/dma/struct.DmaRxStreamBufView.html
            filled += capture.pop(&mut audio[filled..]);
        }
        // using the async version waits for queue to open a slot which fills up the dma queue and
        // then we run into an error
        if let Some(buf) = tx.try_send() {
            *buf = AudioChunk { sequence, pcm: audio };
            tx.send_done();
        } else {
            failed_sends += 1;
        }
        sequence += 1;
        now = Instant::now();
    }
    tracing::info!(failed_sends, capture_duration = capture_duration.as_millis(), "audio captured");
    Ok(sequence)
}
