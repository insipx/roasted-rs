use std::time::Duration;

use color_eyre::eyre::{Result, WrapErr};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::features::ShotSummary;

const ESPRESSO_PROMPT: &str = "You are an espresso coach. In at most three short sentences, \
    describe the most useful observation from the shot summary and suggest one adjustment if \
    the measurements support it. Ask how the shot tasted if more information would help. \
    Use plain text suitable for reading aloud. Never invent measurements or tasting notes.";

#[derive(Serialize)]
struct GenerateRequest<'a> {
    model: &'a str,
    system: &'a str,
    prompt: String,
    stream: bool,
}

#[derive(Deserialize)]
struct GenerateResponse {
    response: String,
}

pub struct Ollama {
    url: Url,
    client: Client,
}

impl Ollama {
    pub async fn connect(url: Url) -> Result<Self> {
        let client = Client::builder().build().wrap_err("building Ollama HTTP client")?;
        let tags_url = url.join("/api/tags").wrap_err("building Ollama tags URL")?;
        client
            .get(tags_url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .wrap_err("connecting to Ollama")?;

        Ok(Self { url, client })
    }

    pub async fn prompt(&self, model: &str, summary: &ShotSummary) -> Result<String> {
        let generate_url =
            self.url.join("/api/generate").wrap_err("building Ollama generate URL")?;
        let response = self
            .client
            .post(generate_url)
            .json(&GenerateRequest {
                model,
                system: ESPRESSO_PROMPT,
                prompt: summary.to_string(),
                stream: false,
            })
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .wrap_err("requesting espresso shot feedback from Ollama")?
            .json::<GenerateResponse>()
            .await
            .wrap_err("reading Ollama's shot feedback")?;

        Ok(response.response)
    }
}
