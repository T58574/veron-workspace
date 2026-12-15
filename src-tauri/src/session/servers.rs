use super::manager::SessionManager;
use super::types::RemoteServer;
use std::path::PathBuf;

pub fn get_veron_ssh_dir() -> PathBuf {
    let dir = if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let p = PathBuf::from(home).join(".veron");
        if std::fs::create_dir_all(&p).is_ok() {
            Some(p)
        } else {
            None
        }
    } else {
        None
    }
    .unwrap_or_else(|| PathBuf::from(".veron"));

    if let Err(e) = std::fs::create_dir_all(&dir) {
        tracing::warn!(path = %dir.display(), error = %e, "Failed to create SSH key directory");
    }
    // This directory holds the Veron SSH private key. Restrict it to the
    // owner on both Unix (0o700) and Windows (owner-only NTFS DACL).
    if let Err(e) = crate::win_platform::restrict_path_to_current_user(&dir) {
        tracing::warn!(
            path = %dir.display(),
            error = %e,
            "Failed to restrict SSH key directory permissions"
        );
    }
    dir
}

pub fn ensure_veron_ssh_key() -> Result<(PathBuf, String), String> {
    let key_dir = get_veron_ssh_dir();
    let private_key = key_dir.join("id_ed25519");
    let public_key = key_dir.join("id_ed25519.pub");

    if !private_key.exists() || !public_key.exists() {
        let ssh_keygen = if cfg!(target_os = "windows") {
            "ssh-keygen.exe"
        } else {
            "ssh-keygen"
        };
        let priv_str = private_key.to_string_lossy().to_string();
        let mut cmd = std::process::Command::new(ssh_keygen);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(crate::pty::CREATE_NO_WINDOW); // CREATE_NO_WINDOW
        }
        let status = cmd
            .args([
                "-t",
                "ed25519",
                "-N",
                "",
                "-f",
                &priv_str,
                "-C",
                "veron-workspace",
            ])
            .status()
            .map_err(|e| format!("Failed to run ssh-keygen: {}", e))?;
        if !status.success() {
            return Err("ssh-keygen exited with non-zero status".to_string());
        }
        let _ = crate::win_platform::restrict_path_to_current_user(&private_key);
    }

    let pub_content = std::fs::read_to_string(&public_key)
        .map_err(|e| format!("Failed to read public key: {}", e))?;

    Ok((private_key, pub_content.trim().to_string()))
}

