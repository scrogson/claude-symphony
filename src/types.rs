use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ─── Inbox ───────────────────────────────────────────────────────────────────

/// A message stored in an agent's inbox JSON file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxMessage {
    pub from: String,
    pub text: String,
    /// ISO 8601 date string.
    pub timestamp: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub read: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// Structured message types that can appear inside `InboxMessage.text` as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StructuredMessage {
    TaskAssignment(TaskAssignmentMessage),
    ShutdownRequest(ShutdownRequestMessage),
    ShutdownApproved(ShutdownApprovedMessage),
    IdleNotification(IdleNotificationMessage),
    PlanApprovalRequest(PlanApprovalRequestMessage),
    PlanApprovalResponse(PlanApprovalResponseMessage),
    PermissionRequest(PermissionRequestMessage),
    PermissionResponse(PermissionResponseMessage),
    PlainText(PlainTextMessage),
}

impl StructuredMessage {
    /// Returns the type discriminant as a string.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::TaskAssignment(_) => "task_assignment",
            Self::ShutdownRequest(_) => "shutdown_request",
            Self::ShutdownApproved(_) => "shutdown_approved",
            Self::IdleNotification(_) => "idle_notification",
            Self::PlanApprovalRequest(_) => "plan_approval_request",
            Self::PlanApprovalResponse(_) => "plan_approval_response",
            Self::PermissionRequest(_) => "permission_request",
            Self::PermissionResponse(_) => "permission_response",
            Self::PlainText(_) => "plain_text",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskAssignmentMessage {
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub subject: String,
    pub description: String,
    #[serde(rename = "assignedBy")]
    pub assigned_by: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShutdownRequestMessage {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub from: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShutdownApprovedMessage {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub from: String,
    pub timestamp: String,
    #[serde(skip_serializing_if = "Option::is_none", rename = "paneId")]
    pub pane_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "backendType")]
    pub backend_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdleNotificationMessage {
    pub from: String,
    pub timestamp: String,
    #[serde(rename = "idleReason")]
    pub idle_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanApprovalRequestMessage {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub from: String,
    #[serde(skip_serializing_if = "Option::is_none", rename = "planContent")]
    pub plan_content: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanApprovalResponseMessage {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub from: String,
    pub approved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionRequestMessage {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub from: String,
    #[serde(rename = "toolName")]
    pub tool_name: String,
    #[serde(skip_serializing_if = "Option::is_none", rename = "toolUseId")]
    pub tool_use_id: Option<String>,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "permissionSuggestions")]
    pub permission_suggestions: Option<Vec<String>>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionResponseMessage {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub from: String,
    pub approved: bool,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlainTextMessage {
    pub text: String,
}

// ─── Team ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamConfig {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Epoch milliseconds.
    #[serde(rename = "createdAt")]
    pub created_at: u64,
    /// Format: `name@teamName`.
    #[serde(rename = "leadAgentId")]
    pub lead_agent_id: String,
    #[serde(rename = "leadSessionId")]
    pub lead_session_id: String,
    pub members: Vec<TeamMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMember {
    /// Format: `name@teamName`.
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub name: String,
    #[serde(rename = "agentType")]
    pub agent_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Epoch milliseconds.
    #[serde(rename = "joinedAt")]
    pub joined_at: u64,
    #[serde(skip_serializing_if = "Option::is_none", rename = "tmuxPaneId")]
    pub tmux_pane_id: Option<String>,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscriptions: Option<Vec<String>>,
}

// ─── Tasks ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskFile {
    pub id: String,
    pub subject: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none", rename = "activeForm")]
    pub active_form: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    pub status: TaskStatus,
    pub blocks: Vec<String>,
    #[serde(rename = "blockedBy")]
    pub blocked_by: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<HashMap<String, serde_json::Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
}

impl std::fmt::Display for TaskStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pending => write!(f, "pending"),
            Self::InProgress => write!(f, "in_progress"),
            Self::Completed => write!(f, "completed"),
        }
    }
}

// ─── Controller Options ──────────────────────────────────────────────────────

/// Predefined agent types. Accepts arbitrary strings via `Custom`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AgentType {
    GeneralPurpose,
    Bash,
    Explore,
    Plan,
    Custom(String),
}

impl AgentType {
    pub fn as_str(&self) -> &str {
        match self {
            Self::GeneralPurpose => "general-purpose",
            Self::Bash => "Bash",
            Self::Explore => "Explore",
            Self::Plan => "Plan",
            Self::Custom(s) => s.as_str(),
        }
    }
}

impl Default for AgentType {
    fn default() -> Self {
        Self::GeneralPurpose
    }
}

impl From<&str> for AgentType {
    fn from(s: &str) -> Self {
        match s {
            "general-purpose" => Self::GeneralPurpose,
            "Bash" => Self::Bash,
            "Explore" => Self::Explore,
            "Plan" => Self::Plan,
            other => Self::Custom(other.to_string()),
        }
    }
}

/// Permission mode for the Claude CLI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionMode {
    Default,
    AcceptEdits,
    BypassPermissions,
    Plan,
    DontAsk,
    Delegate,
}

impl PermissionMode {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Default => "default",
            Self::AcceptEdits => "acceptEdits",
            Self::BypassPermissions => "bypassPermissions",
            Self::Plan => "plan",
            Self::DontAsk => "dontAsk",
            Self::Delegate => "delegate",
        }
    }
}

