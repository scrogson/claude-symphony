use crate::api::action_tracker::ActionTracker;
use crate::api::types::*;
use crate::controller::ClaudeCodeController;
use crate::task_manager::{CreateTaskInput, UpdateTaskInput};
use crate::types::{
    AgentType, ControllerError, ControllerOptions, LogLevel, SpawnAgentOptions, TaskStatus,
};
use axum::{
    extract::{Json, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, patch, post},
    Router,
};
use regex::Regex;
use std::sync::Arc;
use tokio::sync::Mutex;

// ─── Validation ──────────────────────────────────────────────────────────────

fn validate_name(value: &str, field: &str) -> Result<(), (StatusCode, Json<ApiError>)> {
    let re = Regex::new(r"^[a-zA-Z0-9_-]{1,64}$").unwrap();
    if !re.is_match(value) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiError {
                error: format!(
                    "{field} must be 1-64 alphanumeric characters, hyphens, or underscores"
                ),
            }),
        ));
    }
    Ok(())
}

fn validate_task_id(value: &str) -> Result<(), (StatusCode, Json<ApiError>)> {
    let re = Regex::new(r"^[0-9]{1,10}$").unwrap();
    if !re.is_match(value) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiError {
                error: "task id must be a numeric string (1-10 digits)".to_string(),
            }),
        ));
    }
    Ok(())
}

fn is_not_found_error(err: &ControllerError) -> bool {
    matches!(err, ControllerError::TaskNotFound(_) | ControllerError::TeamNotFound(_))
}

// ─── State ───────────────────────────────────────────────────────────────────

pub struct ApiState {
    pub controller: Option<Arc<ClaudeCodeController>>,
    pub tracker: ActionTracker,
    /// True if the controller was created via POST /session/init.
    pub owned: bool,
    /// Prevents concurrent session init/shutdown.
    pub init_lock: bool,
    pub start_time: u64,
}

impl ApiState {
    fn get_controller(&self) -> Result<Arc<ClaudeCodeController>, (StatusCode, Json<ApiError>)> {
        self.controller.clone().ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(ApiError {
                    error: "No active session. Call POST /session/init first.".to_string(),
                }),
            )
        })
    }
}

type SharedState = Arc<Mutex<ApiState>>;

// ─── Routes ──────────────────────────────────────────────────────────────────

pub fn build_routes(state: SharedState) -> Router {
    Router::new()
        // Health
        .route("/health", get(health_handler))
        // Session
        .route("/session", get(session_get_handler))
        .route("/session/init", post(session_init_handler))
        .route("/session/shutdown", post(session_shutdown_handler))
        // Actions
        .route("/actions", get(actions_handler))
        .route("/actions/approvals", get(actions_approvals_handler))
        .route("/actions/tasks", get(actions_tasks_handler))
        .route("/actions/idle-agents", get(actions_idle_handler))
        // Agents
        .route("/agents", get(agents_list_handler))
        .route("/agents", post(agents_spawn_handler))
        .route("/agents/{name}", get(agent_get_handler))
        .route("/agents/{name}/messages", post(agent_message_handler))
        .route("/agents/{name}/kill", post(agent_kill_handler))
        .route("/agents/{name}/shutdown", post(agent_shutdown_handler))
        .route("/agents/{name}/approve-plan", post(agent_approve_plan_handler))
        .route(
            "/agents/{name}/approve-permission",
            post(agent_approve_permission_handler),
        )
        // Broadcast
        .route("/broadcast", post(broadcast_handler))
        // Tasks
        .route("/tasks", get(tasks_list_handler))
        .route("/tasks", post(tasks_create_handler))
        .route("/tasks/{id}", get(task_get_handler))
        .route("/tasks/{id}", patch(task_update_handler))
        .route("/tasks/{id}", delete(task_delete_handler))
        .route("/tasks/{id}/assign", post(task_assign_handler))
        .with_state(state)
}

// ─── Handler Implementations ─────────────────────────────────────────────────

async fn health_handler(
    State(state): State<SharedState>,
) -> impl IntoResponse {
    let s = state.lock().await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    Json(HealthResponse {
        status: "ok".to_string(),
        uptime: now.saturating_sub(s.start_time),
        session: s.controller.is_some(),
    })
}

async fn session_get_handler(
    State(state): State<SharedState>,
) -> impl IntoResponse {
    let s = state.lock().await;
    if let Some(ref ctrl) = s.controller {
        Json(SessionResponse {
            initialized: true,
            team_name: ctrl.team_name.clone(),
        })
    } else {
        Json(SessionResponse {
            initialized: false,
            team_name: String::new(),
        })
    }
}

