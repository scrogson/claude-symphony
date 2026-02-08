# claude-symphony

**Spawn, orchestrate, and control Claude Code agents — programmatically, from Rust.**

[![Crates.io](https://img.shields.io/crates/v/claude-symphony)](https://crates.io/crates/claude-symphony)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

> Control real Claude Code instances through a **REST API** or a **Rust SDK**.
> Spawn agents, send them messages, assign tasks, approve plans — from your code.

---

## What it does

Spawns real Claude Code CLI processes in PTYs and communicates with them through Claude Code's internal filesystem-based inbox protocol. Supports multiple concurrent agents, task assignment, plan/permission approval, and event subscriptions.

- Multi-agent orchestration with async Rust
- REST API via Axum (behind `api` feature flag)
- Task lifecycle management
- Broadcast messaging
- Safe concurrent inbox access with file locking

---

## Install

```toml
[dependencies]
claude-symphony = "0.1"

# With REST API support:
claude-symphony = { version = "0.1", features = ["api"] }
```

**Prerequisite:** [Claude Code CLI](https://docs.anthropic.com/en/docs/claude-code) v2.1.34+

---

## Quick Start

```rust
use claude_symphony::{ClaudeCodeController, ControllerOptions, SpawnAgentOptions};
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ctrl = Arc::new(ClaudeCodeController::new(
        ControllerOptions::new().team_name("my-project"),
    ));
    ctrl.init().await?;

    let agent = ctrl.spawn_agent(
        SpawnAgentOptions::new("coder").model("sonnet"),
    ).await?;

    tokio::time::sleep(std::time::Duration::from_secs(10)).await;

    let answer = agent.ask(
        "Read Cargo.toml and tell me the project name. Reply using SendMessage.",
        None,
    ).await?;
    println!("{answer}");

    ctrl.shutdown().await?;
    Ok(())
}
```

---

## REST API

Enable with `features = ["api"]`:

```rust
use claude_symphony::api::create_api;

#[tokio::main]
async fn main() {
    let app = create_api(None, None).await;
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
```

### Endpoints

#### Session

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/health` | Server health & uptime |
| `GET` | `/session` | Current session info |
| `POST` | `/session/init` | Initialize a new controller session |
| `POST` | `/session/shutdown` | Shut down the controller |

#### Agents

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/agents` | List all agents |
| `POST` | `/agents` | Spawn a new agent |
| `GET` | `/agents/:name` | Get agent details |
| `POST` | `/agents/:name/messages` | Send a message to an agent |
| `POST` | `/agents/:name/kill` | Force-kill an agent |
| `POST` | `/agents/:name/shutdown` | Request graceful shutdown |
| `POST` | `/agents/:name/approve-plan` | Approve or reject a plan |
| `POST` | `/agents/:name/approve-permission` | Approve or deny tool use |

#### Tasks

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/tasks` | List all tasks |
| `POST` | `/tasks` | Create a new task |
| `GET` | `/tasks/:id` | Get task details |
| `PATCH` | `/tasks/:id` | Update a task |
| `DELETE` | `/tasks/:id` | Delete a task |
| `POST` | `/tasks/:id/assign` | Assign task to an agent |

#### Actions

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/actions` | All pending actions |
| `GET` | `/actions/approvals` | Pending approval requests |
| `GET` | `/actions/tasks` | Unassigned tasks |
| `GET` | `/actions/idle-agents` | Idle agents |

#### Broadcasting

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/broadcast` | Send a message to all agents |

---

## Rust SDK

### Controller

```rust
use claude_symphony::{ClaudeCodeController, ControllerOptions};
use std::sync::Arc;

let ctrl = Arc::new(ClaudeCodeController::new(
    ControllerOptions::new()
        .team_name("my-team")
        .cwd("/path/to/project")
        .claude_binary("claude")
        .env([("ANTHROPIC_BASE_URL".into(), "https://proxy.example.com".into())].into())
        .log_level(claude_symphony::LogLevel::Info),
));

ctrl.init().await?;
// ... use the controller ...
ctrl.shutdown().await?;
```

### Spawning Agents

```rust
use claude_symphony::{SpawnAgentOptions, AgentType};

let agent = ctrl.spawn_agent(
    SpawnAgentOptions::new("coder")
        .agent_type(AgentType::GeneralPurpose)
        .model("sonnet")
        .cwd("/specific/directory")
        .permissions(vec!["Bash".into(), "Read".into(), "Write".into()])
        .env([("MY_VAR".into(), "value".into())].into()),
).await?;
```

### AgentHandle

```rust
// Send and receive
agent.send("Analyze the codebase structure.", None).await?;
let response = agent.receive(None).await?;

// Or use ask() for send + receive
let answer = agent.ask("What framework is this project using?", None).await?;

// Lifecycle
let running = agent.is_running().await;
agent.shutdown().await?;  // graceful
agent.kill().await?;       // force
```

### Messaging

```rust
// Direct messaging
ctrl.send("agent-name", "Your instructions here", Some("optional summary")).await?;

// Broadcast to all agents
ctrl.broadcast("Everyone stop and report status.", None).await?;

// Wait for a response
let messages = ctrl.receive("agent-name", None).await?;
```

### Task Management

```rust
use claude_symphony::CreateTaskInput;

let task_id = ctrl.create_task(CreateTaskInput {
    subject: "Add input validation".to_string(),
    description: "Add zod schemas to all API endpoints".to_string(),
    owner: Some("coder".to_string()),
    ..Default::default() // not available, fill in None/defaults
}).await?;

ctrl.assign_task(&task_id, "coder").await?;
let task = ctrl.wait_for_task(&task_id, Some(120_000)).await?;
```

### Events

```rust
let mut rx = ctrl.subscribe();
tokio::spawn(async move {
    while let Ok(event) = rx.recv().await {
        match event {
            ControllerEvent::Message { agent_name, message } => {
                println!("[{agent_name}] {}", message.text);
            }
            ControllerEvent::PlanApprovalRequest { agent_name, message } => {
                println!("{agent_name} wants to execute a plan");
                // approve via ctrl.send_plan_approval(...)
            }
            ControllerEvent::AgentSpawned { agent_name, pid } => {
                println!("{agent_name} started (pid: {pid})");
            }
            ControllerEvent::AgentExited { agent_name, code } => {
                println!("{agent_name} exited (code: {code:?})");
            }
            _ => {}
        }
    }
});
```

---

## How It Works

Claude Code has an internal "teammate" protocol that uses the filesystem for communication. This crate creates the required files, spawns real Claude Code CLI processes via PTY, and communicates through inbox files.

```
~/.claude/
├── teams/{team_name}/
│   ├── config.json
│   └── inboxes/
│       ├── controller.json
│       ├── agent-1.json
│       └── agent-2.json
└── tasks/{team_name}/
    ├── 1.json
    └── 2.json
```

**Architecture:**

```
ClaudeCodeController
├── TeamManager        → Team config CRUD
├── TaskManager        → Task lifecycle management
├── ProcessManager     → PTY-based process spawning
├── InboxPoller        → Polls controller inbox for agent messages
└── AgentHandle[]      → Per-agent convenience wrappers
```

---

## Development

```bash
cargo build                    # build library
cargo build --features api     # build with REST API
cargo test                     # run tests
cargo clippy                   # lint
cargo doc --open               # generate docs
```

---

## License

MIT
