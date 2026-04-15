//! `MemForge` — Linux memory forensics toolkit core library.

#![warn(clippy::pedantic)]
#![allow(clippy::missing_errors_doc)]
#![allow(clippy::missing_panics_doc)]
#![allow(clippy::module_name_repetitions)]
#![allow(clippy::must_use_candidate)]
#![allow(clippy::cast_precision_loss)]
#![allow(clippy::cast_possible_truncation)]
#![allow(clippy::wildcard_enum_match_arm)]

pub mod cli;
pub mod core;
pub mod credits;
pub mod dumper;
pub mod kernel;
