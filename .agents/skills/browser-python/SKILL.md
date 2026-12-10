---
name: browser-python
description: Use when a Session must drive a browser from Python inside `execute` (open a page, scope a snapshot, click, read, screenshot, keep one browser across calls) instead of calling the `agent-browser` CLI. Covers install, the code-mode registry, scoping output, and not leaking browsers.
---

# Browser from Python (pyagentbrowser)

`pyagentbrowser` is the `agent-browser` engine as a Python SDK, in-process: no CLI spawn per call
and typed results, so a script scopes a page to a few hundred bytes before anything reaches the
model. Pinned to `0.43.0.2` (alpha: the API changes between minor versions).

## Setup (once per machine, ~5 s, 35 MB)

```python
import os, sys, subprocess
sys.path.insert(0, subprocess.check_output(
    ["bash", "/root/projects/emberloop-rs/.agents/skills/browser-python/scripts/setup.sh"], text=True).strip())
os.environ.pop("NO_PROXY", None); os.environ.pop("no_proxy", None); os.environ.pop("AGENT_BROWSER_PROXY_BYPASS", None)
import agentbrowser.agent as browser_agent
from agentbrowser import SnapshotSpec
```

`setup.sh` installs into `$EMBERLOOP_HOME/python/pyagentbrowser` (shared by all Sessions) and prints
that path. Resolve the script path from this skill's own folder if the project root differs. The
`NO_PROXY` pops matter: the SDK refuses a proxy-bypass list under some engines.

The browser comes from the env the shell prelude exports (`AGENT_BROWSER_ENGINE`,
`AGENT_BROWSER_EXECUTABLE_PATH`, `AGENT_BROWSER_ARGS`), which `execute` inherits. Chrome headless
shell is the default and runs as root without `--no-sandbox`. Obscura is opt-in
(`AGENT_BROWSER_ENGINE=obscura` in `$EMBERLOOP_ENV_FILE`): it clicks without updating the page,
so use it for text scraping only.

## One browser across `execute` calls

```python
b = browser_agent.get("work") if "work" in browser_agent.names() else browser_agent.create("work")
```

`create(name)` takes no launch options; the env above decides. The registry lives as long as the
`execute` Python process, so later calls use `browser_agent.get("work")`.

## Look at a page cheaply

```python
b.page.open(url)
main = b.page.observe(SnapshotSpec(selector="main"))   # aria tree of one region
print(len(main.text), main.text[:1500])                # the whole page is 50 KB+; scope it
tab = main.one(role="tab", name="Tokens")              # LookupError on 0 or 2+ matches
res = tab.click()
print(res.diff.changed)                                # did the page react
b.page.capture.screenshot("/tmp/shot.png")             # then `tools.read` it to see the image
b.page.evaluate("document.title")                      # one value instead of a dump
b.page.read().content                                  # page text; 35-76 KB, slice it
```

`observe()` with no spec is interactive-only and still large (50 KB on a busy page). Pass a
`SnapshotSpec(selector=...)`. `observe(selector=...)` is a `TypeError`. A selector that matches
nothing raises `Selector ... did not match any element`.

Other useful calls: `b.page.find`, `b.page.wait_for_text / wait_for_selector / wait_for_url`,
`b.page.geometry`, `b.emulation.viewport(...)`, `b.tabs`, `b.native` (raw protocol). Run
`print(browser_agent.help())` for the task map; docs: https://peter-gy.github.io/pyagentbrowser/llms.txt.

## Do not leak browsers

The SDK owns the browser inside the Python process. A normal exit or `SIGINT` closes it;
`SIGTERM`/`SIGKILL` of that process does not, and the idle timeout does not apply. So:

```python
try:
    ...                      # work
finally:
    browser_agent.close("work")      # or browser_agent.close_all()
```

Before finishing, `pgrep -a chrome-headless-shell` must show nothing of yours. Kill stragglers
with `pkill -f chrome-headless-shell`. A page with a reactive loop grows the heap until
`--max-old-space-size=512` fires; see `browser-exploration` for the cgroup cap.

## When to use the CLI instead

One-off check from `bash`: `agent-browser open <url>; agent-browser snapshot -i -s main`. The CLI
daemon closes an idle browser itself (`AGENT_BROWSER_IDLE_TIMEOUT_MS`), so it cannot leak. Use
Python when a task needs several steps with logic between them.
