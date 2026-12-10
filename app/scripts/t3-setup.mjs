// One-time setup on Terminal 3 (testnet by default), following the ADK walkthrough:
//   1. organisation (reuses ORG_DID if set — creating one is not idempotent)
//   2. register contract/target/wasm32-wasip2/release/median_room.wasm at tail "room"
//   3. create the three private maps, readable/writable only by that contract id
//   4. open every room in rooms.json (a self call by the owner)
// Run: T3N_API_KEY=… [ORG_DID=…] npm run setup
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { ownerSession, CONTRACT_TAIL, CONTRACT_VERSION } from "../lib/t3.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const WASM = path.join(here, "..", "..", "contract", "target", "wasm32-wasip2", "release", "median_room.wasm");
const { sdk, t3n, tenant, tenantDid, contractName } = await ownerSession();
console.log("owner", tenantDid);

let orgDid = process.env.ORG_DID;
if (!orgDid) {
  orgDid = (await t3n.createOrganisation("Median Room")).value;
  console.log(`created organisation — export ORG_DID="${orgDid}"`);
}

let contractId;
try {
  const r = await tenant.contracts.register({ tail: CONTRACT_TAIL, version: CONTRACT_VERSION, wasm: await readFile(WASM) });
  contractId = r.contract_id;
  console.log(`registered ${contractName} ${CONTRACT_VERSION} as contract id ${contractId} — keep it`);
} catch (e) {
  if (!/not higher than current version/i.test(String(e.message))) throw e;
  console.log(`${contractName} ${CONTRACT_VERSION} already registered; raise CONTRACT_VERSION for a new build`);
}

if (contractId !== undefined) {
  const acl = { writers: { only: [contractId] }, readers: { only: [contractId] } };
  for (const tail of ["rooms", "entries", "snaps"]) {
    try {
      await tenant.maps.create({ tail, visibility: "private", ...acl });
      console.log(`map z:…:${tail} created`);
    } catch (e) {
      if (!/already.?exists/i.test(String(e.message))) throw e;
      await tenant.maps.update(tail, acl);
      console.log(`map z:…:${tail} moved to contract id ${contractId}`);
    }
  }
}

const version = await sdk.getContractVersion(sdk.getNodeUrl(), contractName);
const rooms = JSON.parse(await readFile(path.join(here, "..", "rooms.json"), "utf8"));
for (const room of rooms) {
  try {
    await t3n.executeAndDecode({ contract_id: contractName, contract_version: version, function_name: "create-room", input: room });
    console.log("room opened:", room.room_id);
  } catch (e) {
    console.log("room", room.room_id, "→", String(e.message));
  }
}
console.log(`balance: ${sdk.formatTokens((await t3n.getBalance()).available)} credits`);
