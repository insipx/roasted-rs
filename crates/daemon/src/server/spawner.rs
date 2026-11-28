//! Main TCP/UDP Server Loop
//! Spawns drivers with UDP and TCP connections upon connections with Zippy clients

use std::{path::PathBuf, sync::Arc, time::Duration};

use color_eyre::{Result, eyre::Context};
use socket2::{SockRef, TcpKeepalive};
use tokio::net::{TcpSocket, UdpSocket};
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
) -> Result<()> {
    let socket = TcpSocket::new_v4()?;
    let keepalive = TcpKeepalive::new()
        .with_time(Duration::from_secs(10))
        .with_interval(Duration::from_secs(3))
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
    loop {
        let (socket, addr) = listener.accept().await?;
        tracing::info!(%addr, ?socket, "accepted connection");
        let gm = gaggimate.clone();
        let db = db.clone();
        let udp = udp.clone();
        let audio = AudioListener::connect(udp, &dtls.cert, &dtls.key).await?;

        let driver = RoastedDriver::new(gm, socket, db, audio);
        tokio::task::spawn_local(async move {
            if let Err(error) = driver.run().await {
                tracing::error!(%addr, ?error, "driver failed");
            }
        });
    }
}
