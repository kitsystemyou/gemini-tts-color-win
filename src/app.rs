use std::fs;
use std::sync::Arc;

use amaterasu::layout::{Dimension, LayoutStyle};
use amaterasu::prelude::*;

use crate::audio::{PLAYBACK_SPEEDS, compute_waveform_sparkline, format_time, wav_to_i16_samples};
use crate::gemini::{AVAILABLE_MODELS, LANGUAGE_OPTIONS, SpeakerConfig};
use crate::presets::{AudioTagCategory, PRESETS, find_preset, tags_for_category};
use crate::state::{AppMsg, AppState, InputBuffer, LeftTab, RightTab};
use crate::storage::{ApiKeySource, AppSettings, default_wav_export_filename};
use crate::voices::{VOICE_LIST, VoiceCategory, filter_voices, find_voice};

pub const HOTKEY_GENERATE: u32 = 1;
const AI_STUDIO_KEY_URL: &str = "https://aistudio.google.com/app/apikey";
const MIN_LEFT_PANE_WIDTH: f32 = 280.0;
const MIN_RIGHT_PANE_WIDTH: f32 = 440.0;
const SPLITTER_WIDTH: f32 = 8.0;
const MAIN_COLS_GAP: f32 = 2.0;

fn no_shrink(mut node: ViewNode) -> ViewNode {
    node.style.flex_shrink = 0.0;
    node
}

fn toolbar_row(gap: f32, height: f32) -> ViewNode {
    let mut node = h_stack()
        .gap(gap)
        .height(height)
        .align_items(AlignItems::Center);
    node.style.min_height = height;
    node.style.flex_shrink = 0.0;
    node
}

fn fixed_label(mut node: ViewNode) -> ViewNode {
    node.style.min_height = 22.0;
    node.style.flex_shrink = 0.0;
    node
}

fn fixed_input(mut node: ViewNode) -> ViewNode {
    node.style.min_height = 32.0;
    node.style.flex_shrink = 0.0;
    node.rounded(8)
}

fn flex_pill(mut node: ViewNode, height: f32) -> ViewNode {
    node.style.width = Dimension::Px(0.0);
    node.style.height = Dimension::Px(height);
    node.style.min_height = height;
    node.style.min_width = 0.0;
    node.style.flex_grow = 1.0;
    node.style.flex_shrink = 1.0;
    node
}

fn fixed_pill(mut node: ViewNode, width: f32, height: f32) -> ViewNode {
    node.style.width = Dimension::Px(width);
    node.style.min_width = width;
    node.style.height = Dimension::Px(height);
    node.style.min_height = height;
    node.style.flex_shrink = 0.0;
    node
}

fn fixed_circle(mut node: ViewNode, diameter: f32) -> ViewNode {
    node.style.width = Dimension::Px(diameter);
    node.style.min_width = diameter;
    node.style.height = Dimension::Px(diameter);
    node.style.min_height = diameter;
    node.style.flex_shrink = 0.0;
    node
}

fn segment_variant(active: bool) -> VisualVariant {
    if active {
        VisualVariant::Accent
    } else {
        VisualVariant::Subtle
    }
}

fn grow_list(mut node: ViewNode, min_height: f32) -> ViewNode {
    node.style.min_height = min_height;
    node.style.flex_grow = 1.0;
    node.style.flex_shrink = 1.0;
    node
}

/// Builds the top-level Amaterasu `App` with message, hotkey, and UI tree handlers.
pub fn build_app(state: AppState) -> App<AppState, AppMsg> {
    let tx_slot = state.tx.clone();
    let app = App::with_messages(state, render_window)
        .on_message(handle_message)
        .on_hotkey(|state, id| {
            if id == HOTKEY_GENERATE {
                trigger_generate(state);
            }
        });
    *tx_slot.borrow_mut() = Some(app.dispatcher());
    app
}

fn handle_message(state: &AppState, msg: AppMsg) {
    match msg {
        AppMsg::KeyValidated(res) => {
            state.validating_key.set(false);
            match res {
                Ok(()) => state
                    .status_banner
                    .set("[成功] API キーの有効性を確認しました。".to_string()),
                Err(err) => state
                    .status_banner
                    .set(format!("[エラー] API キー検証失敗: {err}")),
            }
        }
        AppMsg::SynthesisFinished { request, result } => {
            state.is_generating.set(false);
            match result {
                Ok(output) => {
                    let duration = output.duration_seconds;
                    let model = output.applied_model.clone();
                    let voice = output.applied_voice.clone();
                    let prompt = output.full_prompt_sent.clone();
                    let wav = output.wav_bytes.clone();

                    match state
                        .storage
                        .record_history(&request, &model, &voice, duration, &prompt, &wav)
                    {
                        Ok(updated_history) => {
                            state.history.set(updated_history);
                            state.selected_history_idx.set(Some(0));
                        }
                        Err(err) => {
                            state
                                .status_banner
                                .set(format!("[警告] 履歴保存に失敗しました: {err}"));
                        }
                    }

                    state.load_wav_into_player(wav, duration, model, voice, prompt);
                    state.right_tab.set(RightTab::Player);
                    state.status_banner.set(format!(
                        "[成功] 音声を生成しました ({duration:.2} 秒) — 自動再生中"
                    ));
                    start_playback_from(state, 0.0);
                }
                Err(err) => {
                    state.status_banner.set(format!("[エラー] {err}"));
                }
            }
        }
        AppMsg::PlaybackProgress { current_secs } => {
            let max_secs = state.current_duration_secs.get().max(0.0);
            state
                .current_position_secs
                .set(current_secs.clamp(0.0, max_secs));
        }
        AppMsg::PlaybackFinished => {
            state.is_playing.set(false);
            state.is_paused.set(false);
            state.current_position_secs.set(0.0);
        }
    }
}

fn render_window(state: &AppState, ctx: &RenderContext) -> WindowView {
    let max_left =
        (ctx.viewport.width - 24.0 - (SPLITTER_WIDTH + MAIN_COLS_GAP * 2.0) - MIN_RIGHT_PANE_WIDTH)
            .max(MIN_LEFT_PANE_WIDTH);
    let effective_left_w = state
        .left_pane_width
        .get()
        .clamp(MIN_LEFT_PANE_WIDTH, max_left);

    let width_drag_sig = state.left_pane_width.clone();
    let width_end_sig = state.left_pane_width.clone();
    let storage_end = state.storage.clone();
    let banner_end = state.status_banner.clone();

    let sidebar_splitter = v_splitter()
        .key("sidebar-splitter")
        .a11y_label("サイドバー幅調整ハンドル")
        .width(SPLITTER_WIDTH)
        .on_drag(move |delta| {
            width_drag_sig.update(|w| {
                let cur = w.clamp(MIN_LEFT_PANE_WIDTH, max_left);
                *w = (cur + delta).clamp(MIN_LEFT_PANE_WIDTH, max_left);
            });
        })
        .on_drag_end(move || {
            let clamped = width_end_sig.get().clamp(MIN_LEFT_PANE_WIDTH, max_left);
            if (width_end_sig.get() - clamped).abs() > 0.01 {
                width_end_sig.set(clamped);
            }
            if let Err(err) = storage_end.save_settings(&AppSettings {
                left_pane_width: clamped,
            }) {
                banner_end.set(format!("[警告] 設定保存失敗: {err}"));
            }
        });

    let mut main_cols = h_stack()
        .gap(MAIN_COLS_GAP)
        .flex_grow(1.0)
        .width_percent(100.0)
        .child(render_left_pane(state, effective_left_w))
        .child(sidebar_splitter)
        .child(render_right_pane(state));
    main_cols.style.min_height = 220.0;

    let banner_text = state.status_banner.get();
    let banner_variant =
        if banner_text.starts_with("[成功]") || banner_text.contains("生成しています") {
            VisualVariant::Accent
        } else if banner_text.starts_with("[エラー]") || banner_text.starts_with("[警告]") {
            VisualVariant::Outline
        } else {
            VisualVariant::Standard
        };
    let mut status_badge = badge(banner_text)
        .key("status-banner")
        .a11y_label("ステータス通知")
        .rounded(8)
        .variant(banner_variant)
        .width_percent(100.0)
        .height(26.0);
    status_badge.style.min_height = 26.0;
    status_badge.style.flex_shrink = 0.0;

    let root = v_stack()
        .padding(12.0)
        .gap(8.0)
        .child(render_header(state, ctx))
        .child(status_badge)
        .child(main_cols);

    WindowView::new(
        "Gemini TTS Colors — Windows Native Edition",
        1120.0,
        720.0,
        root,
    )
    .backdrop(Backdrop::Mica)
    .theme_mode(state.theme_mode.get())
    .min_size(880.0, 560.0)
    .hotkey(HotkeySpec::new(
        HOTKEY_GENERATE,
        Modifiers::CTRL | Modifiers::ALT,
        'G',
    ))
}