/// Options for spawning a new agent.
#[derive(Debug, Clone)]
pub struct SpawnAgentOptions {
    pub name: String,
    pub agent_type: Option<AgentType>,
    /// `"sonnet"` | `"opus"` | `"haiku"` | full model id.
    pub model: Option<String>,
    pub cwd: Option<String>,
    pub prompt: Option<String>,
    /// E.g. `["Bash", "Read", "Write"]`.
    pub permissions: Option<Vec<String>>,
    pub permission_mode: Option<PermissionMode>,
    /// Extra environment variables for the agent process.
    pub env: Option<HashMap<String, String>>,
}

impl SpawnAgentOptions {
    /// Create a new builder with the required agent name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            agent_type: None,
            model: None,
            cwd: None,
            prompt: None,
            permissions: None,
            permission_mode: None,
            env: None,
        }
    }

    pub fn agent_type(mut self, agent_type: AgentType) -> Self {
        self.agent_type = Some(agent_type);
        self
    }

    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    pub fn cwd(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn prompt(mut self, prompt: impl Into<String>) -> Self {
        self.prompt = Some(prompt.into());
        self
    }

    pub fn permissions(mut self, permissions: Vec<String>) -> Self {
        self.permissions = Some(permissions);
        self
    }

    pub fn permission_mode(mut self, mode: PermissionMode) -> Self {
        self.permission_mode = Some(mode);
        self
    }

    pub fn env(mut self, env: HashMap<String, String>) -> Self {
        self.env = Some(env);
        self
    }
}

/// Top-level controller configuration.
#[derive(Debug, Clone, Default)]
pub struct ControllerOptions {
    pub team_name: Option<String>,
    pub cwd: Option<String>,
    /// Path to the `claude` binary. Defaults to `"claude"`.
    pub claude_binary: Option<String>,
    /// Default environment variables for all spawned agents.
    pub env: Option<HashMap<String, String>>,
    pub log_level: Option<LogLevel>,
}

impl ControllerOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn team_name(mut self, name: impl Into<String>) -> Self {
        self.team_name = Some(name.into());
        self
    }

    pub fn cwd(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn claude_binary(mut self, path: impl Into<String>) -> Self {
        self.claude_binary = Some(path.into());
        self
    }

    pub fn env(mut self, env: HashMap<String, String>) -> Self {
        self.env = Some(env);
        self
    }

    pub fn log_level(mut self, level: LogLevel) -> Self {
        self.log_level = Some(level);
        self
    }
}


/// Options for `receive()` and `receive_any()`.
#[derive(Debug, Clone)]
pub struct ReceiveOptions {
    /// Timeout in milliseconds. Default: 60,000.
    pub timeout: Option<u64>,
    /// Poll interval in milliseconds. Default: 500.
    pub poll_interval: Option<u64>,
    /// If true, return all unread messages, not just the first one.
    pub all: Option<bool>,
}

impl Default for ReceiveOptions {
    fn default() -> Self {
        Self {
            timeout: None,
            poll_interval: None,
            all: None,
        }
    }
}

// ─── Events ──────────────────────────────────────────────────────────────────

/// Events emitted by the controller.
#[derive(Debug, Clone)]
pub enum ControllerEvent {
    Message {
        agent_name: String,
        message: InboxMessage,
    },
    Idle {
        agent_name: String,
    },
    ShutdownApproved {
        agent_name: String,
        message: ShutdownApprovedMessage,
    },
    PlanApprovalRequest {
        agent_name: String,
        message: PlanApprovalRequestMessage,
    },
    PermissionRequest {
        agent_name: String,
        message: PermissionRequestMessage,
    },
    TaskCompleted {
        task: TaskFile,
    },
    AgentSpawned {
        agent_name: String,
        pid: u32,
    },
    AgentExited {
        agent_name: String,
        code: Option<i32>,
    },
    Error {
        error: String,
    },
}

// ─── Logger ──────────────────────────────────────────────────────────────────

/// Log level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug = 0,
    Info = 1,
    Warn = 2,
    Error = 3,
    Silent = 4,
}

impl Default for LogLevel {
    fn default() -> Self {
        Self::Info
    }
}

impl From<&str> for LogLevel {
    fn from(s: &str) -> Self {
        match s {
            "debug" => Self::Debug,
            "info" => Self::Info,
            "warn" => Self::Warn,
            "error" => Self::Error,
            "silent" => Self::Silent,
            _ => Self::Info,
        }
    }
}

// ─── Errors ──────────────────────────────────────────────────────────────────

#[derive(Debug, thiserror::Error)]
pub enum ControllerError {
    #[error("Controller not initialized. Call init() first.")]
    NotInitialized,

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Timeout ({0}ms) waiting for message from \"{1}\"")]
    ReceiveTimeout(u64, String),

    #[error("Timeout ({0}ms) waiting for any message")]
    ReceiveAnyTimeout(u64),

    #[error("Task #{0} not found")]
    TaskNotFound(String),

    #[error("Team \"{0}\" does not exist (no config.json)")]
    TeamNotFound(String),

    #[error("Timeout waiting for task #{0} to reach \"{1}\"")]
    TaskWaitTimeout(String, String),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("{0}")]
    Other(String),
}
