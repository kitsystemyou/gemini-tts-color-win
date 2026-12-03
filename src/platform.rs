use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Platform integration trait abstracting OS dialogs, clipboard, browser launch, and DPAPI encryption.
pub trait PlatformServices: Send + Sync {
    fn save_wav_dialog(&self, default_filename: &str, fallback_dir: &Path) -> Option<PathBuf>;
    fn copy_to_clipboard(&self, text: &str) -> Result<(), String>;
    fn open_external_url(&self, url: &str) -> Result<(), String>;
    fn encrypt_secret(&self, plain: &[u8]) -> Result<Vec<u8>, String>;
    fn decrypt_secret(&self, cipher: &[u8]) -> Result<Vec<u8>, String>;
}

/// Cross-platform headless services for deterministic automated tests (never opens GUI dialogs).
#[derive(Debug, Default)]
pub struct HeadlessPlatformServices {
    clipboard: Mutex<String>,
}

impl HeadlessPlatformServices {
    pub fn last_clipboard(&self) -> String {
        self.clipboard.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl PlatformServices for HeadlessPlatformServices {
    fn save_wav_dialog(&self, default_filename: &str, fallback_dir: &Path) -> Option<PathBuf> {
        Some(fallback_dir.join("exports").join(default_filename))
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        let mut guard = self
            .clipboard
            .lock()
            .map_err(|_| "clipboard lock poisoned".to_string())?;
        *guard = text.to_string();
        Ok(())
    }

    fn open_external_url(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }

    fn encrypt_secret(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = b"HLES1".to_vec();
        out.extend_from_slice(plain);
        Ok(out)
    }

    fn decrypt_secret(&self, cipher: &[u8]) -> Result<Vec<u8>, String> {
        if let Some(rest) = cipher.strip_prefix(b"HLES1") {
            Ok(rest.to_vec())
        } else {
            Err("invalid headless secret payload".to_string())
        }
    }
}

/// Default OS platform services implementation (Win32 on Windows, deterministic fallback elsewhere).
#[derive(Debug, Default, Clone, Copy)]
pub struct NativePlatformServices;

impl PlatformServices for NativePlatformServices {
    fn save_wav_dialog(&self, default_filename: &str, fallback_dir: &Path) -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            let _ = fallback_dir;
            win32::save_wav_dialog(default_filename)
        }
        #[cfg(not(target_os = "windows"))]
        {
            Some(fallback_dir.join("exports").join(default_filename))
        }
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            win32::copy_to_clipboard(text)
        }
        #[cfg(not(target_os = "windows"))]
        {
            non_win32::copy_to_clipboard(text)
        }
    }

    fn open_external_url(&self, url: &str) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            win32::open_external_url(url)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = url;
            Ok(())
        }
    }

    fn encrypt_secret(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        #[cfg(target_os = "windows")]
        {
            win32::dpapi_encrypt(plain)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let mut out = b"NWIN1".to_vec();
            out.extend_from_slice(plain);
            Ok(out)
        }
    }

    fn decrypt_secret(&self, cipher: &[u8]) -> Result<Vec<u8>, String> {
        #[cfg(target_os = "windows")]
        {
            win32::dpapi_decrypt(cipher)
        }
        #[cfg(not(target_os = "windows"))]
        {
            if let Some(rest) = cipher.strip_prefix(b"NWIN1") {
                Ok(rest.to_vec())
            } else {
                Err("invalid secret payload".to_string())
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod non_win32 {
    use std::sync::Mutex;

    static LAST_CLIPBOARD: Mutex<String> = Mutex::new(String::new());

    pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
        let mut guard = LAST_CLIPBOARD
            .lock()
            .map_err(|_| "clipboard lock poisoned".to_string())?;
        *guard = text.to_string();
        Ok(())
    }

    #[allow(dead_code)]
    pub fn last_clipboard_text() -> String {
        LAST_CLIPBOARD.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

#[cfg(target_os = "windows")]
mod win32 {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::ptr::{copy_nonoverlapping, null, null_mut};

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Handle = *mut c_void;
    type Hglobal = *mut c_void;
    type Bool = i32;

    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    const SW_SHOWNORMAL: i32 = 1;

    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: Hwnd,
        h_instance: Hinstance,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *const c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetSaveFileNameW(lpofn: *mut OpenFileNameW) -> Bool;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(h_wnd_new_owner: Hwnd) -> Bool;
        fn EmptyClipboard() -> Bool;
        fn SetClipboardData(u_format: u32, h_mem: Handle) -> Handle;
        fn CloseClipboard() -> Bool;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> Hglobal;
        fn GlobalLock(h_mem: Hglobal) -> *mut c_void;
        fn GlobalUnlock(h_mem: Hglobal) -> Bool;
        fn GlobalFree(h_mem: Hglobal) -> Hglobal;
        fn LocalFree(h_mem: Handle) -> Handle;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: Hwnd,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> Hinstance;
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> Bool;
        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> Bool;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn save_wav_dialog(default_filename: &str) -> Option<PathBuf> {
        let mut file_buf = vec![0u16; 1024];
        let default_w: Vec<u16> = default_filename.encode_utf16().collect();
        let copy_len = default_w.len().min(file_buf.len() - 1);
        file_buf[..copy_len].copy_from_slice(&default_w[..copy_len]);

        let filter: Vec<u16> = "WAV Audio (*.wav)\0*.wav\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide_null("WAVファイルを保存");
        let def_ext = to_wide_null("wav");

        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: null_mut(),
            h_instance: null_mut(),
            lpstr_filter: filter.as_ptr(),
            lpstr_custom_filter: null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: def_ext.as_ptr(),
            l_cust_data: 0,
            lpfn_hook: null(),
            lp_template_name: null(),
            pv_reserved: null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };

        let ok = unsafe { GetSaveFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let end = file_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(file_buf.len());
        let path_str = String::from_utf16_lossy(&file_buf[..end]);
        if path_str.is_empty() {
            None
        } else {
            Some(PathBuf::from(path_str))
        }
    }

    pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
        let wide = to_wide_null(text);
        let byte_len = wide.len() * std::mem::size_of::<u16>();

        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return Err("クリップボードを開けませんでした。".to_string());
            }
            if EmptyClipboard() == 0 {
                CloseClipboard();
                return Err("クリップボードの初期化に失敗しました。".to_string());
            }
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
            if hmem.is_null() {
                CloseClipboard();
                return Err("クリップボード用メモリの確保に失敗しました。".to_string());
            }
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return Err("クリップボード用メモリのロックに失敗しました。".to_string());
            }
            copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            GlobalUnlock(hmem);

            if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return Err("クリップボードへの書き込みに失敗しました。".to_string());
            }
            CloseClipboard();
        }
        Ok(())
    }

    pub fn open_external_url(url: &str) -> Result<(), String> {
        let op = to_wide_null("open");
        let target = to_wide_null(url);
        let res = unsafe {
            ShellExecuteW(
                null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if (res as usize) <= 32 {
            Err("既定ブラウザの起動に失敗しました。".to_string())
        } else {
            Ok(())
        }
    }

    pub fn dpapi_encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut in_buf = plain.to_vec();
        let in_blob = DataBlob {
            cb_data: in_buf.len() as u32,
            pb_data: if in_buf.is_empty() {
                null_mut()
            } else {
                in_buf.as_mut_ptr()
            },
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                null(),
                null(),
                null_mut(),
                null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err("DPAPI暗号化に失敗しました。".to_string());
        }
        let encrypted =
            unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) }
                .to_vec();
        unsafe {
            LocalFree(out_blob.pb_data as Handle);
        }
        Ok(encrypted)
    }

    pub fn dpapi_decrypt(cipher: &[u8]) -> Result<Vec<u8>, String> {
        let mut in_buf = cipher.to_vec();
        let in_blob = DataBlob {
            cb_data: in_buf.len() as u32,
            pb_data: if in_buf.is_empty() {
                null_mut()
            } else {
                in_buf.as_mut_ptr()
            },
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                null_mut(),
                null(),
                null_mut(),
                null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err("DPAPI復号に失敗しました。".to_string());
        }
        let plain =
            unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) }
                .to_vec();
        unsafe {
            LocalFree(out_blob.pb_data as Handle);
        }
        Ok(plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_roundtrip_works() {
        let platform = NativePlatformServices;
        let encrypted = platform.encrypt_secret(b"AIzaTestKey123").expect("encrypt");
        assert_ne!(encrypted, b"AIzaTestKey123");
        let decrypted = platform.decrypt_secret(&encrypted).expect("decrypt");
        assert_eq!(decrypted, b"AIzaTestKey123");
    }

    #[test]
    fn clipboard_fallback_works() {
        let platform = HeadlessPlatformServices::default();
        platform
            .copy_to_clipboard("hello amaterasu")
            .expect("clipboard copy");
        assert_eq!(platform.last_clipboard(), "hello amaterasu");
    }
}
