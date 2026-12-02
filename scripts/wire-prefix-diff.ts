#!/usr/bin/env bun

import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export type Diff = { equal: boolean; shared: number; path: string | null };

export function sharedPrefix(a: Uint8Array, b: Uint8Array): number {
  const limit = Math.min(a.length, b.length);
  let i = 0;
  while (i < limit && a[i] === b[i]) {
    i += 1;
  }
  return i;
}

export function firstDifferencePath(
  a: unknown,
  b: unknown,
  at = "",
): string | null {
  if (Array.isArray(a) && Array.isArray(b)) {
    for (let i = 0; i < Math.min(a.length, b.length); i += 1) {
      const found = firstDifferencePath(a[i], b[i], `${at}[${i}]`);
      if (found !== null) return found;
    }
    return a.length === b.length ? null : atRoot(at);
  }
  if (
    a !== null &&
    b !== null &&
    typeof a === "object" &&
    typeof b === "object" &&
    !Array.isArray(a) &&
    !Array.isArray(b)
  ) {
    const left = a as Record<string, unknown>;
    const right = b as Record<string, unknown>;
    const leftKeys = Object.keys(left);
    const rightKeys = Object.keys(right);
    for (let i = 0; i < Math.max(leftKeys.length, rightKeys.length); i += 1) {
      if (leftKeys[i] !== rightKeys[i]) {
        const added = rightKeys[i] && !(rightKeys[i] in left) ? rightKeys[i] : undefined;
        const removed = leftKeys[i] && !(leftKeys[i] in right) ? leftKeys[i] : undefined;
        const key = added ?? removed ?? rightKeys[i] ?? leftKeys[i];
        return at === "" ? key : `${at}.${key}`;
      }
      const key = leftKeys[i];
      const found = firstDifferencePath(
        left[key],
        right[key],
        at === "" ? key : `${at}.${key}`,
      );
      if (found !== null) return found;
    }
    return null;
  }
  return a === b ? null : atRoot(at);
}

function atRoot(path: string): string {
  return path === "" ? "$" : path;
}

export function diffBodies(before: string, after: string): Diff {
  const a = new TextEncoder().encode(before);
  const b = new TextEncoder().encode(after);
  const shared = sharedPrefix(a, b);
  if (shared === a.length && a.length === b.length) {
    return { equal: true, shared, path: null };
  }
  const path = firstDifferencePath(JSON.parse(before), JSON.parse(after));
  return { equal: false, shared, path: atRoot(path ?? "") };
}

function printDiff(diff: Diff): void {
  console.log(`first difference: ${diff.path ?? "none"}`);
  console.log(
    `shared prefix: ${diff.shared} bytes (≈ ${Math.round(diff.shared / 4)} tokens)`,
  );
}

function selftest(): number {
  const failures: string[] = [];
  let checks = 0;
  const expect = (label: string, actual: unknown, wanted: unknown) => {
    checks += 1;
    if (JSON.stringify(actual) !== JSON.stringify(wanted)) {
      failures.push(`${label}: got ${JSON.stringify(actual)}, want ${JSON.stringify(wanted)}`);
    }
  };
  const run = (before: string, after: string) => diffBodies(before, after);

  const equal = run('{"a":1}', '{"a":1}');
  expect("equal: equal", equal.equal, true);
  expect("equal: shared", equal.shared, 7);
  expect("equal: path", equal.path, null);

  const appended = run('{"a":1}', '{"a":1,"b":2}');
  expect("appended: equal", appended.equal, false);
  expect("appended: shared", appended.shared, 6);
  expect("appended: path", appended.path, "b");

  const prefix = '{"contents":[{"role":"user","parts":[{"text":"a';
  const before = `${prefix}a"}]}]}`;
  const after = `${prefix}b"}]}]}`;
  const changed = run(before, after);
  expect("changed: equal", changed.equal, false);
  expect("changed: shared", changed.shared, prefix.length);
  expect("changed: path", changed.path, "contents[0].parts[0].text");
  const inserted = run('{"a":1,"c":3}', '{"a":1,"b":2,"c":4}');
  expect("inserted: path", inserted.path, "b");

  const dir = mkdtempSync(join(tmpdir(), "wire-prefix-diff-"));
  try {
    const beforePath = join(dir, "before.json");
    const afterPath = join(dir, "after.json");
    writeFileSync(beforePath, before);
    writeFileSync(afterPath, after);
    const cli = Bun.spawnSync([
      process.execPath,
      import.meta.path,
      beforePath,
      afterPath,
    ]);
    const stdout = cli.stdout.toString();
    expect("cli: exit status", cli.exitCode, 1);
    expect(
      "cli: path line",
      stdout.split("\n")[0],
      "first difference: contents[0].parts[0].text",
    );
    expect(
      "cli: prefix line",
      stdout.split("\n")[1],
      `shared prefix: ${prefix.length} bytes (≈ ${Math.round(prefix.length / 4)} tokens)`,
    );

    const missing = Bun.spawnSync([
      process.execPath,
      import.meta.path,
      join(dir, "absent.json"),
      afterPath,
    ]);
    expect("cli: unreadable status", missing.exitCode, 2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }

  if (failures.length > 0) {
    for (const failure of failures) console.error(failure);
    console.error(`selftest: ${failures.length} failed`);
    return 1;
  }
  console.log(`selftest: ${checks} passed`);
  return 0;
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  if (args[0] === "--selftest") {
    process.exit(selftest());
  }
  if (args.length !== 2) {
    console.error("usage: bun scripts/wire-prefix-diff.ts <before.json> <after.json>");
    process.exit(2);
  }
  let texts: [string, string];
  try {
    texts = [await Bun.file(args[0]).text(), await Bun.file(args[1]).text()];
  } catch {
    console.error(`cannot read ${args[0]} or ${args[1]}`);
    process.exit(2);
  }
  let diff: Diff;
  try {
    diff = diffBodies(texts[0], texts[1]);
  } catch {
    console.error("cannot parse the bodies as JSON");
    process.exit(2);
  }
  printDiff(diff);
  process.exit(diff.equal ? 0 : 1);
}
