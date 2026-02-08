use crate::types::LogLevel;

/// A simple leveled logger that wraps `tracing`.
#[derive(Debug, Clone)]
pub struct Logger {
    level: LogLevel,
}

impl Logger {
    pub fn new(level: LogLevel) -> Self {
        Self { level }
    }

    pub fn silent() -> Self {
        Self {
            level: LogLevel::Silent,
        }
    }

    pub fn debug(&self, msg: &str) {
        if self.level <= LogLevel::Debug {
            tracing::debug!("[claude-ctrl:debug] {}", msg);
        }
    }

    pub fn info(&self, msg: &str) {
        if self.level <= LogLevel::Info {
            tracing::info!("[claude-ctrl:info] {}", msg);
        }
    }

    pub fn warn(&self, msg: &str) {
        if self.level <= LogLevel::Warn {
            tracing::warn!("[claude-ctrl:warn] {}", msg);
        }
    }

    pub fn error(&self, msg: &str) {
        if self.level <= LogLevel::Error {
            tracing::error!("[claude-ctrl:error] {}", msg);
        }
    }
}

impl Default for Logger {
    fn default() -> Self {
        Self::new(LogLevel::Info)
    }
}