fn render_header(state: &AppState, ctx: &RenderContext) -> ViewNode {
    let editing = state.editing_api_key.get();
    let validating = state.validating_key.get();
    let key_src = state.api_key_source.get();
    let active_key = state.api_key.get();
    let theme_label = match state.theme_mode.get() {
        ThemeMode::Dark => "テーマ: Dark",
        ThemeMode::Light => "テーマ: Light",
        ThemeMode::System => "テーマ: System",
    };

    let key_status = match key_src {
        ApiKeySource::SavedEncrypted => format!("APIキー: 保存済 ({})", mask_key(&active_key)),
        ApiKeySource::EnvGemini => "APIキー: GEMINI_API_KEY 検出".to_string(),
        ApiKeySource::EnvGoogle => "APIキー: GOOGLE_API_KEY 検出".to_string(),
        ApiKeySource::DotEnv => "APIキー: .env 検出".to_string(),
        ApiKeySource::None => "APIキー: 未設定".to_string(),
    };

    let theme_sig = state.theme_mode.clone();
    let mut title_lbl = label("Gemini TTS Colors")
        .key("app-title")
        .a11y_label("アプリタイトル")
        .flex_grow(1.0);
    title_lbl.style.min_width = 120.0;

    let mut env_badge = badge(format!("DPI {} · {:?}", ctx.dpi.dpi(), ctx.resolved_theme))
        .key("env-badge")
        .outline()
        .width(120.0)
        .height(26.0);
    env_badge.style.min_width = 110.0;
    env_badge.style.min_height = 26.0;
    env_badge.style.flex_shrink = 0.0;

    let mut row = toolbar_row(6.0, 34.0)
        .width_percent(100.0)
        .child(title_lbl)
        .child(env_badge);

    if editing {
        let save_state = clone_handles_for_save(state);
        let cancel_sig = state.editing_api_key.clone();
        let clear_state = clone_handles_for_clear(state);

        let mut key_in = bound_text_input("api-key-input", &state.api_key_draft)
            .placeholder("Google AI Studio API Key...")
            .a11y_label("APIキー入力欄")
            .rounded(8)
            .width(200.0)
            .height(32.0);
        key_in.style.min_width = 110.0;

        row = row
            .child(key_in)
            .child(fixed_pill(
                pill_button("保存")
                    .key("save-api-key-btn")
                    .a11y_label("APIキーを保存")
                    .accent()
                    .on_click(save_state),
                68.0,
                32.0,
            ))
            .child(fixed_pill(
                pill_button("消去")
                    .key("clear-api-key-btn")
                    .a11y_label("保存済みAPIキーを消去")
                    .outline()
                    .on_click(clear_state),
                68.0,
                32.0,
            ))
            .child(fixed_pill(
                pill_button("閉じる")
                    .key("cancel-api-key-btn")
                    .subtle()
                    .on_click(move || cancel_sig.set(false)),
                68.0,
                32.0,
            ));
    } else {
        let edit_sig = state.editing_api_key.clone();
        let draft_sig = state.api_key_draft.clone();
        let current_key = active_key.clone();
        let validate_fn = make_validate_handler(state);
        let url_banner = state.status_banner.clone();
        let storage_for_url = state.storage.clone();

        let key_variant = if key_src == ApiKeySource::None {
            VisualVariant::Outline
        } else {
            VisualVariant::Accent
        };
        let mut status_badge_btn = badge(key_status)
            .key("api-key-status")
            .variant(key_variant)
            .width(176.0)
            .height(26.0);
        status_badge_btn.style.min_width = 100.0;
        status_badge_btn.style.min_height = 26.0;

        row = row
            .child(status_badge_btn)
            .child(fixed_pill(
                pill_button("キー編集")
                    .key("edit-api-key-btn")
                    .a11y_label("APIキーを編集")
                    .outline()
                    .on_click(move || {
                        draft_sig.set_programmatic(current_key.clone());
                        edit_sig.set(true);
                    }),
                84.0,
                32.0,
            ))
            .child(fixed_pill(
                pill_button(if validating { "検証中..." } else { "検証" })
                    .key("validate-api-key-btn")
                    .a11y_label("APIキーを検証")
                    .subtle()
                    .disabled(validating)
                    .on_click(validate_fn),
                68.0,
                32.0,
            ))
            .child(fixed_pill(
                pill_button("キー取得")
                    .key("open-aistudio-btn")
                    .a11y_label("Google AI Studio を開く")
                    .subtle()
                    .on_click(move || {
                        match storage_for_url
                            .platform()
                            .open_external_url(AI_STUDIO_KEY_URL)
                        {
                            Ok(()) => url_banner
                                .set("ブラウザで Google AI Studio を開きました。".to_string()),
                            Err(e) => url_banner.set(format!("[エラー] {e}")),
                        }
                    }),
                84.0,
                32.0,
            ));
    }

    row.child(fixed_pill(
        pill_button(theme_label)
            .key("theme-toggle-btn")
            .a11y_label("表示テーマ切替")
            .outline()
            .on_click(move || {
                let next = match theme_sig.get() {
                    ThemeMode::Dark => ThemeMode::Light,
                    ThemeMode::Light => ThemeMode::System,
                    ThemeMode::System => ThemeMode::Dark,
                };
                theme_sig.set(next);
            }),
        120.0,
        32.0,
    ))
}

fn clone_handles_for_save(state: &AppState) -> impl Fn() + 'static {
    let storage = state.storage.clone();
    let draft = state.api_key_draft.clone();
    let api_key = state.api_key.clone();
    let key_src = state.api_key_source.clone();
    let editing = state.editing_api_key.clone();
    let banner = state.status_banner.clone();
    move || {
        let val = draft.get().trim().to_string();
        match storage.save_api_key(&val) {
            Ok(src) => {
                let (resolved, _) = storage.resolve_api_key();
                api_key.set(resolved);
                key_src.set(src);
                editing.set(false);
                if val.is_empty() {
                    banner.set("保存済み API キーを削除しました。".to_string());
                } else {
                    banner.set("[成功] API キーを暗号化保存しました。".to_string());
                }
            }
            Err(e) => banner.set(format!("[エラー] {e}")),
        }
    }
}

fn clone_handles_for_clear(state: &AppState) -> impl Fn() + 'static {
    let storage = state.storage.clone();
    let draft = state.api_key_draft.clone();
    let api_key = state.api_key.clone();
    let key_src = state.api_key_source.clone();
    let editing = state.editing_api_key.clone();
    let banner = state.status_banner.clone();
    move || match storage.clear_saved_api_key() {
        Ok(()) => {
            let (resolved, src) = storage.resolve_api_key();
            draft.set_programmatic(resolved.clone());
            api_key.set(resolved);
            key_src.set(src);
            editing.set(false);
            banner.set("保存済み API キーを消去しました。".to_string());
        }
        Err(e) => banner.set(format!("[エラー] {e}")),
    }
}

fn make_validate_handler(state: &AppState) -> impl Fn() + 'static {
    let tx_slot = state.tx.clone();
    let client = Arc::clone(&state.tts_client);
    let api_key = state.api_key.clone();
    let validating = state.validating_key.clone();
    let banner = state.status_banner.clone();

    move || {
        let key = api_key.get();
        if key.trim().is_empty() {
            banner.set("[エラー] 検証する API キーが設定されていません。".to_string());
            return;
        }
        let Some(tx) = tx_slot.borrow().clone() else {
            banner.set("[エラー] メッセージディスパッチャが初期化されていません。".to_string());
            return;
        };
        validating.set(true);
        banner.set("API キーを検証しています...".to_string());
        let client_bg = Arc::clone(&client);
        std::thread::spawn(move || {
            let res = client_bg.validate_api_key(&key);
            tx.send(AppMsg::KeyValidated(res));
        });
    }
}

fn render_left_pane(state: &AppState, width: f32) -> ViewNode {
    let active_tab = state.left_tab.get();
    let tab_sig_1 = state.left_tab.clone();
    let tab_sig_2 = state.left_tab.clone();
    let tab_sig_3 = state.left_tab.clone();

    let tabs = toolbar_row(6.0, 34.0)
        .child(flex_pill(
            pill_button("1.モデル・話者")
                .key("left-tab-model")
                .a11y_label("モデルと話者設定タブ")
                .variant(segment_variant(active_tab == LeftTab::ModelAndVoice))
                .on_click(move || tab_sig_1.set(LeftTab::ModelAndVoice)),
            34.0,
        ))
        .child(flex_pill(
            pill_button("2.演出ノート")
                .key("left-tab-director")
                .a11y_label("ディレクター演出設定タブ")
                .variant(segment_variant(active_tab == LeftTab::Director))
                .on_click(move || tab_sig_2.set(LeftTab::Director)),
            34.0,
        ))
        .child(flex_pill(
            pill_button("3.パラメータ")
                .key("left-tab-params")
                .a11y_label("生成パラメータ設定タブ")
                .variant(segment_variant(active_tab == LeftTab::Parameters))
                .on_click(move || tab_sig_3.set(LeftTab::Parameters)),
            34.0,
        ));

    let body = match active_tab {
        LeftTab::ModelAndVoice => render_left_model_and_voice(state),
        LeftTab::Director => render_left_director(state),
        LeftTab::Parameters => render_left_parameters(state),
    };
    let mut body_card = card()
        .key("left-pane-card")
        .rounded(12)
        .padding(8.0)
        .gap(4.0)
        .flex_grow(1.0)
        .child(body);
    body_card.style.min_height = 140.0;

    v_stack()
        .style(LayoutStyle {
            width: Dimension::Px(width),
            min_width: MIN_LEFT_PANE_WIDTH,
            min_height: 180.0,
            flex_shrink: 0.0,
            gap: 6.0,
            ..Default::default()
        })
        .child(tabs)
        .child(body_card)
}

