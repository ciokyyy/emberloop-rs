# Skill search folds only the query
`skills::valid_name` keeps every skill name lowercase ASCII, so `ranked` lowercases the query alone and compares names as stored; name matching never needs a fold of its own.

Modules: crates/api/src/skills.rs
