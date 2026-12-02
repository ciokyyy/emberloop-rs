//! The one catalogue of tools: every name, schema, prompt id, caller roles, availability need and
//! spill category in a single table.
//!
//! `tools` renders the MCP declarations from it, `proxy` renders its four engine tools from it and
//! reads the allowlist and category from it, so a new tool is one row here plus its implementation.
//! The Google wire dialect (uppercase `"type"`) is a wire concern and stays in `crates/proxy`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::Value;

/// What declares a tool: the MCP server, the proxy's own wire injection, or nothing at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Mcp,
    Proxy,
    Internal,
}

/// The wording a spilled result carries in its `[ctx:…]` placeholder line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Shell,
    FileRead,
    Search,
    WebFetch,
    ToolResult,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Shell => "shell output",
            Self::FileRead => "file read",
            Self::Search => "search output",
            Self::WebFetch => "web fetch",
            Self::ToolResult => "tool result",
        }
    }
}

/// Who calls the tool. `Elephant` is a top-level Session; the rest are subagent roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Elephant = 0,
    Reviewer = 1,
    Scout = 2,
    Worker = 3,
    Goldfish = 4,
}

impl Role {
    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A non-role reason a tool can be unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// `ctx_spill_enabled`: spills and `ctx_search` exist.
    CtxSpill,
    /// The Session's HTTP URL: the subagent tools and `build` call it.
    Session,
}

/// Whether `McpServer::tools()` declares the entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advertise {
    Always,
    Never,
    /// Only while the named tool is unavailable (`find` hides when `execute` exists).
    WhenMissing(&'static str),
}

pub struct Entry {
    pub name: &'static str,
    pub surface: Surface,
    /// Prompt Store id; empty for `Surface::Internal`.
    pub prompt: &'static str,
    /// JSON Schema text; empty for `Surface::Internal`.
    pub schema: &'static str,
    pub category: Category,
    pub roles: u8,
    pub needs: &'static [Need],
    pub advertise: Advertise,
}

impl Entry {
    pub fn allows(&self, role: Role) -> bool {
        self.roles & role.bit() != 0
    }
}

const ALL_ROLES: u8 = Role::Elephant.bit()
    | Role::Reviewer.bit()
    | Role::Scout.bit()
    | Role::Worker.bit()
    | Role::Goldfish.bit();
const ELEPHANT_ONLY: u8 = Role::Elephant.bit();
const NO_GOLDFISH: u8 = ALL_ROLES & !Role::Goldfish.bit();
const EDITORS: u8 = Role::Elephant.bit() | Role::Worker.bit();
const WRITERS: u8 = Role::Elephant.bit() | Role::Reviewer.bit() | Role::Worker.bit();
const NO_NEED: &[Need] = &[];
const CTX_SPILL: &[Need] = &[Need::CtxSpill];
const SESSION: &[Need] = &[Need::Session];

