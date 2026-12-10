use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, ServiceExt};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::Toolbox;

pub struct McpServer {
    toolbox: Arc<Toolbox>,
    descriptions: Arc<HashMap<String, String>>,
    capture_seq: Arc<AtomicU64>,
}

impl Clone for McpServer {
    fn clone(&self) -> Self {
        Self {
            toolbox: Arc::clone(&self.toolbox),
            descriptions: Arc::clone(&self.descriptions),
            capture_seq: Arc::clone(&self.capture_seq),
        }
    }
}

impl McpServer {
    pub fn new(toolbox: Arc<Toolbox>) -> Self {
        Self {
            toolbox,
            descriptions: Arc::new(default_descriptions()),
            capture_seq: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Tool descriptions from the daemon's Prompt Store (user overrides included), keyed by
    /// tool name: the web UI edits `tool.<name>.description` and this is where it lands.
    pub fn with_descriptions(mut self, descriptions: HashMap<String, String>) -> Self {
        self.descriptions = Arc::new(descriptions);
        self
    }

    pub fn tools(&self) -> Vec<Tool> {
        emberloop_core::toolset::mcp()
            .filter(|entry| self.advertises(entry))
            .filter_map(|entry| {
                let mut description = self
                    .descriptions
                    .get(entry.name)
                    .cloned()
                    .unwrap_or_default();
                if entry.name == "execute" && self.toolbox.execute_only() {
                    description.push_str(&self.execute_only_stubs());
                }
                let schema = emberloop_core::toolset::schema_json(entry.name)?
                    .as_object()?
                    .clone();
                Some(Tool::new(entry.name, description, Arc::new(schema)))
            })
            .collect()
    }

    fn advertises(&self, entry: &emberloop_core::toolset::Entry) -> bool {
        if !self.toolbox.tool_available(entry.name) {
            return false;
        }
        if self.toolbox.execute_only() {
            return entry.name == "execute"
                || (entry.name == "submit" && self.toolbox.is_subagent());
        }
        match entry.advertise {
            emberloop_core::toolset::Advertise::Always => true,
            emberloop_core::toolset::Advertise::Never => false,
            emberloop_core::toolset::Advertise::WhenMissing(other) => {
                !self.toolbox.tool_available(other)
            }
        }
    }

    fn execute_only_stubs(&self) -> String {
        let stubs: Vec<String> = emberloop_core::toolset::mcp()
            .filter(|entry| self.toolbox.tool_available(entry.name) && !self.advertises(entry))
            .filter(|entry| !matches!(entry.advertise, emberloop_core::toolset::Advertise::Never))
            .map(|entry| {
                let params = emberloop_core::toolset::schema_json(entry.name)
                    .and_then(|schema| schema.get("properties")?.as_object())
                    .map(|props| props.keys().cloned().collect::<Vec<_>>().join(", "))
                    .unwrap_or_default();
                format!("tools.{}({params})", entry.name)
            })
            .collect();
        format!(
            "\n\nExecute-only mode: this is the only declared tool. Every other tool the policy names is called inside a script as tools.<name>(...); tools.help('<name>') prints one tool's full description. Stubs: {}",
            stubs.join("; ")
        )
    }

    pub async fn call(&self, name: &str, arguments: Option<Map<String, Value>>) -> CallToolResult {
        let args = arguments.map_or_else(|| json!({}), Value::Object);
        if name == "read" {
            if let Some(found) = crate::read::image(&self.toolbox, &args) {
                return match found {
                    Ok((mime, data)) => {
                        self.record_captured_output(name, &args, &format!("[image {mime}]"));
                        CallToolResult::success(vec![ContentBlock::image(data, mime)])
                    }
                    Err(error) => {
                        let msg = error.to_string();
                        self.record_captured_output(name, &args, &msg);
                        CallToolResult::error(vec![ContentBlock::text(msg)])
                    }
                };
            }
        }
        match self.toolbox.call_parts(name, &args).await {
            Ok((text, images)) => {
                self.record_captured_output(name, &args, &text);
                let mut blocks = vec![ContentBlock::text(text)];
                blocks.extend(
                    images
                        .into_iter()
                        .map(|(mime, data)| ContentBlock::image(data, mime)),
                );
                CallToolResult::success(blocks)
            }
            Err(error) => {
                let msg = error.to_string();
                self.record_captured_output(name, &args, &msg);
                CallToolResult::error(vec![ContentBlock::text(msg)])
            }
        }
    }

    fn record_captured_output(&self, name: &str, args: &Value, output: &str) {
        if !self.toolbox.capture_mcp_output() {
            return;
        }
        let dir = self.toolbox.spill_dir().join("mcp_outputs");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let seq = self.capture_seq.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let stem = format!("{millis:016x}_{pid:08x}_{seq:08x}");
        let tmp = dir.join(format!("{stem}.tmp"));
        let final_path = dir.join(format!("{stem}.json"));
        let capped = truncate_utf8(output, MAX_CAPTURED_BYTES);
        let payload = json!({
            "name": name,
            "args": strip_meta_keys(args),
            "output": capped,
        });
        if let Ok(bytes) = serde_json::to_vec(&payload) {
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &final_path);
            }
        }
    }

    pub async fn serve_stdio(
        self: Arc<Self>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let service = Box::pin((*self).clone().serve(rmcp::transport::stdio())).await?;
        service.waiting().await?;
        Ok(())
    }
}

impl ServerHandler for McpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("emberloop-tools", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(self.tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        Ok(self.call(&request.name, request.arguments).await.into())
    }
}

fn default_descriptions() -> HashMap<String, String> {
    prompts::PROMPT_IDS
        .iter()
        .filter_map(|id| {
            let name = prompts::tool_name(id)?;
            Some((name.to_string(), prompts::default_text(id).to_string()))
        })
        .collect()
}

const MAX_CAPTURED_BYTES: usize = 256 * 1024;

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(crate) fn strip_meta_keys(args: &Value) -> Value {
    let Some(obj) = args.as_object() else {
        return args.clone();
    };
    let mut clean = obj.clone();
    clean.remove("toolAction");
    clean.remove("toolSummary");
    Value::Object(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolConfig;

    #[tokio::test]
    async fn captures_mcp_outputs_only_when_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("proj");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("hello.txt"), "hello world\n").unwrap();

        let spill_off = dir.path().join("spill_off");
        let tb_off = Arc::new(Toolbox::new(ToolConfig::new(&root, &spill_off)).unwrap());
        let srv_off = McpServer::new(tb_off);
        let mut args = Map::new();
        args.insert("path".into(), json!("hello.txt"));
        let _ = srv_off.call("read", Some(args.clone())).await;
        assert!(!spill_off.join("mcp_outputs").exists());

        let spill_on = dir.path().join("spill_on");
        let mut cfg = ToolConfig::new(&root, &spill_on);
        cfg.capture_mcp_output = true;
        let tb_on = Arc::new(Toolbox::new(cfg).unwrap());
        let srv_on = McpServer::new(tb_on);
        let _ = srv_on.call("read", Some(args)).await;

        let files: Vec<_> = std::fs::read_dir(spill_on.join("mcp_outputs"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(files.len(), 1);
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(files[0].path()).unwrap()).unwrap();
        assert_eq!(saved["name"], "read");
        assert_eq!(saved["args"], json!({"path": "hello.txt"}));
        assert!(saved["output"].as_str().unwrap().contains("hello world"));
    }
}
