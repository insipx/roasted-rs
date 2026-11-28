//! Drives the execution of the Roasted event loop.
//!  - Starts the Gaggimate Listener
//!  - Asks for audio feedback from ESP32/begins conversation sequences
//!  - Handles communication with Ollama local LLM
//!  - Spawned by server upon connection with Zippy

use std::{path::PathBuf, time::Duration};

use color_eyre::eyre::{Context, Result};
use futures::TryStreamExt;
use roasted_data_streams::zippy::ResponseStream;
use roasted_db::Db;
use roasted_types::zippy::{ZippyAction, ZippyResponse};
use tokio::{
    fs::File,
    io::{AsyncWrite, AsyncWriteExt},
    net::{TcpStream, tcp::OwnedWriteHalf},
};
use url::Url;

use crate::listeners::{audio::AudioListener, gaggimate::GaggimateListener};

pub struct RoastedDriver {
    gaggimate: Url,
    responses: ResponseStream<'static>,
    db: PathBuf,
    tcp_write: OwnedWriteHalf,
    audio: AudioListener,
}

impl RoastedDriver {
    pub fn new(gaggimate: Url, socket: TcpStream, db: PathBuf, audio: AudioListener) -> Self {
        let (read, write) = socket.into_split();
        Self { gaggimate, responses: ResponseStream::new_tokio(read), tcp_write: write, db, audio }
    }

    /// Run the driver
    pub async fn run(self) -> Result<()> {
        run(self).await
    }
}

/// Orchestrate the roasted daemon.
/// Spawned when a zippy connects and closes when it disconnects.
async fn run(driver: RoastedDriver) -> Result<()> {
    let RoastedDriver { gaggimate, mut responses, db, mut audio, mut tcp_write, .. } = driver;
    let mut listener = GaggimateListener::connect(&gaggimate, Duration::from_secs(30)).await?;
    tracing::info!(url = %gaggimate, "connected to gaggimate");

    let mut db = Db::connect(&db)?;
    let mut audio_buffer = Vec::new();

    loop {
        tokio::select! {
            frames = listener.try_next() => {
                let Some(frames) = frames? else {
                    break;
                };
                db.record_frames(&frames)?;
                // derive features
                // initiate LLM facts recital of first shot profiles
                // Ask for shot taste
                listen_for_shot_remarks(&mut tcp_write).await?;
                // give judgement
                // conversation sequence
                // end
            },
            audio = audio.try_next() => {
                let Some((_header, pcm)) = audio? else {
                    break;
                };
                audio_buffer.extend_from_slice(&pcm);
            },
            response = responses.try_next() => {
                let Some(response) = response.wrap_err("while reading tcp connection from daemon to zippy")? else {
                    break;
                };
                match response {
                    ZippyResponse::EndListening => {
                        tracing::info!(len =audio_buffer.len(), "received audio");
                        let time = jiff::Timestamp::now();
                        let name = format!("audiotest-{}.pcm", time.as_second());
                        let mut audio_file = File::options().append(true).create(true).open(name).await?;
                        audio_file.write_all(audio_buffer.as_slice()).await?;
                        audio_buffer.clear();

                    },
                    r => tracing::info!("got a zippy response {:?}", r),
                }
            }
        }
    }
    Ok(())
}

/// start the audio listen sequence
async fn listen_for_shot_remarks(mut write: impl AsyncWrite + Unpin) -> Result<()> {
    let mut buffer = [0u8; std::mem::size_of::<ZippyAction>()];
    let cmd = postcard::to_slice_cobs(&ZippyAction::Listen, &mut buffer)?;
    write.write_all(cmd).await?;
    Ok(())
}
