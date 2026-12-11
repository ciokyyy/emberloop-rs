use std::collections::BTreeSet;

use serde_json::Value;

use crate::turnkeys;

const SHOWN_CHARS: usize = 120;

type FlatPart = (Value, Value);

fn flat_parts(turn: &Value) -> Vec<FlatPart> {
    let mut frame = turnkeys::canonical(turn);
    if let Some(map) = frame.as_object_mut() {
        map.remove("parts");
    }
    turn["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part.get("opaque").is_none() && part.get("text") != Some(&"".into()))
        .map(|part| (frame.clone(), turnkeys::canonical(part)))
        .collect()
}

pub fn same_parts(a: &[Value], b: &[Value]) -> bool {
    let flat = |turns: &[Value]| turns.iter().flat_map(flat_parts).collect::<Vec<_>>();
    flat(a) == flat(b)
}
pub fn flat_spans(contents: &[Value], wanted: &[Value]) -> Vec<Vec<usize>> {
    let want: Vec<FlatPart> = wanted.iter().flat_map(flat_parts).collect();
    if want.is_empty() {
        return Vec::new();
    }
    let views: Vec<Vec<FlatPart>> = contents.iter().map(flat_parts).collect();
    (0..views.len())
        .filter(|&start| views[start].first() == want.first())
        .filter_map(|start| span_at(&views, start, &want))
        .collect()
}

fn span_at(views: &[Vec<FlatPart>], start: usize, want: &[FlatPart]) -> Option<Vec<usize>> {
    let mut seen = 0;
    for (index, view) in views.iter().enumerate().skip(start) {
        let end = seen + view.len();
        if end > want.len() || want[seen..end] != view[..] {
            return None;
        }
        seen = end;
        if seen == want.len() {
            return Some((start..=index).collect());
        }
    }
    None
}

pub fn first_difference(stored: &Value, request: &Value) -> String {
    difference(
        &turnkeys::canonical(stored),
        &turnkeys::canonical(request),
        "",
    )
    .unwrap_or_default()
}

fn difference(stored: &Value, request: &Value, path: &str) -> Option<String> {
    match (stored, request) {
        (Value::Object(a), Value::Object(b)) => a
            .keys()
            .chain(b.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .find_map(|key| field_difference(a.get(key), b.get(key), &format!("{path}/{key}"))),
        (Value::Array(a), Value::Array(b)) => (0..a.len().max(b.len())).find_map(|index| {
            field_difference(a.get(index), b.get(index), &format!("{path}/{index}"))
        }),
        _ => (stored != request).then(|| line(path, Some(stored), Some(request))),
    }
}

fn field_difference(stored: Option<&Value>, request: Option<&Value>, path: &str) -> Option<String> {
    match (stored, request) {
        (Some(a), Some(b)) => difference(a, b, path),
        (None, None) => None,
        _ => Some(line(path, stored, request)),
    }
}

fn line(path: &str, stored: Option<&Value>, request: Option<&Value>) -> String {
    format!(
        "{path}: stored {} vs request {}",
        shown(stored),
        shown(request)
    )
}

fn shown(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "<absent>".to_string();
    };
    let text = value.to_string();
    match text.char_indices().nth(SHOWN_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn result(id: &str, text: &str) -> Value {
        json!({"functionResponse": {"id": id, "name": "tool", "response": {"result": text}}})
    }

    fn user(parts: Vec<Value>) -> Value {
        json!({"role": "user", "parts": parts})
    }

    #[test]
    fn parallel_results_split_in_the_store_match_one_merged_turn() {
        let wanted = vec![user(vec![result("a", "1")]), user(vec![result("b", "2")])];
        let request = vec![
            json!({"role": "model", "parts": [{"text": "go"}]}),
            user(vec![result("a", "1"), result("b", "2")]),
        ];
        assert_eq!(flat_spans(&request, &wanted), vec![vec![1]]);
    }

    #[test]
    fn a_merged_store_matches_split_results_and_a_dropped_thinking_part() {
        let wanted = vec![
            json!({"role": "model", "parts": [{"opaque": {"type": "thinking"}}, {"text": "go"}]}),
            user(vec![result("a", "1"), result("b", "2")]),
        ];
        let request = vec![
            json!({"role": "model", "parts": [{"text": "go"}]}),
            user(vec![result("a", "1")]),
            user(vec![result("b", "2")]),
        ];
        assert_eq!(flat_spans(&request, &wanted), vec![vec![0, 1, 2]]);
    }

    #[test]
    fn a_span_ending_inside_a_request_turn_does_not_match() {
        let wanted = vec![user(vec![result("a", "1")])];
        let request = vec![user(vec![result("a", "1"), result("b", "2")])];
        assert!(flat_spans(&request, &wanted).is_empty());
    }

    #[test]
    fn roles_must_agree() {
        let wanted = vec![json!({"role": "model", "parts": [{"text": "x"}]})];
        let request = vec![json!({"role": "user", "parts": [{"text": "x"}]})];
        assert!(flat_spans(&request, &wanted).is_empty());
    }

    #[test]
    fn the_first_difference_names_the_field_and_cuts_long_values() {
        let stored = user(vec![result("a", "old")]);
        let request = user(vec![result("a", &"n".repeat(300))]);
        let text = first_difference(&stored, &request);
        assert!(
            text.starts_with(
                "/parts/0/functionResponse/response/result: stored \"old\" vs request \"nnn"
            ),
            "{text}"
        );
        assert!(text.ends_with('…'), "{text}");
        assert!(text.chars().count() < 260, "{text}");
        assert_eq!(first_difference(&stored, &stored), "");
    }

    #[test]
    fn a_missing_field_reads_absent() {
        let stored = json!({"role": "user", "parts": [{"text": "a"}], "extra": 1});
        let request = json!({"role": "user", "parts": [{"text": "a"}]});
        assert_eq!(
            first_difference(&stored, &request),
            "/extra: stored 1 vs request <absent>"
        );
    }
}
