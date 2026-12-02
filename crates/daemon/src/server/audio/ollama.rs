use std::time::Duration;

use color_eyre::eyre::{Result, WrapErr, ensure};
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
    think: bool,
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
                think: false,
            })
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .wrap_err("requesting espresso shot feedback from Ollama")?
            .json::<GenerateResponse>()
            .await
            .wrap_err("reading Ollama's shot feedback")?;

        final_feedback(&response.response).map(str::to_owned)
    }
}

fn final_feedback(response: &str) -> Result<&str> {
    let feedback = response.rsplit_once("</think>").map_or(response, |(_, answer)| answer).trim();
    ensure!(
        !feedback.is_empty() && !feedback.contains("<think>"),
        "Ollama returned no final shot feedback"
    );
    Ok(feedback)
}

#[cfg(test)]
mod tests {
    use super::final_feedback;

    #[test]
    fn reads_only_text_after_the_thinking_marker() {
        for response in [
            "Draft text.</think>\nShot hit its target.",
            "<think>Draft text.</think>\nShot hit its target.",
        ] {
            assert_eq!(final_feedback(response).unwrap(), "Shot hit its target.");
        }
    }

    #[test]
    fn keeps_plain_feedback_and_rejects_incomplete_reasoning() {
        assert_eq!(final_feedback(" Shot hit its target. ").unwrap(), "Shot hit its target.");
        assert!(final_feedback("<think>Draft text.").is_err());
        assert!(final_feedback("Draft text.</think>\n").is_err());
    }
}
