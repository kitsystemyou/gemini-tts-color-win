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

#[test]
fn headless_ui_resize_small_and_large_never_collapses_or_overlaps() {
    let (_dir, _player, mut session) = make_test_session();
    session.set_dpi(168);

    fn assert_in_viewport(
        session: &amaterasu::TestSession<AppState, gemini_tts_color_win::state::AppMsg>,
        key: &str,
        vw: f32,
        vh: f32,
        min_w: f32,
        min_h: f32,
    ) -> amaterasu::prelude::Rect {
        let r = session
            .rect(key)
            .unwrap_or_else(|| panic!("missing node '{key}' at viewport {vw}x{vh}"));
        assert!(
            r.width >= min_w,
            "node '{key}' width {} < min {min_w} at {vw}x{vh}",
            r.width
        );
        assert!(
            r.height >= min_h,
            "node '{key}' height {} < min {min_h} at {vw}x{vh}",
            r.height
        );
        assert!(
            r.x >= -0.5 && r.y >= -0.5,
            "node '{key}' negative origin ({}, {}) at {vw}x{vh}",
            r.x,
            r.y
        );
        assert!(
            r.x + r.width <= vw + 1.0 && r.y + r.height <= vh + 1.0,
            "node '{key}' overflows viewport {vw}x{vh}: rect={:?}",
            r
        );
        r
    }

    fn assert_above(top: amaterasu::prelude::Rect, bottom: amaterasu::prelude::Rect, msg: &str) {
        assert!(
            top.y + top.height <= bottom.y + 0.5,
            "{msg}: top {:?} overlaps bottom {:?}",
            top,
            bottom
        );
    }

    fn assert_left_of(left: amaterasu::prelude::Rect, right: amaterasu::prelude::Rect, msg: &str) {
        assert!(
            left.x + left.width <= right.x + 0.5,
            "{msg}: left {:?} overlaps right {:?}",
            left,
            right
        );
    }

    for (vw, vh) in [(880.0_f32, 560.0_f32), (1120.0, 720.0), (1600.0, 1000.0)] {
        session.resize(vw, vh);

        // Header + Left Model/Voice (Single) + Right Script
        session
            .click("left-tab-model")
            .click("mode-single-btn")
            .click("right-tab-script");

        let title = assert_in_viewport(&session, "app-title", vw, vh, 120.0, 20.0);
        let theme_btn = assert_in_viewport(&session, "theme-toggle-btn", vw, vh, 100.0, 30.0);
        assert_left_of(title, theme_btn, "header title vs theme button");

        let banner = assert_in_viewport(&session, "status-banner", vw, vh, 200.0, 20.0);
        assert_above(theme_btn, banner, "header vs status banner");

        let lt3 = assert_in_viewport(&session, "left-tab-params", vw, vh, 60.0, 30.0);
        let rt1 = assert_in_viewport(&session, "right-tab-script", vw, vh, 80.0, 30.0);
        assert_left_of(lt3, rt1, "left pane tabs vs right pane tabs");

        let model_list = assert_in_viewport(&session, "model-list", vw, vh, 200.0, 52.0);
        let lang_btn = assert_in_viewport(&session, "cycle-lang-btn", vw, vh, 80.0, 30.0);
        let single_btn = assert_in_viewport(&session, "mode-single-btn", vw, vh, 80.0, 30.0);
        let voice_list = assert_in_viewport(&session, "single-voice-list", vw, vh, 200.0, 60.0);
        assert_above(model_list, lang_btn, "model-list vs cycle-lang-btn");
        assert_above(lang_btn, single_btn, "cycle-lang-btn vs mode-single-btn");
        assert_above(
            single_btn,
            voice_list,
            "mode-single-btn vs single-voice-list",
        );

        let preset1 = assert_in_viewport(&session, "preset-btn-news", vw, vh, 60.0, 28.0);
        let preset5 = assert_in_viewport(&session, "preset-btn-english", vw, vh, 60.0, 28.0);
        assert_left_of(preset1, preset5, "first vs last preset button");

        let script_list = assert_in_viewport(&session, "script-lines-list", vw, vh, 300.0, 60.0);
        let script_in = assert_in_viewport(&session, "script-line-input", vw, vh, 300.0, 30.0);
        let add_line = assert_in_viewport(&session, "add-line-btn", vw, vh, 60.0, 28.0);
        let gen_btn = assert_in_viewport(&session, "generate-btn", vw, vh, 200.0, 32.0);
        assert_above(preset1, script_list, "preset bar vs script-lines-list");
        assert_above(
            script_list,
            script_in,
            "script-lines-list vs script-line-input",
        );
        assert_above(script_in, add_line, "script-line-input vs add-line-btn");
        assert_above(add_line, gen_btn, "add-line-btn vs generate-btn");

        // Multi-speaker left pane + Player right tab
        session.click("mode-multi-btn").click("right-tab-player");
        let sp_list = assert_in_viewport(&session, "multi-speakers-list", vw, vh, 200.0, 48.0);
        let add_sp = assert_in_viewport(&session, "add-speaker-btn", vw, vh, 80.0, 28.0);
        let sp_picker = assert_in_viewport(&session, "speaker-voice-picker", vw, vh, 200.0, 52.0);
        assert_above(sp_list, add_sp, "multi-speakers-list vs add-speaker-btn");
        assert_above(add_sp, sp_picker, "add-speaker-btn vs speaker-voice-picker");

        let play_btn = assert_in_viewport(&session, "play-pause-btn", vw, vh, 60.0, 30.0);
        let save_wav = assert_in_viewport(&session, "save-wav-btn", vw, vh, 80.0, 30.0);
        let prompt_list = assert_in_viewport(&session, "prompt-lines-list", vw, vh, 300.0, 60.0);
        assert_above(play_btn, save_wav, "play-pause-btn vs save-wav-btn");
        assert_above(save_wav, prompt_list, "save-wav-btn vs prompt-lines-list");

        // Director left tab + History right tab
        session
            .click("left-tab-director")
            .click("right-tab-history");
        let dir_style = assert_in_viewport(&session, "director-style-input", vw, vh, 200.0, 30.0);
        let dir_clear = assert_in_viewport(&session, "clear-director-btn", vw, vh, 160.0, 30.0);
        assert_above(
            dir_style,
            dir_clear,
            "director-style-input vs clear-director-btn",
        );

        let hist_list = assert_in_viewport(&session, "history-list", vw, vh, 300.0, 60.0);
        let hist_play = assert_in_viewport(&session, "history-play-btn", vw, vh, 80.0, 30.0);
        assert_above(hist_list, hist_play, "history-list vs history-play-btn");

        // Parameters left tab
        session.click("left-tab-params");
        let temp_in = assert_in_viewport(&session, "temp-input", vw, vh, 44.0, 30.0);
        let reset_params = assert_in_viewport(&session, "reset-params-btn", vw, vh, 180.0, 30.0);
        assert_above(temp_in, reset_params, "temp-input vs reset-params-btn");
    }
}

