use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::audio::{BITS_PER_SAMPLE, CHANNELS, SAMPLE_RATE, pcm_to_wav_bytes};

/// Model descriptor matching `gemini-tts-color`.
#[derive(Debug, Clone, Copy)]
pub struct ModelOption {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

pub const AVAILABLE_MODELS: &[ModelOption] = &[
    ModelOption {
        id: "gemini-3.1-flash-tts-preview",
        label: "Gemini 3.1 Flash TTS Preview (推奨)",
        description: "最新の3.x系TTSモデル。低遅延・高表現力・オーディオタグ対応",
    },
    ModelOption {
        id: "gemini-2.5-flash-preview-tts",
        label: "Gemini 2.5 Flash Preview TTS",
        description: "高速でコストパフォーマンスに優れたTTSモデル",
    },
    ModelOption {
        id: "gemini-2.5-pro-preview-tts",
        label: "Gemini 2.5 Pro Preview TTS",
        description: "表現力重視の高品位TTSモデル",
    },
    ModelOption {
        id: "gemini-3.8-flash-tts",
        label: "Gemini 3.8 Flash TTS",
        description: "最新の Gemini 3.8 フラッシュモデルによる音声生成テスト",
    },
];

pub const CUSTOM_MODEL_SENTINEL: &str = "__custom__";
pub const DEFAULT_MODEL_ID: &str = "gemini-3.1-flash-tts-preview";

/// Language option (BCP-47) matching `gemini-tts-color`.
#[derive(Debug, Clone, Copy)]
pub struct LanguageOption {
    pub code: &'static str,
    pub label: &'static str,
}

pub const LANGUAGE_OPTIONS: &[LanguageOption] = &[
    LanguageOption {
        code: "",
        label: "自動検出 (Auto Detect)",
    },
    LanguageOption {
        code: "ja-JP",
        label: "日本語 (ja-JP)",
    },
    LanguageOption {
        code: "en-US",
        label: "英語 - 米国 (en-US)",
    },
    LanguageOption {
        code: "en-GB",
        label: "英語 - 英国 (en-GB)",
    },
    LanguageOption {
        code: "ko-KR",
        label: "韓国語 (ko-KR)",
    },
    LanguageOption {
        code: "cmn-CN",
        label: "中国語 普通話 (cmn-CN)",
    },
    LanguageOption {
        code: "fr-FR",
        label: "フランス語 (fr-FR)",
    },
    LanguageOption {
        code: "de-DE",
        label: "ドイツ語 (de-DE)",
    },
    LanguageOption {
        code: "es-ES",
        label: "スペイン語 (es-ES)",
    },
    LanguageOption {
        code: "it-IT",
        label: "イタリア語 (it-IT)",
    },
];

/// Multi-speaker voice mapping entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeakerConfig {
    pub speaker: String,
    pub voice_name: String,
}

/// Complete TTS request parameters ported from `gemini_tts.py`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TtsRequest {
    pub text: String,
    pub model: String,
    pub is_multi_speaker: bool,
    pub voice_name: String,
    pub speakers: Vec<SpeakerConfig>,
    pub scene: String,
    pub audio_profile: String,
    pub director_style: String,
    pub director_pacing: String,
    pub director_accent: String,
    pub system_instruction: String,
    pub language_code: String,
    pub temperature: f32,
    pub top_p: Option<f32>,
    pub top_k: Option<i32>,
    pub seed: Option<i64>,
    pub presence_penalty: Option<f32>,
    pub frequency_penalty: Option<f32>,
    pub max_output_tokens: Option<i32>,
}

impl Default for TtsRequest {
    fn default() -> Self {
        Self {
            text: String::new(),
            model: DEFAULT_MODEL_ID.to_string(),
            is_multi_speaker: false,
            voice_name: "Kore".to_string(),
            speakers: vec![
                SpeakerConfig {
                    speaker: "Speaker 1".to_string(),
                    voice_name: "Kore".to_string(),
                },
                SpeakerConfig {
                    speaker: "Speaker 2".to_string(),
                    voice_name: "Puck".to_string(),
                },
            ],
            scene: String::new(),
            audio_profile: String::new(),
            director_style: String::new(),
            director_pacing: String::new(),
            director_accent: String::new(),
            system_instruction: String::new(),
            language_code: "ja-JP".to_string(),
            temperature: 1.0,
            top_p: None,
            top_k: None,
            seed: None,
            presence_penalty: None,
            frequency_penalty: None,
            max_output_tokens: None,
        }
    }
}

