use super::manager::SessionManager;
use super::types::{default_owner_id, ActiveState, Workspace};
use std::sync::atomic::Ordering;
use uuid::Uuid;

impl SessionManager {
    pub(crate) fn save_workspaces(&self) {
        let workspaces = self.workspaces.read().clone();
        if let Err(err) = super::storage::write_json_encrypted(
            &self.paths.workspaces_file(),
            &workspaces,
            &self.vault,
        ) {
            tracing::warn!("The workspaces were not saved: {}", err);
        }
    }

    pub fn get_active_state(&self) -> ActiveState {
        self.active_state.read().clone()
    }

    pub fn set_active_state(&self, workspace_id: Option<String>, session_id: Option<String>) {
        let mut state = self.active_state.write();

        if let Some(ws) = workspace_id {
            // Switching workspaces invalidates the previous active session:
            // it belongs to a different workspace and must not leak into the
            // new one.
            if state.workspace_id.as_deref() != Some(ws.as_str()) {
                state.session_id = None;
            }
            state.workspace_id = Some(ws);
        }

        match session_id {
            // Explicitly provided: an empty string clears the selection.
            Some(sid) if sid.trim().is_empty() => state.session_id = None,
            Some(sid) => state.session_id = Some(sid),
            // Not provided: keep the current session.
            None => {}
        }
    }

    pub fn list_workspaces(&self) -> Vec<Workspace> {
        self.workspaces.read().clone()
    }

    pub fn get_workspace(&self, id: &str) -> Option<Workspace> {
        self.workspaces.read().iter().find(|w| w.id == id).cloned()
    }

    pub fn get_workspace_session_pids(&self, workspace_id: &str) -> Vec<u32> {
        let sessions = self.sessions.read();
        sessions
            .values()
            .filter(|s| s.workspace_id == workspace_id)
            .filter_map(|s| {
                let pty = s.pty.lock();
                if pty.running.load(Ordering::Relaxed) {
                    pty.process_id()
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn add_workspace(
        &self,
        name: String,
        path: Option<String>,
        kind: Option<String>,
        branch: Option<String>,
        owner_id: Option<String>,
    ) -> Workspace {
        let ws_path = path.unwrap_or_else(|| self.get_default_cwd());
        let ws = Workspace {
            id: Uuid::new_v4().to_string(),
            name,
            path: ws_path,
            kind: kind.or(Some("terminal".to_string())),
            branch,
            owner_id: owner_id.unwrap_or_else(default_owner_id),
        };
        self.workspaces.write().push(ws.clone());
        self.save_workspaces();
        self.set_active_state(Some(ws.id.clone()), None);
        ws
    }

    pub fn remove_workspace(&self, id: &str) -> bool {
        let session_ids: Vec<String> = {
            let sessions = self.sessions.read();
            sessions
                .values()
                .filter(|s| s.workspace_id == id)
                .map(|s| s.id.clone())
                .collect()
        };

        for sid in session_ids {
            self.close_session(&sid);
        }

        let mut workspaces = self.workspaces.write();
        let initial_len = workspaces.len();
        workspaces.retain(|w| w.id != id);

        if workspaces.is_empty() {
            let default_ws = Workspace {
                id: "default".to_string(),
                name: "default".to_string(),
                path: self.get_default_cwd(),
                kind: Some("terminal".to_string()),
                branch: None,
                owner_id: default_owner_id(),
            };
            workspaces.push(default_ws);
        }

        let changed = workspaces.len() != initial_len;
        let next_ws_id = workspaces
            .first()
            .map(|w| w.id.clone())
            .unwrap_or_else(|| "default".to_string());
        drop(workspaces);
        if changed {
            self.save_workspaces();
            let mut state = self.active_state.write();
            if state.workspace_id.as_deref() == Some(id) {
                state.workspace_id = Some(next_ws_id);
                state.session_id = None;
            }
        }
        changed
    }

    pub fn rename_workspace(&self, id: &str, new_name: &str) -> bool {
        let mut workspaces = self.workspaces.write();
        if let Some(ws) = workspaces.iter_mut().find(|w| w.id == id) {
            ws.name = new_name.trim().to_string();
            drop(workspaces);
            self.save_workspaces();
            true
        } else {
            false
        }
    }
}
