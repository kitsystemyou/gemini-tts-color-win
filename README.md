# Gemini TTS Colors — Windows Native Edition

[kitsystemyou/gemini-tts-color](https://github.com/kitsystemyou/gemini-tts-color) を、純粋 Rust 製 Windows 11 ネイティブ GUI フレームワーク **[Amaterasu](https://github.com/kitsystemyou/amaterasu)** を用いて Windows ネイティブアプリとして再構築したデスクトップアプリケーションです。

WebView・Node.js・Python・ローカル HTTP サーバーを一切不要とし、単一のネイティブ実行ファイル（`.exe`）として動作します。

---

## 主な特徴・移植機能

1. **Gemini TTS REST API 直接連携（非同期ワーカースレッド）**
   - `v1beta/models/{model}:generateContent` をアプリ内部から直接呼び出し（`ureq` + `rustls`）。
   - `amaterasu::core::Dispatcher` により、生成中もウィンドウの応答性を損なわず完了時に自動再描画します。
   - モデル選択（`gemini-3.1-flash-tts-preview` [推奨] / `gemini-2.5-flash-preview-tts` / `gemini-2.5-pro-preview-tts` / `gemini-3.8-flash-tts` / カスタム自由入力）。
   - 言語コード切替（自動検出 / `ja-JP` / `en-US` / `en-GB` / `ko-KR` / `cmn-CN` / `fr-FR` / `de-DE` / `es-ES` / `it-IT`）。

2. **30 種類の公式ボイス & 単一 / 複数話者モード**
   - 全 30 種類の公式ボイス（Zephyr, Puck, Charon, Kore, Fenrir など）のメタデータ（特徴・カテゴリ・性別傾向・日本語解説）を収録。
   - キーワード検索および 5 カテゴリフィルタ（`Energetic` / `Professional` / `Gentle` / `Casual` / `Expressive`）。
   - 複数話者（対話）モード：話者の追加・削除・話者名編集・個別ボイス割当に対応。

3. **ディレクター演出設定 & 全生成パラメータ**
   - 5 項目のディレクター演出（Style / Pacing / Accent / The Scene / Audio Profile）と `# AUDIO PROFILE` 構造化プロンプト合成。
   - `Temperature`、`Top-P`、`Top-K`、`Seed`、`Presence Penalty`、`Frequency Penalty`、`Max Output Tokens`、`System Instruction` をすべて設定可能。
   - 実際に送信された統合プロンプト全文の確認とワンクリック・クリップボードコピー。

4. **プリセット（5種） & オーディオタグ挿入パレット（19種）**
   - ニュース速報・元気な案内役・2 人の対談 Podcast・囁きホラー怪談・英語ナレーション。
   - 感情（9種）・動作/音（7種）・テンポ/間（3種）のオーディオタグを選択行へワンクリック挿入。

5. **Windows ネイティブ音声再生・保存・暗号化ストレージ**
   - **WinMM 音声再生 (`winmm.dll`) + WSOLA ピッチ維持タイムストレッチ**: `0.5x`〜`2.0x` の再生速度変更時に声の高さを保ったまま変速再生します（±5秒シーク、一時停止/再開、停止対応）。
   - **WAV ファイル保存**: 24kHz / 16-bit Signed LE Mono PCM に 44 バイト RIFF/WAVE ヘッダを付与し、Windows 標準の保存ダイアログ（`GetSaveFileNameW`）から保存可能。
   - **DPAPI API キー暗号化保存 (`crypt32.dll`)**: 保存した API キーを Windows DPAPI で暗号化して `%LOCALAPPDATA%\GeminiTtsColor\api_key.dpapi` に保存します。環境変数（`GEMINI_API_KEY`, `GOOGLE_API_KEY`）やカレントディレクトリの `.env` からの読み込みにも対応。
   - **WAV 実ファイル履歴管理（最大20件）**: Web 版の `localStorage` 5MB 上限を解消し、`%LOCALAPPDATA%\GeminiTtsColor\history\` に実 WAV ファイル＋メタデータを保存します（再生・WAV 保存・全設定復元・全消去対応）。

---

## Web 版 (`gemini-tts-color`) との UI 適応・制約事項

`amaterasu` は純粋な Win32 標準コントロール（`STATIC`, `BUTTON`, `EDIT`, `LISTBOX`）のみで構成されているため、以下の Web 固有要素はネイティブ表現へ適応しています。

| Web 版の要素 | 本アプリでの実装 / 制約 |
| :--- | :--- |
| 独自 CSS ダークテーマ・グラデーション | Windows 11 `Backdrop::Mica` + DWM ダーク/ライト/システムテーマ切替 |
| アコーディオン・画面全体スクロール | 左右 2 カラムのタブ切替レイアウト（全項目が 1280×860 ウィンドウ内に収まります） |
| 複数行 `<textarea>` | 行リスト（`list_view`）＋選択行エディタ（`text_input`）＋行追加/上下移動/削除 |
| HTML5 `<canvas>` 波形描画 | Unicode スパークライン波形（`▁`〜`█`＋再生位置マーカー `│`） |
| スライダー / `<select>` ドロップダウン | `list_view` 選択・循環ボタン・`[-0.05]`/`[+0.05]` ステップボタン＋数値入力 |
| `input[type="password"]` | 通常時は末尾 4 桁のみマスク表示し、「キー編集」時のみ入力欄を表示 |
| トースト通知・`confirm()` | 画面上部のステータスバナーおよび 2 段階クリック確認ボタン |

---

## ビルド・テスト方法

### テスト・チェック実行（Windows / Linux 両対応）

```bash
# フォーマット・Clippy チェック
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings

# ユニットテスト & Amaterasu TestSession ヘッドレス UI テスト
cargo test

# Linux 環境でのヘッドレスプレビュー確認
cargo run
```

### Windows ネイティブ実行ファイル (`.exe`) ビルド

Windows 10/11 上の Rust（MSVC ツールチェーン）環境で以下を実行します。

```powershell
cargo build --release
```

出力先: `target\release\gemini-tts-color-win.exe`

> **グローバルホットキー**: アプリ起動中は `Ctrl + Alt + G` で音声生成を実行できます。
