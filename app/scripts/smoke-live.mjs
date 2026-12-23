// Live check on T3N testnet, in a room of its own ("smoke-test", k = 5) so no seed room ever
// holds a made-up value. The agent it creates is the maintainer's, not a user: its DID goes to
// results/test_dids.json and scripts/dids.mjs leaves it out. Run: npm run smoke:live
import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import { ownerSession, mintParticipant, participantCall } from "../lib/t3.mjs";

const OUT = new URL("../../results/test_dids.json", import.meta.url);
const room_id = "smoke-test";
const { sdk, t3n, contractName } = await ownerSession();
const version = await sdk.getContractVersion(sdk.getNodeUrl(), contractName);
const open = (input) => t3n.executeAndDecode({ contract_id: contractName, contract_version: version, function_name: "create-room", input });
const room = { room_id, title: "Maintainer smoke test", unit: "KRW", min: 1000, max: 100000, k: 5, bucket: 5000, step: 1 };
await open(room).catch((e) => assert.match(e.message, /already exists/));

const a = await mintParticipant();
const dids = JSON.parse(await readFile(OUT, "utf8").catch(() => "[]"));
await writeFile(OUT, JSON.stringify([...dids, a.did], null, 1) + "\n");
const call = (op, input = {}) => participantCall(a.apiKey, op, { room_id, ...input });
const pass = (name, extra = "") => console.log("PASS ", name, extra);

console.log(`contract ${contractName} ${version}`);
assert.equal((await call("submit", { value: 31337 })).entered, true);
pass("participant agent enters a number as itself, no delegation");
const s = await call("stats");
assert.ok(s.status === "open" ? !JSON.stringify(s).includes("31337") : s.have < s.need);
pass("stats", JSON.stringify(s));
await assert.rejects(call("submit", { value: 999999 }));
pass("out-of-range number is refused");
await assert.rejects(call("create-room", room));
pass("a participant cannot open a room");
await call("leave");
assert.equal((await call("stats")).status, "not_entered");
pass("after leave the entry is gone");
