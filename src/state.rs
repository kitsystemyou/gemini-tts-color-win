use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use amaterasu::prelude::*;

use crate::audio::{AudioPlayer, create_audio_player, wav_to_i16_samples};
use crate::gemini::{
    AVAILABLE_MODELS, CUSTOM_MODEL_SENTINEL, DEFAULT_MODEL_ID, GeminiHttpClient, LANGUAGE_OPTIONS,
    SpeakerConfig, SynthesisOutput, TtsClient, TtsRequest,
};
use crate::presets::AudioTagCategory;
use crate::storage::{ApiKeySource, HistoryEntry, StorageManager};
use crate::voices::VoiceCategory;

/// Separates live typed state (`value`) from rendered `TextInput` props (`seed_text`, `seed_rev`).
///
/// `amaterasu`'s `Win32Backend` calls `SetWindowTextW` whenever a `TextInput`'s props change,
/// which resets the cursor and cancels active Japanese IME composition. Reading only `seed_text`
/// and `seed_rev` during `render` ensures `SetWindowTextW` only runs on programmatic changes.
#[derive(Clone)]
pub struct InputBuffer {
    pub value: Signal<String>,
    pub seed_text: Signal<String>,
    pub seed_rev: Signal<i32>,
}

impl InputBuffer {
    pub fn new(initial: impl Into<String>) -> Self {
        let s = initial.into();
        Self {
            value: Signal::new(s.clone()),
            seed_text: Signal::new(s),
            seed_rev: Signal::new(0),
        }
    }

    pub fn get(&self) -> String {
        self.value.get()
    }

    pub fn on_user_type(&self, text: &str) {
        self.value.set(text.to_string());
    }

    pub fn set_programmatic(&self, text: impl Into<String>) {
        let s = text.into();
        self.value.set(s.clone());
        self.seed_text.set(s);
        self.seed_rev.update(|r| *r = r.wrapping_add(1));
    }
}

/// Active left-pane configuration tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LeftTab {
    #[default]
    ModelAndVoice,
    Director,
    Parameters,
}

/// Active right-pane workspace tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightTab {
    #[default]
    Script,
    Player,
    History,
}

/// Thread-safe messages posted from background HTTP/audio threads to the UI thread.
#[derive(Debug)]
pub enum AppMsg {
    KeyValidated(Result<(), String>),
    SynthesisFinished {
        request: Box<TtsRequest>,
        result: Result<SynthesisOutput, String>,
    },
    PlaybackProgress {
        current_secs: f64,
    },
    PlaybackFinished,
}

/// Complete reactive application state for `gemini-tts-color-win`.
pub struct AppState {
    pub tx: Rc<RefCell<Option<Dispatcher<AppMsg>>>>,
    pub tts_client: Arc<dyn TtsClient>,
    pub audio_player: Arc<dyn AudioPlayer>,
    pub storage: StorageManager,

    // Window & Navigation
    pub theme_mode: Signal<ThemeMode>,
    pub left_tab: Signal<LeftTab>,
    pub right_tab: Signal<RightTab>,
    pub left_pane_width: Signal<f32>,
    pub status_banner: Signal<String>,

    // API Key Management
    pub api_key: Signal<String>,
    pub api_key_draft: InputBuffer,
    pub api_key_source: Signal<ApiKeySource>,
    pub editing_api_key: Signal<bool>,
    pub validating_key: Signal<bool>,

    // Model & Language
    pub selected_model_idx: Signal<usize>,
    pub custom_model: InputBuffer,
    pub selected_language_idx: Signal<usize>,

    // Voices & Speakers
    pub is_multi_speaker: Signal<bool>,
    pub voice_search: InputBuffer,
    pub voice_category: Signal<VoiceCategory>,
    pub selected_voice: Signal<String>,
    pub multi_speakers: Signal<Vec<SpeakerConfig>>,
    pub selected_speaker_idx: Signal<usize>,
    pub speaker_name_buf: InputBuffer,