/// Output produced by TTS synthesis.
#[derive(Debug, Clone)]
pub struct SynthesisOutput {
    pub wav_bytes: Vec<u8>,
    pub duration_seconds: f64,
    pub applied_model: String,
    pub applied_voice: String,
    pub full_prompt_sent: String,
}

/// Integrates director notes and scene description into a structured Markdown prompt.
/// Returns `req.text` verbatim when all 5 director fields are empty.
pub fn build_prompt_with_direction(req: &TtsRequest) -> String {
    let profile = req.audio_profile.trim();
    let scene = req.scene.trim();
    let style = req.director_style.trim();
    let pacing = req.director_pacing.trim();
    let accent = req.director_accent.trim();

    let has_direction = !profile.is_empty()
        || !scene.is_empty()
        || !style.is_empty()
        || !pacing.is_empty()
        || !accent.is_empty();

    if !has_direction {
        return req.text.clone();
    }

    let mut parts = Vec::new();
    if !profile.is_empty() {
        parts.push(format!("# AUDIO PROFILE\n{profile}"));
    }
    if !scene.is_empty() {
        parts.push(format!("## THE SCENE\n{scene}"));
    }

    let mut director_notes = Vec::new();
    if !style.is_empty() {
        director_notes.push(format!("- Style: {style}"));
    }
    if !pacing.is_empty() {
        director_notes.push(format!("- Pacing: {pacing}"));
    }
    if !accent.is_empty() {
        director_notes.push(format!("- Accent: {accent}"));
    }
    if !director_notes.is_empty() {
        parts.push(format!(
            "### DIRECTOR'S NOTES\n{}",
            director_notes.join("\n")
        ));
    }

    parts.push(format!("#### TRANSCRIPT\n{}", req.text.trim()));
    parts.join("\n\n")
}

/// Builds the Gemini `v1beta` `generateContent` JSON payload and human-readable voice summary.
pub fn build_generate_content_payload(req: &TtsRequest) -> (String, String, Value) {
    let prompt = build_prompt_with_direction(req);

    let (speech_config, applied_voice) = if req.is_multi_speaker && !req.speakers.is_empty() {
        let speaker_voice_configs: Vec<Value> = req
            .speakers
            .iter()
            .map(|sp| {
                json!({
                    "speaker": sp.speaker,
                    "voiceConfig": {
                        "prebuiltVoiceConfig": {
                            "voiceName": sp.voice_name
                        }
                    }
                })
            })
            .collect();
        let summary = "Multi-speaker: ".to_string()
            + &req
                .speakers
                .iter()
                .map(|s| format!("{} ({})", s.speaker, s.voice_name))
                .collect::<Vec<_>>()
                .join(", ");

        let mut cfg = serde_json::Map::new();
        if !req.language_code.trim().is_empty() {
            cfg.insert(
                "languageCode".to_string(),
                Value::String(req.language_code.trim().to_string()),
            );
        }
        cfg.insert(
            "multiSpeakerVoiceConfig".to_string(),
            json!({ "speakerVoiceConfigs": speaker_voice_configs }),
        );
        (Value::Object(cfg), summary)
    } else {
        let mut cfg = serde_json::Map::new();
        if !req.language_code.trim().is_empty() {
            cfg.insert(
                "languageCode".to_string(),
                Value::String(req.language_code.trim().to_string()),
            );
        }
        cfg.insert(
            "voiceConfig".to_string(),
            json!({
                "prebuiltVoiceConfig": {
                    "voiceName": req.voice_name
                }
            }),
        );
        (Value::Object(cfg), format!("Single: {}", req.voice_name))
    };

    let mut gen_config = serde_json::Map::new();
    gen_config.insert("responseModalities".to_string(), json!(["AUDIO"]));
    gen_config.insert("speechConfig".to_string(), speech_config);
    gen_config.insert("temperature".to_string(), json!(req.temperature));

    if let Some(top_p) = req.top_p {
        gen_config.insert("topP".to_string(), json!(top_p));
    }
    if let Some(top_k) = req.top_k {
        gen_config.insert("topK".to_string(), json!(top_k));
    }
    if let Some(seed) = req.seed {
        gen_config.insert("seed".to_string(), json!(seed));
    }
    if let Some(pp) = req.presence_penalty {
        gen_config.insert("presencePenalty".to_string(), json!(pp));
    }
    if let Some(fp) = req.frequency_penalty {
        gen_config.insert("frequencyPenalty".to_string(), json!(fp));
    }
    if let Some(max_tokens) = req.max_output_tokens {
        gen_config.insert("maxOutputTokens".to_string(), json!(max_tokens));
    }

    let mut body = serde_json::Map::new();
    body.insert(
        "contents".to_string(),
        json!([{ "parts": [{ "text": prompt }] }]),
    );
    if !req.system_instruction.trim().is_empty() {
        body.insert(
            "systemInstruction".to_string(),
            json!({ "parts": [{ "text": req.system_instruction.trim() }] }),
        );
    }
    body.insert("generationConfig".to_string(), Value::Object(gen_config));

    (prompt, applied_voice, Value::Object(body))
}

