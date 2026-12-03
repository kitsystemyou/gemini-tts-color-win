#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use amaterasu::prelude::*;
use gemini_tts_color_win::app::build_app;
use gemini_tts_color_win::state::AppState;

fn main() -> Result<(), BackendError> {
    let state = AppState::new_default();
    build_app(state).run()
}
