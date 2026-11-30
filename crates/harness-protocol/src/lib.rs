//! Versioned client DTOs. No policy, principal, evidence verdict or grant input.
use serde::{Deserialize, Serialize};
pub const SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRunRequest {
    pub schema_version: u32,
    pub project_id: String,
    pub task_id: String,
    pub task_version: u64,
    pub requested_engine: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DemoResult {
    pub schema_version: u32,
    pub synthetic: bool,
    pub persistence: String,
    pub database: String,
    pub run_id: String,
    pub status: String,
    pub accepted: bool,
    pub revision: u64,
    pub events: u64,
    pub evidence: u64,
    pub decisions: u64,
    pub charged_tokens: u64,
    pub token_limit: u64,
    pub monetary_cost: Option<u64>,
    pub detail: Option<String>,
}
