//! Voice dictation runtime manager & preview-then-insert TinyASR pipeline.

use crate::session::SessionManager;
use crate::voice::audio;
use crate::voice::hotkey::{spawn_ptt_hotkey, PttEvent, PttHotkeyHandle};
use crate::voice::inject::{
    format_tinyasr_words, inject_text, release_combo_modifiers, replay_key_tap, send_menu_mask_key,
};
use crate::voice::models::{
    delete_models, dir_size_bytes, download_pack, is_pack_downloaded, load_models_blocking,
    validate_model_pack, LoadedVoiceModels, ModelDownloadStatus, ModelProgress,
};
use parking_lot::RwLock;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_DICTATION_SECS: u64 = 120;
const OVERLAY_DELAY_MS: u64 = 180;
const OVERLAY_THROTTLE_MS: u64 = 80;
const OVERLAY_PREVIEW_MAX_CHARS: usize = 220;
const DEVICES_CACHE_TTL_SECS: u64 = 10;

fn compute_rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mean_sq = samples.iter().map(|&s| s * s).sum::<f32>() / samples.len() as f32;
    // Map typical speech RMS (~0.01..0.18) smoothly into 0.0..1.0.
    ((mean_sq.sqrt() - 0.006).max(0.0) / 0.14).clamp(0.0, 1.0)
}

fn split_preview_tail(committed: &str, open: &str) -> (String, String) {
    let c_trim = committed.trim();
    let o_trim = open.trim();
    let c_len = c_trim.chars().count();
    let o_len = o_trim.chars().count();
    let total = c_len + o_len + usize::from(!c_trim.is_empty() && !o_trim.is_empty());
    if total <= OVERLAY_PREVIEW_MAX_CHARS {
        return (c_trim.to_string(), o_trim.to_string());
    }
    if o_len >= OVERLAY_PREVIEW_MAX_CHARS {
        let tail: String = o_trim
            .chars()
            .rev()
            .take(OVERLAY_PREVIEW_MAX_CHARS)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return (String::new(), tail);
    }
    let keep_c = OVERLAY_PREVIEW_MAX_CHARS.saturating_sub(o_len + 1);
    let c_tail: String = c_trim
        .chars()
        .rev()
        .take(keep_c)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    (c_tail, o_trim.to_string())
}

/// Resolves the allowed TinyASR language subset from a user setting string
/// (comma-separated codes like `"ru,en"`, `"ru"`, or `"auto"`), preserving the
/// user's requested priority order. Falls back to all languages in the loaded
/// pack when set to `"auto"` or when no requested code exists in the pack.
pub fn resolve_session_langs<'a>(setting: &str, pack_langs: &[&'a str]) -> Vec<&'a str> {
    let trimmed = setting.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed == "auto" {
        return pack_langs.to_vec();
    }

    let mut filtered: Vec<&'a str> = Vec::new();
    for wanted in trimmed
        .split([',', '+', ' ', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(&pack_lang) = pack_langs.iter().find(|l| l.eq_ignore_ascii_case(wanted)) {
            if !filtered.contains(&pack_lang) {
                filtered.push(pack_lang);
            }
        }
    }

    if filtered.is_empty() {
        pack_langs.to_vec()
    } else {
        filtered
    }
}