async fn session_init_handler(
    State(state): State<SharedState>,
    Json(body): Json<InitSessionBody>,
) -> Result<(StatusCode, Json<SessionResponse>), (StatusCode, Json<ApiError>)> {
    let mut s = state.lock().await;
    if s.init_lock {
        return Err((
            StatusCode::CONFLICT,
            Json(ApiError {
                error: "Session init already in progress".to_string(),
            }),
        ));
    }
    s.init_lock = true;

    // Validate team name if provided
    if let Some(ref name) = body.team_name {
        validate_name(name, "teamName")?;
    }

    // Shutdown existing session if owned
    if let Some(ref old_ctrl) = s.controller.take() {
        s.tracker.clear().await;
        if s.owned {
            let _ = old_ctrl.shutdown().await;
        }
    }
    s.controller = None;

    let log_level = body
        .log_level
        .as_deref()
        .map(LogLevel::from)
        .unwrap_or(LogLevel::Info);

    let ctrl = Arc::new(ClaudeCodeController::new(ControllerOptions {
        team_name: body.team_name,
        cwd: body.cwd,
        claude_binary: body.claude_binary,
        env: body.env,
        log_level: Some(log_level),
    }));

    match ctrl.init().await {
        Ok(()) => {}
        Err(e) => {
            let _ = ctrl.shutdown().await;
            s.init_lock = false;
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            ));
        }
    }

    let team_name = ctrl.team_name.clone();
    let rx = ctrl.subscribe();
    s.tracker.attach(rx).await;
    s.controller = Some(ctrl);
    s.owned = true;
    s.init_lock = false;

    Ok((
        StatusCode::CREATED,
        Json(SessionResponse {
            initialized: true,
            team_name,
        }),
    ))
}

async fn session_shutdown_handler(
    State(state): State<SharedState>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    let mut s = state.lock().await;
    if s.init_lock {
        return Err((
            StatusCode::CONFLICT,
            Json(ApiError {
                error: "Session operation in progress".to_string(),
            }),
        ));
    }
    s.init_lock = true;

    let ctrl = s.get_controller()?;
    let was_owned = s.owned;

    s.tracker.clear().await;
    s.controller = None;
    s.owned = false;

    if was_owned {
        let _ = ctrl.shutdown().await;
    }

    s.init_lock = false;
    Ok(Json(OkResponse { ok: true }))
}

async fn actions_handler(
    State(state): State<SharedState>,
) -> Result<Json<ActionsResponse>, (StatusCode, Json<ApiError>)> {
    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    let approvals = s.tracker.get_pending_approvals().await;
    let idle_agents = s.tracker.get_idle_agents().await;

    let tasks = ctrl.tasks().lock().await.list().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;

    let unassigned_tasks: Vec<UnassignedTask> = tasks
        .iter()
        .filter(|t| t.owner.is_none() && t.status != TaskStatus::Completed)
        .map(|t| UnassignedTask {
            id: t.id.clone(),
            subject: t.subject.clone(),
            description: t.description.clone(),
            status: t.status.to_string(),
            action: format!("POST /tasks/{}/assign", t.id),
        })
        .collect();

    let pending = approvals.len() + unassigned_tasks.len() + idle_agents.len();

    Ok(Json(ActionsResponse {
        pending,
        approvals,
        unassigned_tasks,
        idle_agents,
    }))
}

async fn actions_approvals_handler(
    State(state): State<SharedState>,
) -> Result<Json<Vec<PendingApproval>>, (StatusCode, Json<ApiError>)> {
    let s = state.lock().await;
    let _ = s.get_controller()?;
    let approvals = s.tracker.get_pending_approvals().await;
    Ok(Json(approvals))
}

async fn actions_tasks_handler(
    State(state): State<SharedState>,
) -> Result<Json<Vec<UnassignedTask>>, (StatusCode, Json<ApiError>)> {
    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    let tasks = ctrl.tasks().lock().await.list().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;
    let unassigned: Vec<UnassignedTask> = tasks
        .iter()
        .filter(|t| t.owner.is_none() && t.status != TaskStatus::Completed)
        .map(|t| UnassignedTask {
            id: t.id.clone(),
            subject: t.subject.clone(),
            description: t.description.clone(),
            status: t.status.to_string(),
            action: format!("POST /tasks/{}/assign", t.id),
        })
        .collect();
    Ok(Json(unassigned))
}

