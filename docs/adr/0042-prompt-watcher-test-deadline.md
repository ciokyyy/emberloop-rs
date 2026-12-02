# The prompt-override watcher test waits on a real deadline

The watcher is a real thread on a real interval, so its test cannot fake time: it waits on a five-second deadline and yields while waiting, which keeps the wait out of the check's sleep budget that bans direct sleeps in tests.

Modules: crates/prompts/src/tests.rs