fn render_left_model_and_voice(state: &AppState) -> ViewNode {
    let model_idx = state.selected_model_idx.get();
    let model_idx_sig = state.selected_model_idx.clone();
    let mut model_items: Vec<String> = AVAILABLE_MODELS
        .iter()
        .map(|m| m.label.to_string())
        .collect();
    model_items.push("自由入力 (カスタム)...".to_string());

    let is_custom = model_idx >= AVAILABLE_MODELS.len();

    let lang_idx = state.selected_language_idx.get();
    let lang_sig = state.selected_language_idx.clone();
    let lang_label = LANGUAGE_OPTIONS
        .get(lang_idx)
        .map(|l| l.label)
        .unwrap_or("自動検出");

    let is_multi = state.is_multi_speaker.get();
    let mode_single_sig = state.is_multi_speaker.clone();
    let mode_multi_sig = state.is_multi_speaker.clone();

    let mut model_list = list_view(model_items)
        .key("model-list")
        .a11y_label("TTS モデル一覧")
        .selected(Some(model_idx))
        .height(76.0)
        .on_select(move |idx| model_idx_sig.set(idx));
    model_list.style.min_height = 54.0;
    model_list.style.flex_shrink = 0.25;

    let mut lang_lbl =
        fixed_label(label(format!("言語: {lang_label}")).key("lang-current")).flex_grow(1.0);
    lang_lbl.style.min_width = 0.0;

    let mut panel = v_stack()
        .gap(4.0)
        .flex_grow(1.0)
        .child(fixed_label(label("TTS モデル選択").key("lbl-model-sec")))
        .child(model_list);

    if is_custom {
        panel = panel.child(fixed_input(
            bound_text_input("custom-model-input", &state.custom_model)
                .placeholder("例: gemini-3.8-flash-tts-preview")
                .a11y_label("カスタムモデルID"),
        ));
    }

    panel = panel
        .child(
            toolbar_row(6.0, 30.0).child(lang_lbl).child(fixed_pill(
                pill_button("言語を切替")
                    .key("cycle-lang-btn")
                    .a11y_label("読み上げ言語を切り替え")
                    .outline()
                    .on_click(move || {
                        let next = (lang_sig.get() + 1) % LANGUAGE_OPTIONS.len();
                        lang_sig.set(next);
                    }),
                104.0,
                30.0,
            )),
        )
        .child(
            toolbar_row(6.0, 30.0)
                .child(flex_pill(
                    pill_button("単一話者")
                        .key("mode-single-btn")
                        .a11y_label("単一話者モード")
                        .variant(segment_variant(!is_multi))
                        .on_click(move || mode_single_sig.set(false)),
                    30.0,
                ))
                .child(flex_pill(
                    pill_button("複数話者 (対話)")
                        .key("mode-multi-btn")
                        .a11y_label("複数話者モード")
                        .variant(segment_variant(is_multi))
                        .on_click(move || mode_multi_sig.set(true)),
                    30.0,
                )),
        );

    if !is_multi {
        let search_val = state.voice_search.get();
        let cat = state.voice_category.get();
        let cat_sig = state.voice_category.clone();
        let filtered = filter_voices(&search_val, cat);
        let selected_name = state.selected_voice.get();
        let selected_idx = filtered.iter().position(|v| v.name == selected_name);

        let voice_items: Vec<String> = filtered
            .iter()
            .map(|v| format!("{} — {} [{}] {}", v.name, v.trait_en, v.gender_hint, v.desc))
            .collect();

        let filtered_names: Vec<String> = filtered.iter().map(|v| v.name.to_string()).collect();
        let voice_sig = state.selected_voice.clone();

        let active_summary = find_voice(&selected_name)
            .map(|v| {
                format!(
                    "選択中: {} ({} / {}) — {}",
                    v.name, v.category, v.gender_hint, v.desc
                )
            })
            .unwrap_or_else(|| format!("選択中: {selected_name}"));

        let mut search_input = bound_text_input("voice-search-input", &state.voice_search)
            .placeholder("声の名前・特徴で検索...")
            .a11y_label("ボイス検索")
            .rounded(8)
            .height(32.0)
            .flex_grow(1.0);
        search_input.style.min_width = 0.0;

        let mut voice_banner = badge(active_summary)
            .key("selected-voice-banner")
            .rounded(8)
            .variant(VisualVariant::Standard)
            .height(24.0);
        voice_banner.style.min_height = 24.0;
        voice_banner.style.flex_shrink = 0.0;

        panel = panel
            .child(
                toolbar_row(6.0, 32.0).child(search_input).child(fixed_pill(
                    pill_button(format!("分類: {}", cat.label()))
                        .key("voice-category-btn")
                        .a11y_label("ボイスカテゴリ切替")
                        .outline()
                        .on_click(move || {
                            let all = VoiceCategory::ALL_VARIANTS;
                            let pos = all.iter().position(|&c| c == cat_sig.get()).unwrap_or(0);
                            cat_sig.set(all[(pos + 1) % all.len()]);
                        }),
                    124.0,
                    32.0,
                )),
            )
            .child(voice_banner)
            .child(grow_list(
                list_view(voice_items)
                    .key("single-voice-list")
                    .a11y_label("30種類のボイス一覧")
                    .selected(selected_idx)
                    .on_select(move |idx| {
                        if let Some(name) = filtered_names.get(idx) {
                            voice_sig.set(name.clone());
                        }
                    }),
                64.0,
            ));
    } else {
        let speakers = state.multi_speakers.get();
        let sel_sp_idx = state
            .selected_speaker_idx
            .get()
            .min(speakers.len().saturating_sub(1));
        let speaker_items: Vec<String> = speakers
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}: {}  ->  {}", i + 1, s.speaker, s.voice_name))
            .collect();

        let sp_idx_sig = state.selected_speaker_idx.clone();
        let sp_select_list = state.multi_speakers.clone();
        let sp_select_buf = state.speaker_name_buf.clone();
        let sp_add_sig = state.multi_speakers.clone();
        let sp_add_idx_sig = state.selected_speaker_idx.clone();
        let sp_add_buf = state.speaker_name_buf.clone();
        let sp_del_sig = state.multi_speakers.clone();
        let sp_del_idx_sig = state.selected_speaker_idx.clone();
        let sp_del_buf = state.speaker_name_buf.clone();
        let banner_for_del = state.status_banner.clone();

        let current_sp = speakers.get(sel_sp_idx).cloned().unwrap_or(SpeakerConfig {
            speaker: "Speaker 1".to_string(),
            voice_name: "Kore".to_string(),
        });
        let sp_name_sig = state.multi_speakers.clone();
        let sp_name_buf_cb = state.speaker_name_buf.clone();
        let sp_voice_sig = state.multi_speakers.clone();
        let voice_list_items: Vec<String> = VOICE_LIST
            .iter()
            .map(|v| format!("{} — {} ({})", v.name, v.trait_en, v.desc))
            .collect();
        let current_voice_idx = VOICE_LIST
            .iter()
            .position(|v| v.name == current_sp.voice_name);

        let mut sp_list = list_view(speaker_items)
            .key("multi-speakers-list")
            .a11y_label("複数話者リスト")
            .selected(Some(sel_sp_idx))
            .height(58.0)
            .on_select(move |idx| {
                sp_idx_sig.set(idx);
                let name = sp_select_list
                    .with(|l| l.get(idx).map(|s| s.speaker.clone()))
                    .unwrap_or_default();
                sp_select_buf.set_programmatic(name);
            });
        sp_list.style.min_height = 48.0;
        sp_list.style.flex_shrink = 0.2;

        let mut sp_name_in = bound_text_input("speaker-name-input", &state.speaker_name_buf)
            .a11y_label("選択中の話者名")
            .rounded(8)
            .height(30.0)
            .flex_grow(1.0)
            .on_change(move |txt| {
                sp_name_buf_cb.on_user_type(txt);
                sp_name_sig.update(|list| {
                    if let Some(entry) = list.get_mut(sel_sp_idx) {
                        entry.speaker = txt.to_string();
                    }
                });
            });
        sp_name_in.style.min_width = 0.0;

        panel = panel
            .child(fixed_label(
                label("形式: 「話者名: セリフ」で対話 (一覧から選択)").key("multi-speaker-hint"),
            ))
            .child(sp_list)
            .child(
                toolbar_row(6.0, 30.0)
                    .child(flex_pill(
                        pill_button("+ 話者を追加")
                            .key("add-speaker-btn")
                            .a11y_label("話者を追加")
                            .outline()
                            .on_click(move || {
                                let mut new_len = 0;
                                let mut new_name = String::new();
                                sp_add_sig.update(|list| {
                                    let idx = list.len();
                                    let voice = VOICE_LIST[idx % VOICE_LIST.len()].name;
                                    new_name = format!("Speaker {}", idx + 1);
                                    list.push(SpeakerConfig {
                                        speaker: new_name.clone(),
                                        voice_name: voice.to_string(),
                                    });
                                    new_len = list.len();
                                });
                                if new_len > 0 {
                                    sp_add_idx_sig.set(new_len - 1);
                                    sp_add_buf.set_programmatic(new_name);
                                }
                            }),
                        30.0,
                    ))
                    .child(flex_pill(
                        pill_button("選択話者を削除")
                            .key("remove-speaker-btn")
                            .a11y_label("選択中の話者を削除")
                            .subtle()
                            .on_click(move || {
                                let cur_len = sp_del_sig.with(|l| l.len());
                                if cur_len <= 1 {
                                    banner_for_del.set(
                                        "[エラー] 複数話者モードでは最低1人の話者が必要です。"
                                            .to_string(),
                                    );
                                    return;
                                }
                                let rm = sp_del_idx_sig.get().min(cur_len - 1);
                                sp_del_sig.update(|list| {
                                    list.remove(rm);
                                });
                                let next_idx = rm.saturating_sub(1);
                                sp_del_idx_sig.set(next_idx);
                                let next_name = sp_del_sig
                                    .with(|l| l.get(next_idx).map(|s| s.speaker.clone()))
                                    .unwrap_or_default();
                                sp_del_buf.set_programmatic(next_name);
                            }),
                        30.0,
                    )),
            )
            .child(
                toolbar_row(6.0, 30.0)
                    .child(no_shrink(label("話者名:").width(64.0)))
                    .child(sp_name_in),
            )
            .child(grow_list(
                list_view(voice_list_items)
                    .key("speaker-voice-picker")
                    .a11y_label("話者のボイス選択")
                    .selected(current_voice_idx)
                    .on_select(move |vidx| {
                        if let Some(v) = VOICE_LIST.get(vidx) {
                            sp_voice_sig.update(|list| {
                                if let Some(entry) = list.get_mut(sel_sp_idx) {
                                    entry.voice_name = v.name.to_string();
                                }
                            });
                        }
                    }),
                54.0,
            ));
    }

    panel
}

