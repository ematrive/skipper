use serde::Serialize;

/// Error returned to the frontend. Serialized as `{ kind, message, ... }`.
#[derive(Debug, thiserror::Error, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AppError {
    /// The SSH server key is not in known_hosts: the UI must ask the user to trust it.
    #[error("Host key sconosciuta per {host}:{port} ({fingerprint})")]
    #[serde(rename_all = "camelCase")]
    HostKeyUnknown {
        host: String,
        port: u16,
        fingerprint: String,
        message: String,
    },
    /// The SSH server key differs from the one in known_hosts: possible MITM.
    #[error("La host key di {host}:{port} è CAMBIATA (known_hosts riga {line})")]
    #[serde(rename_all = "camelCase")]
    HostKeyChanged {
        host: String,
        port: u16,
        line: usize,
        message: String,
    },
    /// A shared connection changed (or was deleted) on the team archive since this copy was synced.
    #[error("{message}")]
    #[serde(rename_all = "camelCase")]
    TeamConflict {
        updated_by: Option<String>,
        updated_at: Option<String>,
        deleted: bool,
        message: String,
    },
    /// sudo wants the user's password (or the one given was wrong): the UI asks for it and retries.
    #[error("{message}")]
    SudoPassword { message: String, wrong: bool },
    #[error("{message}")]
    Other { message: String },
}

impl AppError {
    pub fn other(msg: impl Into<String>) -> Self {
        AppError::Other { message: msg.into() }
    }
}

impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        match e.downcast::<AppError>() {
            Ok(app) => app,
            Err(e) => AppError::other(format!("{e:#}")),
        }
    }
}

pub type CmdResult<T> = Result<T, AppError>;
