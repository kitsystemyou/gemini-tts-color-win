use std::sync::{Arc, Mutex};

use amaterasu::core::Dispatcher;

use crate::state::AppMsg;

pub const SAMPLE_RATE: u32 = 24_000;
pub const CHANNELS: u16 = 1;
pub const BITS_PER_SAMPLE: u16 = 16;
pub const PLAYBACK_SPEEDS: &[f32] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// Wraps raw 24 kHz 16-bit signed LE mono PCM bytes with a 44-byte RIFF/WAVE header.
pub fn pcm_to_wav_bytes(pcm: &[u8]) -> Vec<u8> {
    let data_len = pcm.len() as u32;
    let riff_chunk_size = 36u32.saturating_add(data_len);
    let byte_rate = SAMPLE_RATE * u32::from(CHANNELS) * u32::from(BITS_PER_SAMPLE / 8);
    let block_align = CHANNELS * (BITS_PER_SAMPLE / 8);

    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_chunk_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&CHANNELS.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(pcm);
    wav
}

/// Extracts signed 16-bit mono PCM samples from WAV bytes (or raw PCM bytes).
pub fn wav_to_i16_samples(wav_or_pcm: &[u8]) -> Vec<i16> {
    let pcm = extract_pcm_slice(wav_or_pcm);
    pcm.chunks_exact(2)
        .map(|chunk| i16::from_le_bytes([chunk[0], chunk[1]]))
        .collect()
}

fn extract_pcm_slice(wav_or_pcm: &[u8]) -> &[u8] {
    if wav_or_pcm.len() >= 12 && &wav_or_pcm[0..4] == b"RIFF" && &wav_or_pcm[8..12] == b"WAVE" {
        let mut offset = 12usize;
        while offset + 8 <= wav_or_pcm.len() {
            let chunk_id = &wav_or_pcm[offset..offset + 4];
            let chunk_len = u32::from_le_bytes([
                wav_or_pcm[offset + 4],
                wav_or_pcm[offset + 5],
                wav_or_pcm[offset + 6],
                wav_or_pcm[offset + 7],
            ]) as usize;
            let data_start = offset + 8;
            if chunk_id == b"data" {
                let data_end = data_start.saturating_add(chunk_len).min(wav_or_pcm.len());
                return &wav_or_pcm[data_start..data_end];
            }
            let padded_len = chunk_len + (chunk_len % 2);
            offset = data_start.saturating_add(padded_len);
        }
    }
    wav_or_pcm
}

/// Converts PCM sample count into duration seconds at 24 kHz.
pub fn samples_duration_secs(sample_count: usize) -> f64 {
    sample_count as f64 / f64::from(SAMPLE_RATE)
}

/// Computes a Unicode sparkline waveform (`▁`..`█`) with optional playhead marker `│`.
pub fn compute_waveform_sparkline(
    samples: &[i16],
    bins: usize,
    progress_ratio: Option<f64>,
) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

    if bins == 0 {
        return String::new();
    }
    if samples.is_empty() {
        return "─".repeat(bins);
    }

    let step = (samples.len() as f64 / bins as f64).max(1.0);
    let mut peaks = Vec::with_capacity(bins);
    let mut global_peak: i32 = 1;

    for i in 0..bins {
        let start = ((i as f64) * step).floor() as usize;
        let end = (((i + 1) as f64) * step).ceil() as usize;
        let slice = &samples[start.min(samples.len())..end.min(samples.len())];
        let bin_peak = slice.iter().map(|&s| (s as i32).abs()).max().unwrap_or(0);
        if bin_peak > global_peak {
            global_peak = bin_peak;
        }
        peaks.push(bin_peak);
    }

    let playhead_idx = progress_ratio.map(|ratio| {
        let clamped = ratio.clamp(0.0, 1.0);
        ((clamped * (bins.saturating_sub(1)) as f64).round() as usize).min(bins - 1)
    });

    let mut out = String::with_capacity(bins * 4);
    for (idx, peak) in peaks.into_iter().enumerate() {
        if playhead_idx == Some(idx) {
            out.push('│');
        } else {
            let norm = (peak as f64 / global_peak as f64).clamp(0.0, 1.0);
            let level = (norm * 7.0).round() as usize;
            out.push(BARS[level.min(7)]);
        }
    }
    out
}