fn render_left_director(state: &AppState) -> ViewNode {
    let clr_style = state.director_style.clone();
    let clr_pacing = state.director_pacing.clone();
    let clr_accent = state.director_accent.clone();
    let clr_scene = state.scene.clone();
    let clr_profile = state.audio_profile.clone();
    let clr_banner = state.status_banner.clone();

    v_stack()
        .gap(3.0)
        .flex_grow(1.0)
        .child(fixed_label(
            label("Gemini に演技指導を与えて表現力を高めます (任意入力)").key("director-hint"),
        ))
        .child(fixed_label(label("演技スタイル・感情 (Style & Emotion)")))
        .child(fixed_input(
            bound_text_input("director-style-input", &state.director_style)
                .placeholder("例: 満面の笑みで親しみやすく")
                .a11y_label("演技スタイル入力"),
        ))
        .child(fixed_label(label("発話テンポ・間 (Pacing)")))
        .child(fixed_input(
            bound_text_input("director-pacing-input", &state.director_pacing)
                .placeholder("例: テンポよく早口で")
                .a11y_label("発話テンポ入力"),
        ))
        .child(fixed_label(label(
            "アクセント・話者属性 (Accent & Persona)",
        )))
        .child(fixed_input(
            bound_text_input("director-accent-input", &state.director_accent)
                .placeholder("例: 丁寧な標準日本語アナウンサー")
                .a11y_label("アクセント入力"),
        ))
        .child(fixed_label(label("シーン・環境設定 (The Scene)")))
        .child(fixed_input(
            bound_text_input("director-scene-input", &state.scene)
                .placeholder("例: 賑やかな朝のラジオ生放送スタジオ")
                .a11y_label("シーン設定入力"),
        ))
        .child(fixed_label(label("キャラクター像 (Audio Profile)")))
        .child(fixed_input(
            bound_text_input("director-profile-input", &state.audio_profile)
                .placeholder("例: 20代の好奇心旺盛なテック解説者")
                .a11y_label("キャラクター像入力"),
        ))
        .child(spacer())
        .child(fixed_pill(
            pill_button("演出設定をすべてクリア")
                .key("clear-director-btn")
                .a11y_label("演出設定をクリア")
                .outline()
                .on_click(move || {
                    clr_style.set_programmatic("");
                    clr_pacing.set_programmatic("");
                    clr_accent.set_programmatic("");
                    clr_scene.set_programmatic("");
                    clr_profile.set_programmatic("");
                    clr_banner.set("ディレクター演出設定をクリアしました。".to_string());
                }),
            200.0,
            34.0,
        ))
}

fn render_left_parameters(state: &AppState) -> ViewNode {
    let temp = state.temperature.get();
    let temp_dec = state.temperature.clone();
    let temp_dec_str = state.temp_input.clone();
    let temp_inc = state.temperature.clone();
    let temp_inc_str = state.temp_input.clone();
    let temp_txt = state.temp_input.clone();
    let temp_val_sig = state.temperature.clone();

    let use_top_p = state.use_top_p.get();
    let use_top_p_sig = state.use_top_p.clone();

    let use_pp = state.use_presence_penalty.get();
    let use_pp_sig = state.use_presence_penalty.clone();

    let use_fp = state.use_frequency_penalty.get();
    let use_fp_sig = state.use_frequency_penalty.clone();

    let rst_temp = state.temperature.clone();
    let rst_temp_in = state.temp_input.clone();
    let rst_use_tp = state.use_top_p.clone();
    let rst_tp = state.top_p_input.clone();
    let rst_tk = state.top_k_input.clone();
    let rst_seed = state.seed_input.clone();
    let rst_use_pp = state.use_presence_penalty.clone();
    let rst_pp = state.presence_penalty_input.clone();
    let rst_use_fp = state.use_frequency_penalty.clone();
    let rst_fp = state.frequency_penalty_input.clone();
    let rst_tok = state.max_tokens_input.clone();
    let rst_sys = state.system_instruction.clone();
    let rst_banner = state.status_banner.clone();

    let mut temp_in = bound_text_input("temp-input", &state.temp_input)
        .a11y_label("Temperature 数値")
        .rounded(8)
        .height(30.0)
        .flex_grow(1.0)
        .on_change(move |s| {
            temp_txt.on_user_type(s);
            if let Ok(v) = s.trim().parse::<f32>() {
                temp_val_sig.set(v.clamp(0.0, 2.0));
            }
        });
    temp_in.style.min_width = 44.0;

    v_stack()
        .gap(4.0)
        .flex_grow(1.0)
        .child(
            toolbar_row(4.0, 30.0)
                .child(no_shrink(label(format!("Temp ({temp:.2})")).width(84.0)))
                .child(fixed_pill(
                    pill_button("-0.05")
                        .key("temp-dec-btn")
                        .outline()
                        .on_click(move || {
                            let next = (temp_dec.get() - 0.05).clamp(0.0, 2.0);
                            temp_dec.set(next);
                            temp_dec_str.set_programmatic(format!("{next:.2}"));
                        }),
                    48.0,
                    30.0,
                ))
                .child(temp_in)
                .child(fixed_pill(
                    pill_button("+0.05")
                        .key("temp-inc-btn")
                        .outline()
                        .on_click(move || {
                            let next = (temp_inc.get() + 0.05).clamp(0.0, 2.0);
                            temp_inc.set(next);
                            temp_inc_str.set_programmatic(format!("{next:.2}"));
                        }),
                    48.0,
                    30.0,
                )),
        )
        .child(
            toolbar_row(6.0, 30.0)
                .child(no_shrink(
                    checkbox("Top-P 有効", use_top_p)
                        .key("use-top-p-check")
                        .a11y_label("Top-P を有効化")
                        .width(138.0)
                        .on_toggle(move |checked| use_top_p_sig.set(checked)),
                ))
                .child(
                    bound_text_input("top-p-input", &state.top_p_input)
                        .a11y_label("Top-P 値")
                        .disabled(!use_top_p)
                        .rounded(8)
                        .height(30.0)
                        .flex_grow(1.0),
                ),
        )
        .child(
            toolbar_row(6.0, 30.0)
                .child(no_shrink(label("Top-K (1..64):").width(138.0)))
                .child(
                    bound_text_input("top-k-input", &state.top_k_input)
                        .placeholder("未指定")
                        .a11y_label("Top-K 値")
                        .rounded(8)
                        .height(30.0)
                        .flex_grow(1.0),
                ),
        )
        .child(
            toolbar_row(6.0, 30.0)
                .child(no_shrink(label("Seed (整数):").width(138.0)))
                .child(
                    bound_text_input("seed-input", &state.seed_input)
                        .placeholder("未指定")
                        .a11y_label("Seed 値")
                        .rounded(8)
                        .height(30.0)
                        .flex_grow(1.0),
                ),
        )
        .child(
            toolbar_row(6.0, 30.0)
                .child(no_shrink(
                    checkbox("Presence Penalty", use_pp)
                        .key("use-pp-check")
                        .a11y_label("Presence Penalty 有効化")
                        .width(138.0)
                        .on_toggle(move |checked| use_pp_sig.set(checked)),
                ))
                .child(
                    bound_text_input("pp-input", &state.presence_penalty_input)
                        .a11y_label("Presence Penalty 値")
                        .disabled(!use_pp)
                        .rounded(8)
                        .height(30.0)
                        .flex_grow(1.0),
                ),
        )
        .child(
            toolbar_row(6.0, 30.0)
                .child(no_shrink(
                    checkbox("Frequency Penalty", use_fp)
                        .key("use-fp-check")
                        .a11y_label("Frequency Penalty 有効化")
                        .width(138.0)
                        .on_toggle(move |checked| use_fp_sig.set(checked)),
                ))
                .child(
                    bound_text_input("fp-input", &state.frequency_penalty_input)
                        .a11y_label("Frequency Penalty 値")
                        .disabled(!use_fp)
                        .rounded(8)
                        .height(30.0)
                        .flex_grow(1.0),
                ),
        )
        .child(
            toolbar_row(6.0, 30.0)
                .child(no_shrink(label("Max Tokens:").width(138.0)))
                .child(
                    bound_text_input("max-tokens-input", &state.max_tokens_input)
                        .placeholder("未指定 (上限 16384)")
                        .a11y_label("Max Output Tokens")
                        .rounded(8)
                        .height(30.0)
                        .flex_grow(1.0),
                ),
        )
        .child(fixed_label(label("System Instruction (システム指示)")))
        .child(fixed_input(
            bound_text_input("system-instruction-input", &state.system_instruction)
                .placeholder("例: あなたはプロのナレーターです")
                .a11y_label("System Instruction 入力"),
        ))
        .child(spacer())
        .child(fixed_pill(
            pill_button("生成パラメータを初期値に戻す")
                .key("reset-params-btn")
                .outline()
                .on_click(move || {
                    rst_temp.set(1.0);
                    rst_temp_in.set_programmatic("1.00");
                    rst_use_tp.set(false);
                    rst_tp.set_programmatic("0.95");
                    rst_tk.set_programmatic("");
                    rst_seed.set_programmatic("");
                    rst_use_pp.set(false);
                    rst_pp.set_programmatic("0.0");
                    rst_use_fp.set(false);
                    rst_fp.set_programmatic("0.0");
                    rst_tok.set_programmatic("");
                    rst_sys.set_programmatic("");
                    rst_banner.set("生成パラメータを初期値に戻しました。".to_string());
                }),
            220.0,
            34.0,
        ))
}

