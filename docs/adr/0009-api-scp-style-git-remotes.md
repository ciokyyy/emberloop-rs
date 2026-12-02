# scp-style git remotes are rewritten before parsing
`git@host:owner/repo` separates owner from repository with a colon where a URL uses a slash, so `repo_name` replaces `:` with `/` before it splits segments; the last segment is then the clone folder in both forms.

Modules: crates/api/src/project_clone.rs
