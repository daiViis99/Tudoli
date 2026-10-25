//! OpenAI-compatible HTTP backend (transcription, chat completions with tools, model list).

use std::time::Duration;

use reqwest::blocking::{multipart, Client};
use serde_json::{json, Value};
use tudoli_core::{Error, Result};

use crate::config::VoiceConfig;

/// What the assistant needs from the AI provider. Implemented over HTTP below and by mocks in tests.
pub trait Backend {
    fn transcribe(&self, audio: &[u8], mime: &str, cfg: &VoiceConfig) -> Result<String>;
    /// One chat-completions turn; returns the assistant `message` object.
    fn chat(&self, messages: &[Value], tools: &[Value], cfg: &VoiceConfig) -> Result<Value>;
}

pub struct OpenAi {
    key: String,
    http: Client,
}

fn net_err(e: reqwest::Error) -> Error {
    // reqwest errors never contain the Authorization header, but keep the message short anyway.
    if e.is_timeout() {
        Error::validation("the AI service did not answer in time")
    } else if e.is_connect() {
        Error::validation(
            "could not reach the AI service (check your internet connection and the API base URL)",
        )
    } else {
        Error::validation(format!("AI request failed: {}", e.without_url()))
    }
}

/// Turn an error response into a short, actionable message.
fn api_error(status: reqwest::StatusCode, body: &str) -> Error {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(200).collect());
    let hint = match status.as_u16() {
        401 => " — the API key was rejected",
        403 => " — the key has no access to this model or API",
        404 => " — unknown model or wrong base URL",
        429 => " — rate limit or quota exceeded",
        _ => "",
    };
    Error::validation(format!(
        "AI service answered {}{hint}: {detail}",
        status.as_u16()
    ))
}

fn extension_for(mime: &str) -> &'static str {
    let m = mime.to_ascii_lowercase();
    if m.contains("webm") {
        "webm"
    } else if m.contains("ogg") {
        "ogg"
    } else if m.contains("mp4") || m.contains("m4a") || m.contains("aac") {
        "m4a"
    } else if m.contains("wav") {
        "wav"
    } else if m.contains("mpeg") || m.contains("mp3") {
        "mp3"
    } else {
        "webm"
    }
}

impl OpenAi {
    pub fn new(key: impl Into<String>) -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(90))
            .build()
            .map_err(net_err)?;
        Ok(OpenAi {
            key: key.into(),
            http,
        })
    }

    fn get(&self, cfg: &VoiceConfig, path: &str) -> Result<Value> {
        let url = format!("{}{path}", cfg.api_base()?);
        let res = self
            .http
            .get(url)
            .bearer_auth(&self.key)
            .send()
            .map_err(net_err)?;
        let status = res.status();
        let body = res.text().map_err(net_err)?;
        if !status.is_success() {
            return Err(api_error(status, &body));
        }
        Ok(serde_json::from_str(&body)?)
    }

    fn post_json(&self, cfg: &VoiceConfig, path: &str, payload: &Value) -> Result<Value> {
        let url = format!("{}{path}", cfg.api_base()?);
        let res = self
            .http
            .post(url)
            .bearer_auth(&self.key)
            .json(payload)
            .send()
            .map_err(net_err)?;
        let status = res.status();
        let body = res.text().map_err(net_err)?;
        if !status.is_success() {
            return Err(api_error(status, &body));
        }
        Ok(serde_json::from_str(&body)?)
    }

    /// Model ids the key can use (also validates the key).
    pub fn list_models(&self, cfg: &VoiceConfig) -> Result<Vec<String>> {
        let v = self.get(cfg, "/models")?;
        let mut ids: Vec<String> = v["data"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|m| m["id"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        ids.sort();
        Ok(ids)
    }

    /// Synthesize speech (returns MP3 bytes).
    pub fn speech(&self, text: &str, cfg: &VoiceConfig) -> Result<Vec<u8>> {
        let voice = if cfg.tts_voice.trim().is_empty() {
            "alloy"
        } else {
            cfg.tts_voice.trim()
        };
        let payload = json!({
            "model": cfg.tts_model,
            "voice": voice,
            "input": text,
            "response_format": "mp3",
            "speed": cfg.tts_rate.clamp(0.5, 2.0),
        });
        let url = format!("{}/audio/speech", cfg.api_base()?);
        let res = self
            .http
            .post(url)
            .bearer_auth(&self.key)
            .json(&payload)
            .send()
            .map_err(net_err)?;
        let status = res.status();
        if !status.is_success() {
            let body = res.text().map_err(net_err)?;
            return Err(api_error(status, &body));
        }
        Ok(res.bytes().map_err(net_err)?.to_vec())
    }

    /// One-shot plain-text completion (no tools): used to summarize a finished plan.
    pub fn complete(&self, system: &str, user: &str, cfg: &VoiceConfig) -> Result<String> {
        let payload = json!({
            "model": cfg.chat_model,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user }
            ]
        });
        let v = self.post_json(cfg, "/chat/completions", &payload)?;
        let text = v
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if text.is_empty() {
            return Err(Error::validation("the AI service returned no text"));
        }
        Ok(text.to_string())
    }
}

impl Backend for OpenAi {
    fn transcribe(&self, audio: &[u8], mime: &str, cfg: &VoiceConfig) -> Result<String> {
        if audio.is_empty() {
            return Err(Error::validation("no audio was recorded"));
        }
        let part = multipart::Part::bytes(audio.to_vec())
            .file_name(format!("audio.{}", extension_for(mime)))
            .mime_str(mime.split(';').next().unwrap_or("audio/webm"))
            .map_err(net_err)?;
        let mut form = multipart::Form::new()
            .part("file", part)
            .text("model", cfg.transcribe_model.clone())
            .text("response_format", "json")
            .text("prompt", "Tudoli task manager. Task references look like WEB-12. Words: task, project, due, tomorrow, priority, agent.");
        if !cfg.language.trim().is_empty() {
            form = form.text("language", cfg.language.trim().to_string());
        }
        let url = format!("{}/audio/transcriptions", cfg.api_base()?);
        let res = self
            .http
            .post(url)
            .bearer_auth(&self.key)
            .multipart(form)
            .send()
            .map_err(net_err)?;
        let status = res.status();
        let body = res.text().map_err(net_err)?;
        if !status.is_success() {
            return Err(api_error(status, &body));
        }
        let v: Value = serde_json::from_str(&body)?;
        Ok(v["text"].as_str().unwrap_or("").trim().to_string())
    }

    fn chat(&self, messages: &[Value], tools: &[Value], cfg: &VoiceConfig) -> Result<Value> {
        let payload = json!({
            "model": cfg.chat_model,
            "messages": messages,
            "tools": tools,
            "tool_choice": "auto"
        });
        let v = self.post_json(cfg, "/chat/completions", &payload)?;
        v.pointer("/choices/0/message")
            .cloned()
            .ok_or_else(|| Error::validation("the AI service returned no message"))
    }
}
