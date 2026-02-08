use crate::agent_handle::{AgentController, AgentHandle};
use crate::inbox::{parse_message, read_unread, write_inbox};
use crate::inbox_poller::InboxPoller;
use crate::logger::Logger;
use crate::process_manager::{ProcessManager, SpawnOptions};
use crate::task_manager::{CreateTaskInput, TaskManager};
use crate::team_manager::TeamManager;
use crate::types::*;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use uuid::Uuid;

const AGENT_COLORS: &[&str] = &[
    "#00FF00", "#00BFFF", "#FF6347", "#FFD700", "#DA70D6", "#40E0D0", "#FF69B4", "#7B68EE",
];

/// Main controller for Claude Code agents.
///
/// Manages team configuration, agent processes, messaging via inbox files,
/// and task management. Emits events via a broadcast channel.
pub struct ClaudeCodeController {
    pub team_name: String,
    team: TeamManager,
    tasks: Arc<Mutex<TaskManager>>,
    processes: Arc<ProcessManager>,
    poller: Arc<InboxPoller>,
    log: Logger,
    cwd: String,
    claude_binary: String,
    default_env: HashMap<String, String>,
    color_index: Arc<Mutex<usize>>,
    initialized: Arc<Mutex<bool>>,
    event_tx: broadcast::Sender<ControllerEvent>,
}

impl ClaudeCodeController {
    /// Create a new controller with the given options.
    pub fn new(opts: ControllerOptions) -> Self {
        let team_name = opts
            .team_name
            .unwrap_or_else(|| format!("ctrl-{}", &Uuid::new_v4().to_string()[..8]));
        let cwd = opts.cwd.unwrap_or_else(|| {
            std::env::current_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| ".".to_string())
        });
        let claude_binary = opts.claude_binary.unwrap_or_else(|| "claude".to_string());
        let default_env = opts.env.unwrap_or_default();
        let log = Logger::new(opts.log_level.unwrap_or_default());

        let (event_tx, _) = broadcast::channel(256);

        let team = TeamManager::new(team_name.clone(), log.clone());
        let tasks = Arc::new(Mutex::new(TaskManager::new(team_name.clone(), log.clone())));
        let processes = Arc::new(ProcessManager::new(log.clone()));
        let poller = Arc::new(InboxPoller::new(
            team_name.clone(),
            "controller".to_string(),
            log.clone(),
            None,
            event_tx.clone(),
        ));

