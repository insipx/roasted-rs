//! Drives the execution of the Roasted event loop.
//!  - Starts the Gaggimate Listener
//!  - Asks for audio feedback from ESP32/begins conversation sequences
//!  - Handles communication with Ollama local LLM
//!  - Spawned by server upon connection with Zippy

use std::{borrow::Cow, path::PathBuf, time::Duration};

use color_eyre::eyre::{Context, Result};
use futures::TryStreamExt;
use roasted_data_streams::{udp::AudioPacketRef, zippy::ResponseStream};
use roasted_db::Db;
use roasted_types::{
    db::UUID,
    zippy::{ZippyAction, ZippyResponse},
};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    net::{TcpStream, tcp::OwnedWriteHalf},
};
use tokio_util::sync::CancellationToken;
use url::Url;

use super::audio::end_listening;
use crate::{
    features::ShotSummary,
    listeners::{audio::AudioListener, gaggimate::GaggimateListener},
    server::audio::{Ollama, QwenTts},
};

const WEBAI_TWIL: &str = "hf.co/webAI-Official/TwIL-8B:TwIL-8B-Q4_K_M-balanced.gguf";
const QWEN: &str = "qwen3.6:35b";

pub struct RoastedDriver {
    gaggimate: Url,
    responses: ResponseStream<'static>,
    db: PathBuf,
    tcp_write: OwnedWriteHalf,
    audio: AudioListener,
    token: CancellationToken,
    tts_url: Url,
    ollama_url: Url,
}

impl RoastedDriver {
    pub fn new(
        gaggimate: Url,
        socket: TcpStream,
        db: PathBuf,
        audio: AudioListener,
        token: CancellationToken,
        tts_url: Url,
        ollama_url: Url,
    ) -> Self {
        let (read, write) = socket.into_split();
        Self {
            gaggimate,
            responses: ResponseStream::new_tokio(read),
            tcp_write: write,
            db,
            audio,
            token,
            tts_url,
            ollama_url,
        }
    }

    /// Run the driver
    pub async fn run(self) -> Result<()> {
        run(self).await
    }
}

/// Orchestrate the roasted daemon.
/// Spawned when a zippy connects and closes when it disconnects.
async fn run(driver: RoastedDriver) -> Result<()> {
    let RoastedDriver { gaggimate, mut responses, db, mut audio, mut tcp_write, token, .. } =
        driver;
    let mut listener = GaggimateListener::connect(&gaggimate, Duration::from_secs(30)).await?;
    tracing::info!(url = %gaggimate, "connected to gaggimate");

    let mut db = Db::connect(&db)?;
    let tts = QwenTts::connect(driver.tts_url).await?;
    let ollama = Ollama::connect(driver.ollama_url).await?;
    let mut audio_buffer: Vec<AudioPacketRef> = Vec::new();

    loop {
        tokio::select! {
            frames = listener.try_next() => {
                let Some(frames) = frames? else {
                    break;
                };
                let _uuid = db.record_frames(&frames)?;
                let summary = ShotSummary::compute(&frames);
                tracing::info!("\n----------------- {summary} -----------------\n----------------------------------");
                let text = ollama.prompt(WEBAI_TWIL, &summary).await?;
                tracing::info!("{text}");
                send_action(&mut tcp_write, &ZippyAction::Playback).await?;
                let frames = tts.speech(&text, audio.sink()).await?;
                send_action(&mut tcp_write, &ZippyAction::EndPlayback { frames }).await?;
                tracing::info!("speech fed");
                // conversation sequence
            },
            audio = audio_frame(&mut audio, &mut audio_buffer) => {
                if audio?.is_none() {
                    break;
                }
            },
            response = responses.try_next() => {
                let Some(response) = response.wrap_err("while reading tcp connection from daemon to zippy")? else {
                    break;
                };
                match response {
                    ZippyResponse::EndListening { uuid, last_sequence_id, .. } => {
                        let uuid = UUID::from(uuid::Uuid::from_bytes(uuid));
                        end_listening(&mut audio, &mut audio_buffer, &mut tcp_write, uuid, last_sequence_id).await?;
                    },
                    ZippyResponse::Die => {
                        tracing::info!("Zippy shutting down");
                        return Ok(());
                    }
                    r => tracing::info!("got a zippy response {:?}", r),
                }
            },
            _ = token.cancelled() => {
                audio.close();
                break;
            }
        }
    }
    Ok(())
}

pub(super) async fn audio_frame(
    audio: &mut AudioListener,
    buf: &mut Vec<AudioPacketRef<'static>>,
) -> Result<Option<()>> {
    let Some((header, pcm)) = audio.try_next().await? else {
        return Ok(None);
    };
    buf.push(AudioPacketRef { header, pcm: Cow::Owned(pcm.into_vec()) });
    Ok(Some(()))
}

#[allow(unused)]
/// start the audio listen sequence
async fn listen_for_shot_remarks(write: impl AsyncWrite + Unpin, uuid: &UUID) -> Result<()> {
    send_action(write, &ZippyAction::Listen { uuid: *uuid.0.as_bytes() }).await
}

pub(super) async fn send_action(
    mut write: impl AsyncWrite + Unpin,
    action: &ZippyAction,
) -> Result<()> {
    let mut buffer = [0u8; std::mem::size_of::<ZippyAction>()];
    let cmd = postcard::to_slice_cobs(action, &mut buffer)?;
    write.write_all(cmd).await?;
    Ok(())
}
