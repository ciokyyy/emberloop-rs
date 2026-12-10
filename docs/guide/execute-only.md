# Execute-only mode

By default a Session sees `execute` plus `read`, `edit`, `bash`, `grep` and the other tools as separate tools. Execute-only mode shows the model one tool, `execute`. Every other tool stays callable inside a script as `tools.<name>(...)`. A subagent (worker, scout, reviewer) also keeps `submit`, because it ends its turn with it.

## Turn it on

Add this variable in the Project's Env tab:

```
EL_EXECUTE_ONLY=1
```

It applies to Sessions started after the change. Remove the variable to go back.

## What the model sees

- One declared tool, `execute`. Its description ends with a list of stubs such as `tools.read(path, limit, offset)` and `tools.edit(input)`.
- `tools.help('edit')` prints one tool's full description. `tools.search('file')` finds tools by word.
- A goldfish reviewer has no `execute`, so it keeps its normal tool list.
- The shared policy text still names tools like `read` and `edit`; the `execute` description tells the model to call them as `tools.<name>(...)`.

## Example

```python
src = tools.read('src/main.rs')
tools.edit(input='[src/main.rs#<tag from the read>]\nPUT 3.=3:\n+fn main() {}')
job = tools.bash('cargo build', background=True)   # returns a bg_<id> handle
print(tools.background('wait', id=job, timeout=60))
```

## Fix a failed script

Each `execute` call is saved as a file, and the reply ends with `[saved exec #N]`. Inside a script, `tools.exec_path(N)` returns that file's path. Fix it with `tools.edit`, then run it again with `tools.run(path)`. `tools.run` runs any `.py` file, so shared helper scripts work too.


## Errors

A failed script prints one line per frame, then the exception, and nothing else:

```
exec #430 line 3: helper()
exec #430 line 2 in helper: tools.read('nope.txt')
ToolError: nope.txt: No such file or directory
```

`exec #N` is the saved file, so `tools.exec_path(N)` opens it. Launcher and bridge frames, the `Traceback` header, `~~~^^^` marks and exception chains are left out. A syntax error keeps one caret line. A background script prints the same text. In the web UI a failed `execute` row shows the last frame and the exception line in a red card.

`tools.help('edit')` prints the full description of a built-in tool, including the `edit` patch syntax.
## What the feed shows

The tool description asks the model to start each script with a `# ` comment line saying what it does. The web UI shows that line as the title. While a turn runs, the feed shows one live line: the intent, the latest call and the elapsed time. When the turn ends, the calls fold into one line such as `Worked for 1m 12s · 2 scripts · 4 calls · +2 −1`. Click it to see every call. The answer and the diff counts stay outside the fold.

## Memory

The Python REPL keeps every variable until you delete it or pass `reset=true`. An image read inside a script leaves only a short marker in Python, so images cost nothing there. A large text file does cost its size. The `[vars: ...]` footer shows a string or bytes value of 1 MB or more in megabytes, such as `big:str(200MB)`. A footer `[repl rss: N MiB; pass reset=true to clear]` appears above 512 MiB.
