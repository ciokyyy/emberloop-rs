#!/usr/bin/env python3
"""Check stored build Sessions against ember-build rules. Deterministic, no model.

usage: python3 -I ember_compliance.py [SESSIONS_DIR]
A build Session = one that sets a ticket to status in-progress/in-review (edit, write, bash or execute).
Rules (each prints ok/FAIL per Session):
  order   first source edit comes after the first in-progress edit
  gate    a check command (scripts/check, cargo, bun run check, nextest) runs before the first reviewer spawn
  pair    both `role: spec` and `role: standards` reviewers were spawned
  record  a done/in-review edit or the tickets script shows the record was kept on disk
"""
import json, os, re, subprocess, sys
from concurrent.futures import ProcessPoolExecutor

ROOT = "/root/.local/share/emberloop-rs/sessions"
TICK = re.compile(r"\.scratch/[A-Za-z0-9_.-]+/(?:issues|tickets)/[0-9]{2}[A-Za-z0-9_.-]*\.md")
START = re.compile(r"(?i)(?:^|\\n|\+)\s*(?:-\s*)?status:\s*(in[ -]progress|in[ -]review)\b")
DONE = re.compile(r"(?i)status:\s*(done|in[ -]review)\b|scripts/tickets|/tickets\b")
GATE = re.compile(r"scripts/check|cargo (?:nextest|test|clippy)|bun run (?:check|test)|vitest")
SCRATCH = re.compile(r"\.scratch/|/\.agents/|/\.tmp/|\.md$")


def load(root, sid):
    d = f"{root}/{sid}"
    lines = []
    p = f"{d}/events.zstd"
    if os.path.exists(p):
        lines += subprocess.run(["zstd", "-dc", p], capture_output=True).stdout.decode("utf8", "replace").split("\n")
    ed = f"{d}/events"
    if os.path.isdir(ed):
        for f in sorted(os.listdir(ed)):
            if f.endswith(".jsonl"):
                lines += open(f"{ed}/{f}", errors="replace").read().split("\n")
    out = []
    for l in lines:
        i = l.find('{"v"')
        if i >= 0:
            try:
                out.append(json.loads(l[i:]))
            except ValueError:
                pass
    return out


def calls(ev):
    # tool name rides the first/finished event; input streams, so keep the longest per call id
    by = {}
    for e in ev:
        if e.get("kind") not in ("tool_started", "tool_finished"):
            continue
        d = e["data"]
        c = by.setdefault(d.get("id"), {"at": e["at"], "name": "", "inp": ""})
        if d.get("name"):
            c["name"] = d["name"].split("__")[-1]
        s = json.dumps(d.get("input"), ensure_ascii=False) if d.get("input") else ""
        if len(s) > len(c["inp"]):
            c["inp"] = s
    return sorted(by.values(), key=lambda c: c["at"])


def one(args):
    root, sid = args
    try:
        cs = calls(load(root, sid))
        title = json.load(open(f"{root}/{sid}/meta.json")).get("title")
    except Exception:
        return None
    started = src = gate = spec = std = rec = None
    for i, c in enumerate(cs):
        n, s = c["name"], c["inp"].replace("\\\\n", "\\n")
        paths = re.findall(r"\[([^\]#]+)#", s) + re.findall(r'"path": "([^"]+)"', s)
        if n in ("edit", "write") and src is None and any(not SCRATCH.search(p) for p in paths):
            src = i
        if n in ("edit", "write", "bash", "execute") and TICK.search(s) and START.search(s) and started is None:
            started = i
        if n in ("bash", "execute") and GATE.search(s) and gate is None:
            gate = i
        if n in ("spawn", "execute") and re.search(r"role\W+spec\b", s) and spec is None:
            spec = i
        if n in ("spawn", "execute") and re.search(r"role\W+standards\b", s) and std is None:
            std = i
        if DONE.search(s) and TICK.search(s) or "scripts/tickets" in s:
            rec = i
    if started is None:
        return None
    first_review = min([x for x in (spec, std) if x is not None], default=None)
    return {
        "sid": sid, "title": title, "src_edits": src is not None,
        "order": src is None or src > started,
        "gate": first_review is None or (gate is not None and gate < first_review),
        "pair": spec is not None and std is not None,
        "record": rec is not None,
    }


if __name__ == "__main__":
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    root = args[0] if args else ROOT
    sids = [s for s in sorted(os.listdir(root)) if os.path.exists(f"{root}/{s}/meta.json")]
    with ProcessPoolExecutor(6) as ex:
        rows = [r for r in ex.map(one, [(root, s) for s in sids], chunksize=4) if r]
    rules = ("order", "gate", "pair", "record")
    for r in rows:
        print(r["sid"][-6:], " ".join(f"{k}={'ok' if r[k] else 'FAIL'}" for k in rules), (r["title"] or "")[:50])
    print(f"{len(rows)} build Sessions of {len(sids)}; " + ", ".join(f"{k} {sum(r[k] for r in rows)}/{len(rows)}" for k in rules))
