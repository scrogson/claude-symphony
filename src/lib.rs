//! # claude-symphony
//!
//! Programmatic API to pilot Claude Code agents via the internal
//! teams/inbox/tasks filesystem protocol.
//!
//! This crate lets you spawn, orchestrate, and control real Claude Code CLI
//! instances from Rust code. Agents communicate through inbox files on disk,
//! and the controller manages their lifecycle, messaging, and task assignment.
//!
//! ## Quick Start
//!
//! ```rust,no_run
//! use claude_symphony::{ClaudeCodeController, ControllerOptions, SpawnAgentOptions};
//! use std::sync::Arc;
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let ctrl = Arc::new(ClaudeCodeController::new(
//!         ControllerOptions::new().team_name("my-project"),
//!     ));
//!     ctrl.init().await?;
//!
//!     let agent = ctrl.spawn_agent(
//!         SpawnAgentOptions::new("coder").model("sonnet"),
//!     ).await?;
//!
//!     // Send a message and wait for a response
//!     let answer = agent.ask("What is 2+2?", None).await?;
//!     println!("{answer}");
//!
//!     ctrl.shutdown().await?;
//!     Ok(())
//! }
//! ```

// Core modules
pub mod types;
pub mod paths;
pub mod logger;
pub mod inbox;
pub mod inbox_poller;
pub mod team_manager;
pub mod task_manager;
pub mod process_manager;
pub mod agent_handle;
pub mod controller;

// API module (behind feature flag)
#[cfg(feature = "api")]
pub mod api;

// Re-exports for convenience
pub use controller::ClaudeCodeController;
pub use agent_handle::AgentHandle;
pub use team_manager::TeamManager;
pub use task_manager::{TaskManager, CreateTaskInput, UpdateTaskInput};
pub use process_manager::ProcessManager;
pub use inbox_poller::InboxPoller;
pub use inbox::{write_inbox, read_inbox, read_unread, parse_message};
pub use logger::Logger;
pub use types::*;
