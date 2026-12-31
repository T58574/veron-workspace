//! Voice dictation runtime manager & live streaming TinyASR pipeline.

use crate::session::SessionManager;
use crate::voice::audio;
use crate::voice::hotkey::{spawn_ptt_hotkey, PttEvent, PttHotkeyHandle};
use crate::voice::inject::{
    compute_streaming_diff, format_tinyasr_words, inject_diff, release_combo_modifiers,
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
const LID_BUFFER_SAMPLES: usize = 12_800; // 0.8s @ 16 kHz
const PARTIAL_THROTTLE_MS: u64 = 80;
const DEVICES_CACHE_TTL_SECS: u64 = 10;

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
                    download_pack(models_dir.clone(), valid_pack.clone(), this.progress.clone())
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

        let (req_ctrl, req_alt, req_shift, req_win) = self.hotkey_handle.current_modifiers();
        if req_ctrl || req_alt || req_shift || req_win {
            release_combo_modifiers(req_ctrl, req_alt, req_shift, req_win);
        }

        self.is_listening.store(true, Ordering::Relaxed);
        if settings.voice_overlay_enabled {
            crate::control::overlay::pulse_voice(15_000, Some("Listening..."));
        }

        let started = Instant::now();
        let mut last_partial_inject = Instant::now() - Duration::from_millis(PARTIAL_THROTTLE_MS);
        let requested_lang = settings.voice_language.trim().to_ascii_lowercase();
        let auto_lang = requested_lang.is_empty() || requested_lang == "auto";

        let mut lid_buf: Vec<f32> = Vec::new();
        let mut session: Option<tinyasr::Session<'_>> = None;
        if !auto_lang {
            match tinyasr::Session::new(&models.asr, &requested_lang, tinyasr::Options::default()) {
                Ok(s) => session = Some(s),
                Err(e) => tracing::warn!(
                    "Failed to start TinyASR session for '{}': {}",
                    requested_lang,
                    e
                ),
            }
        }

        let mut committed_text = String::new();
        let mut open_emitted = String::new();
        let mut pending_partial: Option<String> = None;

        let flush_partial = |next: &str,
                             open_emitted: &mut String,
                             last_inject: &mut Instant| {
            let (bs, add) = compute_streaming_diff(open_emitted, next);
            if bs > 0 || !add.is_empty() {
                if let Err(e) = inject_diff(bs, &add) {
                    tracing::warn!("Voice inject_diff (partial) error: {}", e);
                }
                *open_emitted = next.to_string();
                *last_inject = Instant::now();
                if settings.voice_overlay_enabled {
                    let preview: String = open_emitted
                        .chars()
                        .rev()
                        .take(28)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    crate::control::overlay::pulse_voice(
                        10_000,
                        Some(if preview.trim().is_empty() {
                            "Listening..."
                        } else {
                            preview.trim()
                        }),
                    );
                }
            }
        };

        let apply_events = |events: Vec<tinyasr::Event>,
                            committed: &mut String,
                            open_emitted: &mut String,
                            pending: &mut Option<String>,
                            force_partial: bool,
                            last_inject: &mut Instant| {
            for ev in events {
                match ev {
                    tinyasr::Event::Commit(words) => {
                        *pending = None;
                        let need_space = !committed.is_empty() && !committed.ends_with(' ');
                        let seg = format_tinyasr_words(&words, need_space);
                        let (bs, add) = compute_streaming_diff(open_emitted, &seg);
                        if let Err(e) = inject_diff(bs, &add) {
                            tracing::warn!("Voice inject_diff (commit) error: {}", e);
                        }
                        committed.push_str(&seg);
                        open_emitted.clear();
                    }
                    tinyasr::Event::Replace(words) => {
                        *pending = None;
                        let full = format_tinyasr_words(&words, false);
                        let current = format!("{committed}{open_emitted}");
                        let (bs, add) = compute_streaming_diff(&current, &full);
                        let _ = inject_diff(bs, &add);
                        *committed = full;
                        open_emitted.clear();
                    }
                    tinyasr::Event::Partial { open, tail } => {
                        let mut combined = open;
                        combined.extend(tail);
                        let need_space = !committed.is_empty() && !committed.ends_with(' ');
                        let next = format_tinyasr_words(&combined, need_space);
                        if !force_partial
                            && last_inject.elapsed() < Duration::from_millis(PARTIAL_THROTTLE_MS)
                        {
                            *pending = Some(next);
                            continue;
                        }
                        *pending = None;
                        flush_partial(&next, open_emitted, last_inject);
                    }
                    tinyasr::Event::Eou { .. } => {}
                }
            }
        };

        let mut stopped = false;
        while !stopped && started.elapsed() < Duration::from_secs(MAX_DICTATION_SECS) {
            if let Ok(PttEvent::Released) = ptt_rx.try_recv() {
                stopped = true;
                break;
            }
            if pending_partial.is_some()
                && last_partial_inject.elapsed() >= Duration::from_millis(PARTIAL_THROTTLE_MS)
            {
                if let Some(next) = pending_partial.take() {
                    flush_partial(&next, &mut open_emitted, &mut last_partial_inject);
                }
            }
            match audio_rx.recv_timeout(Duration::from_millis(40)) {
                Ok(chunk) => {
                    if let Some(ref mut s) = session {
                        let events = s.push(&chunk);
                        apply_events(
                            events,
                            &mut committed_text,
                            &mut open_emitted,
                            &mut pending_partial,
                            false,
                            &mut last_partial_inject,
                        );
                    } else if auto_lang {
                        lid_buf.extend_from_slice(&chunk);
                        if lid_buf.len() >= LID_BUFFER_SAMPLES {
                            let lang = detect_lang(&models, &lid_buf);
                            if let Ok(mut s) =
                                tinyasr::Session::new(&models.asr, &lang, tinyasr::Options::default())
                            {
                                let events = s.push(&lid_buf);
                                apply_events(
                                    events,
                                    &mut committed_text,
                                    &mut open_emitted,
                                    &mut pending_partial,
                                    true,
                                    &mut last_partial_inject,
                                );
                                session = Some(s);
                            }
                            lid_buf.clear();
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }

        // Stop capturing microphone immediately on release.
        drop(capture);

        // Drain any remaining queued audio.
        while let Ok(chunk) = audio_rx.try_recv() {
            if let Some(ref mut s) = session {
                let events = s.push(&chunk);
                apply_events(
                    events,
                    &mut committed_text,
                    &mut open_emitted,
                    &mut pending_partial,
                    true,
                    &mut last_partial_inject,
                );
            } else if auto_lang {
                lid_buf.extend_from_slice(&chunk);
            }
        }

        // Handle short utterances that released before LID threshold.
        if session.is_none() && auto_lang && !lid_buf.is_empty() {
            let lang = detect_lang(&models, &lid_buf);
            if let Ok(mut s) = tinyasr::Session::new(&models.asr, &lang, tinyasr::Options::default())
            {
                let events = s.push(&lid_buf);
                apply_events(
                    events,
                    &mut committed_text,
                    &mut open_emitted,
                    &mut pending_partial,
                    true,
                    &mut last_partial_inject,
                );
                session = Some(s);
            }
        }

        if let Some(mut s) = session {
            let final_events = s.finish();
            apply_events(
                final_events,
                &mut committed_text,
                &mut open_emitted,
                &mut pending_partial,
                true,
                &mut last_partial_inject,
            );
        }

        if !committed_text.trim().is_empty() {
            *self.last_transcript.write() = committed_text.trim().to_string();
        }
        self.is_listening.store(false, Ordering::Relaxed);
        if settings.voice_overlay_enabled {
            crate::control::overlay::clear_voice();
        }
    }
}

fn detect_lang(models: &LoadedVoiceModels, audio: &[f32]) -> String {
    let langs = models.asr.langs();
    if let Some(ref lid) = models.lid {
        if let Some((detected, _prob)) = lid.detect(audio, &langs) {
            return detected;
        }
    }
    if langs.contains(&"ru") {
        "ru".to_string()
    } else {
        langs.first().copied().unwrap_or("en").to_string()
    }
}
