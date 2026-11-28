use std::{
    pin::Pin,
    task::{Context, Poll, ready},
    time::Duration,
};

use backon::{ExponentialBuilder, Retryable};
use color_eyre::eyre::{Context as _, Result};
use futures::{Stream, TryStream};
use pin_project_lite::pin_project;
use roasted_types::{
    daemon::{GaggimateState, Merge, ShotSet},
    ws::gaggimate::Message as GmMessage,
};
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message as WsMessage, error::Error as TungError},
};
use url::Url;

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

pin_project! {
    /// Listens to Gaggimate and records each shot under a unique ID.
    /// On shot completion, returns the full trace of the recorded shot.
    pub struct GaggimateListener {
        #[pin]
        inner: GaggimateStream<WsStream>,
        current_state: GaggimateState,
        frames: Vec<GaggimateState>
    }
}

impl GaggimateListener {
    /// Connect the Listener to a Gaggimate device at `url`.
    pub async fn connect(url: &Url, timeout_duration: Duration) -> Result<Self> {
        let mut attempts = 0;
        let stream = (|| GaggimateStream::connect(url, timeout_duration))
            .retry(ExponentialBuilder::default())
            .sleep(tokio::time::sleep)
            .notify(|err: &color_eyre::eyre::Error, dur: Duration| {
                tracing::info!(attempts, ?err, duration = ?dur, "retrying gaggimate connection");
                attempts += 1;
            })
            .await?;
        Ok(Self { inner: stream, current_state: GaggimateState::default(), frames: Vec::default() })
    }
}

impl Stream for GaggimateListener {
    type Item = Result<ShotSet>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut this = self.project();
        loop {
            let Some(item) = ready!(this.inner.as_mut().try_poll_next(cx)).transpose()? else {
                return Poll::Ready(None);
            };
            match item {
                GmMessage::Status(s) => this.current_state.merge(s),
                GmMessage::Unknown => eprintln!("encountered unknown message type, continuing..."),
            }
            tracing::debug!("frame: {:?}", this.current_state);
            // we are pulling a shot
            if this.current_state.process.is_active() {
                this.frames.push(this.current_state.clone());
            }

            if !this.current_state.process.is_active() && !this.frames.is_empty() {
                let frames = std::mem::take(this.frames);
                return Poll::Ready(Some(Ok(ShotSet::new(frames))));
            }
        }
    }
}

pin_project! {
    struct GaggimateStream<S> {
        #[pin]
        inner: S
    }
}

impl<S> GaggimateStream<S> {
    pub fn new(inner: S) -> Self {
        GaggimateStream { inner }
    }
}

impl GaggimateStream<WsStream> {
    async fn connect(url: &Url, timeout_duration: Duration) -> Result<Self> {
        let (stream, _response) = tokio::time::timeout(timeout_duration, connect_async(url))
            .await
            .wrap_err("timed out connecting to Gaggimate")??;
        Ok(Self::new(stream))
    }
}

impl<S> Stream for GaggimateStream<S>
where
    S: TryStream<Ok = WsMessage, Error = TungError>,
{
    type Item = Result<GmMessage>;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        use WsMessage::*;
        let mut this = self.project();
        loop {
            let Some(item) = ready!(this.inner.as_mut().try_poll_next(cx)).transpose()? else {
                return Poll::Ready(None);
            };

            match item {
                // let the underlying tokio-tungstenite stream handle these
                Ping(_) | Pong(_) | Close(_) | Frame(_) => continue,
                Text(m) => return Poll::Ready(Some(serde_json::from_str(&m).map_err(Into::into))),
                Binary(b) => {
                    return Poll::Ready(Some(serde_json::from_slice(&b).map_err(Into::into)));
                }
            }
        }
    }
}
