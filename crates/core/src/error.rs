//! Errores del núcleo.
//!
//! `CoreError` es `Clone` (sin `io::Error` dentro) para poder compartirse entre
//! los que esperan una misma carga deduplicada.

use std::io;
use std::path::{Path, PathBuf};

pub type Result<T, E = CoreError> = std::result::Result<T, E>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    #[error("no existe: {0}")]
    NotFound(PathBuf),

    #[error("no es un archivo regular: {0}")]
    NotAFile(PathBuf),

    #[error("E/S en {path}: {msg}")]
    Io {
        path: PathBuf,
        kind: io::ErrorKind,
        msg: String,
    },

    #[error("formato no soportado: {0}")]
    Unsupported(String),

    #[error("no se pudo decodificar {path}: {msg}")]
    Decode { path: PathBuf, msg: String },

    #[error("no se pudo codificar: {0}")]
    Encode(String),

    #[error("demasiado grande ({path}): {msg}")]
    TooLarge { path: PathBuf, msg: String },

    #[error("recorte inválido: {0}")]
    InvalidCrop(String),

    #[error("argumento inválido: {0}")]
    InvalidArgument(String),

    #[error("error interno: {0}")]
    Internal(String),

    #[error("operación cancelada")]
    Cancelled,

    #[error("el motor se está cerrando")]
    ShutDown,
}

impl CoreError {
    /// Convierte un `io::Error` asociándolo a una ruta.
    pub fn io(path: &Path, err: &io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::NotFound => Self::NotFound(path.to_path_buf()),
            kind => Self::Io {
                path: path.to_path_buf(),
                kind,
                msg: err.to_string(),
            },
        }
    }

    /// Errores que dependen del contenido del archivo (no transitorios): no
    /// tiene sentido reintentarlos mientras la huella del archivo no cambie.
    pub fn is_content_error(&self) -> bool {
        matches!(
            self,
            Self::Unsupported(_) | Self::Decode { .. } | Self::TooLarge { .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_not_found_maps_to_not_found() {
        let err = io::Error::from(io::ErrorKind::NotFound);
        assert_eq!(
            CoreError::io(Path::new("/x"), &err),
            CoreError::NotFound(PathBuf::from("/x"))
        );
    }

    #[test]
    fn io_other_keeps_kind() {
        let err = io::Error::from(io::ErrorKind::PermissionDenied);
        let CoreError::Io { kind, .. } = CoreError::io(Path::new("/x"), &err) else {
            panic!("se esperaba CoreError::Io");
        };
        assert_eq!(kind, io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn content_errors() {
        assert!(CoreError::Unsupported("x".into()).is_content_error());
        assert!(!CoreError::Cancelled.is_content_error());
    }
}
