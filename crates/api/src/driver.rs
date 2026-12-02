use async_trait::async_trait;

use emberloop_core::steer::SteerImage;

use crate::turn::PromptImageDto;

/// The daemon's turn loop, reached from the API. The API records events and
/// queues steers itself; everything that touches the harness goes through here.
#[async_trait]
pub trait SessionDriver: Send + Sync {
    async fn prompt(
        &self,
        session_id: &str,
        text: &str,
        images: Vec<PromptImageDto>,
    ) -> Result<(), String>;
    async fn cancel(&self, session_id: &str) -> Result<(), String>;
    async fn wake(
        &self,
        session_id: &str,
        text: &str,
        images: Vec<PromptImageDto>,
    ) -> Result<(), String>;
    /// Start the Session without sending a prompt, so it can take a steer.
    async fn connect(&self, session_id: &str) -> Result<(), String>;
    /// Apply a model and effort on an idle conversation. Failures must reach the caller.
    async fn configure_model(
        &self,
        _session_id: &str,
        _model: &str,
        _effort: Option<&str>,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Update the thinking effort (`thought_level`) on a live Session if running.
    async fn set_thought_level(&self, _session_id: &str, _level: &str) -> Result<(), String> {
        Ok(())
    }
}

/// Used by tests and by any API router built without a daemon.
pub struct NoopDriver;

#[async_trait]
impl SessionDriver for NoopDriver {
    async fn prompt(
        &self,
        _session_id: &str,
        _text: &str,
        _images: Vec<PromptImageDto>,
    ) -> Result<(), String> {
        Err("no session driver attached".into())
    }

    async fn cancel(&self, _session_id: &str) -> Result<(), String> {
        Err("no session driver attached".into())
    }

    async fn wake(
        &self,
        _session_id: &str,
        _text: &str,
        _images: Vec<PromptImageDto>,
    ) -> Result<(), String> {
        Err("no session driver attached".into())
    }

    async fn connect(&self, _session_id: &str) -> Result<(), String> {
        Err("no session driver attached".into())
    }
}

/// Adapts the Session driver to the steer queue's waker.
pub(crate) struct DriverWaker<'a> {
    pub(crate) driver: &'a dyn SessionDriver,
    pub(crate) session_id: &'a str,
}

#[async_trait]
impl emberloop_core::steer::SteerWaker for DriverWaker<'_> {
    async fn wake(&self, text: &str, images: &[SteerImage]) -> Result<(), String> {
        let images = images
            .iter()
            .map(|image| PromptImageDto {
                mime_type: image.mime_type.clone(),
                data_base64: image.data_base64.clone(),
                name: None,
            })
            .collect();
        self.driver.wake(self.session_id, text, images).await
    }
}
