// End-to-end check of local mode through the real HTTP API:
// 13 participants join one room; stats say "waiting" below k = 10, are served at 10,
// reused at 11–12, refreshed at 13; no response ever carries an exact entry.
// Start the server first: JOINS_PER_HOUR=100 npm run local   (PORT defaults to 8787)
const base = process.env.BASE || "http://localhost:8787";
const post = async (p, b) => (await fetch(base + p, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(b) })).json();

const room = `tutor-math-hs`;
const values = [23000, 27000, 31000, 36000, 41000, 26000, 29000, 33000, 38000, 46000, 52000, 24000, 61000];
const seen = [];
let pass = 0;
let fail = 0;
const check = (name, ok) => (ok ? pass++ : fail++, console.log(`${ok ? "PASS" : "FAIL"}  ${name}`));

const people = [];
for (const v of values) {
  const id = await post("/api/join", {});
  people.push(id);
  const r = await post("/api/call", { op: "submit", room_id: room, value: v, did: id.did });
  seen.push(JSON.stringify(r));
  const s = await post("/api/call", { op: "stats", room_id: room, did: id.did });
  seen.push(JSON.stringify(s));
  const n = people.length;
  if (n < 10) check(`n=${n}: waiting below k`, s.status === "waiting" && s.have === n && s.need === 10 && s.median === undefined);
  if (n === 10) check(`n=10: first result, fresh`, s.fresh === true && s.n === 10);
  if (n === 11 || n === 12) check(`n=${n}: snapshot reused`, s.fresh === false && s.n === 10);
  if (n === 13) check(`n=13: refreshed after 3 new entries`, s.fresh === true && s.n === 13);
}
const outsider = await post("/api/join", {});
const o = await post("/api/call", { op: "stats", room_id: room, did: outsider.did });
check("no stats for someone who has not entered", o.status === "not_entered" && o.median === undefined);
const bad = await post("/api/call", { op: "submit", room_id: room, value: 999999999, did: outsider.did });
check("out-of-range value refused without echoing it", /outside/.test(bad.error || "") && !JSON.stringify(bad).includes("999999999"));
const leaked = values.filter((v) => seen.some((s) => s.includes(String(v))));
check(`no exact entry in ${seen.length} responses`, leaked.length === 0);
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
