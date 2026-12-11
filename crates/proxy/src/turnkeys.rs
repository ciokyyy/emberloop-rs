//! The one owner of the keys a conversation turn carries beside its content. Nothing else names
//! them: the compressor compares turns through `same_turn` and reads the transient mark through
//! `is_transient`, the wire strips and writes the keys through these helpers, and every splice
//! marker comes from `splice_marker`.
//!
//! - `NUDGE` marks the transient nudge turn: proxy-only, carried by one request, never stored by a
//!   fold and never sent upstream.
//! - `RAW` is the chat wires' copy of the exact wire message; `THOUGHT_SIGNATURE` is the Google
//!   wire's signature on a part. Stored originals keep both, because decompress restores them, so
//!   they are ignored by comparison and never stripped from a stored turn.

use serde_json::{json, Value};

/// Marks the transient nudge turn.
pub const NUDGE: &str = "_nudge";
/// The chat wires' copy of the exact wire message a turn was read from.
pub const RAW: &str = "_raw";
/// The Google wire's signature on a function-call part.
pub const THOUGHT_SIGNATURE: &str = "thoughtSignature";
const SPLICE_PREFIX: &str = "emberloop-splice:";
/// Keys that do not take part in turn identity.
const IGNORED_KEYS: [&str; 2] = [RAW, THOUGHT_SIGNATURE];

/// The marker a splice leaves in its tool result, keyed by the tool-result id it attaches to.
pub fn splice_marker(tool_result_id: &str) -> String {
    format!("{SPLICE_PREFIX}{tool_result_id}")
}

pub fn nudge_turn(text: &str) -> Value {
    json!({ "role": "user", "parts": [{ "text": text }], (NUDGE): true })
}

/// Whether the turn is the transient nudge: only the request carrying it holds it.
pub fn is_transient(turn: &Value) -> bool {
    turn.get(NUDGE).is_some()
}

/// Removes the nudge mark, so the turn can go upstream as a plain turn.
pub fn strip_transient(turn: &mut Value) {
    if let Some(map) = turn.as_object_mut() {
        map.remove(NUDGE);
    }
}

/// Files every turn that holds only tool results under `user`.
///
/// The Google wire accepts a `functionResponse` under `model`; Anthropic refuses a `tool_result`
/// outside a user message, and a merge would glue it onto its own call. This is the one writer of a
/// tool-result turn's role, called at ingress (`wire::extract_core_contents`) and by
/// `carry::sanitize`.
pub fn files_tool_results_under_user(turns: &mut [Value]) {
    for turn in turns.iter_mut() {
        let only_results = turn["parts"].as_array().is_some_and(|parts| {
            !parts.is_empty()
                && parts
                    .iter()
                    .all(|part| part.get("functionResponse").is_some())
        });
        if only_results {
            turn["role"] = "user".into();
        }
    }
}

