use super::manager::{SessionManager, DEFAULT_FALLBACK_CWD};
use super::types::VeronSettings;

impl SessionManager {
    pub(crate) fn save_settings(&self) {
        let settings = self.settings.read().clone();
        if let Err(err) = super::storage::write_json_encrypted(
            &self.paths.settings_file(),
            &settings,
            &self.vault,
        ) {
            tracing::warn!("The settings were not saved: {}", err);
        }
    }

    pub fn get_settings(&self) -> VeronSettings {
        self.settings.read().clone()
    }

    pub fn get_default_cwd(&self) -> String {
        self.settings
            .read()
            .default_cwd
            .as_ref()
            .filter(|p| !p.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| {
                std::env::current_dir()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|_| DEFAULT_FALLBACK_CWD.to_string())
            })
    }

    pub fn update_settings(&self, new_settings: VeronSettings) -> VeronSettings {
        {
            let mut settings = self.settings.write();
            *settings = new_settings;
        }
        self.save_settings();

        if let Some(ref cwd) = self.settings.read().default_cwd {
            if !cwd.trim().is_empty() {
                let mut workspaces = self.workspaces.write();
                if let Some(ws) = workspaces.iter_mut().find(|w| w.id == "default") {
                    ws.path = cwd.trim().to_string();
                    drop(workspaces);
                    self.save_workspaces();
                }
            }
        }

        self.get_settings()
    }
}
