# Only a `- <level>:` bullet is a Ponytail intensity row

`filter_skill` keeps one level's row of the intensity table and drops the rest. A line counts as a row only when it is a `- <level>:` bullet, because a `- lite: ...` example also names its level in one token; prose bullets that happen to hold a colon are not examples and must survive the filter.

Modules: crates/prompts/src/lib.rs
