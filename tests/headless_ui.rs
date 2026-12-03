use std::sync::Arc;
use std::thread;
use std::time::Duration;

use amaterasu::prelude::*;
use gemini_tts_color_win::app::build_app;
use gemini_tts_color_win::audio::HeadlessAudioPlayer;
use gemini_tts_color_win::gemini::MockTtsClient;
use gemini_tts_color_win::platform::HeadlessPlatformServices;
use gemini_tts_color_win::state::{AppState, LeftTab, RightTab};
use gemini_tts_color_win::storage::StorageManager;
use tempfile::TempDir;

fn make_test_session() -> (
    TempDir,
    Arc<HeadlessAudioPlayer>,
    amaterasu::TestSession<AppState, gemini_tts_color_win::state::AppMsg>,
) {
    let dir = TempDir::new().expect("temp dir");
    let storage = StorageManager::with_dir(
        dir.path().to_path_buf(),
        Arc::new(HeadlessPlatformServices::default()),
    );
    let player = Arc::new(HeadlessAudioPlayer::new());
    let client = Arc::new(MockTtsClient::default());
    let state = AppState::with_deps(client, player.clone(), storage);
    let app = build_app(state);
    let session = app.mount_headless();
    (dir, player, session)
}

#[test]
fn headless_ui_a11y_presets_tags_and_voice_filter() {
    let (_dir, _player, mut session) = make_test_session();

    // 1. UI Automation labels check
    session.assert_a11y_label("generate-btn", "音声を生成する");
    session.assert_a11y_label("edit-api-key-btn", "APIキーを編集");
    session.assert_a11y_label("single-voice-list", "30種類のボイス一覧");

    // 2. Filter voices by search query without churning TextInput props
    session.type_text("voice-search-input", "Enceladus");
    assert_eq!(session.state().voice_search.get(), "Enceladus");
    assert_eq!(session.state().voice_search.seed_rev.get(), 0);
    let list_node = session.node("single-voice-list").expect("voice list");
    assert_eq!(list_node.props.items.len(), 1);
    assert!(list_node.props.items[0].contains("Enceladus"));

    // Select filtered voice
    session.select("single-voice-list", 0);
    assert_eq!(session.state().selected_voice.get(), "Enceladus");

    // 3. Apply podcast preset -> switches to multi-speaker Anya & Liam and fills 5 lines
    let prev_script_rev = session.state().script_line_buf.seed_rev.get();
    session.click("preset-btn-podcast");
    assert!(session.state().script_line_buf.seed_rev.get() > prev_script_rev);
    assert!(session.state().is_multi_speaker.get());
    assert_eq!(session.state().multi_speakers.get().len(), 2);
    assert_eq!(session.state().multi_speakers.get()[0].speaker, "Anya");
    assert_eq!(session.state().multi_speakers.get()[1].speaker, "Liam");
    assert!(session.state().full_script_text().contains("Anya:"));

    // 4. Switch to single-speaker news preset & insert an audio tag
    session.click("preset-btn-news");
    assert!(!session.state().is_multi_speaker.get());
    assert_eq!(session.state().selected_voice.get(), "Charon");

    session.click("tag-btn-excitedly");
    assert!(
        session.state().script_lines.get()[0].contains("[excitedly]"),
        "tag should be inserted into selected script line"
    );

    // 5. Left tab navigation (Director & Parameters)
    session.click("left-tab-director");
    assert_eq!(session.state().left_tab.get(), LeftTab::Director);
    assert!(session.node("director-style-input").is_some());

    session.click("left-tab-params");
    assert_eq!(session.state().left_tab.get(), LeftTab::Parameters);
    session.toggle("use-top-p-check");
    assert!(session.state().use_top_p.get());
}

#[test]
fn headless_ui_synthesis_playback_save_and_history_restore() {
    let (dir, player, mut session) = make_test_session();

    // 1. Save API Key via UI
    session
        .click("edit-api-key-btn")
        .type_text("api-key-input", "AIzaMockKey9876")
        .click("save-api-key-btn");
    assert_eq!(session.state().api_key.get(), "AIzaMockKey9876");
    assert!(!session.state().editing_api_key.get());

    // 2. Apply preset and trigger TTS synthesis
    session.click("preset-btn-energetic");
    session.click("generate-btn");

    // Wait briefly for worker thread to post AppMsg::SynthesisFinished
    for _ in 0..50 {
        session.step();
        if !session.state().is_generating.get() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!session.state().is_generating.get());

    // 3. Should auto-switch to Player tab and auto-play via HeadlessAudioPlayer
    assert_eq!(session.state().right_tab.get(), RightTab::Player);
    assert!(session.state().current_wav.with(|w| w.is_some()));
    assert!(player.snapshot().is_playing);
    assert!(
        session
            .node("waveform-label")
            .expect("waveform label")
            .props
            .text
            .contains("波形:")
    );

    // 4. Pause, change speed to 1.5x, resume, save WAV
    session.click("play-pause-btn");
    assert!(player.snapshot().is_paused);

    session.click("speed-btn-1.50");
    assert!((session.state().playback_speed.get() - 1.5).abs() < 0.01);

    session.click("play-pause-btn");
    assert!(player.snapshot().is_playing);

    session.click("save-wav-btn");
    let exports_dir = dir.path().join("exports");
    assert!(exports_dir.exists());
    let exported_count = std::fs::read_dir(&exports_dir)
        .expect("read exports")
        .count();
    assert_eq!(exported_count, 1);

    // 5. History tab: verify entry recorded, restore settings, and 2-step clear
    session.click("right-tab-history");
    assert_eq!(session.state().history.with(|h| h.len()), 1);

    // Clear script first, then restore from history
    session.click("right-tab-script").click("clear-script-btn");
    assert_eq!(session.state().full_script_text(), "");

    session
        .click("right-tab-history")
        .select("history-list", 0)
        .click("history-restore-btn");
    assert_eq!(session.state().right_tab.get(), RightTab::Script);
    assert!(session.state().full_script_text().contains("レッツゴー"));

    // 2-step history clear
    session
        .click("right-tab-history")
        .click("clear-history-btn")
        .click("confirm-clear-history-btn");
    assert!(session.state().history.with(|h| h.is_empty()));
}

#[test]
fn headless_ui_dpi_scaling_and_theme_toggle() {
    let (_dir, _player, mut session) = make_test_session();

    let gen_logical = session.rect("generate-btn").expect("logical rect");
    session.set_dpi(144);
    let gen_physical = session
        .physical_rect("generate-btn")
        .expect("physical rect");
    assert_eq!(gen_physical.width, (gen_logical.width * 1.5).round() as i32);

    assert_eq!(session.state().theme_mode.get(), ThemeMode::Dark);
    session.click("theme-toggle-btn");
    assert_eq!(session.state().theme_mode.get(), ThemeMode::Light);
}
