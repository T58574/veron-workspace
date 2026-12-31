//! Background SSH reverse-tunnel supervisor.
//!
//! Keeps `-R 127.0.0.1:<r_port>:127.0.0.1:<l_port>` alive automatically for every
//! saved server with `reverse_tunnel: true`, even when Veron starts silently in
//! the system tray or headless `--daemon` mode without an open SSH terminal tab.

use crate::session::{RemoteServer, SessionManager};
use crate::ssh::{ssh_binary, SshOptions};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct ReverseTunnelSupervisor {
    enabled: AtomicBool,
    shutdown: AtomicBool,
    active_pids: Mutex<HashMap<String, u32>>,
    notify: tokio::sync::Notify,
}

impl ReverseTunnelSupervisor {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            enabled: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            active_pids: Mutex::new(HashMap::new()),
            notify: tokio::sync::Notify::new(),
        })
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    pub fn active_count(&self) -> usize {
        self.active_pids.lock().len()
    }

    pub fn is_server_active(&self, server_id: &str) -> bool {
        self.active_pids.lock().contains_key(server_id)
    }

    pub fn set_enabled(&self, next: bool) -> bool {
        self.enabled.store(next, Ordering::SeqCst);
        if !next {
            let pids: Vec<u32> = self
                .active_pids
                .lock()
                .drain()
                .map(|(_, pid)| pid)
                .collect();
            for pid in pids {
                kill_pid(pid);
            }
        }
        self.notify.notify_waiters();
        next
    }

    pub fn toggle(&self) -> bool {
        let next = !self.is_enabled();
        self.set_enabled(next)
    }

    /// Build the SSH argument list for a background reverse tunnel with an explicit remote port.
    pub fn build_reverse_args_with_port(
        server: &RemoteServer,
        remote_port: u16,
        local_port: u16,
    ) -> Vec<String> {
        let opts = SshOptions {
            connect_timeout_secs: Some(15),
            batch_mode: true,
            server_alive_interval: Some(15),
            server_alive_count_max: Some(3),
            tcp_keep_alive: true,
            exit_on_forward_failure: true,
            extra_args: vec![
                "-N".to_string(),
                "-R".to_string(),
                format!("127.0.0.1:{}:127.0.0.1:{}", remote_port, local_port),
            ],
            ..Default::default()
        };
        opts.arg_vec(server)
    }

    /// Spawn the supervisor inside the current Tokio runtime.
    pub fn start(
        self: &Arc<Self>,
        manager: Arc<SessionManager>,
        local_port: u16,
        auth_token: Arc<String>,
    ) {
        let sup = Arc::clone(self);
        tokio::spawn(async move {
            let launched = Arc::new(Mutex::new(HashSet::<String>::new()));

            while !sup.shutdown.load(Ordering::Relaxed) {
                if !sup.is_enabled() {
                    sup.notify.notified().await;
                    continue;
                }
                let servers = manager.get_servers();
                for srv in servers {
                    if !srv.reverse_tunnel {
                        continue;
                    }
                    let should_spawn = {
                        let mut set = launched.lock();
                        if set.contains(&srv.id) {
                            false
                        } else {
                            set.insert(srv.id.clone());
                            true
                        }
                    };
                    if should_spawn {
                        let sup_c = Arc::clone(&sup);
                        let mgr_c = Arc::clone(&manager);
                        let tok_c = Arc::clone(&auth_token);
                        let launched_c = Arc::clone(&launched);
                        let server_id = srv.id.clone();

                        tokio::spawn(async move {
                            sup_c
                                .run_server_loop(mgr_c, server_id.clone(), local_port, tok_c)
                                .await;
                            launched_c.lock().remove(&server_id);
                        });
                    }
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(10)) => {}
                    _ = sup.notify.notified() => {}
                }
            }
        });
    }

    async fn run_server_loop(
        self: Arc<Self>,
        manager: Arc<SessionManager>,
        server_id: String,
        local_port: u16,
        auth_token: Arc<String>,
    ) {
        let mut backoff_secs = 5u64;

        while !self.shutdown.load(Ordering::Relaxed) && self.is_enabled() {
            let Some(server) = manager.get_server(&server_id) else {
                break;
            };
            if !server.reverse_tunnel {
                break;
            }

            let preferred_port = server.reverse_port.unwrap_or(crate::server::DEFAULT_PORT);
            let tok_opt = if auth_token.trim().is_empty() {
                None
            } else {
                Some(auth_token.trim().to_string())
            };
            let srv_clone = server.clone();
            let remote_port = tokio::task::spawn_blocking(move || {
                prepare_remote_tunnel(&srv_clone, tok_opt.as_deref(), preferred_port)
            })
            .await
            .unwrap_or(preferred_port);

            if self.shutdown.load(Ordering::Relaxed) || !self.is_enabled() {
                break;
            }

            let args = Self::build_reverse_args_with_port(&server, remote_port, local_port);
            let mut cmd = tokio::process::Command::new(ssh_binary());
            cmd.args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());

            #[cfg(windows)]
            {
                cmd.creation_flags(crate::pty::CREATE_NO_WINDOW);
            }

            let started = Instant::now();
            match cmd.spawn() {
                Ok(mut child) => {
                    if let Some(pid) = child.id() {
                        self.active_pids.lock().insert(server_id.clone(), pid);
                    }
                    tracing::info!(
                        server = %server.name,
                        host = %server.host,
                        remote_port = remote_port,
                        "Reverse SSH tunnel started"
                    );
                    let status = child.wait().await;
                    self.active_pids.lock().remove(&server_id);
                    if self.shutdown.load(Ordering::Relaxed) || !self.is_enabled() {
                        break;
                    }
                    if started.elapsed() >= Duration::from_secs(30) {
                        backoff_secs = 5;
                    }
                    tracing::warn!(
                        server = %server.name,
                        status = ?status,
                        retry_secs = backoff_secs,
                        "Reverse SSH tunnel exited; reconnecting"
                    );
                }
                Err(err) => {
                    tracing::warn!(
                        server = %server.name,
                        error = %err,
                        retry_secs = backoff_secs,
                        "Failed to spawn reverse SSH tunnel"
                    );
                }
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                _ = self.notify.notified() => {}
            }
            backoff_secs = (backoff_secs * 2).min(30);
        }
    }

    pub fn shutdown(&self) {
        self.enabled.store(false, Ordering::SeqCst);
        self.shutdown.store(true, Ordering::SeqCst);
        let pids: Vec<u32> = self
            .active_pids
            .lock()
            .drain()
            .map(|(_, pid)| pid)
            .collect();
        for pid in pids {
            kill_pid(pid);
        }
        self.notify.notify_waiters();
    }
}