/// Translates raw Gemini API errors into user-friendly Japanese messages matching `main.py`.
pub fn translate_gemini_error(model: &str, status: Option<u16>, raw: &str) -> String {
    if raw.contains("API_KEY_INVALID") || raw.contains("API key not valid") {
        return "API キーが無効です。Google AI Studio (https://aistudio.google.com/app/apikey) で取得された有効な API キーを入力してください。".to_string();
    }
    if status == Some(429) || raw.contains("RESOURCE_EXHAUSTED") || raw.contains("429") {
        return "API の利用制限（レートリミットまたはクォータ）に達しました。時間をおいて再度お試しください。".to_string();
    }
    if status == Some(404) || raw.contains("NOT_FOUND") || raw.to_lowercase().contains("not found")
    {
        return format!(
            "指定されたモデルが見つからないかアクセスできません。モデル名（{model}）をご確認の上、{DEFAULT_MODEL_ID} などの推奨モデルをお試しください。"
        );
    }
    format!("音声生成中にエラーが発生しました: {raw}")
}

/// Abstraction over Gemini REST synthesis & key validation for live execution and headless tests.
pub trait TtsClient: Send + Sync {
    fn synthesize(&self, api_key: &str, req: &TtsRequest) -> Result<SynthesisOutput, String>;
    fn validate_api_key(&self, api_key: &str) -> Result<(), String>;
}

/// Production Gemini REST API client (`generativelanguage.googleapis.com/v1beta`).
#[derive(Debug, Default, Clone, Copy)]
pub struct GeminiHttpClient;

impl TtsClient for GeminiHttpClient {
    fn synthesize(&self, api_key: &str, req: &TtsRequest) -> Result<SynthesisOutput, String> {
        let effective_key = api_key.trim();
        if effective_key.is_empty() {
            return Err("Google AI Studio の API キーが指定されていません。画面上部または環境変数 GEMINI_API_KEY に設定してください。".to_string());
        }

        let effective_model = if req.model.trim().is_empty() {
            DEFAULT_MODEL_ID
        } else {
            req.model.trim()
        };

        let (prompt, applied_voice, payload) = build_generate_content_payload(req);
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{effective_model}:generateContent"
        );

        let response = match ureq::post(&url)
            .set("x-goog-api-key", effective_key)
            .set("Content-Type", "application/json")
            .send_json(payload)
        {
            Ok(resp) => resp,
            Err(ureq::Error::Status(code, resp)) => {
                let body_text = resp.into_string().unwrap_or_default();
                return Err(translate_gemini_error(
                    effective_model,
                    Some(code),
                    &body_text,
                ));
            }
            Err(ureq::Error::Transport(err)) => {
                return Err(format!("Gemini API への接続に失敗しました: {err}"));
            }
        };

        let json_resp: Value = response
            .into_json()
            .map_err(|e| format!("Gemini API レスポンスの JSON 解析に失敗しました: {e}"))?;