fn render_right_pane(state: &AppState) -> ViewNode {
    let active_tab = state.right_tab.get();
    let hist_count = state.history.with(|h| h.len());
    let tab_1 = state.right_tab.clone();
    let tab_2 = state.right_tab.clone();
    let tab_3 = state.right_tab.clone();

    let tabs = toolbar_row(6.0, 34.0)
        .child(flex_pill(
            pill_button("1.台本 & タグ")
                .key("right-tab-script")
                .a11y_label("台本とタグ編集タブ")
                .variant(segment_variant(active_tab == RightTab::Script))
                .on_click(move || tab_1.set(RightTab::Script)),
            34.0,
        ))
        .child(flex_pill(
            pill_button("2.プレイヤー & プロンプト")
                .key("right-tab-player")
                .a11y_label("音声プレイヤーと送信プロンプトタブ")
                .variant(segment_variant(active_tab == RightTab::Player))
                .on_click(move || tab_2.set(RightTab::Player)),
            34.0,
        ))
        .child(flex_pill(
            pill_button(format!("3.生成履歴 ({hist_count}/20)"))
                .key("right-tab-history")
                .a11y_label("生成履歴タブ")
                .variant(segment_variant(active_tab == RightTab::History))
                .on_click(move || tab_3.set(RightTab::History)),
            34.0,
        ));

    let body = match active_tab {
        RightTab::Script => render_right_script(state),
        RightTab::Player => render_right_player(state),
        RightTab::History => render_right_history(state),
    };
    let mut body_card = card()
        .key("right-pane-card")
        .rounded(12)
        .padding(10.0)
        .gap(4.0)
        .flex_grow(1.0)
        .child(body);
    body_card.style.min_height = 140.0;

    let mut pane = v_stack()
        .flex_grow(1.0)
        .gap(6.0)
        .child(tabs)
        .child(body_card);
    pane.style.min_width = MIN_RIGHT_PANE_WIDTH;
    pane.style.min_height = 180.0;
    pane
}

