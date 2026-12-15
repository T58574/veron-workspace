use crate::server::AppState;
use crate::updater::UpdateStateSnapshot;
use axum::{extract::State, http::StatusCode, Json};

pub async fn get_updater_status(State(state): State<AppState>) -> Json<UpdateStateSnapshot> {
    Json(state.updater.snapshot())
}

pub async fn check_updates_handler(State(state): State<AppState>) -> Json<UpdateStateSnapshot> {
    Json(state.updater.check_for_updates().await)
}

pub async fn download_update_handler(
    State(state): State<AppState>,
) -> Result<Json<UpdateStateSnapshot>, (StatusCode, String)> {
    state
        .updater
        .start_download()
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

pub async fn apply_update_handler(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    // Save session snapshot right before restarting into the new version.
    if let Err(err) = state.manager.save_session_snapshot() {
        tracing::warn!("Snapshot save before update failed: {}", err);
    }

    state
        .updater
        .launch_verified_update()
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    let state_clone = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        state_clone.send_browser_event(crate::browser::BrowserEvent::ShutdownGui);
        let _ = state_clone.shutdown_tx.send(true);
    });

    Ok(Json(serde_json::json!({
        "restarting": true
    })))
}