/// Pure-Rust WSOLA (Waveform Similarity Overlap-Add) pitch-preserving time-stretch for 24 kHz mono speech.
pub fn time_stretch_wsola(samples: &[i16], speed: f32) -> Vec<i16> {
    if samples.is_empty() || (speed - 1.0).abs() < 1e-3 {
        return samples.to_vec();
    }

    let speed = (speed as f64).clamp(0.25, 4.0);
    let frame_len: usize = 480; // 20 ms at 24 kHz
    let overlap: usize = 240; // 10 ms overlap
    let synthesis_hop: usize = frame_len - overlap; // 240 samples
    let tolerance: usize = 120; // +/- 5 ms search window

    if samples.len() <= frame_len + tolerance {
        let out_len = ((samples.len() as f64) / speed).round().max(1.0) as usize;
        return (0..out_len)
            .map(|i| {
                let src = ((i as f64) * speed).min((samples.len() - 1) as f64);
                let lo = src.floor() as usize;
                let hi = (lo + 1).min(samples.len() - 1);
                let frac = src - lo as f64;
                let val = (samples[lo] as f64) * (1.0 - frac) + (samples[hi] as f64) * frac;
                val.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16
            })
            .collect();
    }

    let estimated_out_len = ((samples.len() as f64) / speed).ceil() as usize + frame_len;
    let mut accum = vec![0.0_f64; estimated_out_len];
    let mut norm = vec![0.0_f64; estimated_out_len];

    // Symmetric Hann window of length `frame_len`
    let window: Vec<f64> = (0..frame_len)
        .map(|i| {
            let phase = std::f64::consts::PI * (i as f64) / ((frame_len - 1) as f64);
            phase.sin().powi(2)
        })
        .collect();

    // Place initial frame directly
    for i in 0..frame_len {
        accum[i] += samples[i] as f64 * window[i];
        norm[i] += window[i];
    }

    let mut out_pos = synthesis_hop;
    let mut analysis_cursor = (synthesis_hop as f64) * speed;

    while (analysis_cursor as usize) + frame_len < samples.len() {
        let nominal = analysis_cursor.round() as usize;
        let min_cand = nominal.saturating_sub(tolerance);
        let max_cand = (nominal + tolerance).min(samples.len() - frame_len);

        // Find offset in [min_cand, max_cand] maximizing overlap correlation with current tail
        let mut best_pos = nominal.min(max_cand);
        let mut best_corr = f64::NEG_INFINITY;

        if out_pos + overlap <= accum.len() {
            for cand in min_cand..=max_cand {
                let mut corr = 0.0_f64;
                // Subsample by 2 during correlation search for fast responsiveness
                let mut k = 0;
                while k < overlap {
                    let prev_norm = norm[out_pos + k].max(1e-6);
                    let prev_sample = accum[out_pos + k] / prev_norm;
                    corr += prev_sample * (samples[cand + k] as f64);
                    k += 2;
                }
                if corr > best_corr {
                    best_corr = corr;
                    best_pos = cand;
                }
            }
        }

        if out_pos + frame_len >= accum.len() {
            accum.resize(out_pos + frame_len + synthesis_hop, 0.0);
            norm.resize(out_pos + frame_len + synthesis_hop, 0.0);
        }

        for i in 0..frame_len {
            accum[out_pos + i] += samples[best_pos + i] as f64 * window[i];
            norm[out_pos + i] += window[i];
        }

        out_pos += synthesis_hop;
        analysis_cursor += (synthesis_hop as f64) * speed;
    }

    let final_len = out_pos.min(accum.len());
    (0..final_len)
        .map(|i| {
            let w = norm[i];
            let sample = if w > 1e-6 { accum[i] / w } else { accum[i] };
            sample.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16
        })
        .collect()
}

/// Formats seconds as `m:ss`.
pub fn format_time(secs: f64) -> String {
    let clamped = secs.max(0.0).floor() as u64;
    let mins = clamped / 60;
    let rem = clamped % 60;
    format!("{mins}:{rem:02}")
}

/// Abstraction over Windows WinMM audio playback and headless test playback.
pub trait AudioPlayer: Send + Sync {
    fn play_from(
        &self,
        samples: &[i16],
        offset_secs: f64,
        speed: f32,
        dispatcher: Option<Dispatcher<AppMsg>>,
    ) -> Result<(), String>;
    fn pause(&self) -> Result<(), String>;
    fn resume(&self) -> Result<(), String>;
    fn stop(&self) -> Result<(), String>;
}