    // Director Notes
    pub audio_profile: InputBuffer,
    pub scene: InputBuffer,
    pub director_style: InputBuffer,
    pub director_pacing: InputBuffer,
    pub director_accent: InputBuffer,

    // Generation Parameters
    pub temperature: Signal<f32>,
    pub temp_input: InputBuffer,
    pub use_top_p: Signal<bool>,
    pub top_p_input: InputBuffer,
    pub top_k_input: InputBuffer,
    pub seed_input: InputBuffer,
    pub use_presence_penalty: Signal<bool>,
    pub presence_penalty_input: InputBuffer,
    pub use_frequency_penalty: Signal<bool>,
    pub frequency_penalty_input: InputBuffer,
    pub max_tokens_input: InputBuffer,
    pub system_instruction: InputBuffer,

    // Script Editor & Audio Tags
    pub tag_category: Signal<AudioTagCategory>,
    pub script_lines: Signal<Vec<String>>,
    pub selected_line_idx: Signal<usize>,
    pub script_line_buf: InputBuffer,
    pub is_generating: Signal<bool>,

    // Player & Audio State
    pub current_wav: Signal<Option<Vec<u8>>>,
    pub current_samples: Signal<Vec<i16>>,
    pub current_duration_secs: Signal<f64>,
    pub current_position_secs: Signal<f64>,
    pub playback_speed: Signal<f32>,
    pub is_playing: Signal<bool>,
    pub is_paused: Signal<bool>,
    pub applied_model: Signal<String>,
    pub applied_voice: Signal<String>,
    pub full_prompt_sent: Signal<String>,

    // History
    pub history: Signal<Vec<HistoryEntry>>,
    pub selected_history_idx: Signal<Option<usize>>,
    pub confirm_clear_history: Signal<bool>,
}

impl AppState {
    pub fn new_default() -> Self {
        Self::with_deps(
            Arc::new(GeminiHttpClient),
            create_audio_player(),
            StorageManager::new_default(),
        )
    }

