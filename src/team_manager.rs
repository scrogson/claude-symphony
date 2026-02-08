use crate::logger::Logger;
use crate::paths::{inboxes_dir, tasks_dir, team_config_path, team_dir};
use crate::types::{ControllerError, TeamConfig, TeamMember};
use std::fs;
use uuid::Uuid;

/// Manages team configuration on disk.
pub struct TeamManager {
    pub team_name: String,
    pub session_id: String,
    log: Logger,
}

impl TeamManager {
    pub fn new(team_name: String, logger: Logger) -> Self {
        Self {
            team_name,
            session_id: Uuid::new_v4().to_string(),
            log: logger,
        }
    }

    /// Create the team directory structure and `config.json`.
    /// The controller registers itself as the lead member.
    pub fn create(
        &self,
        description: Option<&str>,
        cwd: Option<&str>,
    ) -> Result<TeamConfig, ControllerError> {
        let dir = team_dir(&self.team_name);
        let inbox_dir = inboxes_dir(&self.team_name);
        let task_dir = tasks_dir(&self.team_name);

        fs::create_dir_all(&dir)?;
        fs::create_dir_all(&inbox_dir)?;
        fs::create_dir_all(&task_dir)?;

        let lead_name = "controller";
        let lead_agent_id = format!("{lead_name}@{}", self.team_name);
        let working_dir = cwd
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                std::env::current_dir()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|_| ".".to_string())
            });

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;

        let config = TeamConfig {
            name: self.team_name.clone(),
            description: description.map(|s| s.to_string()),
            created_at: now,
            lead_agent_id: lead_agent_id.clone(),
            lead_session_id: self.session_id.clone(),
            members: vec![TeamMember {
                agent_id: lead_agent_id,
                name: lead_name.to_string(),
                agent_type: "controller".to_string(),
                model: None,
                joined_at: now,
                tmux_pane_id: Some(String::new()),
                cwd: working_dir,
                subscriptions: Some(Vec::new()),
            }],
        };

        self.write_config(&config)?;
        self.log
            .info(&format!("Team \"{}\" created", self.team_name));
        Ok(config)
    }

    /// Add a member to the team config.
    pub fn add_member(&self, member: TeamMember) -> Result<(), ControllerError> {
        let mut config = self.get_config()?;
        config.members.retain(|m| m.name != member.name);
        let name = member.name.clone();
        config.members.push(member);
        self.write_config(&config)?;
        self.log
            .debug(&format!("Added member \"{name}\" to team"));
        Ok(())
    }

    /// Remove a member from the team config.
    pub fn remove_member(&self, name: &str) -> Result<(), ControllerError> {
        let mut config = self.get_config()?;
        config.members.retain(|m| m.name != name);
        self.write_config(&config)?;
        self.log
            .debug(&format!("Removed member \"{name}\" from team"));
        Ok(())
    }

    /// Read the current team config.
    pub fn get_config(&self) -> Result<TeamConfig, ControllerError> {
        let path = team_config_path(&self.team_name);
        if !path.exists() {
            return Err(ControllerError::TeamNotFound(self.team_name.clone()));
        }
        let raw = fs::read_to_string(&path)?;
        let config: TeamConfig = serde_json::from_str(&raw)?;
        Ok(config)
    }

    /// Check if the team already exists on disk.
    pub fn exists(&self) -> bool {
        team_config_path(&self.team_name).exists()
    }

    /// Destroy the team: remove all team directories and task directories.
    pub fn destroy(&self) -> Result<(), ControllerError> {
        let dir = team_dir(&self.team_name);
        let task_dir = tasks_dir(&self.team_name);

        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        if task_dir.exists() {
            fs::remove_dir_all(&task_dir)?;
        }
        self.log
            .info(&format!("Team \"{}\" destroyed", self.team_name));
        Ok(())
    }

    fn write_config(&self, config: &TeamConfig) -> Result<(), ControllerError> {
        let path = team_config_path(&self.team_name);
        let serialized = serde_json::to_string_pretty(config)?;
        fs::write(path, serialized)?;
        Ok(())
    }
}
