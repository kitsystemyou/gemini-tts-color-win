use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::gemini::TtsRequest;
use crate::platform::{NativePlatformServices, PlatformServices};

pub const MAX_HISTORY: usize = 20;
pub const DEFAULT_LEFT_PANE_WIDTH: f32 = 370.0;

/// User preferences stored locally alongside encrypted credentials.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub left_pane_width: f32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            left_pane_width: DEFAULT_LEFT_PANE_WIDTH,
        }
    }
}

/// Metadata record for a synthesized audio clip stored on disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: u64,
    pub timestamp: String,
    pub text_preview: String,
    pub model: String,
    pub voice_summary: String,
    pub duration_secs: f64,
    pub wav_filename: String,
    pub request: TtsRequest,
    pub full_prompt_sent: String,
}

/// Source of the active API key for status display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKeySource {
    None,
    SavedEncrypted,
    EnvGemini,
    EnvGoogle,
    DotEnv,
}

/// File-backed storage manager for DPAPI-encrypted API keys and WAV history.
#[derive(Clone)]
pub struct StorageManager {
    data_dir: PathBuf,
    platform: Arc<dyn PlatformServices>,
}

impl StorageManager {
    pub fn new_default() -> Self {
        Self::with_dir(default_data_dir(), Arc::new(NativePlatformServices))
    }

    pub fn with_dir(data_dir: PathBuf, platform: Arc<dyn PlatformServices>) -> Self {
        Self { data_dir, platform }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn platform(&self) -> &dyn PlatformServices {
        self.platform.as_ref()
    }

    fn key_file_path(&self) -> PathBuf {
        self.data_dir.join("api_key.dpapi")
    }

    fn history_dir(&self) -> PathBuf {
        self.data_dir.join("history")
    }

    fn history_index_path(&self) -> PathBuf {
        self.history_dir().join("history.json")
    }

    fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    /// Loads persisted UI preferences or returns sensible defaults.
    pub fn load_settings(&self) -> AppSettings {
        let Ok(raw) = fs::read_to_string(self.settings_path()) else {
            return AppSettings::default();
        };
        let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&raw) else {
            return AppSettings::default();
        };
        if !parsed.left_pane_width.is_finite() {
            parsed.left_pane_width = DEFAULT_LEFT_PANE_WIDTH;
        }
        parsed
    }