        extract_audio_from_response(&json_resp, effective_model, &applied_voice, &prompt)
    }

    fn validate_api_key(&self, api_key: &str) -> Result<(), String> {
        let effective_key = api_key.trim();
        if effective_key.is_empty() {
            return Err("API キーが指定されていません。".to_string());
        }
        let url = "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1";
        match ureq::get(url).set("x-goog-api-key", effective_key).call() {
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(code, resp)) => {
                let body = resp.into_string().unwrap_or_default();
                Err(translate_gemini_error(DEFAULT_MODEL_ID, Some(code), &body))
            }
            Err(ureq::Error::Transport(err)) => {
                Err(format!("API キー検証の通信に失敗しました: {err}"))
            }
        }
    }
}

/// Extracts base64-encoded PCM chunks from Gemini `generateContent` JSON and wraps as RIFF WAV.
pub fn extract_audio_from_response(
    json_resp: &Value,
    applied_model: &str,
    applied_voice: &str,
    full_prompt_sent: &str,
) -> Result<SynthesisOutput, String> {
    let candidates = json_resp
        .get("candidates")
        .and_then(|c| c.as_array())
        .filter(|arr| !arr.is_empty())
        .ok_or_else(|| {
            "Gemini API から応答候補 (candidates) が返却されませんでした。プロンプトまたはAPIキーを確認してください。".to_string()
        })?;

    let parts = candidates[0]
        .get("content")
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut raw_pcm = Vec::new();
    let mut text_notes = Vec::new();

    for part in parts {
        let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
        if let Some(b64_str) = inline
            .and_then(|obj| obj.get("data"))
            .and_then(|d| d.as_str())
        {
            let decoded = BASE64
                .decode(b64_str)
                .map_err(|e| format!("音声データの Base64 デコードに失敗しました: {e}"))?;
            raw_pcm.extend_from_slice(&decoded);
        }
        if let Some(txt) = part.get("text").and_then(|t| t.as_str()) {
            let trimmed = txt.trim();
            if !trimmed.is_empty() {
                text_notes.push(trimmed.to_string());
            }
        }
    }

    if raw_pcm.is_empty() {
        let mut msg = "音声データが取得できませんでした。".to_string();
        if !text_notes.is_empty() {
            msg.push_str(&format!(" (モデルからの返答: {})", text_notes.join(" ")));
        }
        return Err(msg);
    }

    let wav_bytes = pcm_to_wav_bytes(&raw_pcm);
    let bytes_per_sec =
        f64::from(SAMPLE_RATE) * f64::from(CHANNELS) * f64::from(BITS_PER_SAMPLE / 8);
    let duration_seconds = ((raw_pcm.len() as f64 / bytes_per_sec) * 100.0).round() / 100.0;

    Ok(SynthesisOutput {
        wav_bytes,
        duration_seconds,
        applied_model: applied_model.to_string(),
        applied_voice: applied_voice.to_string(),
        full_prompt_sent: full_prompt_sent.to_string(),
    })
}

/// Deterministic mock TTS client for offline tests and headless UI verification.
#[derive(Debug, Default, Clone)]
pub struct MockTtsClient {
    pub fail_with: Option<String>,
}

impl TtsClient for MockTtsClient {
    fn synthesize(&self, api_key: &str, req: &TtsRequest) -> Result<SynthesisOutput, String> {
        if api_key.trim().is_empty() {
            return Err("Google AI Studio の API キーが指定されていません。".to_string());
        }
        if let Some(ref err) = self.fail_with {
            return Err(err.clone());
        }
        let (prompt, applied_voice, _) = build_generate_content_payload(req);
        // Generate 0.5 seconds (12000 samples) of 440 Hz sine wave PCM
        let sample_count = (SAMPLE_RATE / 2) as usize;
        let mut raw_pcm = Vec::with_capacity(sample_count * 2);
        for i in 0..sample_count {
            let t = i as f64 / f64::from(SAMPLE_RATE);
            let sample = ((t * 440.0 * std::f64::consts::TAU).sin() * 10000.0) as i16;
            raw_pcm.extend_from_slice(&sample.to_le_bytes());
        }
        let wav_bytes = pcm_to_wav_bytes(&raw_pcm);
        Ok(SynthesisOutput {
            wav_bytes,
            duration_seconds: 0.5,
            applied_model: req.model.clone(),
            applied_voice,
            full_prompt_sent: prompt,
        })
    }

