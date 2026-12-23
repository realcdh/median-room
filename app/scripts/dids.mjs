// Traction report from the organisation's tamper-evident activity log: unique
// participant DIDs and calls per function on the room contract, from the grant
// start (2026-11-10 06:00 UTC). Writes traction.md + traction.csv for the
// DoraHacks "DIDs involved" field and the "user dashboard / analytics" proof, into results/.
// Run: T3N_API_KEY=… ORG_DID=… npm run dids
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const RESULTS = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "results");
import { ownerSession } from "../lib/t3.mjs";

const FROM = Date.UTC(2026, 10, 10, 6, 0, 0);
const { t3n, contractName, tenantDid } = await ownerSession();

const rows = [];
let before_seq;
for (;;) {
  // has_custom: only calls the room contract labelled (it labels every success; denied/error rows carry none).
  const page = await t3n.getActivityLog({ from_ms: FROM, has_custom: true, limit: 1000, ...(before_seq ? { before_seq } : {}) });
  rows.push(...page.entries);
  if (page.next_seq == null) break;
  before_seq = page.next_seq;
}

// The maintainer's own test agents (scripts/smoke-live.mjs) are not users.
const tests = new Set(JSON.parse(await readFile(path.join(RESULTS, "test_dids.json"), "utf8")));
const byDid = new Map();
const byFn = new Map();
for (const e of rows) {
  if (e.contract !== contractName || e.actor === tenantDid || tests.has(e.actor)) continue; // other contracts, owner setup, test agents
  const d = byDid.get(e.actor) || { calls: 0, ok: 0, first: e.timestamp_ms, last: e.timestamp_ms };
  d.calls += 1;
  if (e.outcome === "success") d.ok += 1;
  if (e.custom?.room_op === "submit") d.entered = true;
  d.first = Math.min(d.first, e.timestamp_ms);
  d.last = Math.max(d.last, e.timestamp_ms);
  byDid.set(e.actor, d);
  byFn.set(e.function, (byFn.get(e.function) || 0) + 1);
}

const iso = (t) => new Date(t).toISOString().slice(0, 16).replace("T", " ");
const csv = ["did,calls,successful,first_utc,last_utc", ...[...byDid].map(([did, d]) => `${did},${d.calls},${d.ok},${iso(d.first)},${iso(d.last)}`)];
const md = [
  `# Median Room — traction from the T3 activity log`,
  ``,
  `Contract ${contractName} · window from ${iso(FROM)} UTC · generated ${iso(Date.now())} UTC`,
  ``,
  `| measure | value |`,
  `|---|---|`,
  `| unique participant DIDs with a call | ${byDid.size} |`,
  `| of those, DIDs that entered a number | ${[...byDid.values()].filter((d) => d.entered).length} |`,
  `| maintainer test agents left out | ${tests.size} |`,
  `| contract calls | ${[...byDid.values()].reduce((a, d) => a + d.calls, 0)} |`,
  ...[...byFn].map(([f, n]) => `| calls: ${f} | ${n} |`),
  ``,
  `Per-DID rows: traction.csv`,
];
await writeFile(path.join(RESULTS, "traction.csv"), csv.join("\n") + "\n");
await writeFile(path.join(RESULTS, "traction.md"), md.join("\n") + "\n");
console.log(md.join("\n"));