    pub fn with_deps(
        tts_client: Arc<dyn TtsClient>,
        audio_player: Arc<dyn AudioPlayer>,
        storage: StorageManager,
    ) -> Self {
        let (initial_key, key_source) = storage.resolve_api_key();
        let initial_history = storage.load_history();
        let initial_settings = storage.load_settings();
        let initial_left_width = if initial_settings.left_pane_width.is_finite() {
            initial_settings.left_pane_width.clamp(280.0, 900.0)
        } else {
            370.0
        };
        let status_msg = match key_source {
            ApiKeySource::SavedEncrypted => {
                "準備完了: 保存済み暗号化 API キーを読み込みました。".to_string()
            }
            ApiKeySource::EnvGemini | ApiKeySource::EnvGoogle | ApiKeySource::DotEnv => {
                "準備完了: 環境変数 / .env の API キーを検出しました。".to_string()
            }
            ApiKeySource::None => {
                "待機中: 上部の「キー編集」から Google AI Studio API キーを設定してください。"
                    .to_string()
            }
        };

        let defaults = TtsRequest::default();
        let first_speaker_name = defaults
            .speakers
            .first()
            .map(|s| s.speaker.clone())
            .unwrap_or_else(|| "Speaker 1".to_string());

        Self {
            tx: Rc::new(RefCell::new(None)),
            tts_client,
            audio_player,
            storage,
            theme_mode: Signal::new(ThemeMode::Dark),
            left_tab: Signal::new(LeftTab::ModelAndVoice),
            right_tab: Signal::new(RightTab::Script),
            left_pane_width: Signal::new(initial_left_width),
            status_banner: Signal::new(status_msg),

            api_key: Signal::new(initial_key.clone()),
            api_key_draft: InputBuffer::new(initial_key),
            api_key_source: Signal::new(key_source),
            editing_api_key: Signal::new(false),
            validating_key: Signal::new(false),

            selected_model_idx: Signal::new(0),
            custom_model: InputBuffer::new(String::new()),
            selected_language_idx: Signal::new(1), // ja-JP

            is_multi_speaker: Signal::new(false),
            voice_search: InputBuffer::new(String::new()),
            voice_category: Signal::new(VoiceCategory::All),
            selected_voice: Signal::new(defaults.voice_name),
            multi_speakers: Signal::new(defaults.speakers),
            selected_speaker_idx: Signal::new(0),
            speaker_name_buf: InputBuffer::new(first_speaker_name),

            audio_profile: InputBuffer::new(String::new()),
            scene: InputBuffer::new(String::new()),
            director_style: InputBuffer::new(String::new()),
            director_pacing: InputBuffer::new(String::new()),
            director_accent: InputBuffer::new(String::new()),

            temperature: Signal::new(1.0),
            temp_input: InputBuffer::new("1.00"),
            use_top_p: Signal::new(false),
            top_p_input: InputBuffer::new("0.95"),
            top_k_input: InputBuffer::new(String::new()),
            seed_input: InputBuffer::new(String::new()),
            use_presence_penalty: Signal::new(false),
            presence_penalty_input: InputBuffer::new("0.0"),
            use_frequency_penalty: Signal::new(false),
            frequency_penalty_input: InputBuffer::new("0.0"),
            max_tokens_input: InputBuffer::new(String::new()),
            system_instruction: InputBuffer::new(String::new()),

            tag_category: Signal::new(AudioTagCategory::Emotion),
            script_lines: Signal::new(vec![String::new()]),
            selected_line_idx: Signal::new(0),
            script_line_buf: InputBuffer::new(String::new()),
            is_generating: Signal::new(false),

            current_wav: Signal::new(None),
            current_samples: Signal::new(Vec::new()),
            current_duration_secs: Signal::new(0.0),
            current_position_secs: Signal::new(0.0),
            playback_speed: Signal::new(1.0),
            is_playing: Signal::new(false),
            is_paused: Signal::new(false),
            applied_model: Signal::new(String::new()),
            applied_voice: Signal::new(String::new()),
            full_prompt_sent: Signal::new(String::new()),

            history: Signal::new(initial_history),
            selected_history_idx: Signal::new(None),
            confirm_clear_history: Signal::new(false),
        }
    }

    pub fn full_script_text(&self) -> String {
        self.script_lines.with(|lines| lines.join("\n"))
    }

    pub fn active_model_id(&self) -> String {
        let idx = self.selected_model_idx.get();
        if let Some(m) = AVAILABLE_MODELS.get(idx) {
            m.id.to_string()
        } else {
            let custom = self.custom_model.get();
            let trimmed = custom.trim();
            if trimmed.is_empty() || trimmed == CUSTOM_MODEL_SENTINEL {
                DEFAULT_MODEL_ID.to_string()
            } else {
                trimmed.to_string()
            }
        }
    }

    pub fn active_language_code(&self) -> String {
        let idx = self.selected_language_idx.get();
        LANGUAGE_OPTIONS
            .get(idx)
            .map(|l| l.code.to_string())
            .unwrap_or_default()
    }

    pub fn build_tts_request(&self) -> Result<TtsRequest, String> {
        self.request_handles().build()
    }

    pub fn request_handles(&self) -> RequestHandles {
        RequestHandles {
            script_lines: self.script_lines.clone(),
            selected_model_idx: self.selected_model_idx.clone(),
            custom_model: self.custom_model.clone(),
            selected_language_idx: self.selected_language_idx.clone(),
            is_multi_speaker: self.is_multi_speaker.clone(),
            selected_voice: self.selected_voice.clone(),
            multi_speakers: self.multi_speakers.clone(),
            scene: self.scene.clone(),
            audio_profile: self.audio_profile.clone(),
            director_style: self.director_style.clone(),
            director_pacing: self.director_pacing.clone(),
            director_accent: self.director_accent.clone(),
            system_instruction: self.system_instruction.clone(),
            temperature: self.temperature.clone(),
            use_top_p: self.use_top_p.clone(),
            top_p_input: self.top_p_input.clone(),
            top_k_input: self.top_k_input.clone(),
            seed_input: self.seed_input.clone(),
            use_presence_penalty: self.use_presence_penalty.clone(),
            presence_penalty_input: self.presence_penalty_input.clone(),
            use_frequency_penalty: self.use_frequency_penalty.clone(),
            frequency_penalty_input: self.frequency_penalty_input.clone(),
            max_tokens_input: self.max_tokens_input.clone(),
        }
    }