#[test]
fn headless_ui_sidebar_splitter_drag_resizes_clamps_and_persists() {
    let (dir, player, mut session) = make_test_session();

    let splitter_before = session.rect("sidebar-splitter").expect("splitter initial");
    let right_before = session.rect("right-tab-script").expect("right tab initial");
    assert!((splitter_before.width - 8.0).abs() < 0.5);

    // 1. Drag right by +110 DIP
    session.drag("sidebar-splitter", 110.0);
    let splitter_after = session
        .rect("sidebar-splitter")
        .expect("splitter moved right");
    let right_after = session
        .rect("right-tab-script")
        .expect("right tab moved right");
    let lt3_after = session
        .rect("left-tab-params")
        .expect("left tab 3 moved right");
    assert!(
        (splitter_after.x - splitter_before.x - 110.0).abs() < 1.0,
        "splitter should shift +110 DIP (before={splitter_before:?}, after={splitter_after:?})"
    );
    assert!(lt3_after.x + lt3_after.width <= splitter_after.x + 0.5);
    assert!(splitter_after.x + splitter_after.width <= right_after.x + 0.5);
    assert!(right_after.x > right_before.x + 100.0);

    // 2. Drag far left -> clamps to MIN_LEFT_PANE_WIDTH (280.0) and parameter tab controls fit cleanly
    session.drag("sidebar-splitter", -1000.0);
    assert!((session.state().left_pane_width.get() - 280.0).abs() < 0.5);
    session.click("left-tab-params");
    let splitter_min = session.rect("sidebar-splitter").expect("splitter at min");
    let temp_inc = session.rect("temp-inc-btn").expect("temp-inc-btn at min");
    assert!(
        temp_inc.x + temp_inc.width <= splitter_min.x + 0.5,
        "temp-inc-btn overflows min left pane: temp_inc={temp_inc:?}, splitter={splitter_min:?}"
    );

    // 3. Drag far right -> clamps so right pane keeps >= 440.0 DIP
    session.drag("sidebar-splitter", 2000.0);
    let splitter_max = session.rect("sidebar-splitter").expect("splitter at max");
    let right_max = session.rect("right-tab-script").expect("right tab at max");
    assert!(splitter_max.x + splitter_max.width <= right_max.x + 0.5);
    let right_pane_avail = 1120.0 - 12.0 - right_max.x;
    assert!(
        right_pane_avail >= 439.0,
        "right pane shrank below 440 DIP: {right_pane_avail}"
    );

    // 4. Drag to 440.0 DIP, verify settings.json persisted and restores on new AppState
    session
        .drag("sidebar-splitter", -1000.0)
        .drag("sidebar-splitter", 160.0);
    let expected_w = session.state().left_pane_width.get();
    assert!((expected_w - 440.0).abs() < 0.5);
    assert!(dir.path().join("settings.json").exists());

    let reloaded_storage = StorageManager::with_dir(
        dir.path().to_path_buf(),
        Arc::new(HeadlessPlatformServices::default()),
    );
    let reloaded_state =
        AppState::with_deps(Arc::new(MockTtsClient::default()), player, reloaded_storage);
    assert!((reloaded_state.left_pane_width.get() - expected_w).abs() < 0.5);
}