async fn actions_idle_handler(
    State(state): State<SharedState>,
) -> Result<Json<Vec<IdleAgent>>, (StatusCode, Json<ApiError>)> {
    let s = state.lock().await;
    let _ = s.get_controller()?;
    let idle = s.tracker.get_idle_agents().await;
    Ok(Json(idle))
}

async fn agents_list_handler(
    State(state): State<SharedState>,
) -> Result<Json<Vec<AgentResponse>>, (StatusCode, Json<ApiError>)> {
    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    let config = ctrl.team().get_config().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;

    let mut agents = Vec::new();
    for m in config.members.iter().filter(|m| m.name != "controller") {
        agents.push(AgentResponse {
            name: m.name.clone(),
            agent_type: m.agent_type.clone(),
            model: m.model.clone(),
            pid: None,
            running: ctrl.is_running(&m.name).await,
        });
    }
    Ok(Json(agents))
}

async fn agents_spawn_handler(
    State(state): State<SharedState>,
    Json(body): Json<SpawnAgentBody>,
) -> Result<(StatusCode, Json<AgentResponse>), (StatusCode, Json<ApiError>)> {
    validate_name(&body.name, "name")?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;

    let agent_type_str = body.agent_type.clone().unwrap_or_else(|| "general-purpose".to_string());
    s.tracker
        .register_agent_type(&body.name, &agent_type_str)
        .await;

    let mut opts = SpawnAgentOptions::new(body.name.clone())
        .agent_type(AgentType::from(agent_type_str.as_str()));
    if let Some(model) = body.model { opts = opts.model(model); }
    if let Some(cwd) = body.cwd { opts = opts.cwd(cwd); }
    if let Some(permissions) = body.permissions { opts = opts.permissions(permissions); }
    if let Some(env) = body.env { opts = opts.env(env); }

    let handle = ctrl
        .spawn_agent(opts)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        })?;

    Ok((
        StatusCode::CREATED,
        Json(AgentResponse {
            name: handle.name.clone(),
            agent_type: agent_type_str.to_string(),
            pid: handle.pid,
            model: None,
            running: handle.is_running().await,
        }),
    ))
}

async fn agent_get_handler(
    State(state): State<SharedState>,
    Path(name): Path<String>,
) -> Result<Json<AgentResponse>, (StatusCode, Json<ApiError>)> {
    validate_name(&name, "name")?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    let config = ctrl.team().get_config().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;

    let member = config.members.iter().find(|m| m.name == name).ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            Json(ApiError {
                error: format!("Agent \"{name}\" not found"),
            }),
        )
    })?;

    Ok(Json(AgentResponse {
        name: member.name.clone(),
        agent_type: member.agent_type.clone(),
        model: member.model.clone(),
        pid: None,
        running: ctrl.is_running(&name).await,
    }))
}

async fn agent_message_handler(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    Json(body): Json<SendMessageBody>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    validate_name(&name, "name")?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    ctrl.send(&name, &body.message, body.summary.as_deref())
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        })?;
    Ok(Json(OkResponse { ok: true }))
}

async fn agent_kill_handler(
    State(state): State<SharedState>,
    Path(name): Path<String>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    validate_name(&name, "name")?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    ctrl.do_kill_agent(&name).await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;
    Ok(Json(OkResponse { ok: true }))
}

async fn agent_shutdown_handler(
    State(state): State<SharedState>,
    Path(name): Path<String>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    validate_name(&name, "name")?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    ctrl.send(
        &name,
        &serde_json::json!({
            "type": "shutdown_request",
            "requestId": format!("shutdown-{}@{name}", chrono::Utc::now().timestamp_millis()),
            "from": "controller",
            "reason": "Shutdown requested via API",
            "timestamp": chrono::Utc::now().to_rfc3339(),
        })
        .to_string(),
        None,
    )
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;
    Ok(Json(OkResponse { ok: true }))
}

async fn agent_approve_plan_handler(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    Json(body): Json<ApprovePlanBody>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    validate_name(&name, "name")?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    ctrl.send_plan_approval(
        &name,
        &body.request_id,
        body.approve.unwrap_or(true),
        body.feedback.as_deref(),
    )
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;
    s.tracker.resolve_approval(&body.request_id).await;
    Ok(Json(OkResponse { ok: true }))
}

async fn agent_approve_permission_handler(
    State(state): State<SharedState>,
    Path(name): Path<String>,
    Json(body): Json<ApprovePermissionBody>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    validate_name(&name, "name")?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    ctrl.send_permission_response(&name, &body.request_id, body.approve.unwrap_or(true))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        })?;
    s.tracker.resolve_approval(&body.request_id).await;
    Ok(Json(OkResponse { ok: true }))
}

