//! SQLite foundation and explicitly offline engine protocol adapters.

mod bounded_command;
pub mod catalog;
pub mod checker;
pub mod engine_protocol;
pub mod git_snapshot;
pub mod live_codex;
pub mod native_control;
pub mod native_fixture;
pub mod native_process;
pub mod plan_input;
mod process_receipt;
pub mod records;
pub mod sqlite;
pub mod synthetic;