    /// Saves UI preferences (`settings.json`) to the local app data directory.
    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        fs::create_dir_all(&self.data_dir)
            .map_err(|e| format!("設定保存ディレクトリの作成に失敗しました: {e}"))?;
        let json = serde_json::to_string_pretty(settings)
            .map_err(|e| format!("設定 JSON の生成に失敗しました: {e}"))?;
        fs::write(self.settings_path(), json)
            .map_err(|e| format!("設定ファイルの保存に失敗しました: {e}"))
    }

    /// Resolves the API key following `gemini-tts-color` precedence:
    /// 1) saved encrypted key, 2) `GEMINI_API_KEY`, 3) `GOOGLE_API_KEY`, 4) `.env`.
    pub fn resolve_api_key(&self) -> (String, ApiKeySource) {
        if let Ok(cipher) = fs::read(self.key_file_path())
            && let Ok(plain) = self.platform.decrypt_secret(&cipher)
            && let Ok(key) = String::from_utf8(plain)
        {
            let trimmed = key.trim().to_string();
            if !trimmed.is_empty() {
                return (trimmed, ApiKeySource::SavedEncrypted);
            }
        }

        if let Ok(val) = std::env::var("GEMINI_API_KEY")
            && !val.trim().is_empty()
        {
            return (val.trim().to_string(), ApiKeySource::EnvGemini);
        }

        if let Ok(val) = std::env::var("GOOGLE_API_KEY")
            && !val.trim().is_empty()
        {
            return (val.trim().to_string(), ApiKeySource::EnvGoogle);
        }

        if let Some(val) = read_dotenv_key(Path::new(".env")) {
            return (val, ApiKeySource::DotEnv);
        }

        (String::new(), ApiKeySource::None)
    }

    pub fn save_api_key(&self, raw_key: &str) -> Result<ApiKeySource, String> {
        let trimmed = raw_key.trim();
        if trimmed.is_empty() {
            self.clear_saved_api_key()?;
            let (_, source) = self.resolve_api_key();
            return Ok(source);
        }
        fs::create_dir_all(&self.data_dir)
            .map_err(|e| format!("設定ディレクトリの作成に失敗しました: {e}"))?;
        let encrypted = self.platform.encrypt_secret(trimmed.as_bytes())?;
        fs::write(self.key_file_path(), encrypted)
            .map_err(|e| format!("API キーの保存に失敗しました: {e}"))?;
        Ok(ApiKeySource::SavedEncrypted)
    }

    pub fn clear_saved_api_key(&self) -> Result<(), String> {
        let path = self.key_file_path();
        if path.exists() {
            fs::remove_file(path)
                .map_err(|e| format!("保存済み API キーの削除に失敗しました: {e}"))?;
        }
        Ok(())
    }

    pub fn load_history(&self) -> Vec<HistoryEntry> {
        let path = self.history_index_path();
        let Ok(raw) = fs::read_to_string(path) else {
            return Vec::new();
        };
        serde_json::from_str::<Vec<HistoryEntry>>(&raw).unwrap_or_default()
    }

    /// Saves a generated WAV clip and prepends its metadata entry, capping at 20 entries.
    pub fn record_history(
        &self,
        request: &TtsRequest,
        applied_model: &str,
        applied_voice: &str,
        duration_secs: f64,
        full_prompt_sent: &str,
        wav_bytes: &[u8],
    ) -> Result<Vec<HistoryEntry>, String> {
        let hist_dir = self.history_dir();
        fs::create_dir_all(&hist_dir)
            .map_err(|e| format!("履歴ディレクトリの作成に失敗しました: {e}"))?;

        let id = unique_millis_id();
        let wav_filename = format!("gemini_tts_{id}.wav");
        fs::write(hist_dir.join(&wav_filename), wav_bytes)
            .map_err(|e| format!("WAV 履歴ファイルの書き出しに失敗しました: {e}"))?;

        let preview = make_preview(&request.text, 48);
        let entry = HistoryEntry {
            id,
            timestamp: format_utc_timestamp_from_secs(id / 1000),
            text_preview: preview,
            model: applied_model.to_string(),
            voice_summary: applied_voice.to_string(),
            duration_secs,
            wav_filename,
            request: request.clone(),
            full_prompt_sent: full_prompt_sent.to_string(),
        };

        let mut list = self.load_history();
        list.insert(0, entry);

        while list.len() > MAX_HISTORY {
            if let Some(evicted) = list.pop() {
                let orphan = hist_dir.join(evicted.wav_filename);
                let _ = fs::remove_file(orphan);
            }
        }

        self.write_history_index(&list)?;
        Ok(list)
    }

    pub fn load_history_wav(&self, entry: &HistoryEntry) -> Result<Vec<u8>, String> {
        let path = self.history_dir().join(&entry.wav_filename);
        fs::read(&path).map_err(|e| format!("履歴音声ファイルの読み込みに失敗しました: {e}"))
    }

    pub fn clear_history(&self) -> Result<(), String> {
        let hist_dir = self.history_dir();
        if hist_dir.exists() {
            for entry in self.load_history() {
                let _ = fs::remove_file(hist_dir.join(entry.wav_filename));
            }
            let idx = self.history_index_path();
            if idx.exists() {
                fs::remove_file(idx)
                    .map_err(|e| format!("履歴インデックスの削除に失敗しました: {e}"))?;
            }
        }
        Ok(())
    }

    fn write_history_index(&self, list: &[HistoryEntry]) -> Result<(), String> {
        let json = serde_json::to_string_pretty(list)
            .map_err(|e| format!("履歴 JSON の生成に失敗しました: {e}"))?;
        fs::write(self.history_index_path(), json)
            .map_err(|e| format!("履歴インデックスの保存に失敗しました: {e}"))
    }
}

