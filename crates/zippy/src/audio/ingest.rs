use alloc::collections::VecDeque;
use core::future;

use anyhow::{Result, anyhow};
use backon::{ExponentialBuilder, RetryableWithContext};
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_sync::{
    blocking_mutex::raw::NoopRawMutex,
    zerocopy_channel::{Receiver, Sender},
};
use embassy_time::{Duration, Instant, Timer};
use esp_alloc::EspHeap;
use esp_hal::{
    Async,
    dma::{DmaRxStreamBuf, DmaTxStreamBuf},
    i2c::master::{Config, I2c},
    i2s::master::{I2sRxDmaTransfer, I2sTxDmaTransfer},
    peripherals::{DMA_CH0, GPIO10, GPIO11, GPIO12, GPIO13, GPIO14, GPIO15, GPIO16, I2C0, I2S0},
    time::Rate,
};

use super::audio_chips::*;
use crate::{
    PSRAM_HEAP,
    configuration::{AUDIO_CHUNK_BYTES, MIN_BUFFER_MS},
    eventbus::{Events, PLAYBACK_END},
};

const DMA_BUFFER_BYTES: usize = 7680;

#[derive(Copy, Clone)]
pub struct AudioChunk {
    /// Order of this chunk in the audio stream
    pub sequence: u16,
    /// chunk of 16-bit PCM, 10ms of audio at 24 kHz mono
    pub pcm: [u8; AUDIO_CHUNK_BYTES],
}

impl AudioChunk {
    pub fn new(sequence: u16) -> Self {
        Self { sequence, pcm: [0u8; AUDIO_CHUNK_BYTES] }
    }
}

pub type IngestReceiver<'a> = Receiver<'a, NoopRawMutex, AudioChunk>;
pub type IngestSender<'a> = Sender<'a, NoopRawMutex, AudioChunk>;

pub type OutputReceiver<'a> = Receiver<'a, NoopRawMutex, AudioChunk>;
pub type OutputSender<'a> = Sender<'a, NoopRawMutex, AudioChunk>;

#[derive(bon::Builder)]
pub struct MicrophoneGpio {
    pub gpio10: GPIO10<'static>,
    pub gpio11: GPIO11<'static>,
    pub gpio12: GPIO12<'static>,
    pub gpio13: GPIO13<'static>,
    pub gpio14: GPIO14<'static>,
    pub gpio15: GPIO15<'static>,
    pub gpio16: GPIO16<'static>,
}

struct Args<'a> {
    /// i2s peripheral
    i2s: &'a mut I2S0<'static>,
    /// i2c peripheral
    i2c: &'a mut I2C0<'static>,
    /// DMA peripheral
    dma: &'a mut DMA_CH0<'static>,
    /// required GPIO pins
    gpio: &'a mut MicrophoneGpio,
    /// send buffer for audio to UDP network task
    tx: &'a mut IngestSender<'static>,
    /// Receive buffer for audio from UDP network task
    rx: &'a mut OutputReceiver<'static>,
    /// Receive buffer for audio from microphone
    recv_buf: Option<DmaRxStreamBuf>,
    /// Send buffer for audio into DMA
    send_buf: Option<DmaTxStreamBuf>,
    /// whether the boot tone was attempted
    boot_tone_attempted: bool,
    /// maint task run attempts
    attempt: usize,
    /// Current volume level
    volume: u8,
}