/// Selects the native audio engine for the current OS.
pub fn create_audio_player() -> Arc<dyn AudioPlayer> {
    #[cfg(target_os = "windows")]
    {
        Arc::new(winmm::WinMmAudioPlayer::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Arc::new(HeadlessAudioPlayer::new())
    }
}

/// Deterministic in-memory audio player for Linux headless runs and `TestSession` tests.
#[derive(Debug, Default)]
pub struct HeadlessAudioPlayer {
    pub state: Mutex<HeadlessPlaybackState>,
}

#[derive(Debug, Default, Clone)]
pub struct HeadlessPlaybackState {
    pub is_playing: bool,
    pub is_paused: bool,
    pub speed: f32,
    pub offset_secs: f64,
    pub rendered_samples: usize,
}

impl HeadlessAudioPlayer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> HeadlessPlaybackState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl AudioPlayer for HeadlessAudioPlayer {
    fn play_from(
        &self,
        samples: &[i16],
        offset_secs: f64,
        speed: f32,
        _dispatcher: Option<Dispatcher<AppMsg>>,
    ) -> Result<(), String> {
        if samples.is_empty() {
            return Err("再生する音声データがありません。".to_string());
        }
        let start_idx = ((offset_secs.max(0.0) * f64::from(SAMPLE_RATE)).round() as usize)
            .min(samples.len().saturating_sub(1));
        let stretched = time_stretch_wsola(&samples[start_idx..], speed);
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "audio lock poisoned".to_string())?;
        guard.is_playing = true;
        guard.is_paused = false;
        guard.speed = speed;
        guard.offset_secs = offset_secs;
        guard.rendered_samples = stretched.len();
        Ok(())
    }

    fn pause(&self) -> Result<(), String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "audio lock poisoned".to_string())?;
        if guard.is_playing {
            guard.is_playing = false;
            guard.is_paused = true;
        }
        Ok(())
    }

    fn resume(&self) -> Result<(), String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "audio lock poisoned".to_string())?;
        if guard.is_paused {
            guard.is_playing = true;
            guard.is_paused = false;
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "audio lock poisoned".to_string())?;
        guard.is_playing = false;
        guard.is_paused = false;
        guard.offset_secs = 0.0;
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod winmm {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use amaterasu::core::Dispatcher;

    use super::{AudioPlayer, BITS_PER_SAMPLE, CHANNELS, SAMPLE_RATE, time_stretch_wsola};
    use crate::state::AppMsg;

    type HwaveOut = *mut c_void;
    type MmResult = u32;

    const WAVE_MAPPER: u32 = u32::MAX;
    const WAVE_FORMAT_PCM: u16 = 1;
    const MMSYSERR_NOERROR: MmResult = 0;
    const WHDR_DONE: u32 = 0x0000_0001;
    const TIME_SAMPLES: u32 = 0x0002;
    const CALLBACK_NULL: u32 = 0;

    #[repr(C, packed)]
    struct WaveFormatEx {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        reserved: usize,
    }

    #[repr(C)]
    struct MmTime {
        w_type: u32,
        sample: u32,
        extra: [u32; 2],
    }

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn waveOutOpen(
            phwo: *mut HwaveOut,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> MmResult;
        fn waveOutPrepareHeader(hwo: HwaveOut, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
        fn waveOutWrite(hwo: HwaveOut, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
        fn waveOutPause(hwo: HwaveOut) -> MmResult;
        fn waveOutRestart(hwo: HwaveOut) -> MmResult;
        fn waveOutReset(hwo: HwaveOut) -> MmResult;
        fn waveOutUnprepareHeader(hwo: HwaveOut, pwh: *mut WaveHdr, cbwh: u32) -> MmResult;
        fn waveOutGetPosition(hwo: HwaveOut, pmmt: *mut MmTime, cbmmt: u32) -> MmResult;
        fn waveOutClose(hwo: HwaveOut) -> MmResult;
    }

    struct ActiveSession {
        hwo_raw: usize,
        header: Box<WaveHdr>,
        _pcm_bytes: Vec<u8>,
        cancel: Arc<AtomicBool>,
        handle: Option<thread::JoinHandle<()>>,
    }

    // SAFETY: ActiveSession owns both the heap-allocated WAVEHDR and its backing PCM buffer,
    // is protected by a Mutex, and calls shutdown() (waveOutReset + thread join + unprepare)
    // before dropping the buffer.
    unsafe impl Send for ActiveSession {}

    impl ActiveSession {
        fn shutdown(&mut self) {
            self.cancel.store(true, Ordering::SeqCst);
            let hwo = self.hwo_raw as HwaveOut;
            if !hwo.is_null() {
                unsafe {
                    waveOutReset(hwo);
                }
            }
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
            if !hwo.is_null() {
                unsafe {
                    waveOutUnprepareHeader(
                        hwo,
                        self.header.as_mut(),
                        std::mem::size_of::<WaveHdr>() as u32,
                    );
                    waveOutClose(hwo);
                }
                self.hwo_raw = 0;
            }
        }
    }

    impl Drop for ActiveSession {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    pub struct WinMmAudioPlayer {
        active: Arc<Mutex<Option<ActiveSession>>>,
    }

    impl WinMmAudioPlayer {
        pub fn new() -> Self {
            Self {
                active: Arc::new(Mutex::new(None)),
            }
        }

        fn stop_locked(guard: &mut Option<ActiveSession>) {
            if let Some(mut session) = guard.take() {
                session.shutdown();
            }
        }
    }

    impl AudioPlayer for WinMmAudioPlayer {
        fn play_from(
            &self,
            samples: &[i16],
            offset_secs: f64,
            speed: f32,
            dispatcher: Option<Dispatcher<AppMsg>>,
        ) -> Result<(), String> {
            if samples.is_empty() {
                return Err("再生する音声データがありません。".to_string());
            }
            let start_idx = ((offset_secs.max(0.0) * f64::from(SAMPLE_RATE)).round() as usize)
                .min(samples.len().saturating_sub(1));
            let stretched = time_stretch_wsola(&samples[start_idx..], speed);
            if stretched.is_empty() {
                return Err("再生可能な音声区間がありません。".to_string());
            }

            let mut pcm_bytes = Vec::with_capacity(stretched.len() * 2);
            for s in stretched {
                pcm_bytes.extend_from_slice(&s.to_le_bytes());
            }

            let mut guard = self
                .active
                .lock()
                .map_err(|_| "audio lock poisoned".to_string())?;
            Self::stop_locked(&mut guard);

            let fmt = WaveFormatEx {
                w_format_tag: WAVE_FORMAT_PCM,
                n_channels: CHANNELS,
                n_samples_per_sec: SAMPLE_RATE,
                n_avg_bytes_per_sec: SAMPLE_RATE
                    * u32::from(CHANNELS)
                    * u32::from(BITS_PER_SAMPLE / 8),
                n_block_align: CHANNELS * (BITS_PER_SAMPLE / 8),
                w_bits_per_sample: BITS_PER_SAMPLE,
                cb_size: 0,
            };

            let mut hwo: HwaveOut = null_mut();
            let open_res = unsafe { waveOutOpen(&mut hwo, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) };
            if open_res != MMSYSERR_NOERROR || hwo.is_null() {
                return Err(format!(
                    "Windows オーディオデバイスを開けませんでした (code: {open_res})"
                ));
            }

            let mut header = Box::new(WaveHdr {
                lp_data: pcm_bytes.as_mut_ptr(),
                dw_buffer_length: pcm_bytes.len() as u32,
                dw_bytes_recorded: 0,
                dw_user: 0,
                dw_flags: 0,
                dw_loops: 0,
                lp_next: null_mut(),
                reserved: 0,
            });

            let hdr_size = std::mem::size_of::<WaveHdr>() as u32;
            let prep_res = unsafe { waveOutPrepareHeader(hwo, header.as_mut(), hdr_size) };
            if prep_res != MMSYSERR_NOERROR {
                unsafe {
                    waveOutClose(hwo);
                }
                return Err(format!("音声バッファ準備に失敗しました (code: {prep_res})"));
            }

            let write_res = unsafe { waveOutWrite(hwo, header.as_mut(), hdr_size) };
            if write_res != MMSYSERR_NOERROR {
                unsafe {
                    waveOutUnprepareHeader(hwo, header.as_mut(), hdr_size);
                    waveOutClose(hwo);
                }
                return Err(format!("音声再生開始に失敗しました (code: {write_res})"));
            }

            let cancel = Arc::new(AtomicBool::new(false));
            let cancel_clone = Arc::clone(&cancel);
            let hwo_raw = hwo as usize;
            let hdr_ptr_raw = header.as_mut() as *mut WaveHdr as usize;
            let speed_f64 = f64::from(speed).max(0.25);

            let handle = thread::spawn(move || {
                while !cancel_clone.load(Ordering::SeqCst) {
                    let flags = unsafe {
                        std::ptr::addr_of!((*(hdr_ptr_raw as *const WaveHdr)).dw_flags)
                            .read_volatile()
                    };
                    if (flags & WHDR_DONE) != 0 {
                        if let Some(ref tx) = dispatcher {
                            tx.send(AppMsg::PlaybackFinished);
                        }
                        break;
                    }

                    let mut mm = MmTime {
                        w_type: TIME_SAMPLES,
                        sample: 0,
                        extra: [0; 2],
                    };
                    let pos_res = unsafe {
                        waveOutGetPosition(
                            hwo_raw as HwaveOut,
                            &mut mm,
                            std::mem::size_of::<MmTime>() as u32,
                        )
                    };
                    if pos_res == MMSYSERR_NOERROR && mm.w_type == TIME_SAMPLES {
                        let played_secs =
                            (f64::from(mm.sample) / f64::from(SAMPLE_RATE)) * speed_f64;
                        if let Some(ref tx) = dispatcher {
                            tx.send(AppMsg::PlaybackProgress {
                                current_secs: offset_secs + played_secs,
                            });
                        }
                    }

                    thread::sleep(Duration::from_millis(100));
                }
            });

            *guard = Some(ActiveSession {
                hwo_raw,
                header,
                _pcm_bytes: pcm_bytes,
                cancel,
                handle: Some(handle),
            });

            Ok(())
        }

        fn pause(&self) -> Result<(), String> {
            let guard = self
                .active
                .lock()
                .map_err(|_| "audio lock poisoned".to_string())?;
            if let Some(ref session) = *guard {
                let res = unsafe { waveOutPause(session.hwo_raw as HwaveOut) };
                if res != MMSYSERR_NOERROR {
                    return Err(format!("一時停止に失敗しました (code: {res})"));
                }
            }
            Ok(())
        }

        fn resume(&self) -> Result<(), String> {
            let guard = self
                .active
                .lock()
                .map_err(|_| "audio lock poisoned".to_string())?;
            if let Some(ref session) = *guard {
                let res = unsafe { waveOutRestart(session.hwo_raw as HwaveOut) };
                if res != MMSYSERR_NOERROR {
                    return Err(format!("再生再開に失敗しました (code: {res})"));
                }
            }
            Ok(())
        }

        fn stop(&self) -> Result<(), String> {
            let mut guard = self
                .active
                .lock()
                .map_err(|_| "audio lock poisoned".to_string())?;
            Self::stop_locked(&mut guard);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_matches_24khz_16bit_mono_pcm() {
        let pcm = vec![0x01u8, 0x02, 0x03, 0x04];
        let wav = pcm_to_wav_bytes(&pcm);
        assert_eq!(wav.len(), 48);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 40);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 24000);
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 4);
        assert_eq!(&wav[44..48], &[0x01, 0x02, 0x03, 0x04]);

        let decoded = wav_to_i16_samples(&wav);
        assert_eq!(decoded, vec![0x0201, 0x0403]);
    }

    #[test]
    fn sparkline_renders_expected_length_and_playhead() {
        let samples: Vec<i16> = (0..2400)
            .map(|i| (((i as f64) * 0.1).sin() * 16000.0) as i16)
            .collect();
        let line = compute_waveform_sparkline(&samples, 32, Some(0.5));
        assert_eq!(line.chars().count(), 32);
        assert!(line.contains('│'));
    }

    #[test]
    fn wsola_time_stretch_preserves_bounds_and_adjusts_duration() {
        let samples: Vec<i16> = (0..12000)
            .map(|i| (((i as f64) * 0.08).sin() * 12000.0) as i16)
            .collect();

        let identity = time_stretch_wsola(&samples, 1.0);
        assert_eq!(identity, samples);

        let fast = time_stretch_wsola(&samples, 2.0);
        assert!(fast.len() > 4500 && fast.len() < 7500);

        let slow = time_stretch_wsola(&samples, 0.5);
        assert!(slow.len() > 21000 && slow.len() < 27000);
    }
}