/// The comparison view of a value: the ignored keys dropped at every depth.
pub fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| !is_ignored(key))
                .map(|(key, field)| {
                    let field = if key == "functionResponse" {
                        response_identity(field)
                    } else {
                        canonical(field)
                    };
                    (key.clone(), field)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// A function response without what its copies disagree on: the wires name every tool result
/// "tool", a proxy pair names it after the call and holds its splice marker in `response.splice`
/// while the stored copy holds it in `result`; an empty result is any empty value on some wire.
fn response_identity(field: &Value) -> Value {
    let mut view = canonical(field);
    if let Some(map) = view.as_object_mut() {
        map.remove("name");
        if let Some(response) = map.get_mut("response").and_then(Value::as_object_mut) {
            response.remove("splice");
            if let Some(Value::String(result)) = response.get_mut("result") {
                if let Some(at) = result.find(&format!("[{SPLICE_PREFIX}")) {
                    result.truncate(at);
                }
                *result = result.trim_end().to_string();
            }
            if response.get("result").is_some_and(is_empty) {
                response.remove("result");
            }
        }
        if map.get("response").is_some_and(is_empty) {
            map.remove("response");
        }
    }
    view
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

pub fn same_turn(a: &Value, b: &Value) -> bool {
    canonical(a) == canonical(b)
}

fn is_ignored(key: &str) -> bool {
    IGNORED_KEYS.contains(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A function-call turn carrying every ignored key at a different depth.
    fn wired_call() -> Value {
        json!({
            "role": "model",
            "parts": [{
                "functionCall": { "id": "c1", "name": "read", "args": { "path": "a.rs" } },
                "thoughtSignature": "sig-1"
            }],
            "_raw": { "role": "assistant", "tool_calls": [{ "id": "c1" }] }
        })
    }

    fn bare_call() -> Value {
        json!({
            "role": "model",
            "parts": [{ "functionCall": { "id": "c1", "name": "read", "args": { "path": "a.rs" } } }]
        })
    }

    #[test]
    fn canonical_drops_raw_and_thought_signature_at_any_depth() {
        assert_eq!(canonical(&wired_call()), bare_call());
    }

    #[test]
    fn canonical_keeps_the_nudge_mark_and_every_other_field() {
        let nudge = nudge_turn("nudge: first");
        assert_eq!(canonical(&nudge), nudge);
    }

    #[test]
    fn turns_that_differ_only_in_raw_or_thought_signature_are_the_same() {
        assert!(same_turn(&wired_call(), &bare_call()));
        assert!(same_turn(&bare_call(), &wired_call()));
        assert_eq!(canonical(&wired_call()), canonical(&bare_call()));
    }

    #[test]
    fn any_other_differing_field_is_not_the_same_turn() {
        let mut renamed = bare_call();
        renamed["parts"][0]["functionCall"]["name"] = json!("write");
        let mut text = json!({"role": "user", "parts": [{"text": "a"}]});
        let other_text = json!({"role": "user", "parts": [{"text": "b"}]});
        let with_extra = json!({"role": "user", "parts": [{"text": "a"}], "extra": 1});
        assert!(!same_turn(&bare_call(), &renamed));
        assert!(!same_turn(&text, &other_text));
        assert!(!same_turn(&text, &with_extra));
        assert!(!same_turn(&with_extra, &text));
        text["parts"][0]["text"] = json!("b");
        assert!(same_turn(&text, &other_text));
    }

    #[test]
    fn a_nudge_is_not_the_same_turn_as_a_plain_turn_with_its_text() {
        let plain = json!({"role": "user", "parts": [{"text": "nudge: first"}]});
        assert!(!same_turn(&nudge_turn("nudge: first"), &plain));
    }

    #[test]
    fn a_nudge_turn_is_transient_and_a_plain_turn_is_not() {
        assert!(is_transient(&nudge_turn("nudge: first")));
        assert!(!is_transient(&bare_call()));
        assert!(!is_transient(&wired_call()));
    }

    #[test]
    fn strip_transient_removes_only_the_mark() {
        let mut turn = nudge_turn("nudge: first");
        strip_transient(&mut turn);
        assert_eq!(
            turn,
            json!({"role": "user", "parts": [{"text": "nudge: first"}]})
        );
    }

    #[test]
    fn the_compressor_names_no_turn_key_outside_this_module() {
        let source = include_str!("compressor.rs");
        for key in [
            "\"_nudge\"",
            "\"_raw\"",
            "\"thoughtSignature\"",
            "emberloop-splice:",
        ] {
            assert!(
                !source.contains(key),
                "compressor.rs names {key}; use turnkeys"
            );
        }
    }

    #[test]
    fn no_module_but_this_one_files_a_tool_result_under_a_role() {
        // Spelled through `concat!` so this test does not match its own needle.
        let needle = concat!("role\"]", " = \"user\"");
        for (module, source) in [
            ("carry.rs", include_str!("carry.rs")),
            ("wire.rs", include_str!("wire.rs")),
            ("server.rs", include_str!("server.rs")),
            ("history.rs", include_str!("history.rs")),
            ("compressor.rs", include_str!("compressor.rs")),
            ("splice.rs", include_str!("splice.rs")),
        ] {
            assert!(
                !source.contains(needle),
                "{module} writes a tool result's role; use turnkeys"
            );
        }
        assert!(include_str!("turnkeys.rs").contains(needle));
    }

    #[test]
    fn splice_marker_carries_the_tool_result_id() {
        assert_eq!(splice_marker("call_p"), "emberloop-splice:call_p");
    }
    #[test]
    fn an_empty_result_is_one_value_on_every_wire() {
        let with = |response: Value| json!({"role": "user", "parts": [{"functionResponse": {"id": "c1", "name": "t", "response": response}}]});
        let empty = with(json!({"result": ""}));
        for other in [
            json!({"result": []}),
            json!({"result": {}}),
            json!({"result": null}),
            json!({}),
            Value::Null,
        ] {
            assert!(same_turn(&empty, &with(other.clone())), "{other}");
        }
        assert!(!same_turn(&empty, &with(json!({"result": "x"}))));
    }
}