/// Every tool the workspace knows, in declaration order: 18 MCP, 4 proxy, `build`.
pub const ALL: [Entry; 23] = [
    Entry {
        name: "spawn",
        surface: Surface::Mcp,
        prompt: "tool.spawn.description",
        schema: r#"{"type":"object","properties":{"role":{"type":"string","enum":["spec","standards","worker","scout","goldfish"]},"tier":{"type":"string","enum":["smol","mid","top"]},"ticketPath":{"type":"string"},"startingPoint":{"type":"string"},"text":{"type":"string"},"title":{"type":"string"},"persona":{"type":"string"},"batch":{"type":"string"}},"required":["role"]}"#,
        category: Category::ToolResult,
        roles: ELEPHANT_ONLY,
        needs: SESSION,
        advertise: Advertise::Always,
    },
    Entry {
        name: "steer",
        surface: Surface::Mcp,
        prompt: "tool.steer.description",
        schema: r#"{"type":"object","properties":{"id":{"type":"string"},"text":{"type":"string"},"tier":{"type":"string","enum":["smol","mid","top"]},"ticketPath":{"type":"string"},"startingPoint":{"type":"string"}},"required":["id","text"]}"#,
        category: Category::ToolResult,
        roles: ELEPHANT_ONLY,
        needs: SESSION,
        advertise: Advertise::Always,
    },
    Entry {
        name: "stop",
        surface: Surface::Mcp,
        prompt: "tool.stop.description",
        schema: r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#,
        category: Category::ToolResult,
        roles: ELEPHANT_ONLY,
        needs: SESSION,
        advertise: Advertise::Always,
    },
    Entry {
        name: "result",
        surface: Surface::Mcp,
        prompt: "tool.result.description",
        schema: r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#,
        category: Category::ToolResult,
        roles: ELEPHANT_ONLY,
        needs: SESSION,
        advertise: Advertise::Always,
    },
    Entry {
        name: "submit",
        surface: Surface::Mcp,
        prompt: "tool.submit.description",
        schema: r#"{"type":"object","properties":{"status":{"type":"string","enum":["done","blocked"]},"report":{"type":"string"},"summary":{"type":"string"}},"required":["status"]}"#,
        category: Category::ToolResult,
        roles: ALL_ROLES,
        needs: SESSION,
        advertise: Advertise::Always,
    },
    Entry {
        name: "read",
        surface: Surface::Mcp,
        prompt: "tool.read.description",
        schema: r#"{"type":"object","properties":{"path":{"type":"string","description":"File, directory, http(s) URL, ctx:<handle> pointer, el://skills/<name> or el://docs/<topic>. Append :raw to a file or URL path to read it whole; without it the first 300 lines. A goldfish Session reads only the Project, the skill roots and its own Session directory."},"offset":{"type":"integer","description":"First line, 1-based."},"limit":{"type":"integer","description":"Maximum lines."},"plain":{"type":"boolean","description":"Return regular file and ctx: lines raw, with no tag header and no line numbers, and without recording them for edit anchors."}},"required":["path"]}"#,
        category: Category::FileRead,
        roles: ALL_ROLES,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "grep",
        surface: Surface::Mcp,
        prompt: "tool.grep.description",
        schema: r#"{"type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string"},"glob":{"type":"string"},"case_insensitive":{"type":"boolean"},"context":{"type":"integer"},"max_results":{"type":"integer"},"output_mode":{"type":"string","enum":["content","files","count","json"]}},"required":["pattern"]}"#,
        category: Category::Search,
        roles: ALL_ROLES,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "edit",
        surface: Surface::Mcp,
        prompt: "tool.edit.description",
        schema: r#"{"type":"object","properties":{"input":{"type":"string"}},"required":["input"]}"#,
        category: Category::ToolResult,
        roles: EDITORS,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "bash",
        surface: Surface::Mcp,
        prompt: "tool.bash.description",
        schema: r#"{"type":"object","properties":{"command":{"type":"string"},"timeout":{"type":"integer","description":"Seconds, default 120, max 600."},"background":{"type":"boolean"}},"required":["command"]}"#,
        category: Category::Shell,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "background",
        surface: Surface::Mcp,
        prompt: "tool.background.description",
        schema: r#"{"type":"object","properties":{"action":{"type":"string","enum":["list","read","wait","stop"]},"id":{"type":"string"},"offset":{"type":"integer"},"timeout":{"type":"integer","description":"Seconds for wait, default 60, max 600."}},"required":["action"]}"#,
        category: Category::Shell,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "write",
        surface: Surface::Mcp,
        prompt: "tool.write.description",
        schema: r#"{"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}"#,
        category: Category::ToolResult,
        roles: WRITERS,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "find",
        surface: Surface::Mcp,
        prompt: "tool.find.description",
        schema: r#"{"type":"object","properties":{"query":{"type":"string"},"grep_keywords":{"type":"array","items":{"type":"string"}},"path":{"type":"string"},"mode":{"type":"string","enum":["search","outline","architecture","trace"]},"direction":{"type":"string","enum":["inbound","outbound"]},"depth":{"type":"integer","minimum":1,"maximum":5},"limit":{"type":"integer"}}}"#,
        category: Category::Search,
        roles: ALL_ROLES,
        needs: NO_NEED,
        advertise: Advertise::WhenMissing("execute"),
    },
    Entry {
        name: "todo",
        surface: Surface::Mcp,
        prompt: "tool.todo.description",
        schema: r#"{"type":"object","properties":{"action":{"type":"string","enum":["read","set","add","update","remove","clear"],"description":"read the list, set it whole, add items, update items by id, remove ids, or clear it."},"items":{"type":"array","description":"For set and add.","items":{"type":"object","properties":{"content":{"type":"string"},"status":{"type":"string","enum":["pending","in_progress","completed","cancelled"]}},"required":["content"]}},"after":{"type":"string","description":"For add: insert after this id."},"updates":{"type":"array","description":"For update.","items":{"type":"object","properties":{"id":{"type":"string"},"content":{"type":"string"},"status":{"type":"string","enum":["pending","in_progress","completed","cancelled"]}},"required":["id"]}},"ids":{"type":"array","description":"For remove.","items":{"type":"string"}}},"required":["action"]}"#,
        category: Category::ToolResult,
        roles: ALL_ROLES,
        needs: NO_NEED,
        advertise: Advertise::Never,
    },
    Entry {
        name: "websearch",
        surface: Surface::Mcp,
        prompt: "tool.websearch.description",
        schema: r#"{"type":"object","properties":{"query":{"type":"string"},"count":{"type":"integer"},"freshness":{"type":"string","enum":["day","week","month","year"]},"domains":{"type":"array","items":{"type":"string"}},"provider":{"type":"string","enum":["auto","brave","exa","deepseek"]},"fresh":{"type":"boolean"}},"required":["query"]}"#,
        category: Category::Search,
        roles: ALL_ROLES,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "ctx_search",
        surface: Surface::Mcp,
        prompt: "tool.ctx_search.description",
        schema: r#"{"type":"object","properties":{"queries":{"type":"array","items":{"type":"string"},"description":"One or more search strings."},"source":{"type":"string","description":"Optional ctx: handle to scope the search to one stored output."},"limit":{"type":"integer","description":"Matches per query (default 3)."}},"required":["queries"]}"#,
        category: Category::Search,
        roles: ALL_ROLES,
        needs: CTX_SPILL,
        advertise: Advertise::Always,
    },
    Entry {
        name: "skill_search",
        surface: Surface::Mcp,
        prompt: "tool.skill_search.description",
        schema: r#"{"type":"object","properties":{"query":{"type":"string","description":"One or more words to rank skills by."},"limit":{"type":"integer","description":"Matches to return (default 5, max 20)."}},"required":["query"]}"#,
        category: Category::ToolResult,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "retry_call",
        surface: Surface::Mcp,
        prompt: "tool.retry_call.description",
        schema: r#"{"type":"object","properties":{"id":{"type":"integer","description":"Failed call number from [failed call #N]."},"set":{"type":"object","description":"Top-level argument fields to overwrite (set a key to null to remove it).","additionalProperties":true},"patches":{"type":"array","description":"Sequential exact-once { old, new } string replacements applied across string arguments.","items":{"type":"object","properties":{"old":{"type":"string"},"new":{"type":"string"}},"required":["old","new"]}}},"required":["id"]}"#,
        category: Category::ToolResult,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "execute",
        surface: Surface::Mcp,
        prompt: "tool.execute.description",
        schema: r#"{"type":"object","properties":{"code":{"type":"string","description":"The Python code to run in the persistent REPL."},"timeout":{"type":"integer","description":"Seconds, default 120, max 600."},"background":{"type":"boolean"},"reset":{"type":"boolean","description":"Discard the persistent REPL state first; alone it returns [repl reset]."}}}"#,
        category: Category::Shell,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "compress",
        surface: Surface::Proxy,
        prompt: "compress",
        schema: r#"{"type":"object","properties":{"ranges":{"type":"array","description":"Every range to fold, numbered against the conversation as it is now","items":{"type":"object","properties":{"start":{"type":"integer","description":"First turn index to fold"},"end":{"type":"integer","description":"Turn index after the last folded turn"},"summary":{"type":"string","description":"Summary of the folded turns, the only record kept"},"topic":{"type":"string","description":"Optional short topic"}},"required":["start","end","summary"]}}},"required":["ranges"]}"#,
        category: Category::ToolResult,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "decompress",
        surface: Surface::Proxy,
        prompt: "decompress",
        schema: r#"{"type":"object","properties":{"blockId":{"type":"string","description":"Block id returned by compress"},"toFile":{"type":"string","description":"Plain file name under the session spill dir"},"full":{"type":"boolean","description":"Accepted for parity; phase 1 has one tier"}},"required":["blockId"]}"#,
        category: Category::ToolResult,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "search_context",
        surface: Surface::Proxy,
        prompt: "search_context",
        schema: r#"{"type":"object","properties":{"query":{"type":"string","description":"Words to find, case-insensitive"},"limit":{"type":"integer","description":"Maximum results"}},"required":["query"]}"#,
        category: Category::ToolResult,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "acp_status",
        surface: Surface::Proxy,
        prompt: "acp_status.description",
        schema: r#"{"type":"object","properties":{},"required":[]}"#,
        category: Category::ToolResult,
        roles: NO_GOLDFISH,
        needs: NO_NEED,
        advertise: Advertise::Always,
    },
    Entry {
        name: "build",
        surface: Surface::Internal,
        prompt: "",
        schema: "",
        category: Category::ToolResult,
        roles: ELEPHANT_ONLY,
        needs: SESSION,
        advertise: Advertise::Never,
    },
];

