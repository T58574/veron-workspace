use crate::server::{AppState, VeronError};
use crate::voice::models::validate_model_pack;
use crate::voice::VoiceStatusSnapshot;
use axum::{extract::State, Json};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct UpdateVoiceSettingsPayload {
    pub enabled: Option<bool>,
    pub hotkey: Option<String>,
    pub language: Option<String>,
    pub model_pack: Option<String>,
    pub device: Option<String>,
    pub overlay_enabled: Option<bool>,
}

/// GET /api/voice/status
pub async fn get_voice_status_handler(State(state): State<AppState>) -> Json<VoiceStatusSnapshot> {
    Json(state.voice.status())
}

/// POST /api/voice/settings
pub async fn update_voice_settings_handler(
    State(state): State<AppState>,
    Json(payload): Json<UpdateVoiceSettingsPayload>,
) -> Result<Json<VoiceStatusSnapshot>, VeronError> {
    let mut settings = state.manager.get_settings();
    let mut should_ensure_model = false;

    if let Some(enabled) = payload.enabled {
        settings.voice_enabled = enabled;
        if enabled {
            should_ensure_model = true;
        }
    }
    if let Some(hotkey) = payload.hotkey {
        let trimmed = hotkey.trim().to_string();
        settings.voice_hotkey = if trimmed.is_empty() {
            None
        } else {
            crate::voice::hotkey::parse_ptt_hotkey(&trimmed).map_err(VeronError::bad_request)?;
            Some(trimmed)
        };
    }
    if let Some(lang) = payload.language {
        let trimmed = lang.trim().to_ascii_lowercase();
        if !trimmed.is_empty() {
            settings.voice_language = trimmed;
        }
    }
    if let Some(pack) = payload.model_pack {
        let valid = validate_model_pack(&pack).map_err(VeronError::bad_request)?;
        if valid != settings.voice_model_pack {
            settings.voice_model_pack = valid;
            if settings.voice_enabled {
                should_ensure_model = true;
            }
        }
    }
    if let Some(device) = payload.device {
        let trimmed = device.trim().to_string();
        settings.voice_device = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(overlay) = payload.overlay_enabled {
        settings.voice_overlay_enabled = overlay;
    }

    state.manager.update_settings(settings);
    state.voice.refresh_hotkey();
    if should_ensure_model {
        state.voice.ensure_model_ready_async();
    }

    Ok(Json(state.voice.status()))
}

/// POST /api/voice/model/download
pub async fn download_voice_model_handler(
    State(state): State<AppState>,
) -> Json<VoiceStatusSnapshot> {
    state.voice.ensure_model_ready_async();
    Json(state.voice.status())
}

/// DELETE /api/voice/model
pub async fn delete_voice_model_handler(
    State(state): State<AppState>,
) -> Result<Json<VoiceStatusSnapshot>, VeronError> {
    state
        .voice
        .delete_cached_models()
        .map_err(VeronError::internal)?;
    Ok(Json(state.voice.status()))
}