fn render_right_script(state: &AppState) -> ViewNode {
    // 1. Preset bar (5 pill chips)
    let mut preset_row = toolbar_row(4.0, 30.0);
    for preset in PRESETS {
        let p_id = preset.id;
        let model_sig = state.selected_model_idx.clone();
        let multi_sig = state.is_multi_speaker.clone();
        let voice_sig = state.selected_voice.clone();
        let speakers_sig = state.multi_speakers.clone();
        let sp_idx_sig = state.selected_speaker_idx.clone();
        let style_sig = state.director_style.clone();
        let pacing_sig = state.director_pacing.clone();
        let scene_sig = state.scene.clone();
        let lines_sig = state.script_lines.clone();
        let line_idx_sig = state.selected_line_idx.clone();
        let line_buf_sig = state.script_line_buf.clone();
        let sp_buf_sig = state.speaker_name_buf.clone();
        let banner_sig = state.status_banner.clone();

        preset_row = preset_row.child(flex_pill(
            pill_button(preset.label)
                .key(format!("preset-btn-{p_id}"))
                .a11y_label(format!("プリセット: {}", preset.label))
                .outline()
                .on_click(move || {
                    if let Some(p) = find_preset(p_id) {
                        if let Some(pos) = AVAILABLE_MODELS.iter().position(|m| m.id == p.model) {
                            model_sig.set(pos);
                        }
                        if !p.director_style.is_empty() {
                            style_sig.set_programmatic(p.director_style);
                        }
                        if !p.director_pacing.is_empty() {
                            pacing_sig.set_programmatic(p.director_pacing);
                        }
                        if !p.scene.is_empty() {
                            scene_sig.set_programmatic(p.scene);
                        }
                        if p.is_multi_speaker {
                            multi_sig.set(true);
                            let cfgs = p.speaker_configs();
                            let first_sp =
                                cfgs.first().map(|s| s.speaker.clone()).unwrap_or_default();
                            speakers_sig.set(cfgs);
                            sp_idx_sig.set(0);
                            sp_buf_sig.set_programmatic(first_sp);
                        } else {
                            multi_sig.set(false);
                            voice_sig.set(p.voice.to_string());
                        }
                        let new_lines: Vec<String> =
                            p.text.lines().map(ToString::to_string).collect();
                        let normalized = if new_lines.is_empty() {
                            vec![String::new()]
                        } else {
                            new_lines
                        };
                        let first_line = normalized.first().cloned().unwrap_or_default();
                        lines_sig.set(normalized);
                        line_idx_sig.set(0);
                        line_buf_sig.set_programmatic(first_line);
                        banner_sig.set(format!("プリセット「{}」を適用しました。", p.label));
                    }
                }),
            30.0,
        ));
    }

    // 2. Audio Tag Palette (category pills + tag chips)
    let active_tag_cat = state.tag_category.get();
    let cat_e = state.tag_category.clone();
    let cat_a = state.tag_category.clone();
    let cat_t = state.tag_category.clone();

    let tag_cat_row = toolbar_row(6.0, 30.0)
        .child(no_shrink(label("タグ挿入:").width(64.0)))
        .child(flex_pill(
            pill_button(AudioTagCategory::Emotion.label())
                .key("tag-cat-emotion")
                .variant(segment_variant(active_tag_cat == AudioTagCategory::Emotion))
                .on_click(move || cat_e.set(AudioTagCategory::Emotion)),
            30.0,
        ))
        .child(flex_pill(
            pill_button(AudioTagCategory::Action.label())
                .key("tag-cat-action")
                .variant(segment_variant(active_tag_cat == AudioTagCategory::Action))
                .on_click(move || cat_a.set(AudioTagCategory::Action)),
            30.0,
        ))
        .child(flex_pill(
            pill_button(AudioTagCategory::Tempo.label())
                .key("tag-cat-tempo")
                .variant(segment_variant(active_tag_cat == AudioTagCategory::Tempo))
                .on_click(move || cat_t.set(AudioTagCategory::Tempo)),
            30.0,
        ));

    let tags = tags_for_category(active_tag_cat);
    let mut tag_rows = no_shrink(v_stack().gap(4.0));
    for chunk in tags.chunks(5) {
        let mut r = toolbar_row(4.0, 30.0);
        for t in chunk {
            let tag_str = t.tag;
            let lines_sig = state.script_lines.clone();
            let line_idx_sig = state.selected_line_idx.clone();
            let line_buf_sig = state.script_line_buf.clone();
            let banner_sig = state.status_banner.clone();

            r = r.child(flex_pill(
                pill_button(t.label)
                    .key(format!("tag-btn-{}", sanitize_key(tag_str)))
                    .a11y_label(format!("オーディオタグ {} を挿入", tag_str))
                    .variant(VisualVariant::Standard)
                    .on_click(move || {
                        let idx = line_idx_sig.get();
                        let mut updated_line = String::new();
                        lines_sig.update(|list| {
                            if list.is_empty() {
                                list.push(String::new());
                            }
                            let target = idx.min(list.len() - 1);
                            let line = &mut list[target];
                            if !line.is_empty() && !line.ends_with(' ') {
                                line.push(' ');
                            }
                            line.push_str(tag_str);
                            line.push(' ');
                            updated_line = line.clone();
                        });
                        line_buf_sig.set_programmatic(updated_line);
                        banner_sig.set(format!("タグ {tag_str} を選択行に挿入しました。"));
                    }),
                30.0,
            ));
        }
        for _ in chunk.len()..5 {
            r = r.child(spacer());
        }
        tag_rows = tag_rows.child(r);
    }

    // 3. Multi-line script editor
    let lines = state.script_lines.get();
    let sel_line = state
        .selected_line_idx
        .get()
        .min(lines.len().saturating_sub(1));
    let numbered_lines: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if l.is_empty() {
                format!("{}: (空行)", i + 1)
            } else {
                format!("{}: {l}", i + 1)
            }
        })
        .collect();
    let char_count: usize = lines.join("\n").chars().count();
    let line_count = lines.len();

    let sel_sig = state.selected_line_idx.clone();
    let sel_lines_ref = state.script_lines.clone();
    let sel_buf_sig = state.script_line_buf.clone();
    let edit_lines_sig = state.script_lines.clone();
    let edit_buf_sig = state.script_line_buf.clone();
    let add_lines_sig = state.script_lines.clone();
    let add_idx_sig = state.selected_line_idx.clone();
    let add_buf_sig = state.script_line_buf.clone();
    let up_lines_sig = state.script_lines.clone();
    let up_idx_sig = state.selected_line_idx.clone();
    let up_buf_sig = state.script_line_buf.clone();
    let down_lines_sig = state.script_lines.clone();
    let down_idx_sig = state.selected_line_idx.clone();
    let down_buf_sig = state.script_line_buf.clone();
    let del_lines_sig = state.script_lines.clone();
    let del_idx_sig = state.selected_line_idx.clone();
    let del_buf_sig = state.script_line_buf.clone();
    let clr_lines_sig = state.script_lines.clone();
    let clr_idx_sig = state.selected_line_idx.clone();
    let clr_buf_sig = state.script_line_buf.clone();

    let mut line_actions = toolbar_row(4.0, 30.0)
        .child(flex_pill(
            pill_button("+ 行追加")
                .key("add-line-btn")
                .outline()
                .on_click(move || {
                    let insert_at = add_idx_sig.get() + 1;
                    add_lines_sig.update(|list| {
                        let pos = insert_at.min(list.len());
                        list.insert(pos, String::new());
                    });
                    add_idx_sig.set(insert_at);
                    add_buf_sig.set_programmatic("");
                }),
            30.0,
        ))
        .child(flex_pill(
            pill_button("↑ 上へ")
                .key("move-line-up-btn")
                .subtle()
                .on_click(move || {
                    let cur = up_idx_sig.get();
                    if cur > 0 {
                        let mut moved = String::new();
                        up_lines_sig.update(|list| {
                            if cur < list.len() {
                                list.swap(cur - 1, cur);
                                moved = list[cur - 1].clone();
                            }
                        });
                        up_idx_sig.set(cur - 1);
                        up_buf_sig.set_programmatic(moved);
                    }
                }),
            30.0,
        ))
        .child(flex_pill(
            pill_button("↓ 下へ")
                .key("move-line-down-btn")
                .subtle()
                .on_click(move || {
                    let cur = down_idx_sig.get();
                    let len = down_lines_sig.with(|l| l.len());
                    if cur + 1 < len {
                        let mut moved = String::new();
                        down_lines_sig.update(|list| {
                            list.swap(cur, cur + 1);
                            moved = list[cur + 1].clone();
                        });
                        down_idx_sig.set(cur + 1);
                        down_buf_sig.set_programmatic(moved);
                    }
                }),
            30.0,
        ))
        .child(flex_pill(
            pill_button("行削除")
                .key("remove-line-btn")
                .subtle()
                .on_click(move || {
                    let cur = del_idx_sig.get();
                    del_lines_sig.update(|list| {
                        if list.len() <= 1 {
                            list[0].clear();
                        } else if cur < list.len() {
                            list.remove(cur);
                        }
                    });
                    let next_idx = del_lines_sig.with(|l| cur.min(l.len().saturating_sub(1)));
                    let next_text = del_lines_sig
                        .with(|l| l.get(next_idx).cloned())
                        .unwrap_or_default();
                    del_idx_sig.set(next_idx);
                    del_buf_sig.set_programmatic(next_text);
                }),
            30.0,
        ))
        .child(flex_pill(
            pill_button("台本クリア")
                .key("clear-script-btn")
                .subtle()
                .on_click(move || {
                    clr_lines_sig.set(vec![String::new()]);
                    clr_idx_sig.set(0);
                    clr_buf_sig.set_programmatic("");
                }),
            30.0,
        ));

    if state.is_multi_speaker.get() {
        let sp_list = state.multi_speakers.get();
        let sp_idx = state
            .selected_speaker_idx
            .get()
            .min(sp_list.len().saturating_sub(1));
        if let Some(sp) = sp_list.get(sp_idx) {
            let prefix = format!("{}: ", sp.speaker);
            let lines_sig = state.script_lines.clone();
            let line_idx_sig = state.selected_line_idx.clone();
            let line_buf_sig = state.script_line_buf.clone();
            line_actions = line_actions.child(flex_pill(
                pill_button(format!("+ {}", sp.speaker))
                    .key("insert-speaker-prefix-btn")
                    .a11y_label("選択中の話者名を先頭に挿入")
                    .accent()
                    .on_click(move || {
                        let idx = line_idx_sig.get();
                        let mut updated = String::new();
                        lines_sig.update(|list| {
                            if let Some(target) = list.get_mut(idx) {
                                *target = format!("{prefix}{target}");
                                updated = target.clone();
                            }
                        });
                        line_buf_sig.set_programmatic(updated);
                    }),
                30.0,
            ));
        }
    }

    let is_gen = state.is_generating.get();
    let gen_handler = make_generate_handler(state);
    let mut char_badge = badge(format!("{char_count} 文字 / {line_count} 行"))
        .key("script-char-count")
        .outline()
        .width(152.0)
        .height(28.0);
    char_badge.style.min_width = 120.0;
    char_badge.style.min_height = 28.0;
    char_badge.style.flex_shrink = 0.0;

    v_stack()
        .gap(4.0)
        .flex_grow(1.0)
        .child(preset_row)
        .child(tag_cat_row)
        .child(tag_rows)
        .child(fixed_label(label(
            "読み上げ台本 (行を選択して下の入力欄で編集 / 日本語IME対応)",
        )))
        .child(grow_list(
            list_view(numbered_lines)
                .key("script-lines-list")
                .a11y_label("読み上げ台本の行一覧")
                .selected(Some(sel_line))
                .on_select(move |idx| {
                    sel_sig.set(idx);
                    let line_txt = sel_lines_ref
                        .with(|l| l.get(idx).cloned())
                        .unwrap_or_default();
                    sel_buf_sig.set_programmatic(line_txt);
                }),
            64.0,
        ))
        .child(fixed_input(
            bound_text_input("script-line-input", &state.script_line_buf)
                .placeholder("選択中の行を編集 (Enterは「+ 行追加」ボタンで行を増やせます)")
                .a11y_label("選択行のテキスト入力")
                .on_change(move |txt| {
                    edit_buf_sig.on_user_type(txt);
                    edit_lines_sig.update(|list| {
                        if list.is_empty() {
                            list.push(String::new());
                        }
                        let idx = sel_line.min(list.len() - 1);
                        list[idx] = txt.to_string();
                    });
                }),
        ))
        .child(line_actions)
        .child(
            toolbar_row(8.0, 38.0)
                .child(char_badge)
                .child(spacer())
                .child(fixed_pill(
                    pill_button(if is_gen {
                        "音声を生成中..."
                    } else {
                        "音声を生成する (Ctrl+Alt+G)"
                    })
                    .key("generate-btn")
                    .a11y_label("音声を生成する")
                    .accent()
                    .disabled(is_gen)
                    .on_click(gen_handler),
                    240.0,
                    38.0,
                )),
        )
}

