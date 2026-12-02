# todo loads a pre-id list as a bare array

Lists written before stable ids existed were a bare JSON array of items. Loading accepts that shape as well as the current `{next, items}` plan and assigns ids, so an old Session file still reads back.

Modules: crates/tools/src/todo.rs
