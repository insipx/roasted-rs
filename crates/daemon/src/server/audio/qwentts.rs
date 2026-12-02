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

use std::time::Duration;

use color_eyre::eyre::{Result, WrapErr};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SpeechRequest {
    model: String,
    input: String,
    voice: String,
    lang_code: String,
    response_format: String,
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
        client
            .get(models_url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .wrap_err("connecting to Qwen3-TTS server")?;

        Ok(Self { url, client })
    }
}
