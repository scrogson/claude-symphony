use crate::logger::Logger;
use crate::paths::{task_path, tasks_dir};
use crate::types::{ControllerError, TaskFile, TaskStatus};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use tokio::time::{self, Duration};

/// Manages task files in `~/.claude/tasks/{teamName}/`.
pub struct TaskManager {
    team_name: String,
    next_id: u64,
    log: Logger,
}

impl TaskManager {
    pub fn new(team_name: String, logger: Logger) -> Self {
        Self {
            team_name,
            next_id: 1,
            log: logger,
        }
    }

    /// Initialize the task directory. Also scans for existing tasks to set the next ID correctly.
    pub fn init(&mut self) -> Result<(), ControllerError> {
        let dir = tasks_dir(&self.team_name);
        fs::create_dir_all(&dir)?;

        // Scan existing tasks to find the max ID
        let existing = self.list()?;
        if !existing.is_empty() {
            let max_id = existing
                .iter()
                .filter_map(|t| t.id.parse::<u64>().ok())
                .max()
                .unwrap_or(0);
            self.next_id = max_id + 1;
        }

        Ok(())
    }

    /// Create a new task. Returns the assigned task ID.
    pub fn create(&mut self, task: CreateTaskInput) -> Result<String, ControllerError> {
        let id = self.next_id.to_string();
        self.next_id += 1;

        let full = TaskFile {
            id: id.clone(),
            subject: task.subject,
            description: task.description,
            active_form: task.active_form,
            owner: task.owner,
            status: task.status.unwrap_or(TaskStatus::Pending),
            blocks: task.blocks.unwrap_or_default(),
            blocked_by: task.blocked_by.unwrap_or_default(),
            metadata: task.metadata,
        };

        self.write_task(&full)?;
        self.log
            .debug(&format!("Created task #{id}: {}", full.subject));
        Ok(id)
    }

    /// Get a task by ID.
    pub fn get(&self, task_id: &str) -> Result<TaskFile, ControllerError> {
        let path = task_path(&self.team_name, task_id);
        if !path.exists() {
            return Err(ControllerError::TaskNotFound(task_id.to_string()));
        }
        let raw = fs::read_to_string(&path)?;
        let task: TaskFile = serde_json::from_str(&raw)?;
        Ok(task)
    }

    /// Update a task. Merges the provided fields.
    pub fn update(
        &self,
        task_id: &str,
        updates: UpdateTaskInput,
    ) -> Result<TaskFile, ControllerError> {
        let mut task = self.get(task_id)?;

        if let Some(subject) = updates.subject {
            task.subject = subject;
        }
        if let Some(description) = updates.description {
            task.description = description;
        }
        if let Some(active_form) = updates.active_form {
            task.active_form = Some(active_form);
        }
        if let Some(owner) = updates.owner {
            task.owner = Some(owner);
        }
        if let Some(status) = updates.status {
            task.status = status;
        }
        if let Some(blocks) = updates.blocks {
            task.blocks = blocks;
        }
        if let Some(blocked_by) = updates.blocked_by {
            task.blocked_by = blocked_by;
        }
        if let Some(metadata) = updates.metadata {
            task.metadata = Some(metadata);
        }

        self.write_task(&task)?;
        self.log
            .debug(&format!("Updated task #{task_id}: status={}", task.status));
        Ok(task)
    }

    /// Add blocking relationships.
    pub fn add_blocks(
        &self,
        task_id: &str,
        blocked_task_ids: &[String],
    ) -> Result<(), ControllerError> {
        let mut task = self.get(task_id)?;
        let to_add: Vec<String> = blocked_task_ids
            .iter()
            .filter(|id| !task.blocks.contains(id))
            .cloned()
            .collect();
        task.blocks.extend(to_add.clone());
        self.write_task(&task)?;

        // Also update the blockedBy on the other tasks
        for blocked_id in &to_add {
            let mut blocked = self.get(blocked_id)?;
            if !blocked.blocked_by.contains(&task_id.to_string()) {
                blocked.blocked_by.push(task_id.to_string());
                self.write_task(&blocked)?;
            }
        }

        Ok(())
    }

    /// List all tasks.
    pub fn list(&self) -> Result<Vec<TaskFile>, ControllerError> {
        let dir = tasks_dir(&self.team_name);
        if !dir.exists() {
            return Ok(Vec::new());
        }

        let mut tasks: Vec<TaskFile> = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                let raw = fs::read_to_string(&path)?;
                if let Ok(task) = serde_json::from_str::<TaskFile>(&raw) {
                    tasks.push(task);
                }
            }
        }

        tasks.sort_by(|a, b| {
            let a_id: u64 = a.id.parse().unwrap_or(0);
            let b_id: u64 = b.id.parse().unwrap_or(0);
            a_id.cmp(&b_id)
        });

        Ok(tasks)
    }

    /// Delete a task file.
    pub fn delete(&self, task_id: &str) -> Result<(), ControllerError> {
        let path = task_path(&self.team_name, task_id);
        if path.exists() {
            fs::remove_file(&path)?;
            self.log.debug(&format!("Deleted task #{task_id}"));
        }
        Ok(())
    }

    /// Wait for a task to reach a target status.
    pub async fn wait_for(
        &self,
        task_id: &str,
        target_status: TaskStatus,
        timeout_ms: Option<u64>,
        poll_interval_ms: Option<u64>,
    ) -> Result<TaskFile, ControllerError> {
        let timeout = timeout_ms.unwrap_or(300_000);
        let interval = poll_interval_ms.unwrap_or(1_000);
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout);

        loop {
            let task = self.get(task_id)?;
            if task.status == target_status {
                return Ok(task);
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(ControllerError::TaskWaitTimeout(
                    task_id.to_string(),
                    target_status.to_string(),
                ));
            }
            time::sleep(Duration::from_millis(interval)).await;
        }
    }

    fn write_task(&self, task: &TaskFile) -> Result<(), ControllerError> {
        let path = task_path(&self.team_name, &task.id);
        let serialized = serde_json::to_string_pretty(task)?;
        fs::write(path, serialized)?;
        Ok(())
    }
}

/// Input for creating a new task (without auto-generated fields).
#[derive(Debug, Clone)]
pub struct CreateTaskInput {
    pub subject: String,
    pub description: String,
    pub active_form: Option<String>,
    pub owner: Option<String>,
    pub status: Option<TaskStatus>,
    pub blocks: Option<Vec<String>>,
    pub blocked_by: Option<Vec<String>>,
    pub metadata: Option<HashMap<String, Value>>,
}

/// Input for updating an existing task (all fields optional).
#[derive(Debug, Clone, Default)]
pub struct UpdateTaskInput {
    pub subject: Option<String>,
    pub description: Option<String>,
    pub active_form: Option<String>,
    pub owner: Option<String>,
    pub status: Option<TaskStatus>,
    pub blocks: Option<Vec<String>>,
    pub blocked_by: Option<Vec<String>>,
    pub metadata: Option<HashMap<String, Value>>,
}
