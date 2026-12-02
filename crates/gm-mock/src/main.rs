mod replay;

#[cfg(test)]
mod tests;

use std::{net::SocketAddr, sync::Arc};

use color_eyre::eyre::{Result, WrapErr};
use futures::{SinkExt, StreamExt};
use replay::{Frame, Preset, Speed, idle_status};
use serde::{Deserialize, Serialize};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, broadcast},
    time::{Instant, sleep_until},
};
use tokio_util::sync::CancellationToken;
use warp::{
    Filter, Reply,
    http::StatusCode,
    reply::Response,
    ws::{Message, WebSocket, Ws},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    color_eyre::install()?;
    let Some(addr) = bind_address()? else {
        return Ok(());
    };
    let listener =
        TcpListener::bind(addr).await.wrap_err_with(|| format!("binding gm-mock to {addr}"))?;
    let mock = Mock::new()?;
    let shutdown = mock.shutdown.clone();
    tokio::spawn(async move {
        if let Err(err) = tokio::signal::ctrl_c().await {
            eprintln!("listening for Ctrl-C failed: {err}");
        }
        shutdown.cancel();
    });
    println!("gm-mock listening on http://{} (WebSocket /ws)", listener.local_addr()?);
    serve(listener, mock).await;
    Ok(())
}

fn bind_address() -> Result<Option<SocketAddr>> {
    use lexopt::prelude::*;

    let mut addr = SocketAddr::from(([127, 0, 0, 1], 8090));
    let mut parser = lexopt::Parser::from_env();
    while let Some(arg) = parser.next()? {
        match arg {
            Long("bind") => addr = parser.value()?.parse().wrap_err("parsing --bind")?,
            Short('h') | Long("help") => {
                println!("Usage: gm-mock [--bind ADDRESS:PORT] (default 127.0.0.1:8090)");
                return Ok(None);
            }
            _ => return Err(arg.unexpected().into()),
        }
    }
    Ok(Some(addr))
}

#[derive(Clone)]
struct Mock {
    frames: broadcast::Sender<Frame>,
    idle: Arc<str>,
    replay_slot: Arc<Semaphore>,
    shutdown: CancellationToken,
}

impl Mock {
    fn new() -> serde_json::Result<Self> {
        let (frames, _) = broadcast::channel(64);
        Ok(Self {
            frames,
            idle: idle_status()?.into(),
            replay_slot: Arc::new(Semaphore::new(1)),
            shutdown: CancellationToken::new(),
        })
    }

    fn trigger(self, preset: Preset, query: ReplayQuery) -> Response {
        let Ok(slot) = self.replay_slot.clone().try_acquire_owned() else {
            return warp::reply::with_status("A shot is already playing", StatusCode::CONFLICT)
                .into_response();
        };
        if self.frames.receiver_count() == 0 {
            return warp::reply::with_status(
                "Connect a WebSocket to /ws first",
                StatusCode::CONFLICT,
            )
            .into_response();
        }
        let frames = match preset.frames() {
            Ok(frames) => frames,
            Err(err) => {
                eprintln!("encoding {preset:?} shot failed: {err}");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        };

        let speed = query.speed;
        tokio::spawn(async move {
            let _slot = slot;
            self.play(frames, speed).await;
        });
        warp::reply::with_status(
            warp::reply::json(&AcceptedShot { preset, speed }),
            StatusCode::ACCEPTED,
        )
        .into_response()
    }

    async fn play(&self, frames: Vec<Frame>, speed: Speed) {
        let start = Instant::now();
        for (index, frame) in (0..).zip(frames) {
            let deadline = start + speed.offset(index, &frame);
            tokio::select! {
                _ = self.shutdown.cancelled() => break,
                _ = sleep_until(deadline) => {}
            }
            if self.frames.send(frame).is_err() {
                break;
            }
        }
    }

    async fn subscribe(self, socket: WebSocket) {
        let mut frames = self.frames.subscribe();
        let (mut outgoing, mut incoming) = socket.split();

        if outgoing.send(Message::text(self.idle.to_string())).await.is_err() {
            return;
        }

        // A client joining mid-shot waits for the next complete trace.
        let mut seen_start = false;
        loop {
            tokio::select! {
                _ = self.shutdown.cancelled() => break,
                message = incoming.next() => match message {
                    Some(Ok(message)) if !message.is_close() => {}
                    _ => break,
                },
                frame = frames.recv() => {
                    let Ok(frame) = frame else {
                        break;
                    };
                    seen_start |= frame.starts_shot;
                    if seen_start && outgoing.send(Message::text(frame.text)).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = outgoing.close().await;
    }
}

#[derive(Deserialize)]
struct ReplayQuery {
    #[serde(default)]
    speed: Speed,
}

#[derive(Serialize)]
struct AcceptedShot {
    preset: Preset,
    speed: Speed,
}

async fn serve(listener: TcpListener, mock: Mock) {
    let shutdown = mock.shutdown.clone();
    let state = warp::any().map(move || mock.clone());
    let ws = warp::path!("ws")
        .and(warp::get())
        .and(warp::ws())
        .and(state.clone())
        .map(|ws: Ws, mock: Mock| ws.on_upgrade(move |socket| mock.subscribe(socket)));
    let list = warp::path!("shots").and(warp::get()).map(|| warp::reply::json(&Preset::ALL));
    let trigger = warp::path!("shots" / Preset)
        .and(warp::post())
        .and(warp::query::<ReplayQuery>())
        .and(state)
        .map(|preset, query, mock: Mock| mock.trigger(preset, query));

    warp::serve(ws.or(list).or(trigger))
        .incoming(listener)
        .graceful(async move { shutdown.cancelled().await })
        .run()
        .await;
}
