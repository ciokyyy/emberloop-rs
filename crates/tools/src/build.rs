//! `build`: link this Session to the spec it builds, and end that link. Hidden on purpose:
//! it has no MCP tool spec and no prompt, so only `execute` reaches it and only the
//! `ember-build` skill names it.

use crate::{subagents, ToolError, ToolResult};
use serde_json::{Map, Value};

pub async fn run(session_url: &str, args: &Value) -> ToolResult<String> {
    let body = body(args)?;
    let (status, text) = subagents::post_session(session_url, "build", &body).await?;
    if !status.is_success() {
        return Err(ToolError::msg(format!("{}: {text}", status.as_u16())));
    }
    Ok(text)
}

/// `{spec, end?}` only. The reply's status prefix is what the skill tests for, so a lost
/// argument must fail here instead of reaching the daemon as an ignored key.
fn body(args: &Value) -> ToolResult<Value> {
    let mut body = Map::new();
    let wrong = || ToolError::msg("build takes spec and end");
    let object = args.as_object().ok_or_else(wrong)?;
    let spec = object
        .get("spec")
        .and_then(Value::as_str)
        .ok_or_else(wrong)?;
    body.insert("spec".into(), spec.into());
    if let Some(end) = object.get("end") {
        body.insert("end".into(), end.as_bool().ok_or_else(wrong)?.into());
    }
    if let Some(unknown) = object
        .keys()
        .find(|key| !matches!(key.as_str(), "spec" | "end"))
    {
        return Err(ToolError::msg(format!(
            "build takes spec and end, not {unknown}"
        )));
    }
    Ok(Value::Object(body))
}
