// curl --fail --silent --show-error --no-buffer \
//   http://cyllene.jupiter.lan:8000/v1/audio/speech \
//   -H 'Content-Type: application/json' \
//   -d '{
//     "model": "mlx-community/Qwen3-TTS-12Hz-0.6B-CustomVoice-8bit",
//     "input": "Hello from Cyllene. This audio is being generated and streamed across your local
// network.",
//     "voice": "Ryan",
//     "lang_code": "English",
//     "response_format": "pcm",
//     "stream": true,
//     "streaming_interval": 0.5
//   }'
//

use std::{borrow::Cow, io, pin::pin, time::Duration};

use color_eyre::eyre::{Result, WrapErr, ensure};
use futures::{
    Sink, SinkExt, TryStreamExt,
    io::{AsyncRead, AsyncReadExt},
};
use reqwest::Client;
use roasted_data_streams::udp::{AudioPacketHeader, AudioPacketRef};
use roasted_types::zippy::ZippyAction;
use rubato::{
    Fft, FixedSync, Resampler,
    audioadapter_buffers::{number_to_float::InterleavedNumbers, sample::I16_LE},
};
use serde::{Deserialize, Serialize};
use tokio::{
    net::tcp::OwnedWriteHalf,
    time::{MissedTickBehavior, interval},
};
use url::Url;

use super::AUDIO_CHUNK_BYTES;
use crate::server::driver::send_action;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SpeechRequest<'a> {
    model: &'a str,
    input: &'a str,
    voice: &'a str,
    instruct: &'a str,
    lang_code: &'a str,
    response_format: &'a str,
    stream: bool,
    /// how many chunks to get audio in
    /// For instance, 0.5 is 500ms of audio
    /// 1.0 is 1 second, 1_000ms of audio
    streaming_interval: f32,
}

// 0.6B a bit faster
// const MODEL: &str = "mlx-community/Qwen3-TTS-12Hz-0.6B-CustomVoice-8bit";
const MODEL: &str = "mlx-community/Qwen3-TTS-12Hz-1.7B-CustomVoice-8bit";
const INSTRUCT: &str = "Dry and deadpan. Speak casually, with a short pause before the punchline. Mock the user a little.";
const QWEN_SAMPLE_RATE: usize = 24_000;
const ZIPPY_SAMPLE_RATE: usize = 48_000;
const SAMPLE_BYTES: usize = size_of::<i16>();
const OUTPUT_SAMPLES: usize = AUDIO_CHUNK_BYTES / SAMPLE_BYTES;
const INPUT_SAMPLES: usize = OUTPUT_SAMPLES * QWEN_SAMPLE_RATE / ZIPPY_SAMPLE_RATE;
const INPUT_BYTES: usize = INPUT_SAMPLES * SAMPLE_BYTES;

pub struct QwenTts {
    url: Url,
    client: Client,
}

impl QwenTts {
    pub async fn connect(url: Url) -> Result<Self> {
        let client = Client::builder().build().wrap_err("building Qwen3-TTS HTTP client")?;
        let models_url = url.join("/v1/models").wrap_err("building Qwen3-TTS models URL")?;
        let response = client
            .get(models_url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .wrap_err("connecting to Qwen3-TTS server")?;
        let text = response.text().await?;
        tracing::info!("qwen models {:?}", text);
        Ok(Self { url, client })
    }

    /// Generates speech, flushes it to the sink, and returns the frame count.
    pub async fn speech<'a, S>(
        &self,
        text: &str,
        tcp: &mut OwnedWriteHalf,
        sink: S,
    ) -> Result<usize>
    where
        S: Sink<AudioPacketRef<'a>> + Unpin + 'a,
        S::Error: std::error::Error + Send + Sync + 'static,
    {
        let speech_url =
            self.url.join("/v1/audio/speech").wrap_err("building Qwen3-TTS speech URL")?;
        let response = self
            .client
            .post(speech_url)
            .json(&SpeechRequest {
                model: MODEL,
                instruct: INSTRUCT,
                input: text,
                voice: "Aiden",
                lang_code: "English",
                response_format: "pcm",
                stream: false,
                streaming_interval: 5.0,
            })
            .send()
            .await?
            .error_for_status()?;

        let body = pin!(response.bytes_stream().map_err(io::Error::other).into_async_read());
        send_pcm(body, tcp, sink).await
    }
}

async fn send_pcm<'a, S>(
    mut body: impl AsyncRead + Unpin,
    tcp: &mut OwnedWriteHalf,
    mut sink: S,
) -> Result<usize>
where
    S: Sink<AudioPacketRef<'a>> + Unpin,
    S::Error: std::error::Error + Send + Sync + 'static,
{
    let mut resampler =
        Fft::<f32>::new(QWEN_SAMPLE_RATE, ZIPPY_SAMPLE_RATE, INPUT_SAMPLES, 1, FixedSync::Both)?;
    let mut delay_bytes = resampler.output_delay() * SAMPLE_BYTES;
    let mut input_pcm = Vec::with_capacity(INPUT_BYTES);
    let mut output_pcm = [0; AUDIO_CHUNK_BYTES];
    let mut pending = Vec::with_capacity(2 * AUDIO_CHUNK_BYTES);
    let mut frames = 0;
    let mut cadence = interval(Duration::from_millis(10));
    cadence.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let mut is_action_sent = false;
    loop {
        input_pcm.clear();
        (&mut body).take(INPUT_BYTES as u64).read_to_end(&mut input_pcm).await?;
        if !is_action_sent {
            send_action(&mut *tcp, &ZippyAction::Playback).await?;
            is_action_sent = true;
        }
        let eof = input_pcm.is_empty();
        if eof && pending.is_empty() {
            break;
        }
        ensure!(input_pcm.len() % SAMPLE_BYTES == 0, "Qwen3-TTS returned a partial PCM sample");
        // Pad the last input block and feed one silent block at EOF to drain the filter delay.
        input_pcm.resize(INPUT_BYTES, 0);
        let input =
            InterleavedNumbers::<&[I16_LE], f32>::new_from_bytes(&input_pcm, 1, INPUT_SAMPLES)?;
        let mut output = InterleavedNumbers::<&mut [I16_LE], f32>::new_from_bytes_mut(
            &mut output_pcm,
            1,
            OUTPUT_SAMPLES,
        )?;
        resampler.process_into_buffer(&input, &mut output, None)?;
        pending.extend_from_slice(&output_pcm[std::mem::take(&mut delay_bytes)..]);

        if pending.len() >= AUDIO_CHUNK_BYTES {
            cadence.tick().await;
            sink.send(AudioPacketRef {
                header: AudioPacketHeader { sequence: frames as u16, stream_id: 1 },
                pcm: Cow::Owned(pending.drain(..AUDIO_CHUNK_BYTES).collect()),
            })
            .await?;
            frames += 1;
        }
        if eof {
            break;
        }
    }

    Ok(frames)
}