/// Identifies the single best spoken language from `allowed` using `TinyLID`
/// (with Silero VAD speech filtering and sister-language probability folding,
/// e.g. folding `uk` probability into `ru` when `uk` is excluded).
fn detect_spoken_lang<'a>(
    lid: &tinyasr::lid::Model,
    audio: &[f32],
    allowed: &[&'a str],
) -> Option<(&'a str, f32)> {
    const MIN_SPEECH_SAMPLES: usize = 4_000; // 250 ms @ 16 kHz
    if allowed.is_empty() || audio.len() < MIN_SPEECH_SAMPLES {
        return None;
    }
    let speech_buf = lid.speech(audio);
    let target = match speech_buf.as_deref() {
        Some(s) if s.len() >= MIN_SPEECH_SAMPLES => s,
        Some(_) => return None,
        None => audio,
    };
    let probs = lid.predict_parallel(target, tinyasr::lid::Mode::Fast);
    let restricted = lid.restrict(&probs, allowed);
    for (code, prob) in lid.top(&restricted, allowed.len() + 2) {
        if prob <= 0.0 {
            continue;
        }
        if let Some(&matched) = allowed.iter().find(|l| l.eq_ignore_ascii_case(code)) {
            return Some((matched, prob));
        }
    }
    None
}

/// Runs a single-language full-context `Transcription` pass over the full
/// recorded utterance so multi-sentence dictation never flips languages mid-way.
fn transcribe_single_lang(models: &tinyasr::Models, audio: &[f32], lang: &str) -> String {
    let mut out = String::new();
    let tr = tinyasr::Transcription::new(models, audio, &[lang], tinyasr::DEFAULT_BEAM);
    for words in tr {
        let need_space = !out.is_empty() && !out.ends_with(' ');
        out.push_str(&format_tinyasr_words(&words, need_space));
    }
    out.trim().to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceStatusSnapshot {
    pub platform_supported: bool,
    pub enabled: bool,
    pub hotkey: Option<String>,
    pub hotkey_registered: bool,
    pub hotkey_error: Option<String>,
    pub language: String,
    pub model_pack: String,
    pub device: Option<String>,
    pub overlay_enabled: bool,
    pub devices: Vec<String>,
    pub model: ModelProgress,
    pub is_listening: bool,
    pub last_transcript: String,
}

pub struct VoiceManager {
    session_manager: Arc<SessionManager>,
    models_dir: PathBuf,
    progress: Arc<RwLock<ModelProgress>>,
    loaded: Arc<RwLock<Option<Arc<LoadedVoiceModels>>>>,
    is_listening: Arc<AtomicBool>,
    last_transcript: Arc<RwLock<String>>,
    last_detected_lang: Arc<RwLock<Option<String>>>,
    hotkey_handle: Arc<PttHotkeyHandle>,
    download_in_flight: Arc<AtomicBool>,
    devices_cache: Arc<RwLock<(Option<Instant>, Vec<String>)>>,
}

impl VoiceManager {
    pub fn new(session_manager: Arc<SessionManager>) -> Arc<Self> {
        let models_dir = session_manager.paths().voice_models_dir();
        let settings = session_manager.get_settings();
        let pack = validate_model_pack(&settings.voice_model_pack)
            .unwrap_or_else(|_| "en-ru-uk".to_string());

        let mut initial_progress = ModelProgress::initial(&pack);
        if is_pack_downloaded(&models_dir, &pack) {
            initial_progress.size_bytes = dir_size_bytes(&models_dir);
            initial_progress.percent = 100;
        }

        let progress = Arc::new(RwLock::new(initial_progress));
        let loaded = Arc::new(RwLock::new(None));
        let is_listening = Arc::new(AtomicBool::new(false));
        let last_transcript = Arc::new(RwLock::new(String::new()));
        let last_detected_lang = Arc::new(RwLock::new(None));
        let download_in_flight = Arc::new(AtomicBool::new(false));

        let (ptt_tx, ptt_rx) = sync_channel::<PttEvent>(16);
        let initial_hotkey = if settings.voice_enabled {
            settings.voice_hotkey.as_deref()
        } else {
            None
        };
        let hotkey_handle = spawn_ptt_hotkey(initial_hotkey, ptt_tx);

        let mgr = Arc::new(Self {
            session_manager,
            models_dir,
            progress,
            loaded,
            is_listening,
            last_transcript,
            last_detected_lang,
            hotkey_handle,
            download_in_flight,
            devices_cache: Arc::new(RwLock::new((None, Vec::new()))),
        });

        Self::spawn_ptt_worker(mgr.clone(), ptt_rx);
        mgr
    }

    pub fn startup_init(self: &Arc<Self>) {
        let settings = self.session_manager.get_settings();
        if settings.voice_enabled {
            self.ensure_model_ready_async();
        }
    }

    fn cached_devices(&self) -> Vec<String> {
        let should_refresh = {
            let guard = self.devices_cache.read();
            match guard.0 {
                Some(ts) => ts.elapsed() >= Duration::from_secs(DEVICES_CACHE_TTL_SECS),
                None => true,
            }
        };
        if should_refresh {
            let list = audio::list_input_devices();
            let mut guard = self.devices_cache.write();
            *guard = (Some(Instant::now()), list.clone());
            return list;
        }
        self.devices_cache.read().1.clone()
    }

    pub fn status(&self) -> VoiceStatusSnapshot {
        let settings = self.session_manager.get_settings();
        let (hotkey_registered, hotkey_error) = self.hotkey_handle.status();
        VoiceStatusSnapshot {
            platform_supported: cfg!(windows),
            enabled: settings.voice_enabled,
            hotkey: settings.voice_hotkey,
            hotkey_registered,
            hotkey_error,
            language: settings.voice_language,
            model_pack: settings.voice_model_pack,
            device: settings.voice_device,
            overlay_enabled: settings.voice_overlay_enabled,
            devices: self.cached_devices(),
            model: self.progress.read().clone(),
            is_listening: self.is_listening.load(Ordering::Relaxed),
            last_transcript: self.last_transcript.read().clone(),
        }
    }

    pub fn refresh_hotkey(&self) {
        let settings = self.session_manager.get_settings();
        if settings.voice_enabled {
            self.hotkey_handle
                .update_spec(settings.voice_hotkey.as_deref());
        } else {
            self.hotkey_handle.update_spec(None);
        }
    }

    pub fn ensure_model_ready_async(self: &Arc<Self>) {
        if self.download_in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = self.clone();
        let pack = self.session_manager.get_settings().voice_model_pack;
        let models_dir = self.models_dir.clone();

        tokio::spawn(async move {
            let res = async {
                let valid_pack = validate_model_pack(&pack)?;
                if let Some(existing) = this.loaded.read().clone() {
                    if existing.pack == valid_pack {
                        let mut p = this.progress.write();
                        p.status = ModelDownloadStatus::Ready;
                        p.model_pack = valid_pack;
                        p.percent = 100;
                        p.size_bytes = dir_size_bytes(&models_dir);
                        p.error = None;
                        return Ok(());
                    }
                }

                if !is_pack_downloaded(&models_dir, &valid_pack) {
                    download_pack(
                        models_dir.clone(),
                        valid_pack.clone(),
                        this.progress.clone(),
                    )
                    .await?;
                }

                {
                    let mut p = this.progress.write();
                    p.status = ModelDownloadStatus::Loading;
                    p.current_file = None;
                    p.percent = 100;
                }

                let dir_clone = models_dir.clone();
                let pack_clone = valid_pack.clone();
                let loaded_models = tokio::task::spawn_blocking(move || {
                    load_models_blocking(&dir_clone, &pack_clone)
                })
                .await
                .map_err(|e| format!("Model load task failed: {e}"))??;

                *this.loaded.write() = Some(Arc::new(loaded_models));
                let mut p = this.progress.write();
                p.status = ModelDownloadStatus::Ready;
                p.model_pack = valid_pack;
                p.size_bytes = dir_size_bytes(&models_dir);
                p.percent = 100;
                p.error = None;
                Ok::<(), String>(())
            }
            .await;

            if let Err(err) = res {
                tracing::warn!("TinyASR model setup failed: {}", err);
                let mut p = this.progress.write();
                p.status = ModelDownloadStatus::Error;
                p.current_file = None;
                p.error = Some(err);
            }
            this.download_in_flight.store(false, Ordering::SeqCst);
        });
    }

    pub fn delete_cached_models(&self) -> Result<(), String> {
        *self.loaded.write() = None;
        delete_models(&self.models_dir)?;
        let pack = self.session_manager.get_settings().voice_model_pack;
        *self.progress.write() = ModelProgress::initial(&pack);
        Ok(())
    }

    pub fn shutdown(&self) {
        self.hotkey_handle.update_spec(None);
        self.is_listening.store(false, Ordering::Relaxed);
    }

    fn spawn_ptt_worker(mgr: Arc<Self>, rx: Receiver<PttEvent>) {
        let _ = std::thread::Builder::new()
            .name("veron-voice-worker".to_string())
            .spawn(move || {
                while let Ok(ev) = rx.recv() {
                    if ev != PttEvent::Pressed {
                        continue;
                    }
                    let settings = mgr.session_manager.get_settings();
                    if !settings.voice_enabled {
                        continue;
                    }
                    let Some(models) = mgr.loaded.read().clone() else {
                        tracing::warn!("Voice hotkey pressed but TinyASR model is not loaded yet");
                        continue;
                    };

                    mgr.run_dictation_session(&rx, models, &settings);
                }
            });
    }

    fn run_dictation_session(
        &self,
        ptt_rx: &Receiver<PttEvent>,
        models: Arc<LoadedVoiceModels>,
        settings: &crate::session::VeronSettings,
    ) {
        let (audio_tx, audio_rx) = sync_channel::<Vec<f32>>(128);
        let capture = match audio::start_capture(settings.voice_device.as_deref(), audio_tx) {
            Ok(cap) => cap,
            Err(err) => {
                tracing::warn!("Voice capture failed: {}", err);
                return;
            }
        };

        self.is_listening.store(true, Ordering::Relaxed);

        let started = Instant::now();
        let mut overlay_shown = false;
        let mut last_overlay_update = Instant::now() - Duration::from_millis(OVERLAY_THROTTLE_MS);
        let all_langs = models.asr.langs();
        let selected_langs = resolve_session_langs(&settings.voice_language, &all_langs);
        let start_lang = self
            .last_detected_lang
            .read()
            .as_deref()
            .and_then(|last| {
                selected_langs
                    .iter()
                    .copied()
                    .find(|l| l.eq_ignore_ascii_case(last))
            })
            .or_else(|| selected_langs.first().copied())
            .unwrap_or("")
            .to_string();

        let mut session = tinyasr::Session::new(
            &models.asr,
            &selected_langs,
            tinyasr::Options {
                start_lang,
                ..tinyasr::Options::default()
            },
        );

        let mut recorded_audio: Vec<f32> = Vec::with_capacity(16_000 * 10);
        let mut live_lang_locked = selected_langs.len() <= 1;
        let mut next_lid_check_samples: usize = 16_000;
        let mut committed_text = String::new();
        let mut open_partial = String::new();
        let mut menu_mask_alt = false;
        let mut overlay_dirty = false;
        let mut current_level = 0.0f32;

        let apply_events = |events: Vec<tinyasr::Event>,
                            committed: &mut String,
                            open_partial: &mut String,
                            dirty: &mut bool| {
            for ev in events {
                match ev {
                    tinyasr::Event::Commit(words) => {
                        let need_space = !committed.is_empty() && !committed.ends_with(' ');
                        let seg = format_tinyasr_words(&words, need_space);
                        committed.push_str(&seg);
                        open_partial.clear();
                        *dirty = true;
                    }
                    tinyasr::Event::Replace(words) => {
                        *committed = format_tinyasr_words(&words, false);
                        open_partial.clear();
                        *dirty = true;
                    }
                    tinyasr::Event::Partial { open, tail } => {
                        let mut combined = open;
                        combined.extend(tail);
                        let need_space = !committed.is_empty() && !committed.ends_with(' ');
                        *open_partial = format_tinyasr_words(&combined, need_space);
                        *dirty = true;
                    }
                    tinyasr::Event::Language(lang) => {
                        tracing::debug!("TinyASR detected language: {}", lang);
                    }
                    tinyasr::Event::Eou { .. } => {}
                }
            }
        };

        while started.elapsed() < Duration::from_secs(MAX_DICTATION_SECS) {
            match ptt_rx.try_recv() {
                Ok(PttEvent::Cancelled) => {
                    drop(capture);
                    if overlay_shown {
                        crate::control::overlay::clear_voice();
                    }
                    self.is_listening.store(false, Ordering::Relaxed);
                    return;
                }
                Ok(PttEvent::CancelledAndReplayTap(vk)) => {
                    drop(capture);
                    if overlay_shown {
                        crate::control::overlay::clear_voice();
                    }
                    self.is_listening.store(false, Ordering::Relaxed);
                    replay_key_tap(vk);
                    return;
                }
                Ok(PttEvent::Released { menu_mask_alt: m }) => {
                    menu_mask_alt = m;
                    break;
                }
                Ok(PttEvent::Pressed) | Err(_) => {}
            }

            if settings.voice_overlay_enabled
                && started.elapsed() >= Duration::from_millis(OVERLAY_DELAY_MS)
            {
                let should_show_now = !overlay_shown;
                let should_refresh = overlay_dirty
                    && last_overlay_update.elapsed() >= Duration::from_millis(OVERLAY_THROTTLE_MS);
                if should_show_now || should_refresh {
                    let (c_tail, o_tail) = split_preview_tail(&committed_text, &open_partial);
                    crate::control::overlay::pulse_voice_preview(
                        15_000,
                        &c_tail,
                        &o_tail,
                        Some(current_level),
                    );
                    overlay_shown = true;
                    overlay_dirty = false;
                    last_overlay_update = Instant::now();
                }
            }

            match audio_rx.recv_timeout(Duration::from_millis(40)) {
                Ok(chunk) => {
                    current_level = compute_rms_level(&chunk);
                    if overlay_shown {
                        crate::control::overlay::set_voice_level(current_level);
                    }
                    recorded_audio.extend_from_slice(&chunk);

                    // Once ~1.0s of audio is captured in multi-lang mode (re-checked at
                    // most once per second until confident), let TinyLID lock the live
                    // preview session to the actual spoken language so preview text
                    // never flickers between languages.
                    if !live_lang_locked && recorded_audio.len() >= next_lid_check_samples {
                        next_lid_check_samples = recorded_audio.len() + 16_000;
                        if let Some(ref lid) = models.lid {
                            if let Some((lang, prob)) =
                                detect_spoken_lang(lid, &recorded_audio, &selected_langs)
                            {
                                if prob >= 0.72 {
                                    live_lang_locked = true;
                                    if !session.lang().eq_ignore_ascii_case(lang) {
                                        tracing::debug!(
                                            "TinyLID locked live preview to '{}' (p={:.2})",
                                            lang,
                                            prob
                                        );
                                        session = tinyasr::Session::new(
                                            &models.asr,
                                            &[lang],
                                            tinyasr::Options::default(),
                                        );
                                        committed_text.clear();
                                        open_partial.clear();
                                        let events = session.push(&recorded_audio);
                                        apply_events(
                                            events,
                                            &mut committed_text,
                                            &mut open_partial,
                                            &mut overlay_dirty,
                                        );
                                        continue;
                                    }
                                }
                            }
                        }
                    }

                    let events = session.push(&chunk);
                    apply_events(
                        events,
                        &mut committed_text,
                        &mut open_partial,
                        &mut overlay_dirty,
                    );
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }

        // Stop capturing microphone immediately on release.
        drop(capture);

        // Drain any remaining queued audio.
        while let Ok(chunk) = audio_rx.try_recv() {
            recorded_audio.extend_from_slice(&chunk);
            let events = session.push(&chunk);
            apply_events(
                events,
                &mut committed_text,
                &mut open_partial,
                &mut overlay_dirty,
            );
        }

        // In multi-language mode, identify the single spoken language over the
        // entire utterance via TinyLID (with VAD + sister-language folding) and
        // run a clean single-language full-context decode so sentences never mix
        // languages.
        let mut final_text = String::new();
        let mut detected_lang: Option<String> = None;
        if selected_langs.len() > 1 {
            if let Some(ref lid) = models.lid {
                if let Some((winner, prob)) =
                    detect_spoken_lang(lid, &recorded_audio, &selected_langs)
                {
                    tracing::info!(
                        "TinyLID selected '{}' (p={:.2}) from {:?} ({:.1}s audio)",
                        winner,
                        prob,
                        selected_langs,
                        recorded_audio.len() as f32 / 16_000.0
                    );
                    final_text = transcribe_single_lang(&models.asr, &recorded_audio, winner);
                    detected_lang = Some(winner.to_string());
                }
            }
        }

        if final_text.is_empty() {
            let final_events = session.finish();
            apply_events(
                final_events,
                &mut committed_text,
                &mut open_partial,
                &mut overlay_dirty,
            );
            final_text = format!("{committed_text}{open_partial}").trim().to_string();
            if detected_lang.is_none() {
                detected_lang = Some(session.lang().to_string());
            }
        }

        if let Some(lang) = detected_lang {
            *self.last_detected_lang.write() = Some(lang);
        }

        if overlay_shown {
            crate::control::overlay::clear_voice();
        }
        self.is_listening.store(false, Ordering::Relaxed);

        if menu_mask_alt {
            send_menu_mask_key();
        }

        if !final_text.is_empty() {
            let (req_ctrl, req_alt, req_shift, req_win) = self.hotkey_handle.current_modifiers();
            if req_ctrl || req_alt || req_shift || req_win {
                release_combo_modifiers(req_ctrl, req_alt, req_shift, req_win);
                std::thread::sleep(Duration::from_millis(20));
            }
            if let Err(e) = inject_text(&final_text) {
                tracing::warn!("Voice inject_text error: {}", e);
            }
            *self.last_transcript.write() = final_text;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_language_subsets_and_fallbacks() {
        let pack = ["en", "ru", "uk"];
        assert_eq!(resolve_session_langs("ru,en", &pack), vec!["ru", "en"]);
        assert_eq!(resolve_session_langs("RU, en", &pack), vec!["ru", "en"]);
        assert_eq!(resolve_session_langs("en,ru", &pack), vec!["en", "ru"]);
        assert_eq!(resolve_session_langs("ru", &pack), vec!["ru"]);
        assert_eq!(resolve_session_langs("auto", &pack), vec!["en", "ru", "uk"]);
        assert_eq!(resolve_session_langs("", &pack), vec!["en", "ru", "uk"]);
        assert_eq!(
            resolve_session_langs("ru,en", &["fr", "de"]),
            vec!["fr", "de"]
        );
    }

    #[test]
    fn splits_preview_tail_for_overlay() {
        assert_eq!(split_preview_tail("", "  "), (String::new(), String::new()));
        assert_eq!(
            split_preview_tail("hello ", "world"),
            ("hello".to_string(), "world".to_string())
        );

        let long = "a".repeat(300);
        let (c_tail, o_tail) = split_preview_tail(&long, "next");
        assert!(c_tail.chars().count() + o_tail.chars().count() < OVERLAY_PREVIEW_MAX_CHARS);
        assert_eq!(o_tail, "next");
        assert!(compute_rms_level(&[0.0; 16]) == 0.0);
        assert!(compute_rms_level(&[0.2; 16]) > 0.8);
    }
}
