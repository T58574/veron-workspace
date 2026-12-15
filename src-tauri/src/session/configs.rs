use super::manager::SessionManager;
use super::types::NamedConfig;

impl SessionManager {
    pub(crate) fn save_configs(&self) {
        let configs = self.configs.read().clone();
        if let Err(err) =
            super::storage::write_json_encrypted(&self.paths.configs_file(), &configs, &self.vault)
        {
            tracing::warn!("The named configs were not saved: {}", err);
        }
    }

    pub fn get_configs(&self) -> Vec<NamedConfig> {
        self.configs.read().clone()
    }

    pub fn get_config(&self, id: &str) -> Option<NamedConfig> {
        self.configs.read().iter().find(|c| c.id == id).cloned()
    }

    pub fn save_config(&self, mut config: NamedConfig) -> NamedConfig {
        if config.id.trim().is_empty() {
            config.id = uuid::Uuid::new_v4().to_string();
        }
        config.name = config.name.trim().to_string();
        config.path = config.path.trim().to_string();
        config.server_id = config
            .server_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        config.format = if config.format.trim().is_empty() {
            "auto".to_string()
        } else {
            config.format.trim().to_lowercase()
        };
        config.restart_service = config
            .restart_service
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        config.description = config
            .description
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let mut configs = self.configs.write();
        if let Some(idx) = configs.iter().position(|c| c.id == config.id) {
            configs[idx] = config.clone();
        } else {
            configs.push(config.clone());
        }
        drop(configs);
        self.save_configs();
        config
    }

    pub fn delete_config(&self, id: &str) -> bool {
        let mut configs = self.configs.write();
        let initial_len = configs.len();
        configs.retain(|c| c.id != id);
        let changed = configs.len() != initial_len;
        drop(configs);
        if changed {
            self.save_configs();
        }
        changed
    }
}
