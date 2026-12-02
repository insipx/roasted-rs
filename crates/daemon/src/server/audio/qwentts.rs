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

use std::{borrow::Cow, pin::pin, time::Duration};

use color_eyre::eyre::{Result, WrapErr, ensure};
use futures::{Sink, SinkExt, TryStreamExt};
use reqwest::Client;
use roasted_data_streams::udp::{AudioPacketHeader, AudioPacketRef};
use serde::{Deserialize, Serialize};
use url::Url;

use super::AUDIO_CHUNK_BYTES;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SpeechRequest<'a> {
    model: &'a str,
    input: &'a str,
    voice: &'a str,
    lang_code: &'a str,
    response_format: &'a str,
    stream: bool,
    /// how many chunks to get audio in
    /// For instance, 0.5 is 500ms of audio
    /// 1.0 is 1 second, 1_000ms of audio
    streaming_interval: f32,
}

const MODEL: &str = "mlx-community/Qwen3-TTS-12Hz-0.6B-CustomVoice-8bit";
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
    pub async fn speech<'a, S>(&self, text: &str, mut sink: S) -> Result<usize>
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
                input: text,
                voice: "Ryan",
                lang_code: "English",
                response_format: "pcm",
                stream: true,
                streaming_interval: 2.0,
            })
            .send()
            .await?
            .error_for_status()?;

        let mut body = pin!(response.bytes_stream());
        // Half a packet of 24 kHz PCM becomes a full packet at 48 kHz.
        let input_packet_bytes = AUDIO_CHUNK_BYTES / 2;
        let mut pcm = Vec::with_capacity(input_packet_bytes);
        let mut frames = 0;
        while let Some(bytes) = body.try_next().await? {
            let mut remaining = bytes.as_ref();
            while !remaining.is_empty() {
                let len = (input_packet_bytes - pcm.len()).min(remaining.len());
                pcm.extend_from_slice(&remaining[..len]);
                remaining = &remaining[len..];
                if pcm.len() == input_packet_bytes {
                    sink.feed(AudioPacketRef {
                        header: AudioPacketHeader { sequence: frames as u16, stream_id: 1 },
                        pcm: Cow::Owned(duplicate_samples(&pcm)),
                    })
                    .await?;
                    pcm.clear();
                    frames += 1;
                }
            }
        }

        if !pcm.is_empty() {
            ensure!(pcm.len() % 2 == 0, "Qwen3-TTS returned a partial PCM sample");
            pcm.resize(input_packet_bytes, 0);
            sink.feed(AudioPacketRef {
                header: AudioPacketHeader { sequence: frames as u16, stream_id: 1 },
                pcm: Cow::Owned(duplicate_samples(&pcm)),
            })
            .await?;
            frames += 1;
        }

        sink.flush().await?;
        Ok(frames)
    }
}

fn duplicate_samples(pcm: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(pcm.len() * 2);
    for sample in pcm.chunks_exact(2) {
        output.extend_from_slice(sample);
        output.extend_from_slice(sample);
    }
    output
}
