use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, Notify};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenUsage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub thinking_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
}

impl TokenUsage {
    pub fn from_json(val: &Value) -> Option<Self> {
        let obj = val.as_object()?;
        let read_u64 = |keys: &[&str]| -> u64 {
            for k in keys {
                if let Some(v) = obj.get(*k) {
                    if let Some(n) = v.as_u64() {
                        return n;
                    }
                    if let Some(n) = v.as_i64().filter(|&n| n >= 0) {
                        return n as u64;
                    }
                }
            }
            0
        };

        let input_tokens = read_u64(&["input_tokens", "prompt_tokens", "input"]);
        let output_tokens = read_u64(&["output_tokens", "completion_tokens", "output"]);
        let thinking_tokens = read_u64(&["thinking_tokens", "reasoning_tokens", "thinking"]);
        let cache_read_tokens = read_u64(&[
            "cache_read_tokens",
            "cache_read_input_tokens",
            "cached_tokens",
            "cache",
        ]);
        let raw_total = read_u64(&["total_tokens", "total"]);
        let total_tokens = if raw_total > 0 {
            raw_total
        } else {
            input_tokens
                .saturating_add(output_tokens)
                .saturating_add(thinking_tokens)
        };

        if input_tokens == 0
            && output_tokens == 0
            && thinking_tokens == 0
            && cache_read_tokens == 0
            && total_tokens == 0
        {
            return None;
        }

        Some(Self {
            input_tokens,
            output_tokens,
            thinking_tokens,
            cache_read_tokens,
            total_tokens,
        })
    }

