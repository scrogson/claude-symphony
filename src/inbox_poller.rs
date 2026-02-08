use crate::inbox::{parse_message, read_unread};
use crate::logger::Logger;
use crate::types::{ControllerEvent, InboxMessage, StructuredMessage};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use tokio::task::JoinHandle;
use tokio::time::{self, Duration};

/// A single poll event: the raw inbox message plus its parsed structured form.
#[derive(Debug, Clone)]
pub struct PollEvent {
    pub raw: InboxMessage,
    pub parsed: StructuredMessage,
}

/// Polls an agent's inbox for new messages.
/// Used by the controller to watch its own inbox for responses from agents.
pub struct InboxPoller {
    team_name: String,
    agent_name: String,
    interval_ms: u64,
    log: Logger,
    handle: Arc<Mutex<Option<JoinHandle<()>>>>,
    event_tx: broadcast::Sender<ControllerEvent>,
}

impl InboxPoller {
    pub fn new(
        team_name: String,
        agent_name: String,
        logger: Logger,
        interval_ms: Option<u64>,
        event_tx: broadcast::Sender<ControllerEvent>,
    ) -> Self {
        Self {
            team_name,
            agent_name,
            interval_ms: interval_ms.unwrap_or(500),
            log: logger,
            handle: Arc::new(Mutex::new(None)),
            event_tx,
        }
    }

    /// Start polling in a background tokio task.
    pub async fn start(&self) {
        let mut guard = self.handle.lock().await;
        if guard.is_some() {
            return;
        }

        let team_name = self.team_name.clone();
        let agent_name = self.agent_name.clone();
        let interval = self.interval_ms;
        let log = self.log.clone();
        let tx = self.event_tx.clone();

        log.debug(&format!(
            "Starting inbox poller for \"{agent_name}\" (interval={interval}ms)"
        ));

        let handle = tokio::spawn(async move {
            let mut ticker = time::interval(Duration::from_millis(interval));
            loop {
                ticker.tick().await;
                if let Err(e) = Self::poll_once(&team_name, &agent_name, &log, &tx) {
                    log.error(&format!("Inbox poll error: {e}"));
                }
            }
        });

        *guard = Some(handle);
    }

    /// Stop polling.
    pub async fn stop(&self) {
        let mut guard = self.handle.lock().await;
        if let Some(handle) = guard.take() {
            handle.abort();
            self.log
                .debug(&format!("Stopped inbox poller for \"{}\"", self.agent_name));
        }
    }

    /// Poll once for new messages and emit events.
    fn poll_once(
        team_name: &str,
        agent_name: &str,
        log: &Logger,
        tx: &broadcast::Sender<ControllerEvent>,
    ) -> Result<Vec<PollEvent>, crate::types::ControllerError> {
        let unread = read_unread(team_name, agent_name)?;
        if unread.is_empty() {
            return Ok(Vec::new());
        }

        let events: Vec<PollEvent> = unread
            .into_iter()
            .map(|raw| {
                let parsed = parse_message(&raw);
                PollEvent { raw, parsed }
            })
            .collect();

        for event in &events {
            let from = event.raw.from.clone();
            let controller_event = match &event.parsed {
                StructuredMessage::IdleNotification(_) => {
                    ControllerEvent::Idle { agent_name: from }
                }
                StructuredMessage::ShutdownApproved(msg) => {
                    log.info(&format!(
                        "Shutdown approved by \"{}\" (requestId={})",
                        from, msg.request_id
                    ));
                    ControllerEvent::ShutdownApproved {
                        agent_name: from,
                        message: msg.clone(),
                    }
                }
                StructuredMessage::PlanApprovalRequest(msg) => {
                    log.info(&format!(
                        "Plan approval request from \"{}\" (requestId={})",
                        from, msg.request_id
                    ));
                    ControllerEvent::PlanApprovalRequest {
                        agent_name: from,
                        message: msg.clone(),
                    }
                }
                StructuredMessage::PermissionRequest(msg) => {
                    log.info(&format!(
                        "Permission request from \"{}\": {} (requestId={})",
                        from, msg.tool_name, msg.request_id
                    ));
                    ControllerEvent::PermissionRequest {
                        agent_name: from,
                        message: msg.clone(),
                    }
                }
                _ => ControllerEvent::Message {
                    agent_name: from,
                    message: event.raw.clone(),
                },
            };

            // Best-effort send; if no receivers, that's ok.
            let _ = tx.send(controller_event);
        }

        Ok(events)
    }
}
