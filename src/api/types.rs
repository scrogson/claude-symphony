use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ─── Request Bodies ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct InitSessionBody {
    #[serde(rename = "teamName")]
    pub team_name: Option<String>,
    pub cwd: Option<String>,
    #[serde(rename = "claudeBinary")]
    pub claude_binary: Option<String>,
    pub env: Option<HashMap<String, String>>,
    #[serde(rename = "logLevel")]
    pub log_level: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpawnAgentBody {
    pub name: String,
    #[serde(rename = "type")]
    pub agent_type: Option<String>,
    pub model: Option<String>,
    pub cwd: Option<String>,
    pub permissions: Option<Vec<String>>,
    pub env: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendMessageBody {
    pub message: String,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BroadcastBody {
    pub message: String,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApprovePlanBody {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub approve: Option<bool>,
    pub feedback: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApprovePermissionBody {
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub approve: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTaskBody {
    pub subject: String,
    pub description: String,
    #[serde(rename = "activeForm")]
    pub active_form: Option<String>,
    pub owner: Option<String>,
    pub status: Option<String>,
    pub blocks: Option<Vec<String>>,
    #[serde(rename = "blockedBy")]
    pub blocked_by: Option<Vec<String>>,
    pub metadata: Option<HashMap<String, serde_json::Value>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateTaskBody {
    pub subject: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "activeForm")]
    pub active_form: Option<String>,
    pub owner: Option<String>,
    pub status: Option<String>,
    pub blocks: Option<Vec<String>>,
    #[serde(rename = "blockedBy")]
    pub blocked_by: Option<Vec<String>>,
    pub metadata: Option<HashMap<String, serde_json::Value>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssignTaskBody {
    pub agent: String,
}

// ─── Response Types ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct ApiError {
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentResponse {
    pub name: String,
    #[serde(rename = "type")]
    pub agent_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionResponse {
    pub initialized: bool,
    #[serde(rename = "teamName")]
    pub team_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthResponse {
    pub status: String,
    pub uptime: u64,
    pub session: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OkResponse {
    pub ok: bool,
}

// ─── Actions ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct UnassignedTask {
    pub id: String,
    pub subject: String,
    pub description: String,
    pub status: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionsResponse {
    pub pending: usize,
    pub approvals: Vec<PendingApproval>,
    #[serde(rename = "unassignedTasks")]
    pub unassigned_tasks: Vec<UnassignedTask>,
    #[serde(rename = "idleAgents")]
    pub idle_agents: Vec<IdleAgent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingApproval {
    #[serde(rename = "type")]
    pub approval_type: String,
    pub agent: String,
    #[serde(rename = "requestId")]
    pub request_id: String,
    pub timestamp: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none", rename = "planContent")]
    pub plan_content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "toolName")]
    pub tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IdleAgent {
    pub name: String,
    #[serde(rename = "type")]
    pub agent_type: String,
    #[serde(rename = "idleSince")]
    pub idle_since: String,
    pub action: String,
}

// ─── API Options ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct CreateApiOptions {
    /// Base path prefix for all routes (e.g. "/api/v1").
    /// Defaults to empty (no prefix).
    pub base_path: Option<String>,
    /// Enable CORS. Default: true.
    pub cors: Option<bool>,
}

impl Default for CreateApiOptions {
    fn default() -> Self {
        Self {
            base_path: None,
            cors: None,
        }
    }
}
