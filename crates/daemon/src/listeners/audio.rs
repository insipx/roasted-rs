use std::{
    ffi::CStr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use color_eyre::eyre::{Result, WrapErr};
use futures::{Sink, Stream};
use getrandom::SysRng;
use pin_project_lite::pin_project;
use roasted_data_streams::{
    error::DtlsSendError,
    udp::{AudioPacketHeader, AudioPacketRef, UdpDtlsSocket, UdpSocketPeer},
};
use tokio::net::UdpSocket;

pin_project! {
    pub struct AudioListener {
        #[pin]
        inner: UdpDtlsSocket<'static>,
    }
}

impl AudioListener {
    /// Create a DTLS/UDP audio listener bound to a single Zippy peer.
    pub async fn connect(
        socket: Arc<UdpSocket>,
        certificate_chain: &CStr,
        private_key: &CStr,
    ) -> Result<Self> {
        let peer = socket.peek_sender().await.wrap_err("no audio peer")?;
        let transport = UdpSocketPeer::new(socket, peer);
        let inner = UdpDtlsSocket::new_server(
            Box::new(transport),
            SysRng,
            peer,
            certificate_chain,
            private_key,
        )
        .wrap_err_with(|| format!("failed DTLS setup for {peer}"))?;

        tracing::info!(%peer, "listening for DTLS audio");
        Ok(Self { inner })
    }

    pub fn close(&mut self) {
        self.inner.close()
    }

    pub fn sink(&mut self) -> impl Sink<AudioPacketRef<'_>, Error = DtlsSendError> + '_ {
        &mut self.inner
    }
}

impl Stream for AudioListener {
    type Item = Result<(AudioPacketHeader, Box<[u8]>)>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.project().inner.poll_next(cx).map(|item| item.map(|packet| packet.map_err(Into::into)))
    }
}
