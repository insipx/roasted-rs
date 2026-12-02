//! CLI Args for the daemon

use color_eyre::eyre::{Result, WrapErr, bail};
use url::Url;

#[derive(Clone)]
pub struct Args {
    /// Url for Gaggimate
    pub gaggimate: Url,
    /// port to bind webserver on, default 443
    pub tcp_port: u16,
    /// port to bind webserver on to accept audio from esp32.
    /// Default 54444
    pub udp_port: u16,
    /// Url. when given will send application logs to Loki.
    pub loki: Option<Url>,
    /// Optional base URL for the Ollama server.
    pub ollama_url: Url,
    /// Optional base URL for the Qwen3-TTS server.
    pub qwen3_tts_url: Url,
}

/// Parse the static website directory from the command line
pub fn parse_args() -> Result<Args> {
    use lexopt::prelude::*;

    let mut gaggimate = None;
    let mut tcp_port = 80;
    let mut udp_port = 54444;
    let mut loki = None;
    let mut ollama_url = None;
    let mut qwen3_tts_url = None;
    let mut parser = lexopt::Parser::from_env();
    let err = |name| format!("failed to parse argument `{name}`");
    while let Some(arg) = parser.next()? {
        match arg {
            Short('g') | Long("gaggimate") => {
                gaggimate = Some(parser.value()?.parse().wrap_err(err("gaggimate"))?);
            }
            Long("loki") => {
                loki = Some(parser.value()?.parse().wrap_err(err("loki"))?);
            }
            Long("ollama-url") => {
                ollama_url = Some(parser.value()?.parse::<Url>().wrap_err(err("ollama-url"))?);
            }
            Long("qwen3-tts-url") => {
                qwen3_tts_url =
                    Some(parser.value()?.parse::<Url>().wrap_err(err("qwen3-tts-url"))?);
            }
            Long("tcp_port") => {
                tcp_port = parser.value()?.parse().wrap_err(err("tcp_port"))?;
            }
            Long("udp_port") => {
                udp_port = parser.value()?.parse().wrap_err(err("udp_port"))?;
            }
            Short('h') | Long("help") => {
                println!(
                    "Usage: roasted-daemon -g URL [--tcp_port PORT] [--udp_port PORT] \
                     [--loki URL] [--ollama-url URL] [--qwen3-tts-url URL]"
                );
                std::process::exit(0);
            }
            _ => bail!(arg.unexpected()),
        }
    }

    if gaggimate.is_none() {
        panic!("no gaggimate URL provided")
    }

    if qwen3_tts_url.is_none() {
        panic!("no qwen3-tts-url");
    }

    if ollama_url.is_none() {
        panic!("no ollama_url");
    }

    Ok(Args {
        gaggimate: gaggimate.unwrap(),
        tcp_port,
        udp_port,
        loki,
        ollama_url: ollama_url.unwrap(),
        qwen3_tts_url: qwen3_tts_url.unwrap(),
    })
}