async fn broadcast_handler(
    State(state): State<SharedState>,
    Json(body): Json<BroadcastBody>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    ctrl.broadcast(&body.message, body.summary.as_deref())
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        })?;
    Ok(Json(OkResponse { ok: true }))
}

async fn tasks_list_handler(
    State(state): State<SharedState>,
) -> Result<Json<Vec<crate::types::TaskFile>>, (StatusCode, Json<ApiError>)> {
    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    let tasks = ctrl.tasks().lock().await.list().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;
    Ok(Json(tasks))
}

async fn tasks_create_handler(
    State(state): State<SharedState>,
    Json(body): Json<CreateTaskBody>,
) -> Result<(StatusCode, Json<crate::types::TaskFile>), (StatusCode, Json<ApiError>)> {
    if let Some(ref owner) = body.owner {
        validate_name(owner, "owner")?;
    }

    let status = body.status.as_deref().map(|s| match s {
        "pending" => TaskStatus::Pending,
        "in_progress" => TaskStatus::InProgress,
        "completed" => TaskStatus::Completed,
        _ => TaskStatus::Pending,
    });

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    let task_id = ctrl
        .create_task(CreateTaskInput {
            subject: body.subject,
            description: body.description,
            active_form: body.active_form,
            owner: body.owner,
            status,
            blocks: body.blocks,
            blocked_by: body.blocked_by,
            metadata: body.metadata,
        })
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        })?;

    let task = ctrl.tasks().lock().await.get(&task_id).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;

    Ok((StatusCode::CREATED, Json(task)))
}

async fn task_get_handler(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<crate::types::TaskFile>, (StatusCode, Json<ApiError>)> {
    validate_task_id(&id)?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    let task = ctrl.tasks().lock().await.get(&id).map_err(|e| {
        if is_not_found_error(&e) {
            (
                StatusCode::NOT_FOUND,
                Json(ApiError {
                    error: format!("Task \"{id}\" not found"),
                }),
            )
        } else {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        }
    })?;
    Ok(Json(task))
}

async fn task_update_handler(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<UpdateTaskBody>,
) -> Result<Json<crate::types::TaskFile>, (StatusCode, Json<ApiError>)> {
    validate_task_id(&id)?;

    let status = body.status.as_deref().map(|s| match s {
        "pending" => TaskStatus::Pending,
        "in_progress" => TaskStatus::InProgress,
        "completed" => TaskStatus::Completed,
        _ => TaskStatus::Pending,
    });

    let s = state.lock().await;
    let ctrl = s.get_controller()?;
    let task = ctrl
        .tasks()
        .lock()
        .await
        .update(
            &id,
            UpdateTaskInput {
                subject: body.subject,
                description: body.description,
                active_form: body.active_form,
                owner: body.owner,
                status,
                blocks: body.blocks,
                blocked_by: body.blocked_by,
                metadata: body.metadata,
            },
        )
        .map_err(|e| {
            if is_not_found_error(&e) {
                (
                    StatusCode::NOT_FOUND,
                    Json(ApiError {
                        error: format!("Task \"{id}\" not found"),
                    }),
                )
            } else {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiError {
                        error: e.to_string(),
                    }),
                )
            }
        })?;
    Ok(Json(task))
}

async fn task_delete_handler(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    validate_task_id(&id)?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;

    // Check it exists first
    ctrl.tasks().lock().await.get(&id).map_err(|e| {
        if is_not_found_error(&e) {
            (
                StatusCode::NOT_FOUND,
                Json(ApiError {
                    error: format!("Task \"{id}\" not found"),
                }),
            )
        } else {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        }
    })?;

    ctrl.tasks().lock().await.delete(&id).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;
    Ok(Json(OkResponse { ok: true }))
}

async fn task_assign_handler(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<AssignTaskBody>,
) -> Result<Json<OkResponse>, (StatusCode, Json<ApiError>)> {
    validate_task_id(&id)?;
    validate_name(&body.agent, "agent")?;

    let s = state.lock().await;
    let ctrl = s.get_controller()?;

    // Check it exists first
    ctrl.tasks().lock().await.get(&id).map_err(|e| {
        if is_not_found_error(&e) {
            (
                StatusCode::NOT_FOUND,
                Json(ApiError {
                    error: format!("Task \"{id}\" not found"),
                }),
            )
        } else {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        }
    })?;

    ctrl.assign_task(&id, &body.agent).await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiError {
                error: e.to_string(),
            }),
        )
    })?;
    Ok(Json(OkResponse { ok: true }))
}