/// Helper to normalize file paths so OpenSSH and shlex never mangle Windows backslashes
pub fn normalize_ssh_path(p: &std::path::Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

impl SessionManager {
    pub(crate) fn save_servers(&self) {
        let servers = self.servers.read().clone();
        if let Err(err) =
            super::storage::write_json_encrypted(&self.paths.servers_file(), &servers, &self.vault)
        {
            tracing::warn!("The servers were not saved: {}", err);
        }
    }

    pub fn get_servers(&self) -> Vec<RemoteServer> {
        self.servers.read().clone()
    }

    pub fn get_server(&self, id: &str) -> Option<RemoteServer> {
        self.servers.read().iter().find(|s| s.id == id).cloned()
    }

    pub fn save_server(&self, mut server: RemoteServer) -> RemoteServer {
        if server.id.trim().is_empty() {
            server.id = uuid::Uuid::new_v4().to_string();
        }
        if let Some(ref mut k) = server.key_path {
            let normalized = k.trim().replace('\\', "/");
            *k = normalized;
        }
        let mut servers = self.servers.write();
        if let Some(idx) = servers.iter().position(|s| s.id == server.id) {
            servers[idx] = server.clone();
        } else {
            servers.push(server.clone());
        }
        drop(servers);
        self.save_servers();
        server
    }

    pub fn delete_server(&self, id: &str) -> bool {
        let mut servers = self.servers.write();
        let initial_len = servers.len();
        servers.retain(|s| s.id != id);
        let changed = servers.len() != initial_len;
        drop(servers);
        if changed {
            self.save_servers();
        }
        changed
    }

    #[cfg(test)]
    pub fn build_ssh_command(&self, server: &RemoteServer, custom_cmd: Option<&str>) -> String {
        self.build_ssh_command_with_context(server, custom_cmd, None, None)
    }

    #[cfg(test)]
    pub fn build_ssh_command_with_context(
        &self,
        server: &RemoteServer,
        custom_cmd: Option<&str>,
        local_port: Option<u16>,
        auth_token: Option<&str>,
    ) -> String {
        let remote_reverse_port = if server.reverse_tunnel {
            Some(server.reverse_port.unwrap_or(crate::server::DEFAULT_PORT))
        } else {
            None
        };
        self.build_ssh_command_for_session(
            server,
            custom_cmd,
            local_port,
            auth_token,
            remote_reverse_port,
        )
    }

    pub fn build_ssh_command_for_session(
        &self,
        server: &RemoteServer,
        custom_cmd: Option<&str>,
        local_port: Option<u16>,
        auth_token: Option<&str>,
        remote_reverse_port: Option<u16>,
    ) -> String {
        // Reverse Tunnel: forward remote reverse_port (default 4567) to local Veron port (default 4567 or local_port)
        // Explicitly bind to remote 127.0.0.1 loopback to prevent exposure if GatewayPorts is enabled
        let default_r_port = server.reverse_port.unwrap_or(crate::server::DEFAULT_PORT);
        let l_port = local_port.unwrap_or(crate::server::DEFAULT_PORT);

        // Every flag has to precede the destination host: OpenSSH's getopt on
        // Windows does not permute arguments, so a trailing flag would be run
        // as the remote command instead.
        let mut forwards: Vec<String> = Vec::new();
        if let Some(r_port) = remote_reverse_port {
            forwards.push("-R".to_string());
            forwards.push(format!("127.0.0.1:{}:127.0.0.1:{}", r_port, l_port));
        }
        // Forward additional web ports (e.g. 3000, 8080) from remote to local
        for port in &server.forward_ports {
            forwards.push("-L".to_string());
            forwards.push(format!("{}:127.0.0.1:{}", port, port));
        }

        let options = crate::ssh::SshOptions {
            extra_args: forwards,
            ..crate::ssh::SshOptions::session()
        };

        let mut args: Vec<String> = vec![crate::ssh::ssh_binary().to_string()];
        for arg in options.connection_args(server) {
            args.push(crate::ssh::shell_quote(&arg));
        }

        args.push(crate::ssh::SshOptions::target(server));

        let mut remote_cmd = match remote_reverse_port {
            Some(r_port) => format!("export VERON_PORT={};", r_port),
            None => format!(
                "export VERON_PORT=$(cat ~/.veron/tunnel_port 2>/dev/null || echo {});",
                default_r_port
            ),
        };
        if let Some(tok) = auth_token {
            if !tok.trim().is_empty() {
                // The token is a credential: quote it so a stray quote or
                // `$` in it cannot break out of the remote shell command.
                remote_cmd.push_str(&format!(
                    " export VERON_TOKEN={}; mkdir -p ~/.veron && (umask 077 && printf '%s' \"$VERON_TOKEN\" > ~/.veron/token);",
                    crate::ssh::shell_escape(tok.trim())
                ));
            }
        }

        if let Some(dir) = &server.default_cwd {
            if !dir.trim().is_empty() {
                // Quote the directory: it reaches a remote shell, so an
                // unquoted value would allow command injection and would
                // break on paths containing spaces.
                remote_cmd.push_str(&format!(" cd {} &&", crate::ssh::shell_escape(dir.trim())));
            }
        }

        if let Some(cmd) = custom_cmd.or(server.init_cmd.as_deref()) {
            if !cmd.trim().is_empty() {
                remote_cmd.push_str(&format!(" {}", cmd.trim()));
            } else {
                remote_cmd.push_str(" exec bash -l");
            }
        } else {
            remote_cmd.push_str(" exec bash -l");
        }

        args.push(format!("'{}'", remote_cmd.replace('\'', "'\\''")));
        args.join(" ")
    }
}