fn render_right_player(state: &AppState) -> ViewNode {
    let has_audio = state.current_wav.with(|w| w.is_some());
    let duration = state.current_duration_secs.get();
    let position = state.current_position_secs.get();
    let speed = state.playback_speed.get();
    let is_playing = state.is_playing.get();
    let is_paused = state.is_paused.get();
    let samples = state.current_samples.get();
    let ratio = if duration > 0.0 {
        Some((position / duration).clamp(0.0, 1.0))
    } else {
        None
    };

    let meta_text = if has_audio {
        format!(
            "モデル: {} | 話者: {} | 長さ: {:.2}秒 (24kHz / 16-bit Mono WAV)",
            state.applied_model.get(),
            state.applied_voice.get(),
            duration
        )
    } else {
        "まだ音声が生成されていません。「1.台本 & タグ」から生成してください。".to_string()
    };

    let waveform_text = compute_waveform_sparkline(&samples, 48, ratio);
    let time_text = format!("{} / {}", format_time(position), format_time(duration));
    let play_btn_label = if is_playing {
        "⏸ 一時停止"
    } else if is_paused {
        "▶ 再開"
    } else {
        "▶ 再生"
    };

    let toggle_fn = make_toggle_play_handler(state);
    let stop_fn = make_stop_handler(state);
    let back_fn = make_seek_handler(state, -5.0);
    let fwd_fn = make_seek_handler(state, 5.0);
    let save_fn = make_save_current_wav_handler(state);

    let mut speed_row = toolbar_row(4.0, 32.0).child(no_shrink(label("速度:").width(44.0)));
    for &spd in PLAYBACK_SPEEDS {
        let active = (speed - spd).abs() < 0.01;
        let speed_fn = make_speed_handler(state, spd);
        speed_row = speed_row.child(flex_pill(
            pill_button(format!("{spd}x"))
                .key(format!("speed-btn-{:.2}", spd))
                .a11y_label(format!("再生速度 {spd}倍"))
                .variant(segment_variant(active))
                .disabled(!has_audio)
                .on_click(speed_fn),
            32.0,
        ));
    }
    speed_row = speed_row.child(fixed_pill(
        pill_button("WAVを保存")
            .key("save-wav-btn")
            .a11y_label("WAVファイルを名前を付けて保存")
            .accent()
            .disabled(!has_audio)
            .on_click(save_fn),
        112.0,
        32.0,
    ));

    let prompt_text = state.full_prompt_sent.get();
    let prompt_lines: Vec<String> = if prompt_text.is_empty() {
        vec!["(送信されたプロンプトがここに表示されます)".to_string()]
    } else {
        prompt_text.lines().map(ToString::to_string).collect()
    };
    let copy_storage = state.storage.clone();
    let copy_banner = state.status_banner.clone();
    let copy_prompt = prompt_text.clone();

    let mut prompt_lbl = fixed_label(label("送信された統合プロンプト全文")).flex_grow(1.0);
    prompt_lbl.style.min_width = 0.0;

    let mut waveform_badge = badge(format!("波形: {waveform_text}"))
        .key("waveform-label")
        .a11y_label("音声波形プレビュー")
        .rounded(10)
        .variant(VisualVariant::Standard)
        .width_percent(100.0)
        .height(30.0);
    waveform_badge.style.min_height = 30.0;
    waveform_badge.style.flex_shrink = 0.0;

    let mut time_badge = badge(time_text)
        .key("player-time-label")
        .outline()
        .width(116.0)
        .height(28.0);
    time_badge.style.min_width = 104.0;
    time_badge.style.min_height = 28.0;
    time_badge.style.flex_shrink = 0.0;

    v_stack()
        .gap(6.0)
        .flex_grow(1.0)
        .child(fixed_label(label(meta_text).key("player-meta-label")))
        .child(waveform_badge)
        .child(
            toolbar_row(8.0, 40.0)
                .child(flex_pill(
                    pill_button(play_btn_label)
                        .key("play-pause-btn")
                        .a11y_label("再生または一時停止")
                        .accent()
                        .disabled(!has_audio)
                        .on_click(toggle_fn),
                    40.0,
                ))
                .child(fixed_circle(
                    circle_button("⏹", 40.0)
                        .key("stop-btn")
                        .a11y_label("再生停止")
                        .outline()
                        .disabled(!has_audio)
                        .on_click(stop_fn),
                    40.0,
                ))
                .child(fixed_circle(
                    circle_button("-5s", 40.0)
                        .key("seek-back-btn")
                        .a11y_label("5秒戻す")
                        .subtle()
                        .disabled(!has_audio)
                        .on_click(back_fn),
                    40.0,
                ))
                .child(fixed_circle(
                    circle_button("+5s", 40.0)
                        .key("seek-fwd-btn")
                        .a11y_label("5秒進む")
                        .subtle()
                        .disabled(!has_audio)
                        .on_click(fwd_fn),
                    40.0,
                ))
                .child(time_badge),
        )
        .child(speed_row)
        .child(
            toolbar_row(8.0, 32.0).child(prompt_lbl).child(fixed_pill(
                pill_button("プロンプトをコピー")
                    .key("copy-prompt-btn")
                    .a11y_label("送信プロンプトをクリップボードにコピー")
                    .outline()
                    .disabled(prompt_text.is_empty())
                    .on_click(move || {
                        match copy_storage.platform().copy_to_clipboard(&copy_prompt) {
                            Ok(()) => copy_banner.set(
                                "送信プロンプトをクリップボードにコピーしました。".to_string(),
                            ),
                            Err(e) => copy_banner.set(format!("[エラー] {e}")),
                        }
                    }),
                160.0,
                32.0,
            )),
        )
        .child(grow_list(
            list_view(prompt_lines)
                .key("prompt-lines-list")
                .a11y_label("送信プロンプト内容"),
            72.0,
        ))
}

fn render_right_history(state: &AppState) -> ViewNode {
    let items = state.history.get();
    let sel_idx = state.selected_history_idx.get();
    let confirm_clear = state.confirm_clear_history.get();

    let display_rows: Vec<String> = if items.is_empty() {
        vec!["(履歴はまだありません)".to_string()]
    } else {
        items
            .iter()
            .map(|h| {
                format!(
                    "[{}] {} | {} ({:.2}s) — {}",
                    h.timestamp, h.voice_summary, h.model, h.duration_secs, h.text_preview
                )
            })
            .collect()
    };

    let sel_sig = state.selected_history_idx.clone();
    let confirm_sig = state.confirm_clear_history.clone();
    let cancel_confirm_sig = state.confirm_clear_history.clone();
    let clear_storage = state.storage.clone();
    let clear_hist_sig = state.history.clone();
    let clear_sel_sig = state.selected_history_idx.clone();
    let clear_confirm_sig = state.confirm_clear_history.clone();
    let clear_banner = state.status_banner.clone();

    let mut count_lbl = fixed_label(
        label(format!(
            "生成履歴: {} / 20 件 (WAV実ファイル保存)",
            items.len()
        ))
        .key("history-count-label"),
    )
    .flex_grow(1.0);
    count_lbl.style.min_width = 0.0;

    let mut header_row = toolbar_row(6.0, 34.0).child(count_lbl);

    if confirm_clear {
        header_row = header_row
            .child(fixed_pill(
                pill_button("本当に全消去する")
                    .key("confirm-clear-history-btn")
                    .a11y_label("履歴全消去を確定")
                    .accent()
                    .on_click(move || match clear_storage.clear_history() {
                        Ok(()) => {
                            clear_hist_sig.set(Vec::new());
                            clear_sel_sig.set(None);
                            clear_confirm_sig.set(false);
                            clear_banner.set("生成履歴をすべて消去しました。".to_string());
                        }
                        Err(e) => clear_banner.set(format!("[エラー] {e}")),
                    }),
                148.0,
                34.0,
            ))
            .child(fixed_pill(
                pill_button("キャンセル")
                    .key("cancel-clear-history-btn")
                    .subtle()
                    .on_click(move || cancel_confirm_sig.set(false)),
                100.0,
                34.0,
            ));
    } else {
        header_row = header_row.child(fixed_pill(
            pill_button("履歴を消去")
                .key("clear-history-btn")
                .a11y_label("生成履歴を消去")
                .outline()
                .disabled(items.is_empty())
                .on_click(move || confirm_sig.set(true)),
            120.0,
            34.0,
        ));
    }

    let valid_sel = sel_idx.filter(|&i| i < items.len());
    let play_hist_fn = make_history_play_handler(state, valid_sel);
    let save_hist_fn = make_history_save_handler(state, valid_sel);
    let restore_hist_fn = make_history_restore_handler(state, valid_sel);

    v_stack()
        .gap(6.0)
        .flex_grow(1.0)
        .child(header_row)
        .child(grow_list(
            list_view(display_rows)
                .key("history-list")
                .a11y_label("生成履歴一覧")
                .selected(valid_sel)
                .on_select(move |idx| {
                    if !items.is_empty() {
                        sel_sig.set(Some(idx));
                    }
                }),
            72.0,
        ))
        .child(
            toolbar_row(6.0, 34.0)
                .child(flex_pill(
                    pill_button("▶ この履歴を再生")
                        .key("history-play-btn")
                        .a11y_label("選択した履歴を再生")
                        .accent()
                        .disabled(valid_sel.is_none())
                        .on_click(play_hist_fn),
                    34.0,
                ))
                .child(flex_pill(
                    pill_button("WAVを保存")
                        .key("history-save-btn")
                        .a11y_label("選択した履歴をWAV保存")
                        .outline()
                        .disabled(valid_sel.is_none())
                        .on_click(save_hist_fn),
                    34.0,
                ))
                .child(flex_pill(
                    pill_button("↺ 設定を復元")
                        .key("history-restore-btn")
                        .a11y_label("選択した履歴の設定をUIへ復元")
                        .subtle()
                        .disabled(valid_sel.is_none())
                        .on_click(restore_hist_fn),
                    34.0,
                )),
        )
}

fn trigger_generate(state: &AppState) {
    if state.is_generating.get() {
        return;
    }
    let req = match state.build_tts_request() {
        Ok(r) => r,
        Err(msg) => {
            state.status_banner.set(format!("[エラー] {msg}"));
            return;
        }
    };
    let Some(tx) = state.tx.borrow().clone() else {
        state
            .status_banner
            .set("[エラー] メッセージディスパッチャが未初期化です。".to_string());
        return;
    };
    let _ = state.audio_player.stop();
    state.is_playing.set(false);
    state.is_paused.set(false);
    state.is_generating.set(true);
    state
        .status_banner
        .set("Gemini API で音声を生成しています...".to_string());

    let api_key = state.api_key.get();
    let client = Arc::clone(&state.tts_client);
    std::thread::spawn(move || {
        let result = client.synthesize(&api_key, &req);
        tx.send(AppMsg::SynthesisFinished {
            request: Box::new(req),
            result,
        });
    });
}

fn make_generate_handler(state: &AppState) -> impl Fn() + 'static {
    let tx_slot = state.tx.clone();
    let client = Arc::clone(&state.tts_client);
    let player = Arc::clone(&state.audio_player);
    let api_key_sig = state.api_key.clone();
    let is_gen = state.is_generating.clone();
    let is_playing = state.is_playing.clone();
    let is_paused = state.is_paused.clone();
    let banner = state.status_banner.clone();
    let req_handles = state.request_handles();

    move || {
        if is_gen.get() {
            return;
        }
        let req = match req_handles.build() {
            Ok(r) => r,
            Err(msg) => {
                banner.set(format!("[エラー] {msg}"));
                return;
            }
        };

        let Some(tx) = tx_slot.borrow().clone() else {
            banner.set("[エラー] メッセージディスパッチャが未初期化です。".to_string());
            return;
        };

        let _ = player.stop();
        is_playing.set(false);
        is_paused.set(false);
        is_gen.set(true);
        banner.set("Gemini API で音声を生成しています...".to_string());

        let api_key = api_key_sig.get();
        let client_bg = Arc::clone(&client);
        std::thread::spawn(move || {
            let result = client_bg.synthesize(&api_key, &req);
            tx.send(AppMsg::SynthesisFinished {
                request: Box::new(req),
                result,
            });
        });
    }
}

