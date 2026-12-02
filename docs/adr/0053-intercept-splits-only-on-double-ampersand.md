# The bash gate splits on `&&` but not on a lone `&`

A lone `&` belongs to its unit (`>&2`, a trailing background marker), so splitting on it would read `echo x >&2` as a file write. Only `&&` separates the units the routing gate inspects.

Modules: crates/tools/src/intercept.rs