    pub fn restore_handles(&self) -> RestoreHandles {
        RestoreHandles {
            selected_model_idx: self.selected_model_idx.clone(),
            custom_model: self.custom_model.clone(),
            selected_language_idx: self.selected_language_idx.clone(),
            is_multi_speaker: self.is_multi_speaker.clone(),
            selected_voice: self.selected_voice.clone(),
            multi_speakers: self.multi_speakers.clone(),
            selected_speaker_idx: self.selected_speaker_idx.clone(),
            speaker_name_buf: self.speaker_name_buf.clone(),
            audio_profile: self.audio_profile.clone(),
            scene: self.scene.clone(),
            director_style: self.director_style.clone(),
            director_pacing: self.director_pacing.clone(),
            director_accent: self.director_accent.clone(),
            temperature: self.temperature.clone(),
            temp_input: self.temp_input.clone(),
            use_top_p: self.use_top_p.clone(),
            top_p_input: self.top_p_input.clone(),
            top_k_input: self.top_k_input.clone(),
            seed_input: self.seed_input.clone(),
            use_presence_penalty: self.use_presence_penalty.clone(),
            presence_penalty_input: self.presence_penalty_input.clone(),
            use_frequency_penalty: self.use_frequency_penalty.clone(),
            frequency_penalty_input: self.frequency_penalty_input.clone(),
            max_tokens_input: self.max_tokens_input.clone(),
            system_instruction: self.system_instruction.clone(),
            script_lines: self.script_lines.clone(),
            selected_line_idx: self.selected_line_idx.clone(),
            script_line_buf: self.script_line_buf.clone(),
        }
    }

    pub fn load_wav_into_player(
        &self,
        wav_bytes: Vec<u8>,
        duration_secs: f64,
        model: String,
        voice: String,
        full_prompt: String,
    ) {
        let samples = wav_to_i16_samples(&wav_bytes);
        self.current_wav.set(Some(wav_bytes));
        self.current_samples.set(samples);
        self.current_duration_secs.set(duration_secs);
        self.current_position_secs.set(0.0);
        self.applied_model.set(model);
        self.applied_voice.set(voice);
        self.full_prompt_sent.set(full_prompt);
        self.is_playing.set(false);
        self.is_paused.set(false);
    }

    pub fn restore_from_request(&self, req: &TtsRequest) {
        self.restore_handles().apply(req);
    }
}

/// Cloneable signal bundle used to build a [`TtsRequest`] inside event closures.
#[derive(Clone)]
pub struct RequestHandles {
    pub script_lines: Signal<Vec<String>>,
    pub selected_model_idx: Signal<usize>,
    pub custom_model: InputBuffer,
    pub selected_language_idx: Signal<usize>,
    pub is_multi_speaker: Signal<bool>,
    pub selected_voice: Signal<String>,
    pub multi_speakers: Signal<Vec<SpeakerConfig>>,
    pub scene: InputBuffer,
    pub audio_profile: InputBuffer,
    pub director_style: InputBuffer,
    pub director_pacing: InputBuffer,
    pub director_accent: InputBuffer,
    pub system_instruction: InputBuffer,
    pub temperature: Signal<f32>,
    pub use_top_p: Signal<bool>,
    pub top_p_input: InputBuffer,
    pub top_k_input: InputBuffer,
    pub seed_input: InputBuffer,
    pub use_presence_penalty: Signal<bool>,
    pub presence_penalty_input: InputBuffer,
    pub use_frequency_penalty: Signal<bool>,
    pub frequency_penalty_input: InputBuffer,
    pub max_tokens_input: InputBuffer,
}

