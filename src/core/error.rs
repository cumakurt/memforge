use thiserror::Error;

#[derive(Debug, Error)]
pub enum MemForgeError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("kernel interface error: {0}")]
    Kernel(#[from] crate::kernel::KernelError),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("operation requires elevated privileges: {0}")]
    PrivilegeRequired(&'static str),

    #[error(transparent)]
    Dump(#[from] crate::core::DumpError),
}
