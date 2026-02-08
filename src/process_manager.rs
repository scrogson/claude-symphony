use crate::logger::Logger;
use crate::types::ControllerError;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

/// Options for spawning a Claude CLI process.
#[derive(Debug, Clone)]
pub struct SpawnOptions {
    pub team_name: String,
    pub agent_name: String,
    pub agent_id: String,
    pub agent_type: Option<String>,
    pub model: Option<String>,
    pub cwd: Option<String>,
    pub parent_session_id: Option<String>,
    pub color: Option<String>,
    pub claude_binary: Option<String>,
    pub permissions: Option<Vec<String>>,
    pub permission_mode: Option<String>,
    pub teammate_mode: Option<String>,
    /// Extra environment variables for the agent process.
    pub env: Option<HashMap<String, String>>,
}

/// Tracks a running agent process.
struct AgentProcess {
    child: tokio::process::Child,
    pid: Option<u32>,
    /// The PTY handle — kept alive so the file descriptor stays open.
    _pty: pty_process::Pty,
}

/// Manages Claude Code agent processes.
/// Spawns agents inside a native PTY (via `pty-process`) since the Claude Code
/// TUI binary requires a real terminal to function.
pub struct ProcessManager {
    processes: Arc<Mutex<HashMap<String, AgentProcess>>>,
    log: Logger,
}

impl ProcessManager {
    pub fn new(logger: Logger) -> Self {
        Self {
            processes: Arc::new(Mutex::new(HashMap::new())),
            log: logger,
        }
    }

    /// Spawn a new claude CLI process in teammate mode.
    /// Allocates a native PTY and spawns the process attached to it,
    /// so the Claude Code TUI sees a real terminal.
    /// Returns the PID of the spawned process.
    pub async fn spawn(&self, opts: SpawnOptions) -> Result<Option<u32>, ControllerError> {
        let mut binary = opts.claude_binary.unwrap_or_else(|| "claude".to_string());

        // Resolve binary path if not absolute
        if !binary.starts_with('/') {
            if let Ok(output) = std::process::Command::new("which")
                .arg(&binary)
                .output()
            {
                if output.status.success() {
                    binary = String::from_utf8_lossy(&output.stdout).trim().to_string();
                }
            }
        }

        let mut claude_args: Vec<String> = vec![
            "--teammate-mode".to_string(),
            opts.teammate_mode.unwrap_or_else(|| "auto".to_string()),
            "--agent-id".to_string(),
            opts.agent_id.clone(),
            "--agent-name".to_string(),
            opts.agent_name.clone(),
            "--team-name".to_string(),
            opts.team_name.clone(),
        ];

        if let Some(ref agent_type) = opts.agent_type {
            claude_args.push("--agent-type".to_string());
            claude_args.push(agent_type.clone());
        }
        if let Some(ref color) = opts.color {
            claude_args.push("--agent-color".to_string());
            claude_args.push(color.clone());
        }
        if let Some(ref parent_session_id) = opts.parent_session_id {
            claude_args.push("--parent-session-id".to_string());
            claude_args.push(parent_session_id.clone());
        }
        if let Some(ref model) = opts.model {
            claude_args.push("--model".to_string());
            claude_args.push(model.clone());
        }
        if let Some(ref permission_mode) = opts.permission_mode {
            claude_args.push("--permission-mode".to_string());
            claude_args.push(permission_mode.clone());
        }
        if let Some(ref permissions) = opts.permissions {
            for perm in permissions {
                claude_args.push("--allowedTools".to_string());
                claude_args.push(perm.clone());
            }
        }

        self.log.info(&format!(
            "Spawning agent \"{}\": {} {}",
            opts.agent_name,
            binary,
            claude_args.join(" ")
        ));

        let cwd = opts.cwd.unwrap_or_else(|| {
            std::env::current_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| ".".to_string())
        });

        // Allocate a native PTY pair
        let (pty, pts) = pty_process::open().map_err(|e| {
            ControllerError::Other(format!("Failed to open PTY: {e}"))
        })?;

        // Build the command to run inside the PTY.
        // `pty_process::Command` uses a builder pattern (takes `self`, returns `Self`).
        let mut cmd = pty_process::Command::new(&binary)
            .args(&claude_args)
            .current_dir(&cwd)
            .env("CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS", "1");

        if let Some(extra_env) = opts.env {
            for (key, val) in &extra_env {
                cmd = cmd.env(key, val);
            }
        }

        // Spawn the process attached to the PTY
        let child = cmd.spawn(pts).map_err(|e| {
            ControllerError::Other(format!(
                "Failed to spawn agent \"{}\": {}",
                opts.agent_name, e
            ))
        })?;

        let pid = child.id();
        let agent_name = opts.agent_name.clone();

        let mut procs = self.processes.lock().await;
        procs.insert(
            agent_name.clone(),
            AgentProcess {
                child,
                pid,
                _pty: pty,
            },
        );

        Ok(pid)
    }

    /// Check if an agent process is still running.
    pub async fn is_running(&self, name: &str) -> bool {
        let mut procs = self.processes.lock().await;
        if let Some(proc) = procs.get_mut(name) {
            match proc.child.try_wait() {
                Ok(Some(_)) => false,
                Ok(None) => true,
                Err(_) => false,
            }
        } else {
            false
        }
    }

    /// Get the PID of a running agent.
    pub async fn get_pid(&self, name: &str) -> Option<u32> {
        let procs = self.processes.lock().await;
        procs.get(name).and_then(|p| p.pid)
    }

    /// Kill a specific agent process.
    pub async fn kill(&self, name: &str) -> Result<(), ControllerError> {
        let mut procs = self.processes.lock().await;
        if let Some(mut proc) = procs.remove(name) {
            let _ = proc.child.kill().await;
            let _ = proc.child.wait().await;
            self.log.info(&format!("Killed agent \"{name}\""));
        }
        Ok(())
    }

    /// Kill all agent processes.
    pub async fn kill_all(&self) -> Result<(), ControllerError> {
        let mut procs = self.processes.lock().await;
        let names: Vec<String> = procs.keys().cloned().collect();
        for name in &names {
            if let Some(mut proc) = procs.remove(name) {
                let _ = proc.child.kill().await;
                let _ = proc.child.wait().await;
                self.log.info(&format!("Killed agent \"{name}\""));
            }
        }
        Ok(())
    }

    /// Get all running agent names.
    pub async fn running_agents(&self) -> Vec<String> {
        let mut procs = self.processes.lock().await;
        let mut running = Vec::new();
        let mut exited = Vec::new();

        for (name, proc) in procs.iter_mut() {
            match proc.child.try_wait() {
                Ok(Some(_)) => exited.push(name.clone()),
                Ok(None) => running.push(name.clone()),
                Err(_) => exited.push(name.clone()),
            }
        }

        for name in &exited {
            procs.remove(name);
        }

        running
    }

    /// Wait for a specific agent to exit and return its exit code.
    pub async fn wait_for_exit(&self, name: &str) -> Option<i32> {
        let mut procs = self.processes.lock().await;
        if let Some(proc) = procs.get_mut(name) {
            match proc.child.wait().await {
                Ok(status) => {
                    let code = status.code();
                    procs.remove(name);
                    self.log
                        .info(&format!("Agent \"{name}\" exited (code={code:?})"));
                    code
                }
                Err(_) => {
                    procs.remove(name);
                    None
                }
            }
        } else {
            None
        }
    }

    /// Remove a process from the registry (used when exit is detected externally).
    pub async fn remove(&self, name: &str) {
        let mut procs = self.processes.lock().await;
        procs.remove(name);
    }
}
