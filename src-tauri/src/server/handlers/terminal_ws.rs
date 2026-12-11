use crate::server::AppState;
use crate::session::SessionManager;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use futures::{sink::SinkExt, stream::StreamExt};
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::broadcast;
use tracing::info;

#[derive(Deserialize)]
#[serde(tag = "type")]
pub enum WsClientMessage {
    #[serde(rename = "input")]
    Input { data: String },
    #[serde(rename = "resize")]
    Resize { rows: u16, cols: u16 },
}

pub async fn ws_terminal_handler(
    ws: WebSocketUpgrade,
    Path(id): Path<String>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if let Some(origin) = headers.get("origin") {
        let lan_enabled = state
            .lan_enabled
            .load(std::sync::atomic::Ordering::Relaxed);
        if !crate::server::is_allowed_origin_with_lan(origin, lan_enabled) {
            tracing::warn!(
                "WebSocket connection rejected: disallowed origin {:?}",
                origin
            );
            return (StatusCode::FORBIDDEN, "Forbidden origin").into_response();
        }
    }

    let session = match state.manager.get_session(&id) {
        Some(s) => s,
        None => return (StatusCode::NOT_FOUND, "Session not found").into_response(),
    };

    ws.on_upgrade(move |socket| handle_terminal_socket(socket, session, state.manager))
}

pub async fn handle_terminal_socket(
    socket: WebSocket,
    session: Arc<crate::session::Session>,
    manager: Arc<SessionManager>,
) {
    let (mut ws_sender, mut ws_receiver) = socket.split();

    // 1. Subscribe to PTY output stream FIRST so no output is missed during handshake
    let mut pty_rx = session.output.subscribe();

    // 2. Capture initial scrollback history and its sequence boundary
    let (initial_hist, mut last_synced_seq) = session.output.snapshot();

    if !initial_hist.is_empty() {
        let _ = ws_sender.send(Message::Binary(initial_hist.into())).await;
    }

    let output = session.output.clone();
    let session_id = session.id.clone();
    let session_id_clone = session_id.clone();

    let last_pong = Arc::new(std::sync::atomic::AtomicU64::new(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    ));
    let last_pong_send = last_pong.clone();
    let last_pong_recv = last_pong.clone();

    // Task to forward PTY output -> WebSocket (with 25s heartbeat ping and Lagged recovery)
    let mut send_task = tokio::spawn(async move {
        let mut ping_interval = tokio::time::interval(tokio::time::Duration::from_secs(25));
        ping_interval.tick().await;

        loop {
            tokio::select! {
                res = pty_rx.recv() => {
                    match res {
                        Ok(chunk) => {
                            if chunk.seq <= last_synced_seq {
                                // Already captured in initial history snapshot
                                continue;
                            }
                            last_synced_seq = chunk.seq;
                            if ws_sender.send(Message::Binary(chunk.data.into())).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(missed)) => {
                            tracing::warn!("Terminal WS stream lagged by {} messages, recovering from history", missed);
                            let (payload, new_seq) = output.recovery();
                            last_synced_seq = new_seq;
                            if ws_sender.send(Message::Binary(payload.into())).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = ping_interval.tick() => {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    let last = last_pong_send.load(std::sync::atomic::Ordering::Relaxed);
                    if now.saturating_sub(last) > 60 {
                        tracing::warn!("WebSocket zombie detected (no pong in 60s), closing");
                        break;
                    }
                    if ws_sender.send(Message::Ping(axum::body::Bytes::new())).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    // Task to forward WebSocket messages -> PTY input / resize
    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = ws_receiver.next().await {
            match msg {
                Message::Pong(_) => {
                    last_pong_recv.store(
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs(),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                }
                Message::Text(text) => {
                    if let Ok(cmd) = serde_json::from_str::<WsClientMessage>(&text) {
                        match cmd {
                            WsClientMessage::Input { data } => {
                                let _ = manager.write_input(&session_id_clone, data.as_bytes());
                            }
                            WsClientMessage::Resize { rows, cols } => {
                                let _ = manager.resize_session(&session_id_clone, rows, cols);
                            }
                        }
                    } else {
                        let _ = manager.write_input(&session_id_clone, text.as_bytes());
                    }
                }
                Message::Binary(bin) => {
                    let _ = manager.write_input(&session_id_clone, &bin);
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });

    tokio::select! {
        _ = (&mut send_task) => recv_task.abort(),
        _ = (&mut recv_task) => send_task.abort(),
    };
    info!("WebSocket disconnected for session: {}", session_id);
}
