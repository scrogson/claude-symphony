pub mod action_tracker;
pub mod routes;
pub mod types;

use crate::controller::ClaudeCodeController;
use action_tracker::ActionTracker;
use routes::{build_routes, ApiState};
use std::sync::Arc;
use tokio::sync::Mutex;
use tower_http::cors::{Any, CorsLayer};

/// Create a standalone Axum router that exposes a `ClaudeCodeController` as a REST API.
///
/// **Mode 1 – Pre-initialized controller:**
/// Pass an already-initialized controller. The API is ready to use immediately.
///
/// **Mode 2 – Lazy init via API:**
/// Pass `None`. Use `POST /session/init` to create a session.
pub async fn create_api(
    controller: Option<Arc<ClaudeCodeController>>,
    options: Option<types::CreateApiOptions>,
) -> axum::Router {
    let options = options.unwrap_or_default();
    let tracker = ActionTracker::new();

    // If a controller was provided, attach the tracker immediately
    if let Some(ref ctrl) = controller {
        let rx = ctrl.subscribe();
        tracker.attach(rx).await;
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let state = Arc::new(Mutex::new(ApiState {
        controller,
        tracker,
        owned: false,
        init_lock: false,
        start_time: now,
    }));

    let router = build_routes(state);

    // CORS: enabled by default
    if options.cors.unwrap_or(true) {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any);
        router.layer(cors)
    } else {
        router
    }
}

// Re-export types for consumers
pub use action_tracker::ActionTracker as ActionTrackerExport;
pub use types::*;
