//! Drives the execution of the Roasted event loop.
//!  - Starts the Gaggimate Listener
//!  - Asks for audio feedback from ESP32/begins conversation sequences
//!  - Handles communication with Ollama local LLM
//!  - Spawned by server upon connection with Zippy

use std::{borrow::Cow, path::PathBuf, time::Duration};

use color_eyre::eyre::{Context, Error, Result, eyre};
use futures::{StreamExt, TryStreamExt, stream};
use roasted_data_streams::{
    udp::{AudioPacketHeader, AudioPacketRef},
    zippy::ResponseStream,
};
use roasted_db::Db;
use roasted_types::zippy::{ZippyAction, ZippyResponse};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    net::{TcpStream, tcp::OwnedWriteHalf},
};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::listeners::{audio::AudioListener, gaggimate::GaggimateListener};

const AUDIO_CHUNK_BYTES: usize = 960;

pub struct RoastedDriver {
    gaggimate: Url,
    responses: ResponseStream<'static>,
    db: PathBuf,
    tcp_write: OwnedWriteHalf,
    audio: AudioListener,
    token: CancellationToken,
}

impl RoastedDriver {
    pub fn new(
        gaggimate: Url,
        socket: TcpStream,
        db: PathBuf,
        audio: AudioListener,
        token: CancellationToken,
    ) -> Self {
        let (read, write) = socket.into_split();
        Self {
            gaggimate,
            responses: ResponseStream::new_tokio(read),
            tcp_write: write,
            db,
            audio,
            token,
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
    let mut audio_buffer: Vec<AudioPacketRef> = Vec::new();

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
                    ZippyResponse::EndListening { stream_id: _, last_sequence_id } => {
                        // collect any extra frames
                        if audio_buffer.len() < last_sequence_id.into() {
                            let res = tokio::time::timeout(Duration::from_millis(500), async {
                                loop {
                                    audio_frame(&mut audio, &mut audio_buffer).await?;
                                }
                                // for type inference
                                #[allow(unreachable_code)]
                                Ok::<_, Error>(())
                            }).await;
                            match res {
                                Err(_) | Ok(Ok(_)) => (),
                                _ => return res?,
                            }
                        }
                        tracing::info!(len = audio_buffer.len(), "received audio");
                        // TODO: can make this more memory efficient
                        // fill any dropped packets with silence
                        let mut pcm = vec![0; usize::from(last_sequence_id) * AUDIO_CHUNK_BYTES];
                        for packet in &audio_buffer {
                            let offset = usize::from(packet.header.sequence) * AUDIO_CHUNK_BYTES;
                            if let Some(chunk) = pcm.get_mut(offset..offset + AUDIO_CHUNK_BYTES) {
                                chunk.copy_from_slice(&packet.pcm);
                            }
                        }
                        tracing::info!(len = pcm.len(), "assembled audio");
                        send_action(&mut tcp_write, &ZippyAction::Playback { frames: pcm.len() / AUDIO_CHUNK_BYTES }).await?;
                        let sink = audio.sink();
                        let audio = stream::iter(pcm.as_chunks::<AUDIO_CHUNK_BYTES>().0.iter().enumerate().map(async |(i, pcm)| {
                            // build in a 10ms buffer to emulate speech and avoid overfilling esp channel buffers
                            tokio::time::sleep(Duration::from_millis(10)).await;
                             Ok(AudioPacketRef {
                                header: AudioPacketHeader {
                                    sequence: i as u16,
                                    stream_id: 1
                                },
                                pcm: Cow::Borrowed(pcm)
                            })
                        })).buffered(1);
                        audio.forward(sink).await.map_err(|_| eyre!("sending audio brokey"))?;
                        audio_buffer.clear();
                        tracing::info!("audio written to zippy");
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

async fn audio_frame(
    audio: &mut AudioListener,
    buf: &mut Vec<AudioPacketRef<'static>>,
) -> Result<Option<()>> {
    let Some((header, pcm)) = audio.try_next().await? else {
        return Ok(None);
    };
    buf.push(AudioPacketRef { header, pcm: Cow::Owned(pcm.into_vec()) });
    Ok(Some(()))
}

/// start the audio listen sequence
async fn listen_for_shot_remarks(write: impl AsyncWrite + Unpin) -> Result<()> {
    send_action(write, &ZippyAction::Listen).await
}

async fn send_action(mut write: impl AsyncWrite + Unpin, action: &ZippyAction) -> Result<()> {
    let mut buffer = [0u8; std::mem::size_of::<ZippyAction>()];
    let cmd = postcard::to_slice_cobs(action, &mut buffer)?;
    write.write_all(cmd).await?;
    Ok(())
}
