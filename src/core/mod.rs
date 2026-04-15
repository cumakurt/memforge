//! Shared utilities: configuration, errors, helpers.

pub mod config;
pub mod dump;
pub mod error;
pub mod paths;
pub mod utils;

pub use config::Config;
pub use dump::DumpError;
pub use error::MemForgeError;
