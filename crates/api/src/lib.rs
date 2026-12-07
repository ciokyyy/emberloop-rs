#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
pub mod attachments;
pub mod build;
pub mod design;
pub mod driver;
pub mod files;
pub mod fs;
pub mod mcp_host;
pub mod models;
pub mod persist;
pub mod personas;
pub mod project_clone;
pub mod providers;
pub mod push;
pub mod routes;
pub mod rules;
mod session_setup;
pub mod skills;
pub mod sse;
pub mod state;
pub mod status;
pub mod supervision;
pub mod transcribe;
mod turn;
pub mod usage;

pub use driver::{NoopDriver, SessionDriver};
pub use routes::build_router;
pub use state::AppState;
