use std::{error::Error, io};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use kento_core::{LibraryError, StoreError};
use kento_drive_sync::DriveError;
use serde_json::json;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WebError {
    #[error("no se puede usar el puerto {port}")]
    Port { port: u16, source: io::Error },
    #[error("la interfaz dejó de funcionar")]
    Serve(#[source] io::Error),
    #[error(transparent)]
    Library(#[from] LibraryError),
}

/// Lo que se responde cuando algo no se puede hacer: el estado y un mensaje para mostrar.
#[derive(Debug)]
pub(crate) struct Refusal {
    status: StatusCode,
    message: String,
}

impl Refusal {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn into_message(self) -> String {
        self.message
    }

    fn because(status: StatusCode, error: &dyn Error) -> Self {
        let mut message = error.to_string();
        let mut cause = error.source();
        while let Some(error) = cause {
            message.push_str(": ");
            message.push_str(&error.to_string());
            cause = error.source();
        }
        Self { status, message }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error": self.message}))).into_response()
    }
}

impl From<StoreError> for Refusal {
    fn from(error: StoreError) -> Self {
        let status = match error {
            StoreError::ItemNotFound(_) | StoreError::FileNotFound(_) => StatusCode::NOT_FOUND,
            StoreError::Sqlite(_) | StoreError::SchemaTooNew => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self::because(status, &error)
    }
}

impl From<LibraryError> for Refusal {
    fn from(error: LibraryError) -> Self {
        match error {
            LibraryError::Store(error) => error.into(),
            LibraryError::NotAPdf(_) | LibraryError::Altered(_) => {
                Self::because(StatusCode::UNPROCESSABLE_ENTITY, &error)
            }
            _ => Self::because(StatusCode::INTERNAL_SERVER_ERROR, &error),
        }
    }
}

impl From<DriveError> for Refusal {
    fn from(error: DriveError) -> Self {
        Self::because(StatusCode::BAD_GATEWAY, &error)
    }
}

impl From<io::Error> for Refusal {
    fn from(error: io::Error) -> Self {
        Self::because(StatusCode::INTERNAL_SERVER_ERROR, &error)
    }
}