fn parse_remote_port_output(stdout: &str, fallback: u16) -> u16 {
    stdout
        .lines()
        .rev()
        .find_map(|line| line.trim().parse::<u16>().ok().filter(|&p| p > 0))
        .unwrap_or(fallback)
}

/// Sync `~/.veron/token` (if provided) and pick a free loopback port on the remote
/// host starting at `preferred_port`, persisting it to `~/.veron/tunnel_port`.
pub fn prepare_remote_tunnel(
    server: &RemoteServer,
    token: Option<&str>,
    preferred_port: u16,
) -> u16 {
    let clean_token = token.filter(|t| !t.trim().is_empty());
    let token_step = if clean_token.is_some() {
        "(umask 077 && cat > ~/.veron/token) && "
    } else {
        ""
    };
    let end_port = preferred_port.saturating_add(32);
    let remote_cmd = format!(
        "mkdir -p ~/.veron && {token_step}\
         port=\"\"; \
         if command -v python3 >/dev/null 2>&1; then \
           port=$(python3 -c 'import socket,sys; pref=int(sys.argv[1]); \
for p in [pref]+list(range(pref+1,pref+33))+[0]:\n\
 s=socket.socket(socket.AF_INET,socket.SOCK_STREAM)\n\
 try:\n  s.bind((\"127.0.0.1\",p)); print(s.getsockname()[1]); s.close(); break\n\
 except OSError:\n  s.close()' {preferred_port} 2>/dev/null); \
         fi; \
         if [ -z \"$port\" ]; then \
           for p in $(seq {preferred_port} {end_port}); do \
             if ! (ss -tln 2>/dev/null | grep -q \"127\\.0\\.0\\.1:$p\\b\"); then port=$p; break; fi; \
           done; \
         fi; \
         port=${{port:-{preferred_port}}}; \
         (umask 077 && printf '%s' \"$port\" > ~/.veron/tunnel_port); \
         printf '%s\\n' \"$port\""
    );
    let mut cmd = SshOptions::one_shot(8).base_command(server);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::pty::CREATE_NO_WINDOW);
    }
    cmd.arg(remote_cmd)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    if let Some(tok) = clean_token {
        cmd.stdin(std::process::Stdio::piped());
        let Ok(mut child) = cmd.spawn() else {
            return preferred_port;
        };
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            let _ = stdin.write_all(tok.as_bytes());
        }
        match child.wait_with_output() {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                parse_remote_port_output(&stdout, preferred_port)
            }
            _ => preferred_port,
        }
    } else {
        cmd.stdin(std::process::Stdio::null());
        match cmd.output() {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                parse_remote_port_output(&stdout, preferred_port)
            }
            _ => preferred_port,
        }
    }
}

#[cfg(windows)]
fn kill_pid(pid: u32) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/F", "/T"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(crate::pty::CREATE_NO_WINDOW)
        .status();
}

#[cfg(not(windows))]
fn kill_pid(pid: u32) {
    let _ = std::process::Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reverse_tunnel_args_order() {
        let srv = RemoteServer {
            id: "vps".to_string(),
            name: "VPS".to_string(),
            host: "example.com".to_string(),
            port: 22,
            user: "alice".to_string(),
            key_path: Some("C:\\Users\\user\\.veron\\id_ed25519".to_string()),
            default_cwd: None,
            reverse_tunnel: true,
            reverse_port: Some(4567),
            forward_ports: vec![],
            init_cmd: None,
        };
        let args = ReverseTunnelSupervisor::build_reverse_args_with_port(&srv, 4567, 4567);
        let target_pos = args.iter().position(|a| a == "alice@example.com").unwrap();
        let n_pos = args.iter().position(|a| a == "-N").unwrap();
        let r_pos = args.iter().position(|a| a == "-R").unwrap();
        assert!(n_pos < target_pos);
        assert!(r_pos < target_pos);
        assert_eq!(args[r_pos + 1], "127.0.0.1:4567:127.0.0.1:4567");
        assert!(args.iter().any(|a| a == "ExitOnForwardFailure=yes"));
    }
}
