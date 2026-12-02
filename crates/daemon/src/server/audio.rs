use std::{borrow::Cow, time::Duration};

use color_eyre::eyre::{Error, Result, eyre};
use futures::{SinkExt, StreamExt, stream};
use roasted_data_streams::udp::{AudioPacketHeader, AudioPacketRef};
use roasted_types::{db::UUID, zippy::ZippyAction};
use tokio::net::tcp::OwnedWriteHalf;

use super::driver::{audio_frame, send_action};
use crate::listeners::audio::AudioListener;

pub(super) mod ollama;
pub(super) mod qwentts;
pub(super) use ollama::*;
pub(super) use qwentts::*;

const AUDIO_CHUNK_BYTES: usize = 960;

pub(super) async fn end_listening(
    audio: &mut AudioListener,
    audio_buffer: &mut Vec<AudioPacketRef<'static>>,
    tcp_write: &mut OwnedWriteHalf,
    uuid: UUID,
    last_sequence_id: u16,
) -> Result<()> {
    // collect any extra frames
    if audio_buffer.len() < last_sequence_id.into() {
        let res = tokio::time::timeout(Duration::from_millis(500), async {
            loop {
                audio_frame(audio, audio_buffer).await?;
            }
            // for type inference
            #[allow(unreachable_code)]
            Ok::<_, Error>(())
        })
        .await;
        if let Ok(result) = res {
            result?;
        }
    }
    tracing::info!(%uuid, len = audio_buffer.len(), "received audio");
    // TODO: can make this more memory efficient
    // fill any dropped packets with silence
    let mut pcm = vec![0; usize::from(last_sequence_id) * AUDIO_CHUNK_BYTES];
    for packet in audio_buffer.iter() {
        let offset = usize::from(packet.header.sequence) * AUDIO_CHUNK_BYTES;
        if let Some(chunk) = pcm.get_mut(offset..offset + AUDIO_CHUNK_BYTES) {
            chunk.copy_from_slice(&packet.pcm);
        }
    }
    tracing::info!(len = pcm.len(), "assembled audio");
    send_action(&mut *tcp_write, &ZippyAction::Playback).await?;
    let mut sink = audio.sink();
    let (chunks, _) = pcm.as_chunks::<AUDIO_CHUNK_BYTES>();
    let mut packets = stream::iter(chunks.iter().enumerate().map(async |(i, pcm)| {
        // build in a 10ms buffer to emulate speech and avoid overfilling esp channel buffers
        tokio::time::sleep(Duration::from_millis(10)).await;
        Ok(AudioPacketRef {
            header: AudioPacketHeader { sequence: i as u16, stream_id: 1 },
            pcm: Cow::Borrowed(pcm),
        })
    }))
    .buffered(1);
    sink.send_all(&mut packets).await.map_err(|_| eyre!("sending audio brokey"))?;
    audio_buffer.clear();
    send_action(
        &mut *tcp_write,
        &ZippyAction::EndPlayback { frames: pcm.len() / AUDIO_CHUNK_BYTES },
    )
    .await?;

    tracing::info!("audio written to zippy");
    Ok(())
}