#[test]
fn headless_ui_modern_rounded_styles_applied() {
    let (_dir, _player, mut session) = make_test_session();

    // Surface cards
    for card_key in ["left-pane-card", "right-pane-card"] {
        let card = session
            .node(card_key)
            .unwrap_or_else(|| panic!("missing surface card '{card_key}'"));
        assert!(card.props.surface_fill);
        assert_eq!(card.props.corner_style, CornerStyle::Rounded(12));
    }

    // Header & status pills/badges
    let status = session.node("status-banner").expect("status-banner");
    assert!(status.props.surface_fill);
    assert_eq!(status.props.corner_style, CornerStyle::Rounded(8));

    let env_badge = session.node("env-badge").expect("env-badge");
    assert!(env_badge.props.surface_fill);
    assert_eq!(env_badge.props.corner_style, CornerStyle::Pill);

    let key_badge = session.node("api-key-status").expect("api-key-status");
    assert!(key_badge.props.surface_fill);
    assert_eq!(key_badge.props.corner_style, CornerStyle::Pill);

    // Primary CTA, tabs, presets, tags
    let gen_btn = session.node("generate-btn").expect("generate-btn");
    assert_eq!(gen_btn.props.corner_style, CornerStyle::Pill);
    assert_eq!(gen_btn.props.variant, VisualVariant::Accent);

    let left_tab_1 = session.node("left-tab-model").expect("left-tab-model");
    assert_eq!(left_tab_1.props.corner_style, CornerStyle::Pill);
    assert_eq!(left_tab_1.props.variant, VisualVariant::Accent);

    let left_tab_2 = session
        .node("left-tab-director")
        .expect("left-tab-director");
    assert_eq!(left_tab_2.props.corner_style, CornerStyle::Pill);
    assert_eq!(left_tab_2.props.variant, VisualVariant::Subtle);

    let preset_btn = session.node("preset-btn-news").expect("preset-btn-news");
    assert_eq!(preset_btn.props.corner_style, CornerStyle::Pill);
    assert_eq!(preset_btn.props.variant, VisualVariant::Outline);

    let tag_btn = session
        .node("tag-btn-excitedly")
        .expect("tag-btn-excitedly");
    assert_eq!(tag_btn.props.corner_style, CornerStyle::Pill);

    let theme_btn = session.node("theme-toggle-btn").expect("theme-toggle-btn");
    assert_eq!(theme_btn.props.corner_style, CornerStyle::Pill);

    // Player tab: circle transport buttons & pill play/save/waveform badge
    session.click("right-tab-player");
    let play_btn = session.node("play-pause-btn").expect("play-pause-btn");
    assert_eq!(play_btn.props.corner_style, CornerStyle::Pill);
    assert_eq!(play_btn.props.variant, VisualVariant::Accent);

    for circle_key in ["stop-btn", "seek-back-btn", "seek-fwd-btn"] {
        let btn = session
            .node(circle_key)
            .unwrap_or_else(|| panic!("missing circle button '{circle_key}'"));
        assert_eq!(btn.props.corner_style, CornerStyle::Circle);
    }

    let waveform = session.node("waveform-label").expect("waveform-label");
    assert!(waveform.props.surface_fill);
    assert_eq!(waveform.props.corner_style, CornerStyle::Rounded(10));
    assert!(waveform.props.text.contains("波形:"));
}