/// The parsed `Entry.schema` of every declaring row, built once.
static PARSED: LazyLock<BTreeMap<&'static str, Value>> = LazyLock::new(|| {
    ALL.iter()
        .filter(|entry| entry.surface != Surface::Internal)
        .filter_map(|entry| {
            let schema = serde_json::from_str(entry.schema).ok()?;
            Some((entry.name, schema))
        })
        .collect()
});

pub fn get(name: &str) -> Option<&'static Entry> {
    ALL.iter().find(|entry| entry.name == name)
}

pub fn mcp() -> impl Iterator<Item = &'static Entry> {
    ALL.iter().filter(|entry| entry.surface == Surface::Mcp)
}

pub fn proxy() -> impl Iterator<Item = &'static Entry> {
    ALL.iter().filter(|entry| entry.surface == Surface::Proxy)
}

pub fn is_proxy(name: &str) -> bool {
    get(name).is_some_and(|entry| entry.surface == Surface::Proxy)
}

/// Whether `role` may call the tool. An unknown name (a dotted MCP tool) is allowed.
pub fn allows(name: &str, role: Role) -> bool {
    get(name).is_none_or(|entry| entry.allows(role))
}

/// A declared tool marked `Advertise::Never` is switched off: no caller reaches it, `execute`
/// scripts included. `find` (`WhenMissing`) and the `Internal` rows stay reachable.
pub fn disabled(name: &str) -> bool {
    get(name).is_some_and(|e| e.surface == Surface::Mcp && e.advertise == Advertise::Never)
}

