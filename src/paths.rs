use std::path::PathBuf;

fn claude_dir() -> PathBuf {
    dirs::home_dir()
        .expect("could not determine home directory")
        .join(".claude")
}

pub fn teams_dir() -> PathBuf {
    claude_dir().join("teams")
}

pub fn team_dir(team_name: &str) -> PathBuf {
    teams_dir().join(team_name)
}

pub fn team_config_path(team_name: &str) -> PathBuf {
    team_dir(team_name).join("config.json")
}

pub fn inboxes_dir(team_name: &str) -> PathBuf {
    team_dir(team_name).join("inboxes")
}

pub fn inbox_path(team_name: &str, agent_name: &str) -> PathBuf {
    inboxes_dir(team_name).join(format!("{agent_name}.json"))
}

pub fn tasks_base_dir() -> PathBuf {
    claude_dir().join("tasks")
}

pub fn tasks_dir(team_name: &str) -> PathBuf {
    tasks_base_dir().join(team_name)
}

pub fn task_path(team_name: &str, task_id: &str) -> PathBuf {
    tasks_dir(team_name).join(format!("{task_id}.json"))
}