fn start_playback_from(state: &AppState, offset_secs: f64) {
    let samples = state.current_samples.get();
    if samples.is_empty() {
        return;
    }
    let speed = state.playback_speed.get();
    let tx = state.tx.borrow().clone();
    match state
        .audio_player
        .play_from(&samples, offset_secs, speed, tx)
    {
        Ok(()) => {
            state.current_position_secs.set(offset_secs);
            state.is_playing.set(true);
            state.is_paused.set(false);
        }
        Err(e) => {
            state
                .status_banner
                .set(format!("[エラー] 再生開始失敗: {e}"));
        }
    }
}

fn make_toggle_play_handler(state: &AppState) -> impl Fn() + 'static {
    let player = Arc::clone(&state.audio_player);
    let tx_slot = state.tx.clone();
    let samples_sig = state.current_samples.clone();
    let dur_sig = state.current_duration_secs.clone();
    let pos_sig = state.current_position_secs.clone();
    let spd_sig = state.playback_speed.clone();
    let playing_sig = state.is_playing.clone();
    let paused_sig = state.is_paused.clone();
    let banner = state.status_banner.clone();

    move || {
        if playing_sig.get() {
            match player.pause() {
                Ok(()) => {
                    playing_sig.set(false);
                    paused_sig.set(true);
                }
                Err(e) => banner.set(format!("[エラー] {e}")),
            }
        } else if paused_sig.get() {
            match player.resume() {
                Ok(()) => {
                    playing_sig.set(true);
                    paused_sig.set(false);
                }
                Err(e) => banner.set(format!("[エラー] {e}")),
            }
        } else {
            let samples = samples_sig.get();
            let offset = if pos_sig.get() >= dur_sig.get() {
                0.0
            } else {
                pos_sig.get()
            };
            match player.play_from(&samples, offset, spd_sig.get(), tx_slot.borrow().clone()) {
                Ok(()) => {
                    pos_sig.set(offset);
                    playing_sig.set(true);
                    paused_sig.set(false);
                }
                Err(e) => banner.set(format!("[エラー] {e}")),
            }
        }
    }
}

fn make_stop_handler(state: &AppState) -> impl Fn() + 'static {
    let player = Arc::clone(&state.audio_player);
    let playing_sig = state.is_playing.clone();
    let paused_sig = state.is_paused.clone();
    let pos_sig = state.current_position_secs.clone();
    move || {
        let _ = player.stop();
        playing_sig.set(false);
        paused_sig.set(false);
        pos_sig.set(0.0);
    }
}

fn make_seek_handler(state: &AppState, delta_secs: f64) -> impl Fn() + 'static {
    let player = Arc::clone(&state.audio_player);
    let tx_slot = state.tx.clone();
    let samples_sig = state.current_samples.clone();
    let dur_sig = state.current_duration_secs.clone();
    let pos_sig = state.current_position_secs.clone();
    let spd_sig = state.playback_speed.clone();
    let playing_sig = state.is_playing.clone();
    let paused_sig = state.is_paused.clone();
    let banner = state.status_banner.clone();

    move || {
        let dur = dur_sig.get().max(0.0);
        let next = (pos_sig.get() + delta_secs).clamp(0.0, dur);
        pos_sig.set(next);
        if playing_sig.get() || paused_sig.get() {
            let samples = samples_sig.get();
            match player.play_from(&samples, next, spd_sig.get(), tx_slot.borrow().clone()) {
                Ok(()) => {
                    playing_sig.set(true);
                    paused_sig.set(false);
                }
                Err(e) => banner.set(format!("[エラー] {e}")),
            }
        }
    }
}

fn make_speed_handler(state: &AppState, new_speed: f32) -> impl Fn() + 'static {
    let player = Arc::clone(&state.audio_player);
    let tx_slot = state.tx.clone();
    let samples_sig = state.current_samples.clone();
    let pos_sig = state.current_position_secs.clone();
    let spd_sig = state.playback_speed.clone();
    let playing_sig = state.is_playing.clone();
    let banner = state.status_banner.clone();

    move || {
        spd_sig.set(new_speed);
        if playing_sig.get() {
            let samples = samples_sig.get();
            if let Err(e) =
                player.play_from(&samples, pos_sig.get(), new_speed, tx_slot.borrow().clone())
            {
                banner.set(format!("[エラー] {e}"));
            }
        }
    }
}

fn make_save_current_wav_handler(state: &AppState) -> impl Fn() + 'static {
    let wav_sig = state.current_wav.clone();
    let storage = state.storage.clone();
    let banner = state.status_banner.clone();
    move || {
        let Some(wav) = wav_sig.get() else {
            return;
        };
        let default_name = default_wav_export_filename(None);
        save_wav_with_dialog(&storage, &default_name, &wav, &banner);
    }
}

fn make_history_play_handler(state: &AppState, sel_idx: Option<usize>) -> impl Fn() + 'static {
    let storage = state.storage.clone();
    let hist_sig = state.history.clone();
    let cur_wav = state.current_wav.clone();
    let cur_samples = state.current_samples.clone();
    let cur_dur = state.current_duration_secs.clone();
    let cur_pos = state.current_position_secs.clone();
    let app_model = state.applied_model.clone();
    let app_voice = state.applied_voice.clone();
    let app_prompt = state.full_prompt_sent.clone();
    let right_tab = state.right_tab.clone();
    let playing_sig = state.is_playing.clone();
    let paused_sig = state.is_paused.clone();
    let spd_sig = state.playback_speed.clone();
    let player = Arc::clone(&state.audio_player);
    let tx_slot = state.tx.clone();
    let banner = state.status_banner.clone();

    move || {
        let Some(idx) = sel_idx else {
            return;
        };
        let Some(entry) = hist_sig.with(|list| list.get(idx).cloned()) else {
            return;
        };
        match storage.load_history_wav(&entry) {
            Ok(wav) => {
                let samples = wav_to_i16_samples(&wav);
                cur_wav.set(Some(wav));
                cur_samples.set(samples.clone());
                cur_dur.set(entry.duration_secs);
                cur_pos.set(0.0);
                app_model.set(entry.model.clone());
                app_voice.set(entry.voice_summary.clone());
                app_prompt.set(entry.full_prompt_sent.clone());
                right_tab.set(RightTab::Player);
                match player.play_from(&samples, 0.0, spd_sig.get(), tx_slot.borrow().clone()) {
                    Ok(()) => {
                        playing_sig.set(true);
                        paused_sig.set(false);
                        banner.set("履歴の音声を再生しています。".to_string());
                    }
                    Err(e) => banner.set(format!("[エラー] {e}")),
                }
            }
            Err(e) => banner.set(format!("[エラー] {e}")),
        }
    }
}

fn make_history_save_handler(state: &AppState, sel_idx: Option<usize>) -> impl Fn() + 'static {
    let storage = state.storage.clone();
    let hist_sig = state.history.clone();
    let banner = state.status_banner.clone();

    move || {
        let Some(idx) = sel_idx else {
            return;
        };
        let Some(entry) = hist_sig.with(|list| list.get(idx).cloned()) else {
            return;
        };
        match storage.load_history_wav(&entry) {
            Ok(wav) => {
                let default_name = default_wav_export_filename(Some(entry.id));
                save_wav_with_dialog(&storage, &default_name, &wav, &banner);
            }
            Err(e) => banner.set(format!("[エラー] {e}")),
        }
    }
}

fn make_history_restore_handler(state: &AppState, sel_idx: Option<usize>) -> impl Fn() + 'static {
    let hist_sig = state.history.clone();
    let banner = state.status_banner.clone();
    let right_tab = state.right_tab.clone();
    let restore = state.restore_handles();

    move || {
        let Some(idx) = sel_idx else {
            return;
        };
        let Some(entry) = hist_sig.with(|list| list.get(idx).cloned()) else {
            return;
        };
        restore.apply(&entry.request);
        right_tab.set(RightTab::Script);
        banner.set("履歴から設定とテキストを復元しました。".to_string());
    }
}

fn save_wav_with_dialog(
    storage: &crate::storage::StorageManager,
    default_filename: &str,
    wav_bytes: &[u8],
    banner: &Signal<String>,
) {
    let Some(path) = storage
        .platform()
        .save_wav_dialog(default_filename, storage.data_dir())
    else {
        banner.set("WAV ファイルの保存をキャンセルしました。".to_string());
        return;
    };
    if let Some(parent) = path.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        banner.set(format!("[エラー] 保存先フォルダ作成失敗: {e}"));
        return;
    }
    match fs::write(&path, wav_bytes) {
        Ok(()) => banner.set(format!(
            "[成功] WAV ファイルを保存しました: {}",
            path.display()
        )),
        Err(e) => banner.set(format!("[エラー] WAV 保存失敗: {e}")),
    }
}

fn mask_key(key: &str) -> String {
    let count = key.chars().count();
    if count <= 4 {
        "****".to_string()
    } else {
        let tail: String = key.chars().skip(count - 4).collect();
        format!("••••{tail}")
    }
}

fn bound_text_input(key: impl Into<String>, buf: &InputBuffer) -> ViewNode {
    let b = buf.clone();
    text_input(buf.seed_text.get())
        .key(key)
        .tab_index(buf.seed_rev.get())
        .on_change(move |txt| b.on_user_type(txt))
}

fn sanitize_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}