    pub fn effective_total(&self) -> u64 {
        if self.total_tokens > 0 {
            self.total_tokens
        } else {
            self.input_tokens
                .saturating_add(self.output_tokens)
                .saturating_add(self.thinking_tokens)
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgyRequest {
    pub bin: String,
    pub workdir: PathBuf,
    pub timeout_secs: u64,
    pub mode: String,
    pub effort: String,
    pub model: Option<String>,
    pub conversation_id: Option<String>,
    pub prompt: String,
}

#[derive(Debug, Clone)]
pub struct AgyResult {
    pub conversation_id: Option<String>,
    pub response: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
    pub cancelled: bool,
    pub duration_secs: u64,
    pub usage: Option<TokenUsage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgyModelInfo {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone)]
pub enum AgyProgress {
    Thinking {
        elapsed_secs: u64,
    },
    Step {
        elapsed_secs: u64,
        step: String,
    },
    Streaming {
        elapsed_secs: u64,
        preview: String,
        full_text: String,
    },
}

#[derive(Clone, Default)]
pub struct CancelHandle {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl CancelHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub async fn notified(&self) {
        if self.is_cancelled() {
            return;
        }
        self.notify.notified().await;
    }
}

pub fn build_agy_args(req: &AgyRequest) -> Vec<String> {
    let mut args = vec![
        "--mode".to_string(),
        req.mode.clone(),
        "--effort".to_string(),
        req.effort.clone(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--print-timeout".to_string(),
        format!("{}s", req.timeout_secs),
    ];

    if let Some(ref model) = req.model {
        let trimmed = model.trim();
        if !trimmed.is_empty() {
            args.push("--model".to_string());
            args.push(trimmed.to_string());
        }
    }

    if let Some(ref conv_id) = req.conversation_id {
        let trimmed = conv_id.trim();
        if !trimmed.is_empty() {
            args.push("--conversation".to_string());
            args.push(trimmed.to_string());
        }
    }

    args.push("--disable-slash-commands".to_string());
    args.push("-p".to_string());
    args.push(req.prompt.clone());
    args
}

/// Strips ANSI escape sequences (`ESC [ ... letter`) from CLI output.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

/// Parses `agy models` stdout into structured `(id, label)` entries.
pub fn parse_agy_models_output(raw: &str) -> Vec<AgyModelInfo> {
    let mut models = Vec::new();
    let mut seen = HashSet::new();

    for raw_line in raw.lines() {
        let after_cr = raw_line.rsplit('\r').next().unwrap_or(raw_line);
        let cleaned = strip_ansi(after_cr).trim().to_string();
        if cleaned.is_empty() || cleaned.to_ascii_lowercase().starts_with("fetching ") {
            continue;
        }
        let mut split_iter = cleaned.splitn(2, char::is_whitespace);
        let Some(model_id) = split_iter.next().map(str::trim) else {
            continue;
        };
        let label = split_iter.next().map(str::trim).unwrap_or("");
        if model_id.is_empty() || label.is_empty() {
            continue;
        }
        let valid_id = model_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'));
        if !valid_id || !seen.insert(model_id.to_string()) {
            continue;
        }
        models.push(AgyModelInfo {
            id: model_id.to_string(),
            label: label.to_string(),
        });
    }
    models
}

pub async fn list_agy_models(agy_bin: &str) -> Result<Vec<AgyModelInfo>, String> {
    let mut cmd = Command::new(agy_bin);
    cmd.arg("models").kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| "agy models timed out".to_string())?
        .map_err(|e| format!("Failed to run agy models: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("agy models exited with {:?}", output.status.code())
        } else {
            stderr
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_agy_models_output(&stdout))
}

#[derive(Default)]
struct StreamAccumulator {
    conv_id: Option<String>,
    deltas: String,
    final_response: Option<String>,
    error_msg: Option<String>,
    last_step: Option<String>,
    usage: Option<TokenUsage>,
    saw_json: bool,
    raw_fallback: String,
}

impl StreamAccumulator {
    fn ingest_line(&mut self, raw_line: &str) -> bool {
        let line = raw_line.trim();
        if line.is_empty() {
            return false;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            if !self.saw_json {
                if !self.raw_fallback.is_empty() {
                    self.raw_fallback.push('\n');
                }
                self.raw_fallback.push_str(line);
            }
            return false;
        };
        let Some(obj) = val.as_object() else {
            return false;
        };
        self.saw_json = true;
        let mut progress_changed = false;

        if let Some(cid) = obj.get("conversation_id").and_then(Value::as_str) {
            if !cid.is_empty() {
                self.conv_id = Some(cid.to_string());
            }
        }

        let event = obj.get("event").and_then(Value::as_str).unwrap_or("");
        match event {
            "step_update" => {
                if let Some(su) = obj.get("step_update").and_then(Value::as_object) {
                    if let Some(cid) = su.get("conversation_id").and_then(Value::as_str) {
                        if !cid.is_empty() {
                            self.conv_id = Some(cid.to_string());
                        }
                    }
                    let step_type = su.get("step_type").and_then(Value::as_str).unwrap_or("");
                    if step_type == "agent_response" {
                        if let Some(delta) = su.get("text_delta").and_then(Value::as_str) {
                            if !delta.is_empty() {
                                self.deltas.push_str(delta);
                                progress_changed = true;
                            }
                        }
                    } else if !step_type.is_empty() && step_type != "user_input" {
                        let changed = self.last_step.as_deref() != Some(step_type);
                        self.last_step = Some(step_type.to_string());
                        if changed {
                            progress_changed = true;
                        }
                    }
                }
            }
            "result" => {
                if let Some(res) = obj.get("result").and_then(Value::as_object) {
                    if let Some(cid) = res.get("conversation_id").and_then(Value::as_str) {
                        if !cid.is_empty() {
                            self.conv_id = Some(cid.to_string());
                        }
                    }
                    if let Some(text) = res.get("response").and_then(Value::as_str) {
                        if !text.trim().is_empty() {
                            self.final_response = Some(text.trim().to_string());
                        }
                    }
                    if let Some(u) = res.get("usage").and_then(TokenUsage::from_json) {
                        self.usage = Some(u);
                    }
                }
                if self.usage.is_none() {
                    if let Some(u) = obj.get("usage").and_then(TokenUsage::from_json) {
                        self.usage = Some(u);
                    }
                }
            }
            "error" => {
                if let Some(msg) = obj
                    .get("error")
                    .or_else(|| obj.get("message"))
                    .and_then(Value::as_str)
                {
                    if !msg.trim().is_empty() {
                        self.error_msg = Some(msg.trim().to_string());
                    }
                }
            }
            _ => {
                if let Some(u) = obj.get("usage").and_then(TokenUsage::from_json) {
                    self.usage = Some(u);
                }
            }
        }
        progress_changed
    }

    fn current_progress(&self, elapsed_secs: u64) -> AgyProgress {
        let preview = self.deltas.trim();
        if !preview.is_empty() {
            let tail: String = preview
                .chars()
                .rev()
                .take(550)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            AgyProgress::Streaming {
                elapsed_secs,
                preview: tail,
                full_text: preview.to_string(),
            }
        } else if let Some(ref step) = self.last_step {
            AgyProgress::Step {
                elapsed_secs,
                step: step.clone(),
            }
        } else {
            AgyProgress::Thinking { elapsed_secs }
        }
    }

    fn finish(self) -> (Option<String>, String, Option<TokenUsage>) {
        let response = if let Some(text) = self.final_response {
            text
        } else if !self.deltas.trim().is_empty() {
            self.deltas.trim().to_string()
        } else if let Some(err) = self.error_msg {
            format!("Agent error: {}", err)
        } else if !self.saw_json {
            self.raw_fallback.trim().to_string()
        } else {
            String::new()
        };
        (self.conv_id, response, self.usage)
    }
}

/// Parses `agy --output-format stream-json` NDJSON output (used in tests and batch helpers).
#[allow(dead_code)]
pub fn parse_stream_json(stdout: &str) -> (Option<String>, String) {
    let (cid, resp, _) = parse_stream_json_with_usage(stdout);
    (cid, resp)
}

#[allow(dead_code)]
pub fn parse_stream_json_with_usage(stdout: &str) -> (Option<String>, String, Option<TokenUsage>) {
    let mut acc = StreamAccumulator::default();
    for line in stdout.lines() {
        acc.ingest_line(line);
    }
    acc.finish()
}

/// Runs `agy` with live line-by-line NDJSON streaming, progress updates, timeout, and cancel support.
pub async fn run_agy_streaming(
    req: &AgyRequest,
    cancel: CancelHandle,
    progress_tx: Option<mpsc::UnboundedSender<AgyProgress>>,
) -> Result<AgyResult, String> {
    let args = build_agy_args(req);
    let mut cmd = Command::new(&req.bin);
    cmd.current_dir(&req.workdir)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let started = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch {}: {}", req.bin, e))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture agy stdout".to_string())?;
    let mut stderr = child.stderr.take();

    // Drain stderr concurrently so the child never blocks on a full stderr pipe.
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stderr {
            let _ = s.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).trim().to_string()
    });

    let mut lines = BufReader::new(stdout).lines();
    let mut acc = StreamAccumulator {
        conv_id: req.conversation_id.clone(),
        ..Default::default()
    };

    let deadline = tokio::time::Instant::now() + Duration::from_secs(req.timeout_secs + 15);
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let mut timed_out = false;
    let mut was_cancelled = false;

    loop {
        tokio::select! {
            _ = cancel.notified() => {
                was_cancelled = true;
                let _ = child.kill().await;
                break;
            }
            _ = tokio::time::sleep_until(deadline) => {
                timed_out = true;
                let _ = child.kill().await;
                break;
            }
            _ = tick.tick() => {
                if let Some(ref tx) = progress_tx {
                    let _ = tx.send(acc.current_progress(started.elapsed().as_secs()));
                }
            }
            next_line = lines.next_line() => {
                match next_line {
                    Ok(Some(line)) => {
                        if acc.ingest_line(&line) {
                            if let Some(ref tx) = progress_tx {
                                let _ = tx.send(acc.current_progress(started.elapsed().as_secs()));
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        tracing::warn!("Error reading agy stdout: {}", err);
                        break;
                    }
                }
            }
        }
    }

    let status = child.wait().await.ok();
    let stderr_text = stderr_task.await.unwrap_or_default();
    let duration_secs = started.elapsed().as_secs();

    if timed_out {
        return Err(format!(
            "Agent request timed out after {}s.",
            req.timeout_secs
        ));
    }

    let (conv_id, response, usage) = acc.finish();
    Ok(AgyResult {
        conversation_id: conv_id,
        response,
        stderr: stderr_text,
        exit_code: status.and_then(|s| s.code()),
        cancelled: was_cancelled,
        duration_secs,
        usage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_args_includes_conversation_model_and_disable_slash() {
        let req = AgyRequest {
            bin: "/usr/local/bin/agy".to_string(),
            workdir: PathBuf::from("/tmp"),
            timeout_secs: 180,
            mode: "accept-edits".to_string(),
            effort: "medium".to_string(),
            model: Some("gemini-3-pro".to_string()),
            conversation_id: Some("abc-123".to_string()),
            prompt: "hello".to_string(),
        };
        let args = build_agy_args(&req);
        assert!(args.windows(2).any(|w| w == ["--mode", "accept-edits"]));
        assert!(args.windows(2).any(|w| w == ["--effort", "medium"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--output-format", "stream-json"]));
        assert!(args.windows(2).any(|w| w == ["--print-timeout", "180s"]));
        assert!(args.windows(2).any(|w| w == ["--model", "gemini-3-pro"]));
        assert!(args.windows(2).any(|w| w == ["--conversation", "abc-123"]));
        assert!(args.contains(&"--disable-slash-commands".to_string()));
        assert_eq!(&args[args.len() - 2..], &["-p", "hello"]);
    }

    #[test]
    fn parse_stream_json_extracts_conversation_and_result() {
        let sample = concat!(
            "{\"event\":\"init\",\"conversation_id\":\"cid-999\"}\n",
            "{\"event\":\"step_update\",\"step_update\":{\"conversation_id\":\"cid-999\",\"step_type\":\"agent_response\",\"text_delta\":\"Hel\"}}\n",
            "{\"event\":\"step_update\",\"step_update\":{\"conversation_id\":\"cid-999\",\"step_type\":\"agent_response\",\"text_delta\":\"lo!\"}}\n",
            "{\"event\":\"result\",\"result\":{\"conversation_id\":\"cid-999\",\"response\":\"Hello world!\"}}\n"
        );
        let (cid, text) = parse_stream_json(sample);
        assert_eq!(cid.as_deref(), Some("cid-999"));
        assert_eq!(text, "Hello world!");
    }

    #[test]
    fn parse_stream_json_extracts_token_usage_fields() {
        let sample = concat!(
            "{\"event\":\"init\",\"conversation_id\":\"cid-777\"}\n",
            "{\"event\":\"result\",\"result\":{\"conversation_id\":\"cid-777\",\"response\":\"Done\",\"usage\":{\"input_tokens\":1200,\"output_tokens\":350,\"thinking_tokens\":150,\"cache_read_tokens\":800,\"total_tokens\":1700}}}\n"
        );
        let (cid, text, usage) = parse_stream_json_with_usage(sample);
        assert_eq!(cid.as_deref(), Some("cid-777"));
        assert_eq!(text, "Done");
        assert_eq!(
            usage,
            Some(TokenUsage {
                input_tokens: 1200,
                output_tokens: 350,
                thinking_tokens: 150,
                cache_read_tokens: 800,
                total_tokens: 1700,
            })
        );

        // Fallback key names and derived total
        let alt = serde_json::json!({
            "prompt_tokens": 500,
            "completion_tokens": 120,
            "reasoning_tokens": 80,
            "cached_tokens": 200
        });
        let parsed = TokenUsage::from_json(&alt).unwrap();
        assert_eq!(parsed.input_tokens, 500);
        assert_eq!(parsed.output_tokens, 120);
        assert_eq!(parsed.thinking_tokens, 80);
        assert_eq!(parsed.cache_read_tokens, 200);
        assert_eq!(parsed.total_tokens, 700);
    }

    #[test]
    fn parse_agy_models_strips_ansi_and_spinner() {
        let sample = "Fetching models...\n\r\x1b[32mgemini-3-pro\x1b[0m   Gemini 3 Pro\nclaude-sonnet  Claude Sonnet\n";
        let models = parse_agy_models_output(sample);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gemini-3-pro");
        assert_eq!(models[0].label, "Gemini 3 Pro");
        assert_eq!(models[1].id, "claude-sonnet");
    }
}
