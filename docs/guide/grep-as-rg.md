# grep runs as rg

`bash` rewrites a plain `grep` call to `rg` (ripgrep) when an `rg` binary is on the daemon's `PATH`. `rg` skips ignored and binary files (`node_modules`, `.git`, build output) and runs 5-10x faster; on 189 logged commands it also printed 2.3x less output (`.scratch/execute-polish/audit/grep-rg-replay.md`). The model is told to use `rg` and that `grep` is rewritten (`tool.bash.md`).

## What changes

grep's default regex is the basic one, where `\|`, `\(`, `\{`, `\+` and `\?` are operators and the bare characters are literal. `rg` uses Rust regex, the other way round. The rewrite swaps them, so `grep -rn 'foo\|bar' crates` runs as `rg -n -e 'foo|bar' crates`. It also maps flags: `-r`, `-R` and `-I` are dropped, `-h` becomes `-I`, `-L` becomes `--files-without-match`, `-s` becomes `--no-messages`, `-c` adds `--include-zero`, `--include=G` and `--exclude-dir=D` become `-g 'G'` and `-g '!D'`.

## What stays grep

A call runs as `grep`, unchanged, when the rewrite cannot be exact: `-P`, a backreference such as `\1`, `$VAR` or `$(...)`, a subshell, a redirect other than `2>&1` and `2>/dev/null`, `&`, a flag it does not know, a grep with no path that reads stdin, and `git grep`. Without an `rg` binary nothing is rewritten.

## rtk

`rtk rewrite` still runs after this step and turns `rg ...` into `rtk rg ...` (compact, grouped output). Without an `rg` binary the command is left as written, so rtk never produces a failing `rtk rg`. Prefix `rtk bypass` to get raw output.

## Install rg

Put an `rg` binary on the `PATH` the daemon runs with, for example from https://github.com/BurntSushi/ripgrep/releases to `/usr/local/bin/rg`, then check with `rg --version`. No restart is needed: `bash` looks for it on every call.