#[embassy_executor::task]
pub async fn audio(
    mut i2s: I2S0<'static>,
    mut i2c: I2C0<'static>,
    mut gpio: MicrophoneGpio,
    mut dma: DMA_CH0<'static>,
    mut tx: IngestSender<'static>,
    mut rx: OutputReceiver<'static>,
) {
    let recv_buf = esp_hal::dma_rx_stream_buffer!(DMA_BUFFER_BYTES, AUDIO_CHUNK_BYTES);
    let send_buf = esp_hal::dma_tx_stream_buffer!(DMA_BUFFER_BYTES, AUDIO_CHUNK_BYTES);
    // let tracing::info!("starting audio ingest");
    let args = Args {
        i2s: &mut i2s,
        i2c: &mut i2c,
        dma: &mut dma,
        gpio: &mut gpio,
        tx: &mut tx,
        rx: &mut rx,
        recv_buf: Some(recv_buf),
        send_buf: Some(send_buf),
        boot_tone_attempted: false,
        attempt: 0,
        volume: 75,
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
    let Args {
        i2s, dma, i2c, gpio, tx, rx, recv_buf, send_buf, boot_tone_attempted, volume, ..
    } = args;

    // setup the ES7210 chip (for microphone) and i2c bus (at address 0x40, 0x41, 0x43)
    let mut i2c = I2c::new(i2c.reborrow(), Config::default().with_frequency(Rate::from_khz(100)))?
        .with_scl(gpio.gpio10.reborrow())
        .with_sda(gpio.gpio11.reborrow())
        .into_async();
    configure_es7210(&mut i2c)?;
    let es8311 = configure_es8311(&mut i2c, *volume)?;
    configure_tca9555(&mut i2c).await?;

    if !*boot_tone_attempted {
        tracing::info!("speaker amp enabled");
        // give some room before test beep.
        Timer::after_millis(400).await;
        let i2s_tx = init_tx(
            i2s.reborrow(),
            dma.reborrow(),
            gpio.gpio12.reborrow(),
            gpio.gpio13.reborrow(),
            gpio.gpio14.reborrow(),
            gpio.gpio16.reborrow(),
        )?;
        *boot_tone_attempted = true;
        // One cycle of a 1 kHz sine wave at 48 kHz, with a peak of 3,000.
        const SINE_CYCLE: [i16; 48] = [
            0, 392, 776, 1148, 1500, 1826, 2121, 2380, 2598, 2772, 2898, 2974, 3000, 2974, 2898,
            2772, 2598, 2380, 2121, 1826, 1500, 1148, 776, 392, 0, -392, -776, -1148, -1500, -1826,
            -2121, -2380, -2598, -2772, -2898, -2974, -3000, -2974, -2898, -2772, -2598, -2380,
            -2121, -1826, -1500, -1148, -776, -392,
        ];
        let mut tone = esp_hal::dma_loop_buffer!(10 * SINE_CYCLE.len() * size_of::<i16>());
        for (bytes, sample) in tone.chunks_exact_mut(2).zip(SINE_CYCLE.iter().cycle()) {
            bytes.copy_from_slice(&sample.to_le_bytes());
        }
        tracing::info!("playing speaker test tone");
        let playback = i2s_tx
            .write(tone)
            .map_err(|(err, _, _)| anyhow!("failed to start speaker test tone: {err:?}"))?;
        Timer::after_millis(250).await;
        let _ = playback.stop();
    }

    let mut subscriber = crate::eventbus::subscriber()?;
    let publisher = crate::eventbus::publisher()?;
    loop {
        match subscriber.next_message_pure().await {
            Events::BeginListening { uuid } => {
                let gpio12 = gpio.gpio12.reborrow();
                let gpio13 = gpio.gpio13.reborrow();
                let gpio14 = gpio.gpio14.reborrow();
                let gpio15 = gpio.gpio15.reborrow();
                let i2s = i2s.reborrow();
                let dma = dma.reborrow();

                let i2s_rx = init_rx(i2s, dma, gpio12, gpio13, gpio14, gpio15)?;
                let buf = recv_buf.take().unwrap();
                // if read fails we're left with dangling point for recv_buf.
                // The question is: how can a rx.read(buf) fail here?
                let mut capture = i2s_rx.read(buf).map_err(|(err, _rx, buf)| {
                    *recv_buf = Some(buf);
                    anyhow!("failed to start I²S RX DMA: {err:?}")
                })?;
                let result = capture_audio_for(Duration::from_secs(10), tx, &mut capture).await;
                let (_i2s_rx, buf) = capture.stop();
                *recv_buf = Some(buf);
                let last_sequence_id = result?;
                publisher.publish_immediate(Events::EndListening {
                    uuid,
                    stream_id: 0,
                    last_sequence_id,
                });
            }
            Events::BeginOutput => {
                tracing::info!("starting output");
                // use a timeout to stop receiving when we haven't received a frame
                let timeout = Duration::from_millis(1_000);
                // keep a ~100ms buffer before beginning playback for smoothness
                let mut ordered_buffer = VecDeque::with_capacity_in(500, &PSRAM_HEAP);
                let prefill = MIN_BUFFER_MS as usize / 10;
                buffer_audio(prefill, timeout.clone(), rx, &mut ordered_buffer).await?;
                let mut buf = send_buf.take().unwrap();
                let items = DMA_BUFFER_BYTES / AUDIO_CHUNK_BYTES;
                for chunk in ordered_buffer.drain(..items) {
                    buf.push(&chunk.pcm);
                }
                let gpio12 = gpio.gpio12.reborrow();
                let gpio13 = gpio.gpio13.reborrow();
                let gpio14 = gpio.gpio14.reborrow();
                let gpio16 = gpio.gpio16.reborrow();
                let i2s = i2s.reborrow();
                let dma = dma.reborrow();

                let i2s_tx = init_tx(i2s, dma, gpio12, gpio13, gpio14, gpio16)?;
                let mut playback = i2s_tx.write(buf).map_err(|(err, _tx, buf)| {
                    *send_buf = Some(buf);
                    anyhow!("failed to start I²S TX DMA: {err:?}")
                })?;
                play_audio(rx, &mut playback, ordered_buffer).await?;
                let (_, buf) = playback.stop();
                *send_buf = Some(buf);
            }
            Events::VolumeUp => {
                *volume += 5;
                es8311
                    .volume_set(&mut i2c, *volume, None)
                    .map_err(|err| anyhow!("ES8311 Volume setup failed: {err:?}"))?;
            }
            Events::VolumeDown => {
                *volume -= 5;
                es8311
                    .volume_set(&mut i2c, *volume, None)
                    .map_err(|err| anyhow!("ES8311 Volume setup failed: {err:?}"))?;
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
    let mut audio = [0u8; AUDIO_CHUNK_BYTES];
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

// buffer audio for smooth playback
// # Arguments
// `frames` - number of frames to buffer. 1 frame = 10ms
// `timeout` - timeout to wait before callling it quits (in between frames)
// `rx` - zerocopy channel receiver from UDP task
async fn buffer_audio(
    frames: usize,
    timeout: Duration,
    rx: &mut OutputReceiver<'_>,
    ring: &mut VecDeque<AudioChunk, &'static EspHeap>,
) -> Result<()> {
    tracing::info!(frames, timeout = ?timeout, "buffering audio");
    while ring.len() <= frames {
        match select(rx.receive(), Timer::after(timeout)).await {
            Either::First(audio) => {
                match ring.binary_search_by_key(&audio.sequence, |a: &AudioChunk| a.sequence) {
                    Err(index) => ring.insert(index, *audio),
                    // an "Ok(index)" would indicate a duplicate element. probably impossible?
                    // should be able to ignore.
                    Ok(_index) => (),
                }
                rx.receive_done();
            }
            // timed out
            Either::Second(_) => {
                anyhow::bail!("audio timed out before playback began")
            }
        }
    }
    Ok(())
}

async fn end_signal(now: Instant, total_frames: &mut Option<usize>) {
    if total_frames.is_none() {
        *total_frames = Some(PLAYBACK_END.wait().await);
    }
    let frames = total_frames.as_ref().unwrap();
    let deadline = now + Duration::from_millis((frames * 10) as u64);
    // each frame is ~10ms
    Timer::at(deadline).await
}
/// Play audio to the speaker.
///
/// # Arguments
/// `frames` : the total number of audio frames to play
/// `timeout`: stop playback after this [`Duration`] if `frames` is not hit
/// `rx`: zerocopy channel communication with the Network task where Udp exists
/// `playback` the Dma transfer buf for playback to audio device/chip/driver
async fn play_audio(
    rx: &mut OutputReceiver<'_>,
    playback: &mut I2sTxDmaTransfer<'_, Async, DmaTxStreamBuf>,
    mut ring: VecDeque<AudioChunk, &'static EspHeap>,
) -> Result<()> {
    let now = Instant::now();
    tracing::info!("playing back audio");
    let mut empty_count = 0;
    let mut total_frames = None;
    loop {
        match select3(end_signal(now, &mut total_frames), rx.receive(), async {
            if ring.is_empty() {
                empty_count += 1;
                tracing::info!(empty_count, "ring buffer empty");
                return future::pending().await;
            } else {
                while playback.available_bytes() == 0 {
                    playback
                        .wait_for_available_async()
                        .await
                        .map_err(|e| anyhow!("no available space in playback buffer {e:?}"))?;
                }
            }
            Ok::<_, anyhow::Error>(())
        })
        .await
        {
            // timed out, stop receiving audio
            Either3::First(_) => {
                tracing::info!("audio timed out");
                break;
            }
            Either3::Second(audio) => {
                match ring.binary_search_by_key(&audio.sequence, |a: &AudioChunk| a.sequence) {
                    Err(index) => ring.insert(index, *audio),
                    // an "Ok(index)" would indicate a duplicate element. probably impossible?
                    // should be able to ignore.
                    Ok(_index) => (),
                }
                rx.receive_done();
            }
            // dma has bytes available
            Either3::Third(_) => {
                if let Some(frame) = ring.pop_front() {
                    let mut written = 0;
                    while written < frame.pcm.len() {
                        written += playback.push(&frame.pcm[written..]);
                        if playback.available_bytes() == 0 {
                            playback.wait_for_available_async().await.map_err(|e| {
                                anyhow!(
                                    "failed to wait for available space in playback buffer {e:?}"
                                )
                            })?;
                        }
                    }
                }
            }
        }
    }
    tracing::info!("audio played");
    Ok(())
}
