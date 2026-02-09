use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::{fs::OpenOptions, panic};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanErrorKind {
    InvalidInput,
    PermissionDenied,
    Io,
    Cancelled,
    Panic,
}

#[derive(Debug, Error)]
pub enum ScanError {
    #[error("invalid scan input: {0}")]
    InvalidInput(&'static str),
    #[error("failed to spawn scan thread: {0}")]
    ThreadSpawn(#[source] io::Error),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("scan cancelled")]
    Cancelled,
    #[error("scan worker panicked: {0}")]
    Panic(String),
}

impl ScanError {
    pub fn path(&self) -> Option<&Path> {
        match self {
            ScanError::Io { path, .. } => Some(path.as_path()),
            _ => None,
        }
    }

    pub fn kind(&self) -> ScanErrorKind {
        match self {
            ScanError::InvalidInput(_) => ScanErrorKind::InvalidInput,
            ScanError::ThreadSpawn(source) => {
                if source.kind() == io::ErrorKind::PermissionDenied {
                    ScanErrorKind::PermissionDenied
                } else {
                    ScanErrorKind::Io
                }
            }
            ScanError::Io { source, .. } => {
                if source.kind() == io::ErrorKind::PermissionDenied {
                    ScanErrorKind::PermissionDenied
                } else {
                    ScanErrorKind::Io
                }
            }
            ScanError::Cancelled => ScanErrorKind::Cancelled,
            ScanError::Panic(_) => ScanErrorKind::Panic,
        }
    }

    pub fn is_permission_denied(&self) -> bool {
        self.kind() == ScanErrorKind::PermissionDenied
    }
}

#[derive(Debug, Error)]
pub enum DeleteError {
    #[error("delete support is not enabled for this build")]
    Unsupported,
    #[error("node path could not be resolved")]
    NodePathUnavailable,
}

#[derive(Debug, Clone)]
pub struct PanicDetails {
    pub message: String,
}

impl PanicDetails {
    pub fn from_payload(payload: Box<dyn std::any::Any + Send>) -> Self {
        if let Some(s) = payload.downcast_ref::<&str>() {
            return Self {
                message: (*s).to_string(),
            };
        }
        if let Some(s) = payload.downcast_ref::<String>() {
            return Self { message: s.clone() };
        }
        Self {
            message: "unknown panic payload".to_string(),
        }
    }
}

static PANIC_FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

pub fn install_panic_log_hook(path: impl AsRef<Path>) -> io::Result<()> {
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let _ = PANIC_FILE.set(Mutex::new(file));

    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if let Some(lock) = PANIC_FILE.get() {
            if let Ok(mut file) = lock.lock() {
                let _ =
                    std::io::Write::write_all(&mut *file, format!("panic: {info}\n").as_bytes());
            }
        }
        previous(info);
    }));

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ScanError, ScanErrorKind};
    use std::path::PathBuf;

    #[test]
    fn detects_permission_errors() {
        let err = ScanError::Io {
            path: PathBuf::from("/tmp/x"),
            source: std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"),
        };
        assert!(err.is_permission_denied());
        assert_eq!(err.kind(), ScanErrorKind::PermissionDenied);
        assert!(err.path().is_some());
    }
}
