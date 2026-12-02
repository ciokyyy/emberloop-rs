# retry_call boxes its future

`retry_call` re-enters `Toolbox::call`, so its future is boxed to break the async `Send`-checking recursion.

Modules: crates/tools/src/failedcalls.rs
