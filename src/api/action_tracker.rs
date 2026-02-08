use crate::api::types::{IdleAgent, PendingApproval};
use crate::types::ControllerEvent;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

/// Listens to controller events and maintains an in-memory snapshot
/// of all actions that need attention (approvals, idle agents).
pub struct ActionTracker {
    approvals: Arc<Mutex<HashMap<String, PendingApproval>>>,
    idles: Arc<Mutex<HashMap<String, IdleAgent>>>,
    agent_types: Arc<Mutex<HashMap<String, String>>>,
    task_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl ActionTracker {
    pub fn new() -> Self {
        Self {
            approvals: Arc::new(Mutex::new(HashMap::new())),
            idles: Arc::new(Mutex::new(HashMap::new())),
            agent_types: Arc::new(Mutex::new(HashMap::new())),
            task_handle: Arc::new(Mutex::new(None)),
        }
    }

    /// Start listening to controller events.
    pub async fn attach(&self, mut rx: broadcast::Receiver<ControllerEvent>) {
        // Stop any previous listener
        self.detach().await;

        let approvals = self.approvals.clone();
        let idles = self.idles.clone();
        let agent_types = self.agent_types.clone();

        let handle = tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(event) => {
                        match event {
                            ControllerEvent::PlanApprovalRequest {
                                agent_name,
                                message,
                            } => {
                                let mut approvals = approvals.lock().await;
                                approvals.insert(
                                    message.request_id.clone(),
                                    PendingApproval {
                                        approval_type: "plan".to_string(),
                                        agent: agent_name.clone(),
                                        request_id: message.request_id,
                                        timestamp: message.timestamp,
                                        plan_content: message.plan_content,
                                        action: format!(
                                            "POST /agents/{agent_name}/approve-plan"
                                        ),
                                        tool_name: None,
                                        description: None,
                                    },
                                );
                            }
                            ControllerEvent::PermissionRequest {
                                agent_name,
                                message,
                            } => {
                                let mut approvals = approvals.lock().await;
                                approvals.insert(
                                    message.request_id.clone(),
                                    PendingApproval {
                                        approval_type: "permission".to_string(),
                                        agent: agent_name.clone(),
                                        request_id: message.request_id,
                                        timestamp: message.timestamp,
                                        tool_name: Some(message.tool_name),
                                        description: Some(message.description),
                                        action: format!(
                                            "POST /agents/{agent_name}/approve-permission"
                                        ),
                                        plan_content: None,
                                    },
                                );
                            }
                            ControllerEvent::Idle { agent_name } => {
                                let types = agent_types.lock().await;
                                let agent_type =
                                    types.get(&agent_name).cloned().unwrap_or_else(|| "unknown".to_string());
                                drop(types);
                                let mut idles = idles.lock().await;
                                idles.insert(
                                    agent_name.clone(),
                                    IdleAgent {
                                        name: agent_name.clone(),
                                        agent_type,
                                        idle_since: chrono::Utc::now().to_rfc3339(),
                                        action: format!(
                                            "POST /agents/{agent_name}/messages"
                                        ),
                                    },
                                );
                            }
                            ControllerEvent::Message { agent_name, .. } => {
                                let mut idles = idles.lock().await;
                                idles.remove(&agent_name);
                            }
                            ControllerEvent::AgentSpawned { agent_name, .. } => {
                                let mut idles = idles.lock().await;
                                idles.remove(&agent_name);
                            }
                            ControllerEvent::AgentExited { agent_name, .. } => {
                                let mut idles = idles.lock().await;
                                idles.remove(&agent_name);
                                // Clean up stale approvals from the dead agent
                                let mut approvals = approvals.lock().await;
                                approvals.retain(|_, a| a.agent != agent_name);
                            }
                            _ => {}
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        *self.task_handle.lock().await = Some(handle);
    }

    /// Stop listening.
    pub async fn detach(&self) {
        if let Some(handle) = self.task_handle.lock().await.take() {
            handle.abort();
        }
    }

    /// Track agent type so idle entries have the right type.
    pub async fn register_agent_type(&self, name: &str, agent_type: &str) {
        self.agent_types
            .lock()
            .await
            .insert(name.to_string(), agent_type.to_string());
    }

    /// Remove a resolved approval.
    pub async fn resolve_approval(&self, request_id: &str) {
        self.approvals.lock().await.remove(request_id);
    }

    /// Get pending approvals.
    pub async fn get_pending_approvals(&self) -> Vec<PendingApproval> {
        self.approvals.lock().await.values().cloned().collect()
    }

    /// Get idle agents.
    pub async fn get_idle_agents(&self) -> Vec<IdleAgent> {
        self.idles.lock().await.values().cloned().collect()
    }

    /// Clear all tracked state.
    pub async fn clear(&self) {
        self.detach().await;
        self.approvals.lock().await.clear();
        self.idles.lock().await.clear();
        self.agent_types.lock().await.clear();
    }
}
