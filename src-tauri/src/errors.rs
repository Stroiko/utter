//! Problems the user needs to see. Startup errors happen before the window is listening for
//! events, so they are kept here and the UI asks for them when it loads.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

/// What stopped working, so the UI can say it plainly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ErrorKind {
    /// Dictation can't run (model missing, microphone or clipboard unavailable).
    Dictation,
    /// Dictation works but the dictionary isn't being saved.
    Storage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppError {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Default)]
pub struct AppErrors(Mutex<Vec<AppError>>);

impl AppErrors {
    pub fn push(&self, kind: ErrorKind, message: impl Into<String>) -> AppError {
        let error = AppError { kind, message: message.into() };
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(error.clone());
        error
    }

    pub fn list(&self) -> Vec<AppError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Records the error and tells a UI that is already listening.
    pub fn report(&self, app: &AppHandle, kind: ErrorKind, message: impl Into<String>) {
        let error = self.push(kind, message);
        let _ = app.emit("utter://error", error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reported_errors_are_kept_for_a_ui_that_loads_later() {
        let errors = AppErrors::default();
        errors.push(ErrorKind::Dictation, "model file missing");
        errors.push(ErrorKind::Storage, "database locked");
        let all = errors.list();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].kind, ErrorKind::Dictation);
        assert_eq!(all[1].message, "database locked");
    }

    #[test]
    fn push_returns_the_error_to_emit() {
        let errors = AppErrors::default();
        let e = errors.push(ErrorKind::Storage, "disk full");
        assert_eq!(e, AppError { kind: ErrorKind::Storage, message: "disk full".into() });
    }
}