pub fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA")
            && !local_app_data.trim().is_empty()
        {
            return PathBuf::from(local_app_data).join("GeminiTtsColor");
        }
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("gemini-tts-color-win");
    }
    PathBuf::from(".gemini-tts-color-win")
}

/// Generates a filesystem-safe export filename matching `gemini-tts-color` conventions.
pub fn default_wav_export_filename(id: Option<u64>) -> String {
    match id {
        Some(item_id) => format!("gemini_tts_{item_id}.wav"),
        None => {
            let secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let ts = format_utc_timestamp_from_secs(secs).replace([':', ' ', '-'], "_");
            format!("gemini_tts_{ts}.wav")
        }
    }
}

fn read_dotenv_key(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    for target_var in ["GEMINI_API_KEY", "GOOGLE_API_KEY"] {
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=')
                && k.trim() == target_var
            {
                let unquoted = v.trim().trim_matches('"').trim_matches('\'').trim();
                if !unquoted.is_empty() {
                    return Some(unquoted.to_string());
                }
            }
        }
    }
    None
}

fn make_preview(text: &str, max_chars: usize) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single_line.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

fn unique_millis_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST_ID: AtomicU64 = AtomicU64::new(0);

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1);
    let mut prev = LAST_ID.load(Ordering::SeqCst);
    loop {
        let next = if now > prev { now } else { prev + 1 };
        match LAST_ID.compare_exchange(prev, next, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return next,
            Err(actual) => prev = actual,
        }
    }
}

/// Converts Unix epoch seconds into `YYYY-MM-DD HH:MM:SS` (UTC) without external date crates.
pub fn format_utc_timestamp_from_secs(unix_secs: u64) -> String {
    let sec = (unix_secs % 60) as u32;
    let min = ((unix_secs / 60) % 60) as u32;
    let hour = ((unix_secs / 3600) % 24) as u32;
    let days = (unix_secs / 86400) as i64;

    // Howard Hinnant civil_from_days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    format!("{year:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn api_key_save_load_and_clear() {
        let dir = TempDir::new().expect("temp dir");
        let store =
            StorageManager::with_dir(dir.path().to_path_buf(), Arc::new(NativePlatformServices));

        let src = store.save_api_key("AIzaSample1234").expect("save key");
        assert_eq!(src, ApiKeySource::SavedEncrypted);

        let (resolved, resolved_src) = store.resolve_api_key();
        assert_eq!(resolved, "AIzaSample1234");
        assert_eq!(resolved_src, ApiKeySource::SavedEncrypted);

        store.clear_saved_api_key().expect("clear key");
        assert!(!dir.path().join("api_key.dpapi").exists());
    }

    #[test]
    fn history_caps_at_20_and_removes_evicted_wavs() {
        let dir = TempDir::new().expect("temp dir");
        let store =
            StorageManager::with_dir(dir.path().to_path_buf(), Arc::new(NativePlatformServices));

        let mut req = TtsRequest::default();
        let mut first_wav_name = String::new();

        for idx in 0..25 {
            req.text = format!("ライン {idx}");
            let list = store
                .record_history(
                    &req,
                    "gemini-3.1-flash-tts-preview",
                    "Single: Kore",
                    1.0,
                    &req.text,
                    b"RIFFmock",
                )
                .expect("record history");
            if idx == 0 {
                first_wav_name = list[0].wav_filename.clone();
            }
            assert!(list.len() <= MAX_HISTORY);
        }

        let loaded = store.load_history();
        assert_eq!(loaded.len(), MAX_HISTORY);
        assert!(loaded[0].text_preview.contains("24"));
        assert!(!dir.path().join("history").join(first_wav_name).exists());

        let wav = store.load_history_wav(&loaded[0]).expect("load latest wav");
        assert_eq!(wav, b"RIFFmock");

        store.clear_history().expect("clear history");
        assert!(store.load_history().is_empty());
    }
}
