use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tracing::{info, warn};

/// Windows process creation flag: spawn helper processes without a console window.
#[cfg(target_os = "windows")]
pub const CREATE_NO_WINDOW: u32 = 0x08000000;

/// How much input may wait in the queue of the writer thread.
///
/// The queue only grows when the child stops reading its input. Past this
/// limit the caller is told instead of the memory growing without bound.
const MAX_QUEUED_INPUT_BYTES: usize = 4 * 1024 * 1024;

pub struct PtyInstance {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    pub running: Arc<AtomicBool>,
    /// The geometry the PTY currently has. A reconnected session starts with
    /// the same size instead of waiting for the next resize of the client.
    pub rows: u16,
    pub cols: u16,
    /// The queue of the writer thread. Handing the data over never blocks.
    input_tx: Sender<Vec<u8>>,
    /// How many bytes are waiting in the queue.
    queued_bytes: Arc<std::sync::atomic::AtomicUsize>,
}

impl PtyInstance {
    /// Spawns a PTY and starts the reader thread.
    ///
    /// The output of the shell goes to `output`: it records the chunk in the
    /// scrollback *before* the chunk goes out on the broadcast channel. A
    /// WebSocket client that connects takes a snapshot of the history and then
    /// follows the live stream, so the history has to be a superset of what
    /// was broadcast. Appending afterwards left a window in which a chunk was
    /// already on the wire but not yet in the snapshot, and a client that
    /// connected inside that window never saw it.
    pub fn spawn(
        shell_cmd: &str,
        cwd: Option<&str>,
        rows: u16,
        cols: u16,
        output: crate::session::output::SessionOutput,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let pty_system = native_pty_system();
        let rows = rows.clamp(5, 500);
        let cols = cols.clamp(10, 1000);
        let pair = pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        // On Windows or when paths with backslashes are passed, shlex treats backslashes
        // as escape characters (e.g. C:\Users\... becomes C:Users...).
        // Normalize Windows drive letter and backslash paths so arguments remain intact.
        let normalized_shell_cmd =
            if shell_cmd.contains(":\\") || shell_cmd.contains(".\\") || shell_cmd.contains("..\\")
            {
                let mut out = String::with_capacity(shell_cmd.len());
                let chars: Vec<char> = shell_cmd.chars().collect();
                let mut i = 0;
                while i < chars.len() {
                    if chars[i] == '\\' {
                        // If followed by space or quote, it might be an intentional shell escape
                        if i + 1 < chars.len()
                            && (chars[i + 1] == ' ' || chars[i + 1] == '"' || chars[i + 1] == '\'')
                        {
                            out.push('\\');
                        } else {
                            out.push('/');
                        }
                    } else {
                        out.push(chars[i]);
                    }
                    i += 1;
                }
                out
            } else {
                shell_cmd.to_string()
            };

        let parts =
            shlex::split(&normalized_shell_cmd).unwrap_or_else(|| vec![shell_cmd.to_string()]);
        let (prog, args) = if let Some((first, rest)) = parts.split_first() {
            (first.clone(), rest.to_vec())
        } else {
            (shell_cmd.to_string(), Vec::new())
        };

        let mut cmd = CommandBuilder::new(&prog);
        if !args.is_empty() {
            cmd.args(&args);
        }
        if let Some(dir) = cwd {
            cmd.cwd(dir);
        }

        // Clean startup for PowerShell if plain shell requested
        if prog.contains("powershell") && args.is_empty() {
            cmd.args(["-NoLogo"]);
            cmd.env("PSREADLINE_VTINPUT", "1");
        }

        // Environment variables for modern UTF-8 support
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("PYTHONIOENCODING", "utf-8");

        let child = pair.slave.spawn_command(cmd)?;
        let writer = pair.master.take_writer()?;
        let mut reader = pair.master.try_clone_reader()?;

        let running = Arc::new(AtomicBool::new(true));
        let running_clone = running.clone();

        // The input is written by its own thread. Writing into a PTY blocks
        // as long as the child does not read its input, and that must not
        // happen on an async worker that also has to answer the API.
        let (input_tx, input_rx) = channel::<Vec<u8>>();
        let queued_bytes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let queued_bytes_writer = queued_bytes.clone();
        let running_writer = running.clone();

        thread::Builder::new()
            .name("pty-writer".into())
            .spawn(move || {
                let mut writer = writer;
                while running_writer.load(Ordering::Relaxed) {
                    let chunk = match input_rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(chunk) => chunk,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break,
                    };

                    // Coalesce whatever else is waiting: a paste arrives in
                    // many pieces and does not need a syscall each.
                    let mut pending = vec![chunk];
                    while let Ok(next) = input_rx.try_recv() {
                        pending.push(next);
                    }

                    let written: usize = pending.iter().map(|c| c.len()).sum();
                    let failed = pending
                        .iter()
                        .try_for_each(|c| writer.write_all(c))
                        .is_err();
                    let _ = writer.flush();
                    queued_bytes_writer.fetch_sub(written, Ordering::Relaxed);

                    if failed {
                        warn!("PTY write failed, the input queue is dropped");
                        break;
                    }
                }

                // Whatever is left goes out before the thread leaves.
                while let Ok(chunk) = input_rx.try_recv() {
                    let _ = writer.write_all(&chunk);
                }
                let _ = writer.flush();
            })?;

