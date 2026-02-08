use crate::logger::Logger;
use crate::paths::inbox_path;
use crate::types::{ControllerError, InboxMessage, StructuredMessage, PlainTextMessage};
use fs2::FileExt;
use std::fs::{self, OpenOptions};
use std::path::Path;

/// Ensure the parent directory exists.
fn ensure_dir(file_path: &Path) -> Result<(), ControllerError> {
    if let Some(parent) = file_path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

/// Ensure the inbox file exists (create with `[]` if missing).
fn ensure_file(file_path: &Path) -> Result<(), ControllerError> {
    ensure_dir(file_path)?;
    if !file_path.exists() {
        fs::write(file_path, "[]")?;
    }
    Ok(())
}

/// Write a message to an agent's inbox with file-locking.
pub fn write_inbox(
    team_name: &str,
    agent_name: &str,
    from: &str,
    text: &str,
    timestamp: &str,
    summary: Option<&str>,
    logger: &Logger,
) -> Result<(), ControllerError> {
    let path = inbox_path(team_name, agent_name);
    ensure_file(&path)?;

    let file = OpenOptions::new().read(true).write(true).open(&path)?;
    file.lock_exclusive()?;

    let result = (|| -> Result<(), ControllerError> {
        let raw = fs::read_to_string(&path)?;
        let mut messages: Vec<InboxMessage> = serde_json::from_str(&raw).unwrap_or_default();
        messages.push(InboxMessage {
            from: from.to_string(),
            text: text.to_string(),
            timestamp: timestamp.to_string(),
            color: None,
            read: false,
            summary: summary.map(|s| s.to_string()),
        });
        let serialized = serde_json::to_string_pretty(&messages)?;
        fs::write(&path, serialized)?;
        logger.debug(&format!("Wrote message to inbox {agent_name} from {from}"));
        Ok(())
    })();

    file.unlock()?;
    result
}

/// Read all messages from an agent's inbox.
pub fn read_inbox(
    team_name: &str,
    agent_name: &str,
) -> Result<Vec<InboxMessage>, ControllerError> {
    let path = inbox_path(team_name, agent_name);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path)?;
    let messages: Vec<InboxMessage> = serde_json::from_str(&raw).unwrap_or_default();
    Ok(messages)
}

/// Read unread messages from an agent's inbox and mark them as read.
pub fn read_unread(
    team_name: &str,
    agent_name: &str,
) -> Result<Vec<InboxMessage>, ControllerError> {
    let path = inbox_path(team_name, agent_name);
    if !path.exists() {
        return Ok(Vec::new());
    }

    let file = OpenOptions::new().read(true).write(true).open(&path)?;
    file.lock_exclusive()?;

    let result = (|| -> Result<Vec<InboxMessage>, ControllerError> {
        let raw = fs::read_to_string(&path)?;
        let mut messages: Vec<InboxMessage> = serde_json::from_str(&raw).unwrap_or_default();

        let unread: Vec<InboxMessage> = messages.iter().filter(|m| !m.read).cloned().collect();
        if unread.is_empty() {
            return Ok(Vec::new());
        }

        // Mark all as read
        for m in messages.iter_mut() {
            m.read = true;
        }
        let serialized = serde_json::to_string_pretty(&messages)?;
        fs::write(&path, serialized)?;
        Ok(unread)
    })();

    file.unlock()?;
    result
}

/// Parse a structured message from an inbox message's text field.
/// Messages can be either JSON-encoded structured messages or plain text.
pub fn parse_message(msg: &InboxMessage) -> StructuredMessage {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&msg.text) {
        if let Some(obj) = value.as_object() {
            if let Some(type_field) = obj.get("type").and_then(|v| v.as_str()) {
                // Try to deserialize based on the type field
                match type_field {
                    "task_assignment" => {
                        if let Ok(m) = serde_json::from_value(value.clone()) {
                            return StructuredMessage::TaskAssignment(m);
                        }
                    }
                    "shutdown_request" => {
                        if let Ok(m) = serde_json::from_value(value.clone()) {
                            return StructuredMessage::ShutdownRequest(m);
                        }
                    }
                    "shutdown_approved" => {
                        if let Ok(m) = serde_json::from_value(value.clone()) {
                            return StructuredMessage::ShutdownApproved(m);
                        }
                    }
                    "idle_notification" => {
                        if let Ok(m) = serde_json::from_value(value.clone()) {
                            return StructuredMessage::IdleNotification(m);
                        }
                    }
                    "plan_approval_request" => {
                        if let Ok(m) = serde_json::from_value(value.clone()) {
                            return StructuredMessage::PlanApprovalRequest(m);
                        }
                    }
                    "plan_approval_response" => {
                        if let Ok(m) = serde_json::from_value(value.clone()) {
                            return StructuredMessage::PlanApprovalResponse(m);
                        }
                    }
                    "permission_request" => {
                        if let Ok(m) = serde_json::from_value(value.clone()) {
                            return StructuredMessage::PermissionRequest(m);
                        }
                    }
                    "permission_response" => {
                        if let Ok(m) = serde_json::from_value(value.clone()) {
                            return StructuredMessage::PermissionResponse(m);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // Not JSON or unrecognized type → plain text
    StructuredMessage::PlainText(PlainTextMessage {
        text: msg.text.clone(),
    })
}
