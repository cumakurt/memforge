//! Low-level access to `/proc`, `/sys`, and related kernel interfaces.

pub mod proc;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum KernelError {
    #[error("procfs error: {0}")]
    Procfs(#[from] procfs::ProcError),

    #[error("failed to read {path}: {source}")]
    ReadFailed {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

pub type Result<T> = std::result::Result<T, KernelError>;
