use crate::types::{ControllerError, InboxMessage, ReceiveOptions};
use std::sync::Arc;

/// Interface for the controller methods that AgentHandle needs.
/// This avoids a circular dependency with the full controller.
#[async_trait::async_trait]
pub trait AgentController: Send + Sync {
    async fn send_message(
        &self,
        agent_name: &str,
        message: &str,
        summary: Option<&str>,
    ) -> Result<(), ControllerError>;

    async fn receive_messages(
        &self,
        agent_name: &str,
        opts: Option<ReceiveOptions>,
    ) -> Result<Vec<InboxMessage>, ControllerError>;

    async fn kill_agent(&self, agent_name: &str) -> Result<(), ControllerError>;

    async fn send_shutdown_request(&self, agent_name: &str) -> Result<(), ControllerError>;

    async fn is_agent_running(&self, agent_name: &str) -> bool;
}

/// Proxy object for interacting with a specific agent.
pub struct AgentHandle {
    controller: Arc<dyn AgentController>,
    pub name: String,
    pub pid: Option<u32>,
}

impl AgentHandle {
    pub fn new(controller: Arc<dyn AgentController>, name: String, pid: Option<u32>) -> Self {
        Self {
            controller,
            name,
            pid,
        }
    }

    /// Send a message to this agent.
    pub async fn send(&self, message: &str, summary: Option<&str>) -> Result<(), ControllerError> {
        self.controller
            .send_message(&self.name, message, summary)
            .await
    }

    /// Wait for a response from this agent.
    /// Returns the text of the first unread plain-text message.
    pub async fn receive(&self, opts: Option<ReceiveOptions>) -> Result<String, ControllerError> {
        let messages = self
            .controller
            .receive_messages(&self.name, opts)
            .await?;
        let texts: Vec<&str> = messages.iter().map(|m| m.text.as_str()).collect();
        Ok(texts.join("\n"))
    }

    /// Send a message and wait for the response.
    pub async fn ask(
        &self,
        question: &str,
        opts: Option<ReceiveOptions>,
    ) -> Result<String, ControllerError> {
        self.send(question, None).await?;
        self.receive(opts).await
    }

    /// Check if the agent process is still running.
    pub async fn is_running(&self) -> bool {
        self.controller.is_agent_running(&self.name).await
    }

    /// Request the agent to shut down gracefully.
    pub async fn shutdown(&self) -> Result<(), ControllerError> {
        self.controller.send_shutdown_request(&self.name).await
    }

    /// Force-kill the agent process.
    pub async fn kill(&self) -> Result<(), ControllerError> {
        self.controller.kill_agent(&self.name).await
    }

    /// Async iterator for agent events (messages from this agent).
    /// Polls the controller's inbox for messages from this agent.
    pub async fn events(
        &self,
        poll_interval_ms: Option<u64>,
        timeout_ms: Option<u64>,
    ) -> AgentEventStream {
        AgentEventStream {
            controller: self.controller.clone(),
            agent_name: self.name.clone(),
            poll_interval_ms: poll_interval_ms.unwrap_or(500),
            timeout_ms: timeout_ms.unwrap_or(0),
            started_at: tokio::time::Instant::now(),
        }
    }
}

/// Async stream of messages from a specific agent.
pub struct AgentEventStream {
    controller: Arc<dyn AgentController>,
    agent_name: String,
    poll_interval_ms: u64,
    timeout_ms: u64,
    started_at: tokio::time::Instant,
}

impl AgentEventStream {
    /// Get the next batch of messages, or `None` if the agent has stopped
    /// or timeout has been reached.
    pub async fn next(&self) -> Option<Vec<InboxMessage>> {
        let deadline = if self.timeout_ms > 0 {
            Some(self.started_at + tokio::time::Duration::from_millis(self.timeout_ms))
        } else {
            None
        };

        if let Some(deadline) = deadline {
            if tokio::time::Instant::now() >= deadline {
                return None;
            }
        }

        match self
            .controller
            .receive_messages(
                &self.agent_name,
                Some(ReceiveOptions {
                    timeout: Some(self.poll_interval_ms),
                    poll_interval: Some(self.poll_interval_ms),
                    all: None,
                }),
            )
            .await
        {
            Ok(messages) if !messages.is_empty() => Some(messages),
            _ => {
                if !self.controller.is_agent_running(&self.agent_name).await {
                    return None;
                }
                Some(Vec::new())
            }
        }
    }
}
