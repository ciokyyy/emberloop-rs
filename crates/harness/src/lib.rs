#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};
use std::pin::Pin;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessWiring {
    pub proxy_url: String,
    pub mcp_command: Option<Vec<String>>,
    pub env: Vec<(String, String)>,
    #[serde(default)]
    pub resume_token: Option<String>,
    #[serde(default)]
    pub workdir: Option<std::path::PathBuf>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub thought_level: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptImage {
    pub mime_type: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum HarnessEvent {
    AssistantChunk(String),
    ThoughtChunk(String),
    ToolStarted {
        id: String,
        name: String,
        input: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    ToolFinished {
        id: String,
        output: serde_json::Value,
        #[serde(default)]
        status: Option<String>,
    },
    TurnFinished {
        stop_reason: Option<String>,
        usage: Option<serde_json::Value>,
    },
    Error(String),
}

pub type EventStream = Pin<Box<dyn Stream<Item = HarnessEvent> + Send>>;

#[async_trait]
pub trait HarnessSession: Send + Sync {
    async fn send(&self, prompt: &str, images: Vec<PromptImage>) -> Result<(), HarnessError>;
    fn events(&self) -> EventStream;
    async fn cancel(&self) -> Result<(), HarnessError>;
    async fn wake(&self, text: &str, images: Vec<PromptImage>) -> Result<(), HarnessError>;
    fn resume_token(&self) -> Option<String> {
        None
    }
    fn resumed(&self) -> bool {
        false
    }
    async fn close(&self) -> Result<(), HarnessError> {
        Ok(())
    }
    async fn configure_model(
        &self,
        _model: &str,
        _effort: Option<&str>,
    ) -> Result<(), HarnessError> {
        Err(HarnessError::Protocol(
            "live model changes are not supported".into(),
        ))
    }
    async fn set_thought_level(&self, _level: &str) -> Result<(), HarnessError> {
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("Process error: {0}")]
    Process(String),
    #[error("Protocol error: {0}")]
    Protocol(String),
}

#[async_trait]
pub trait Harness: Send + Sync {
    async fn spawn(
        &self,
        session_id: &str,
        wiring: HarnessWiring,
    ) -> Result<Box<dyn HarnessSession>, HarnessError>;
}