impl RequestHandles {
    pub fn build(&self) -> Result<TtsRequest, String> {
        let full_text = self.script_lines.with(|lines| lines.join("\n"));
        let trimmed_text = full_text.trim().to_string();
        if trimmed_text.is_empty() {
            return Err("読み上げテキストを入力してください。".to_string());
        }

        let model = AVAILABLE_MODELS
            .get(self.selected_model_idx.get())
            .map(|m| m.id.to_string())
            .unwrap_or_else(|| {
                let custom = self.custom_model.get();
                let trimmed = custom.trim();
                if trimmed.is_empty() || trimmed == CUSTOM_MODEL_SENTINEL {
                    DEFAULT_MODEL_ID.to_string()
                } else {
                    trimmed.to_string()
                }
            });

        let language_code = LANGUAGE_OPTIONS
            .get(self.selected_language_idx.get())
            .map(|l| l.code.to_string())
            .unwrap_or_default();

        let top_p = parse_checked_f32(
            self.use_top_p.get(),
            &self.top_p_input.get(),
            "Top-P",
            0.0,
            1.0,
        )?;
        let top_k = parse_optional_i32(&self.top_k_input.get(), "Top-K")?.map(|v| v.clamp(1, 64));
        let seed = parse_optional_i64(&self.seed_input.get(), "Seed")?;
        let presence_penalty = parse_checked_f32(
            self.use_presence_penalty.get(),
            &self.presence_penalty_input.get(),
            "Presence Penalty",
            -2.0,
            2.0,
        )?;
        let frequency_penalty = parse_checked_f32(
            self.use_frequency_penalty.get(),
            &self.frequency_penalty_input.get(),
            "Frequency Penalty",
            -2.0,
            2.0,
        )?;
        let max_output_tokens =
            parse_optional_i32(&self.max_tokens_input.get(), "Max Output Tokens")?;

        Ok(TtsRequest {
            text: trimmed_text,
            model,
            is_multi_speaker: self.is_multi_speaker.get(),
            voice_name: self.selected_voice.get(),
            speakers: self.multi_speakers.get(),
            scene: self.scene.get().trim().to_string(),
            audio_profile: self.audio_profile.get().trim().to_string(),
            director_style: self.director_style.get().trim().to_string(),
            director_pacing: self.director_pacing.get().trim().to_string(),
            director_accent: self.director_accent.get().trim().to_string(),
            system_instruction: self.system_instruction.get().trim().to_string(),
            language_code,
            temperature: self.temperature.get().clamp(0.0, 2.0),
            top_p,
            top_k,
            seed,
            presence_penalty,
            frequency_penalty,
            max_output_tokens,
        })
    }
}

/// Cloneable signal bundle used to restore UI fields from a [`TtsRequest`].
#[derive(Clone)]
pub struct RestoreHandles {
    pub selected_model_idx: Signal<usize>,
    pub custom_model: InputBuffer,
    pub selected_language_idx: Signal<usize>,
    pub is_multi_speaker: Signal<bool>,
    pub selected_voice: Signal<String>,
    pub multi_speakers: Signal<Vec<SpeakerConfig>>,
    pub selected_speaker_idx: Signal<usize>,
    pub speaker_name_buf: InputBuffer,
    pub audio_profile: InputBuffer,
    pub scene: InputBuffer,
    pub director_style: InputBuffer,
    pub director_pacing: InputBuffer,
    pub director_accent: InputBuffer,
    pub temperature: Signal<f32>,
    pub temp_input: InputBuffer,
    pub use_top_p: Signal<bool>,
    pub top_p_input: InputBuffer,
    pub top_k_input: InputBuffer,
    pub seed_input: InputBuffer,
    pub use_presence_penalty: Signal<bool>,
    pub presence_penalty_input: InputBuffer,
    pub use_frequency_penalty: Signal<bool>,
    pub frequency_penalty_input: InputBuffer,
    pub max_tokens_input: InputBuffer,
    pub system_instruction: InputBuffer,
    pub script_lines: Signal<Vec<String>>,
    pub selected_line_idx: Signal<usize>,
    pub script_line_buf: InputBuffer,
}

