# A build link route refuses a subagent caller
A Session that has `bash` can POST an API route itself, so an HTTP route is not a trust boundary against a subagent acting for its parent. The build link handler therefore refuses a Session that carries a reviewer role (403), on top of the entry points that already guard one-shot Sessions.

Modules: crates/api/src/build.rs