        Self {
            team_name,
            team,
            tasks,
            processes,
            poller,
            log,
            cwd,
            claude_binary,
            default_env,
            color_index: Arc::new(Mutex::new(0)),
            initialized: Arc::new(Mutex::new(false)),
            event_tx,
        }
    }

    // ─── Lifecycle ───────────────────────────────────────────────────────

    /// Initialize the controller: create the team and start polling.
    /// Must be called before any other operations.
    pub async fn init(&self) -> Result<(), ControllerError> {
        let mut init = self.initialized.lock().await;
        if *init {
            return Ok(());
        }

        self.team.create(None, Some(&self.cwd))?;
        self.tasks.lock().await.init()?;
        self.poller.start().await;
        *init = true;
        self.log
            .info(&format!("Controller initialized (team=\"{}\")", self.team_name));
        Ok(())
    }

    /// Graceful shutdown:
    /// 1. Send shutdown requests to all agents
    /// 2. Wait briefly for acknowledgment
    /// 3. Kill remaining processes
    /// 4. Clean up team files
    pub async fn shutdown(&self) -> Result<(), ControllerError> {
        self.log.info("Shutting down controller...");

        // Send shutdown requests to all running agents
        let running = self.processes.running_agents().await;
        for name in &running {
            if let Err(e) = self.do_send_shutdown_request(name).await {
                self.log
                    .warn(&format!("Failed to send shutdown to \"{name}\": {e}"));
            }
        }

        // Wait a bit for graceful shutdown
        if !running.is_empty() {
            tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
        }

        // Force kill any remaining
        self.processes.kill_all().await?;

        // Stop polling
        self.poller.stop().await;

        // Clean up filesystem
        self.team.destroy()?;
        *self.initialized.lock().await = false;
        self.log.info("Controller shut down");
        Ok(())
    }

    // ─── Agent Management ────────────────────────────────────────────────

    /// Spawn a new Claude Code agent.
    pub async fn spawn_agent(
        self: &Arc<Self>,
        opts: SpawnAgentOptions,
    ) -> Result<AgentHandle, ControllerError> {
        self.ensure_initialized().await?;

        let agent_id = format!("{}@{}", opts.name, self.team_name);
        let mut ci = self.color_index.lock().await;
        let color = AGENT_COLORS[*ci % AGENT_COLORS.len()].to_string();
        *ci += 1;
        drop(ci);

        let cwd = opts.cwd.unwrap_or_else(|| self.cwd.clone());
        let agent_type_str = opts
            .agent_type
            .as_ref()
            .map(|t| t.as_str().to_string())
            .unwrap_or_else(|| "general-purpose".to_string());

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;

        // Register member in team config
        let member = TeamMember {
            agent_id: agent_id.clone(),
            name: opts.name.clone(),
            agent_type: agent_type_str.clone(),
            model: opts.model.clone(),
            joined_at: now,
            tmux_pane_id: Some(String::new()),
            cwd: cwd.clone(),
            subscriptions: Some(Vec::new()),
        };
        self.team.add_member(member)?;

        // Merge default env with per-agent env (per-agent takes precedence)
        let env = if !self.default_env.is_empty() || opts.env.is_some() {
            let mut merged = self.default_env.clone();
            if let Some(agent_env) = opts.env {
                merged.extend(agent_env);
            }
            Some(merged)
        } else {
            None
        };

        // Spawn the CLI process
        let pid = self
            .processes
            .spawn(SpawnOptions {
                team_name: self.team_name.clone(),
                agent_name: opts.name.clone(),
                agent_id,
                agent_type: Some(agent_type_str),
                model: opts.model,
                cwd: Some(cwd),
                parent_session_id: Some(self.team.session_id.clone()),
                color: Some(color),
                claude_binary: Some(self.claude_binary.clone()),
                permissions: opts.permissions,
                permission_mode: opts.permission_mode.map(|m| m.as_str().to_string()),
                teammate_mode: None,
                env,
            })
            .await?;

        let _ = self.event_tx.send(ControllerEvent::AgentSpawned {
            agent_name: opts.name.clone(),
            pid: pid.unwrap_or(0),
        });

        Ok(AgentHandle::new(
            self.clone() as Arc<dyn AgentController>,
            opts.name,
            pid,
        ))
    }

    // ─── Messaging ───────────────────────────────────────────────────────

    /// Send a message to a specific agent.
    pub async fn send(
        &self,
        agent_name: &str,
        message: &str,
        summary: Option<&str>,
    ) -> Result<(), ControllerError> {
        self.ensure_initialized().await?;
        let timestamp = chrono::Utc::now().to_rfc3339();
        write_inbox(
            &self.team_name,
            agent_name,
            "controller",
            message,
            &timestamp,
            summary,
            &self.log,
        )
    }

    /// Send a structured shutdown request to an agent.
    async fn do_send_shutdown_request(&self, agent_name: &str) -> Result<(), ControllerError> {
        let request_id = format!("shutdown-{}@{}", chrono::Utc::now().timestamp_millis(), agent_name);
        let msg = serde_json::json!({
            "type": "shutdown_request",
            "requestId": request_id,
            "from": "controller",
            "reason": "Controller shutdown requested",
            "timestamp": chrono::Utc::now().to_rfc3339(),
        });
        self.send(agent_name, &msg.to_string(), None).await
    }

    /// Broadcast a message to all registered agents (except controller).
    pub async fn broadcast(
        &self,
        message: &str,
        summary: Option<&str>,
    ) -> Result<(), ControllerError> {
        self.ensure_initialized().await?;
        let config = self.team.get_config()?;
        let agents: Vec<String> = config
            .members
            .iter()
            .filter(|m| m.name != "controller")
            .map(|m| m.name.clone())
            .collect();
        for agent in agents {
            self.send(&agent, message, summary).await?;
        }
        Ok(())
    }

    /// Wait for messages from a specific agent.
    pub async fn receive(
        &self,
        agent_name: &str,
        opts: Option<ReceiveOptions>,
    ) -> Result<Vec<InboxMessage>, ControllerError> {
        let opts = opts.unwrap_or_default();
        let timeout = opts.timeout.unwrap_or(60_000);
        let interval = opts.poll_interval.unwrap_or(500);
        let return_all = opts.all.unwrap_or(false);
        let deadline =
            tokio::time::Instant::now() + tokio::time::Duration::from_millis(timeout);

        let protocol_types = ["shutdown_approved", "plan_approval_response", "permission_response"];

        loop {
            if tokio::time::Instant::now() >= deadline {
                return Err(ControllerError::ReceiveTimeout(
                    timeout,
                    agent_name.to_string(),
                ));
            }

            let unread = read_unread(&self.team_name, "controller")?;
            let from_agent: Vec<InboxMessage> = unread
                .into_iter()
                .filter(|m| m.from == agent_name)
                .collect();

            if !from_agent.is_empty() {
                // Prefer content messages (plain text or SendMessage from agent)
                let meaningful: Vec<InboxMessage> = from_agent
                    .iter()
                    .filter(|m| {
                        let parsed = parse_message(m);
                        let type_name = parsed.type_name();
                        type_name != "idle_notification"
                            && !protocol_types.contains(&type_name)
                    })
                    .cloned()
                    .collect();

                if !meaningful.is_empty() {
                    return Ok(if return_all {
                        meaningful
                    } else {
                        vec![meaningful[0].clone()]
                    });
                }

                // If only idle/protocol messages, check if there's an idle (= agent done)
                let idles: Vec<InboxMessage> = from_agent
                    .iter()
                    .filter(|m| {
                        let parsed = parse_message(m);
                        parsed.type_name() == "idle_notification"
                    })
                    .cloned()
                    .collect();

                if !idles.is_empty() {
                    return Ok(if return_all {
                        idles
                    } else {
                        vec![idles[0].clone()]
                    });
                }
            }

            tokio::time::sleep(tokio::time::Duration::from_millis(interval)).await;
        }
    }

    /// Wait for any message from any agent.
    pub async fn receive_any(
        &self,
        opts: Option<ReceiveOptions>,
    ) -> Result<InboxMessage, ControllerError> {
        let opts = opts.unwrap_or_default();
        let timeout = opts.timeout.unwrap_or(60_000);
        let interval = opts.poll_interval.unwrap_or(500);
        let deadline =
            tokio::time::Instant::now() + tokio::time::Duration::from_millis(timeout);

        loop {
            if tokio::time::Instant::now() >= deadline {
                return Err(ControllerError::ReceiveAnyTimeout(timeout));
            }

            let unread = read_unread(&self.team_name, "controller")?;
            let meaningful: Vec<InboxMessage> = unread
                .into_iter()
                .filter(|m| {
                    let parsed = parse_message(m);
                    parsed.type_name() != "idle_notification"
                })
                .collect();

            if !meaningful.is_empty() {
                return Ok(meaningful[0].clone());
            }

            tokio::time::sleep(tokio::time::Duration::from_millis(interval)).await;
        }
    }

    // ─── Tasks ───────────────────────────────────────────────────────────

    /// Create a task and optionally notify the assigned agent.
    pub async fn create_task(
        &self,
        input: CreateTaskInput,
    ) -> Result<String, ControllerError> {
        self.ensure_initialized().await?;
        let owner = input.owner.clone();
        let task_id = self.tasks.lock().await.create(input)?;

        // Notify the assigned agent if any
        if let Some(ref owner_name) = owner {
            let full_task = self.tasks.lock().await.get(&task_id)?;
            let assignment_msg = serde_json::json!({
                "type": "task_assignment",
                "taskId": task_id,
                "subject": full_task.subject,
                "description": full_task.description,
                "assignedBy": "controller",
                "timestamp": chrono::Utc::now().to_rfc3339(),
            });
            self.send(owner_name, &assignment_msg.to_string(), None)
                .await?;
        }

        Ok(task_id)
    }

    /// Assign a task to an agent.
    pub async fn assign_task(
        &self,
        task_id: &str,
        agent_name: &str,
    ) -> Result<(), ControllerError> {
        let task = self.tasks.lock().await.update(
            task_id,
            crate::task_manager::UpdateTaskInput {
                owner: Some(agent_name.to_string()),
                ..Default::default()
            },
        )?;
        let msg = serde_json::json!({
            "type": "task_assignment",
            "taskId": task_id,
            "subject": task.subject,
            "description": task.description,
            "assignedBy": "controller",
            "timestamp": chrono::Utc::now().to_rfc3339(),
        });
        self.send(agent_name, &msg.to_string(), None).await
    }

    // ─── Protocol Responses ───────────────────────────────────────────

    /// Approve or reject a teammate's plan.
    pub async fn send_plan_approval(
        &self,
        agent_name: &str,
        request_id: &str,
        approve: bool,
        feedback: Option<&str>,
    ) -> Result<(), ControllerError> {
        let msg = serde_json::json!({
            "type": "plan_approval_response",
            "requestId": request_id,
            "from": "controller",
            "approved": approve,
            "feedback": feedback,
            "timestamp": chrono::Utc::now().to_rfc3339(),
        });
        self.send(agent_name, &msg.to_string(), None).await
    }

    /// Approve or reject a teammate's permission/tool-use request.
    pub async fn send_permission_response(
        &self,
        agent_name: &str,
        request_id: &str,
        approve: bool,
    ) -> Result<(), ControllerError> {
        let msg = serde_json::json!({
            "type": "permission_response",
            "requestId": request_id,
            "from": "controller",
            "approved": approve,
            "timestamp": chrono::Utc::now().to_rfc3339(),
        });
        self.send(agent_name, &msg.to_string(), None).await
    }

    /// Wait for a task to be completed.
    pub async fn wait_for_task(
        &self,
        task_id: &str,
        timeout_ms: Option<u64>,
    ) -> Result<TaskFile, ControllerError> {
        self.tasks
            .lock()
            .await
            .wait_for(task_id, TaskStatus::Completed, timeout_ms, None)
            .await
    }

    // ─── Utilities ───────────────────────────────────────────────────────

    /// Check if an agent process is still running.
    pub async fn is_running(&self, name: &str) -> bool {
        self.processes.is_running(name).await
    }

    /// Kill a specific agent.
    pub async fn do_kill_agent(&self, name: &str) -> Result<(), ControllerError> {
        self.processes.kill(name).await?;
        self.team.remove_member(name)?;
        Ok(())
    }

    /// Get the installed Claude Code version.
    pub fn get_claude_version(&self) -> Option<String> {
        let output = std::process::Command::new(&self.claude_binary)
            .arg("--version")
            .output()
            .ok()?;
        if output.status.success() {
            Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            None
        }
    }

    /// Verify that the required CLI flags exist in the installed version.
    pub fn verify_compatibility(&self) -> (bool, Option<String>) {
        let version = self.get_claude_version();
        (version.is_some(), version)
    }

    /// Subscribe to controller events.
    pub fn subscribe(&self) -> broadcast::Receiver<ControllerEvent> {
        self.event_tx.subscribe()
    }

    /// Get a reference to the team manager.
    pub fn team(&self) -> &TeamManager {
        &self.team
    }

    /// Access the task manager.
    pub fn tasks(&self) -> &Arc<Mutex<TaskManager>> {
        &self.tasks
    }

    // ─── Internal ────────────────────────────────────────────────────────

    async fn ensure_initialized(&self) -> Result<(), ControllerError> {
        if !*self.initialized.lock().await {
            return Err(ControllerError::NotInitialized);
        }
        Ok(())
    }
}

// Implement the AgentController trait so AgentHandle can use the controller.
#[async_trait::async_trait]
impl AgentController for ClaudeCodeController {
    async fn send_message(
        &self,
        agent_name: &str,
        message: &str,
        summary: Option<&str>,
    ) -> Result<(), ControllerError> {
        self.send(agent_name, message, summary).await
    }

    async fn receive_messages(
        &self,
        agent_name: &str,
        opts: Option<ReceiveOptions>,
    ) -> Result<Vec<InboxMessage>, ControllerError> {
        self.receive(agent_name, opts).await
    }

    async fn kill_agent(&self, agent_name: &str) -> Result<(), ControllerError> {
        self.do_kill_agent(agent_name).await
    }

    async fn send_shutdown_request(&self, agent_name: &str) -> Result<(), ControllerError> {
        self.do_send_shutdown_request(agent_name).await
    }

    async fn is_agent_running(&self, agent_name: &str) -> bool {
        self.is_running(agent_name).await
    }
}
