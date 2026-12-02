use std::path::PathBuf;

use color_eyre::eyre::{Result, WrapErr, eyre};
use kittentts::download::{LoadProgress, load_from_hub_cb};
use roasted_db::Db;
use tracing::Level;
use tracing_subscriber::{filter::Targets, fmt, layer::SubscriberExt, util::SubscriberInitExt};

use crate::{args::Args, server::dtls::DtlsKeys};

mod args;
mod features;
mod listeners;
mod psa;
mod server;

const TTS_MODEL: &str = "KittenML/kitten-tts-nano-0.8-int8";

#[tokio::main(flavor = "local")]
async fn main() -> Result<()> {
    color_eyre::install()?;
    let Args { gaggimate, tcp_port, udp_port, loki, ollama_url: _ollama_url } = args::parse_args()?;
    load_tts().await?;

    if let Some(loki_url) = loki {
        let (layer, task) = tracing_loki::builder()
            .label("host", "roasted-rs-daemon")?
            .extra_field("pid", format!("{}", std::process::id()))?
            .build_url(loki_url)?;
        tracing_subscriber::registry().with(layer).init();
        tokio::spawn(task);
    } else {
        tracing_subscriber::registry()
            .with(
                Targets::new()
                    .with_default(Level::INFO)
                    .with_target(env!("CARGO_PKG_NAME"), Level::TRACE),
            )
            .with(fmt::layer().compact().with_file(false))
            .init();
    }
    let db_path = PathBuf::from(std::env::var("DATABASE_URL").expect("DATABASE_URL must be set"));
    Db::migrate(&db_path)
        .wrap_err_with(|| format!("failed to migrate SQLite database at {}", db_path.display()))?;
    let keys = DtlsKeys::new()?;
    psa::init()?;
    let handle = tokio::task::spawn_local(server::spawner::server(
        tcp_port, udp_port, gaggimate, db_path, keys,
    ));

    tokio::try_join!(handle)?.0?;
    Ok(())
}

// load TTS to cache it for use in a session
async fn load_tts() -> Result<()> {
    let _tts = tokio::task::spawn_blocking(move || {
        load_from_hub_cb(TTS_MODEL, |progress| match progress {
            LoadProgress::Fetching { step, total, file } => {
                tracing::info!(step, total, %file, "Fetching KittenTTS asset");
            }
            LoadProgress::Loading => {
                tracing::info!("Initializing KittenTTS ONNX session");
            }
        })
    })
    .await
    .wrap_err("joining KittenTTS loader")?
    .map_err(|err| eyre!("loading KittenTTS: {err:#}"))?;
    Ok(())
}
