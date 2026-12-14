//! The layout of the `.veron` directory.
//!
//! The layout was derived in four places, and the places disagreed: the
//! browser profile of a machine had two names, the tasks looked for their
//! script in a directory of their own, and the tests pointed the state at a
//! directory through a backdoor. One owner for the layout means one answer
//! to the question "where does this file live".

use std::path::PathBuf;

/// The files and the directories of `.veron`.
#[derive(Clone, Debug)]
pub struct VeronPaths {
    root: PathBuf,
}

impl VeronPaths {
    /// The layout inside `root`.
    pub fn in_dir(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The layout of the `.veron` directory of the current working directory.
    pub fn from_cwd() -> Self {
        let root = std::env::current_dir()
            .map(|p| p.join(".veron"))
            .unwrap_or_else(|_| PathBuf::from(".veron"));
        Self::in_dir(root)
    }

    /// The captures of the screen.
    pub fn captures(&self) -> PathBuf {
        self.root.join("captures")
    }

    /// The downloads of the built-in browser.
    pub fn downloads(&self) -> PathBuf {
        self.root.join("downloads")
    }

    /// Cached Linux `veron-bridge` / `veron-mind` binaries downloaded from GitHub Releases.
    pub fn bridge_cache(&self) -> PathBuf {
        self.root.join("cache").join("bridge")
    }

    /// The directory of the browser profiles.
    pub fn browser_profiles(&self) -> PathBuf {
        self.root.join("browser-profiles")
    }

    /// The profile of a machine.
    ///
    /// One profile per machine: the local machine included. The built-in
    /// browser and the external Chromium of the same machine share it.
    pub fn browser_profile(&self, server_id: Option<&str>) -> PathBuf {
        self.browser_profiles()
            .join(crate::browser::sanitize_profile_name(server_id))
    }

    /// The settings of the app.
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    /// The workspaces.
    pub fn workspaces_file(&self) -> PathBuf {
        self.root.join("workspaces.json")
    }

    /// The servers.
    pub fn servers_file(&self) -> PathBuf {
        self.root.join("servers.json")
    }

    /// The named configs registry.
    pub fn configs_file(&self) -> PathBuf {
        self.root.join("configs.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_lives_in_the_root() {
        let paths = VeronPaths::in_dir("/tmp/veron");

        assert_eq!(paths.captures(), PathBuf::from("/tmp/veron/captures"));
        assert_eq!(paths.downloads(), PathBuf::from("/tmp/veron/downloads"));
        assert_eq!(
            paths.bridge_cache(),
            PathBuf::from("/tmp/veron/cache/bridge")
        );
        assert_eq!(
            paths.settings_file(),
            PathBuf::from("/tmp/veron/settings.json")
        );
        assert_eq!(
            paths.workspaces_file(),
            PathBuf::from("/tmp/veron/workspaces.json")
        );
        assert_eq!(
            paths.servers_file(),
            PathBuf::from("/tmp/veron/servers.json")
        );
    }

    #[test]
    fn a_machine_has_one_profile() {
        let paths = VeronPaths::in_dir("/tmp/veron");

        // The local machine and a server that points at it are the same
        // machine: one profile.
        assert_eq!(
            paths.browser_profile(None),
            PathBuf::from("/tmp/veron/browser-profiles/local")
        );
        assert_eq!(
            paths.browser_profile(Some("srv-1")),
            PathBuf::from("/tmp/veron/browser-profiles/srv-1")
        );
        // A user supplied id cannot escape the directory.
        assert_eq!(
            paths.browser_profile(Some("../../etc")),
            PathBuf::from("/tmp/veron/browser-profiles/etc")
        );
    }
}
