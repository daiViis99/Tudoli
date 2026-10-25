use serde::{Deserialize, Serialize};
use tudoli_core::{Error, Result, Tudoli};

pub const SETTING_KEY: &str = "voice.config";

/// Voice settings, stored in the `voice.config` setting. Everything except the API key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct VoiceConfig {
    /// Master switch: off hides the microphone and unregisters the global shortcut.
    pub enabled: bool,
    /// OpenAI-compatible API root.
    pub base_url: String,
    pub transcribe_model: String,
    pub chat_model: String,
    /// ISO-639-1 hint for transcription (e.g. `cs`, `en`); empty = auto-detect.
    pub language: String,
    /// Read replies aloud.
    pub speak_replies: bool,
    /// Who reads replies aloud: `system` (the OS/webview voices, free) or `openai` (neural voices
    /// from the speech API, billed to your key).
    pub tts_engine: String,
    /// Voice name: a system voice name, or an OpenAI voice such as `alloy`/`nova`. Empty = default.
    pub tts_voice: String,
    /// Speech model for the `openai` engine.
    pub tts_model: String,
    /// Speaking speed, 0.5-2.0 (1 = normal).
    pub tts_rate: f64,
    /// Playback volume of spoken replies, 0.0-1.0.
    pub tts_volume: f64,
    /// Hold-to-talk chord while the app is focused.
    pub ptt_key: String,
    /// Hold-to-talk shortcut that works from any app (Tauri syntax).
    pub global_shortcut: String,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        VoiceConfig {
            enabled: false,
            base_url: "https://api.openai.com/v1".into(),
            transcribe_model: "whisper-1".into(),
            chat_model: "gpt-4o-mini".into(),
            language: String::new(),
            speak_replies: true,
            tts_engine: "system".into(),
            tts_voice: String::new(),
            tts_model: "gpt-4o-mini-tts".into(),
            tts_rate: 1.0,
            tts_volume: 1.0,
            ptt_key: "ctrl+space".into(),
            global_shortcut: "CommandOrControl+Shift+F9".into(),
        }
    }
}

impl VoiceConfig {
    pub fn load(t: &Tudoli) -> Result<Self> {
        Ok(match t.get_setting(SETTING_KEY)? {
            Some(v) => serde_json::from_value(v)?,
            None => VoiceConfig::default(),
        })
    }

    /// The API root without a trailing slash. The key is only ever sent to this server, so it
    /// must be https (plain http only for local test servers).
    pub fn api_base(&self) -> Result<String> {
        let url = self.base_url.trim().trim_end_matches('/').to_string();
        let local = url.starts_with("http://localhost")
            || url.starts_with("http://127.0.0.1")
            || url.starts_with("http://[::1]");
        if url.starts_with("https://") || local {
            Ok(url)
        } else {
            Err(Error::validation(
                "the API base URL must start with https:// (http:// is only allowed for localhost)",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_url_rules() {
        let c = VoiceConfig::default();
        assert!(!c.enabled);
        assert_eq!(c.api_base().unwrap(), "https://api.openai.com/v1");
        let mut c = c;
        c.base_url = "http://api.example.com/v1".into();
        assert!(c.api_base().is_err());
        c.base_url = "http://127.0.0.1:9999/v1/".into();
        assert_eq!(c.api_base().unwrap(), "http://127.0.0.1:9999/v1");
    }

    #[test]
    fn loads_partial_settings() {
        let t = Tudoli::open_in_memory().unwrap();
        assert_eq!(VoiceConfig::load(&t).unwrap(), VoiceConfig::default());
        t.set_setting(
            &tudoli_core::Actor::User,
            SETTING_KEY,
            serde_json::json!({ "enabled": true, "chat_model": "custom" }),
        )
        .unwrap();
        let c = VoiceConfig::load(&t).unwrap();
        assert!(c.enabled);
        assert_eq!(c.chat_model, "custom");
        assert_eq!(c.transcribe_model, "whisper-1");
    }
}