        // Background thread to read PTY output and broadcast to all connected clients
        thread::Builder::new()
            .name("pty-reader".into())
            .spawn(move || {
                let mut buffer = [0u8; 16384];
                // Continue sequence numbering monotonically across PTY restarts
                // so open WebSocket streams never drop post-reconnect chunks.
                let mut seq: u64 = output.last_seq();
                while running_clone.load(Ordering::Relaxed) {
                    match reader.read(&mut buffer) {
                        Ok(0) => {
                            info!("PTY stream reached EOF");
                            break;
                        }
                        Ok(n) => {
                            seq = seq.wrapping_add(1);
                            let chunk = crate::session::OutputChunk {
                                seq,
                                data: buffer[..n].to_vec(),
                            };

                            // The output records the chunk before it goes out
                            // on the broadcast channel, so a client that
                            // connects right now cannot miss it.
                            output.record(chunk);
                        }
                        Err(err) => {
                            warn!("PTY read error or terminated: {:?}", err);
                            break;
                        }
                    }
                }
                running_clone.store(false, Ordering::Relaxed);
            })?;

        Ok(Self {
            master: pair.master,
            child,
            running,
            rows,
            cols,
            input_tx,
            queued_bytes,
        })
    }

    /// Hands the input over to the writer thread.
    ///
    /// The call never waits for the child: the data goes into the queue and
    /// the writer thread pushes it into the PTY when the child reads it. A
    /// child that stopped reading its input must not block the API.
    pub fn write_input(&self, data: &[u8]) -> Result<(), std::io::Error> {
        let queued = self.queued_bytes.load(Ordering::Relaxed);
        if queued + data.len() > MAX_QUEUED_INPUT_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "the terminal is not reading its input",
            ));
        }

        // The bytes are reserved before the handover, so the writer thread can
        // never subtract more than what was reserved.
        self.queued_bytes.fetch_add(data.len(), Ordering::Relaxed);
        if self.input_tx.send(data.to_vec()).is_err() {
            self.queued_bytes.fetch_sub(data.len(), Ordering::Relaxed);
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "the terminal is closed",
            ));
        }
        Ok(())
    }

    pub fn resize(
        &mut self,
        rows: u16,
        cols: u16,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let rows = rows.clamp(5, 500);
        let cols = cols.clamp(10, 1000);
        self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        self.rows = rows;
        self.cols = cols;
        Ok(())
    }

    pub fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }

    pub fn try_wait(&mut self) -> Option<i32> {
        if let Ok(Some(status)) = self.child.try_wait() {
            self.running.store(false, Ordering::Relaxed);
            Some(status.exit_code() as i32)
        } else {
            None
        }
    }

    pub fn kill(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        #[cfg(target_os = "windows")]
        if let Some(pid) = self.child.process_id() {
            // Terminate process tree on Windows to ensure child processes (node, python, etc.) don't become zombies
            let mut cmd = std::process::Command::new("taskkill");
            cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
            if let Ok(mut child) = cmd.spawn() {
                let _ = child.wait();
            }
        }
        #[cfg(not(target_os = "windows"))]
        if let Some(pid) = self.child.process_id() {
            if pid > 1 {
                let mut cmd = std::process::Command::new("kill");
                cmd.args(["-TERM", "--", &format!("-{}", pid)]);
                cmd.stdout(std::process::Stdio::null());
                cmd.stderr(std::process::Stdio::null());
                let _ = cmd.status();
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for PtyInstance {
    fn drop(&mut self) {
        self.kill();
    }
}
