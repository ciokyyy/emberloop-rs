# Month buckets use Hinnant's civil-date algorithm
`status` buckets usage by UTC month and converts epoch milliseconds with Howard Hinnant's civil-from-days / days-from-civil pair (proleptic Gregorian) instead of adding a date crate for two functions.

Modules: crates/api/src/status.rs