impl RestoreHandles {
    pub fn apply(&self, req: &TtsRequest) {
        if let Some(pos) = AVAILABLE_MODELS.iter().position(|m| m.id == req.model) {
            self.selected_model_idx.set(pos);
            self.custom_model.set_programmatic(String::new());
        } else {
            self.selected_model_idx.set(AVAILABLE_MODELS.len());
            self.custom_model.set_programmatic(req.model.clone());
        }

        if let Some(lang_pos) = LANGUAGE_OPTIONS
            .iter()
            .position(|l| l.code == req.language_code)
        {
            self.selected_language_idx.set(lang_pos);
        }

        self.is_multi_speaker.set(req.is_multi_speaker);
        self.selected_voice.set(req.voice_name.clone());
        if !req.speakers.is_empty() {
            self.multi_speakers.set(req.speakers.clone());
            self.selected_speaker_idx.set(0);
            self.speaker_name_buf
                .set_programmatic(req.speakers[0].speaker.clone());
        }

        self.audio_profile
            .set_programmatic(req.audio_profile.clone());
        self.scene.set_programmatic(req.scene.clone());
        self.director_style
            .set_programmatic(req.director_style.clone());
        self.director_pacing
            .set_programmatic(req.director_pacing.clone());
        self.director_accent
            .set_programmatic(req.director_accent.clone());

        self.temperature.set(req.temperature);
        self.temp_input
            .set_programmatic(format!("{:.2}", req.temperature));

        if let Some(tp) = req.top_p {
            self.use_top_p.set(true);
            self.top_p_input.set_programmatic(format!("{tp:.2}"));
        } else {
            self.use_top_p.set(false);
        }
        self.top_k_input
            .set_programmatic(req.top_k.map(|v| v.to_string()).unwrap_or_default());
        self.seed_input
            .set_programmatic(req.seed.map(|v| v.to_string()).unwrap_or_default());

        if let Some(pp) = req.presence_penalty {
            self.use_presence_penalty.set(true);
            self.presence_penalty_input
                .set_programmatic(format!("{pp:.1}"));
        } else {
            self.use_presence_penalty.set(false);
        }
        if let Some(fp) = req.frequency_penalty {
            self.use_frequency_penalty.set(true);
            self.frequency_penalty_input
                .set_programmatic(format!("{fp:.1}"));
        } else {
            self.use_frequency_penalty.set(false);
        }
        self.max_tokens_input.set_programmatic(
            req.max_output_tokens
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.system_instruction
            .set_programmatic(req.system_instruction.clone());

        let lines: Vec<String> = if req.text.is_empty() {
            vec![String::new()]
        } else {
            req.text.lines().map(ToString::to_string).collect()
        };
        let first_line = lines.first().cloned().unwrap_or_default();
        self.script_lines.set(lines);
        self.selected_line_idx.set(0);
        self.script_line_buf.set_programmatic(first_line);
    }
}

fn parse_checked_f32(
    enabled: bool,
    raw: &str,
    field: &str,
    min: f32,
    max: f32,
) -> Result<Option<f32>, String> {
    if !enabled {
        return Ok(None);
    }
    let val = raw
        .trim()
        .parse::<f32>()
        .map_err(|_| format!("{field} は {min:.1}〜{max:.1} の数値で入力してください。"))?;
    Ok(Some(val.clamp(min, max)))
}

fn parse_optional_i32(raw: &str, field: &str) -> Result<Option<i32>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<i32>()
        .map(Some)
        .map_err(|_| format!("{field} は整数で入力してください。"))
}

fn parse_optional_i64(raw: &str, field: &str) -> Result<Option<i64>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<i64>()
        .map(Some)
        .map_err(|_| format!("{field} は整数で入力してください。"))
}