    fn validate_api_key(&self, api_key: &str) -> Result<(), String> {
        if api_key.trim().is_empty() {
            Err("API キーが指定されていません。".to_string())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_builder_matches_web_version() {
        let mut req = TtsRequest {
            text: "こんにちは".to_string(),
            ..Default::default()
        };
        assert_eq!(build_prompt_with_direction(&req), "こんにちは");

        req.audio_profile = "テック系ポッドキャスター".to_string();
        req.scene = "静かなスタジオ".to_string();
        req.director_style = "明るく明瞭".to_string();
        req.director_pacing = "少し早め".to_string();
        req.director_accent = "標準語".to_string();

        let prompt = build_prompt_with_direction(&req);
        assert!(prompt.contains("# AUDIO PROFILE\nテック系ポッドキャスター"));
        assert!(prompt.contains("## THE SCENE\n静かなスタジオ"));
        assert!(prompt.contains(
            "### DIRECTOR'S NOTES\n- Style: 明るく明瞭\n- Pacing: 少し早め\n- Accent: 標準語"
        ));
        assert!(prompt.contains("#### TRANSCRIPT\nこんにちは"));
    }

    #[test]
    fn payload_switches_single_and_multi_speaker_and_optional_params() {
        let mut req = TtsRequest {
            text: "テスト".to_string(),
            top_p: Some(0.95),
            system_instruction: "プロのナレーター".to_string(),
            ..Default::default()
        };
        let (_, voice_single, body_single) = build_generate_content_payload(&req);
        assert_eq!(voice_single, "Single: Kore");
        assert_eq!(
            body_single["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"],
            "Kore"
        );
        assert!(
            body_single["generationConfig"]
                .get("presencePenalty")
                .is_none()
        );
        assert_eq!(
            body_single["systemInstruction"]["parts"][0]["text"],
            "プロのナレーター"
        );

        req.is_multi_speaker = true;
        req.speakers = vec![
            SpeakerConfig {
                speaker: "Anya".to_string(),
                voice_name: "Kore".to_string(),
            },
            SpeakerConfig {
                speaker: "Liam".to_string(),
                voice_name: "Puck".to_string(),
            },
        ];
        let (_, voice_multi, body_multi) = build_generate_content_payload(&req);
        assert_eq!(voice_multi, "Multi-speaker: Anya (Kore), Liam (Puck)");
        assert_eq!(
            body_multi["generationConfig"]["speechConfig"]["multiSpeakerVoiceConfig"]["speakerVoiceConfigs"]
                [1]["speaker"],
            "Liam"
        );
    }

    #[test]
    fn extract_audio_decodes_inline_data_and_reports_text_fallback() {
        let pcm = vec![0x10u8, 0x20, 0x30, 0x40];
        let b64 = BASE64.encode(&pcm);
        let resp = json!({
            "candidates": [{
                "content": {
                    "parts": [{
                        "inlineData": {
                            "mimeType": "audio/L16;rate=24000",
                            "data": b64
                        }
                    }]
                }
            }]
        });
        let out = extract_audio_from_response(&resp, DEFAULT_MODEL_ID, "Single: Kore", "hello")
            .expect("audio extracted");
        assert_eq!(&out.wav_bytes[0..4], b"RIFF");
        assert_eq!(&out.wav_bytes[44..], &pcm);

        let text_only = json!({
            "candidates": [{
                "content": {
                    "parts": [{ "text": "Safety blocked" }]
                }
            }]
        });
        let err = extract_audio_from_response(&text_only, DEFAULT_MODEL_ID, "Single: Kore", "hi")
            .unwrap_err();
        assert!(err.contains("Safety blocked"));
    }

    #[test]
    fn error_translator_handles_known_gemini_errors() {
        assert!(
            translate_gemini_error("m", Some(400), "API_KEY_INVALID").contains("API キーが無効")
        );
        assert!(translate_gemini_error("m", Some(429), "RESOURCE_EXHAUSTED").contains("利用制限"));
        assert!(translate_gemini_error("bad-model", Some(404), "NOT_FOUND").contains("bad-model"));
    }
}
