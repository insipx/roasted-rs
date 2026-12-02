//! Main TCP/UDP Server Loop
//! Spawns drivers with UDP and TCP connections upon connections with Zippy clients

use std::{path::PathBuf, sync::Arc, time::Duration};

use color_eyre::{Result, eyre::Context};
use futures::future::join_all;
use socket2::{SockRef, TcpKeepalive};
use tokio::{
    net::{TcpSocket, UdpSocket},
    signal,
    time::timeout,
};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::{
    listeners::audio::AudioListener,
    server::{driver::RoastedDriver, dtls::DtlsKeys},
};

pub async fn server(
    port: u16,
    udp_port: u16,
    gaggimate: Url,
    db: PathBuf,
    dtls: DtlsKeys,
    tts_url: Url,
    ollama_url: Url,
) -> Result<()> {
    let socket = TcpSocket::new_v4()?;
    let keepalive = TcpKeepalive::new()
        .with_time(Duration::from_secs(30))
        .with_interval(Duration::from_secs(5))
        .with_retries(3);
    SockRef::from(&socket).set_tcp_keepalive(&keepalive)?;
    socket.bind(format!("0.0.0.0:{port}").parse()?)?;
    let listener = socket.listen(1024)?;
    tracing::info!("tcp listening on 0.0.0.0:{port}");
    let udp = UdpSocket::bind(format!("0.0.0.0:{udp_port}"))
        .await
        .wrap_err_with(|| format!("server failed binding to 0.0.0.0:{udp_port}"))?;
    let udp = Arc::new(udp);

    tracing::info!(port = 54444, address = "0.0.0.0", "connected to UDP socket at");
    // TODO: maybe need to do something in case of audio listeners (probably dtls) or listener
    // accept error
    // multiple zippies wont work b/c of race conditions sharing UDP but we don't care about that

    let token = CancellationToken::new();
    let mut handles = Vec::new();
    'server: loop {
        tokio::select! {
            conn = listener.accept() => {
                let (socket, addr) = conn?;
                tracing::info!(%addr, ?socket, "accepted connection");
                let gm = gaggimate.clone();
                let db = db.clone();
                let udp = udp.clone();
                let audio = AudioListener::connect(udp, &dtls.cert, &dtls.key).await?;

                let driver = RoastedDriver::new(gm, socket, db, audio, token.clone(), tts_url.clone(), ollama_url.clone());
                let handle = tokio::task::spawn_local(async move {
                    if let Err(error) = driver.run().await {
                        tracing::error!(%addr, ?error, "driver failed");
                    }
                });
                handles.push(handle);
            },
            _ = signal::ctrl_c() => {
                token.cancel();
                let _ = timeout(Duration::from_millis(5_000), join_all(handles)).await;
                break 'server;
            }
        }
    }
    Ok(())
}