/// The state `available` reads: the caller's role plus the two non-role switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Availability {
    pub role: Role,
    pub ctx_spill: bool,
    pub session: bool,
}

/// Whether the tool is allowed for `state.role` and every `need` is met.
pub fn available(name: &str, state: Availability) -> bool {
    let Some(entry) = get(name) else {
        return true;
    };
    entry.allows(state.role)
        && entry.needs.iter().all(|need| match need {
            Need::CtxSpill => state.ctx_spill,
            Need::Session => state.session,
        })
}

/// The entry's input schema, parsed once. `None` for an internal row and an unknown name.
pub fn schema_json(name: &str) -> Option<&'static Value> {
    PARSED.get(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_has_one_prompt_id_and_one_schema() {
        assert_eq!(ALL.len(), 23);
        for entry in ALL.iter() {
            let internal = entry.surface == Surface::Internal;
            assert_eq!(
                schema_json(entry.name).is_some(),
                !internal,
                "{} schema",
                entry.name
            );
            assert_eq!(entry.prompt.is_empty(), internal, "{} prompt", entry.name);
            assert_eq!(
                entry.schema.is_empty(),
                internal,
                "{} schema text",
                entry.name
            );
        }
        assert_eq!(mcp().count(), 18);
        assert_eq!(proxy().count(), 4);
    }

    #[test]
    fn internal_entries_are_never_advertised_or_declared() {
        for entry in ALL.iter().filter(|e| e.surface == Surface::Internal) {
            assert_eq!(entry.advertise, Advertise::Never, "{}", entry.name);
            assert!(!mcp().any(|declared| declared.name == entry.name));
            assert!(!proxy().any(|declared| declared.name == entry.name));
            assert!(!is_proxy(entry.name));
        }
    }
}
