// Terminal 3 side of Median Room. Written against @terminal3/t3n-sdk 5.46
// following docs.terminal3.io (Quickstart, Create Organisation, Register,
// Store-grant-check). Needs T3N_API_KEY, ORG_DID and the contract registered by
// scripts/t3-setup.mjs. Not yet run against testnet — see README "Status".

export const CONTRACT_TAIL = process.env.CONTRACT_TAIL || "room";
export const CONTRACT_VERSION = process.env.CONTRACT_VERSION || "0.1.0";
export const ROOM_FUNCTIONS = ["submit", "stats", "leave"];

let cached;

/** Authenticated owner session (the builder's tenant). */
export async function ownerSession() {
  if (cached) return cached;
  const sdk = await import("@terminal3/t3n-sdk");
  const env = process.env.T3N_ENV || "testnet";
  sdk.setEnvironment(env);
  const key = process.env.T3N_API_KEY;
  if (!key) throw new Error("T3N_API_KEY is not set");
  const wasmComponent = await sdk.loadWasmComponent();
  const address = sdk.eth_get_address(key);
  const t3n = new sdk.T3nClient({
    trustAnchor: await sdk.resolveTrustAnchor(env),
    wasmComponent,
    handlers: { EthSign: sdk.metamask_sign(address, undefined, key) },
  });
  await t3n.handshake();
  const tenantDid = (await t3n.authenticate(sdk.createEthAuthInput(address))).value;
  const contractName = `z:${tenantDid.slice("did:t3n:".length)}:${CONTRACT_TAIL}`;
  const tenant = new sdk.TenantClient({ t3n, baseUrl: sdk.getNodeUrl(), tenantDid });
  cached = { sdk, t3n, tenant, tenantDid, contractName };
  return cached;
}

/**
 * One participant = one org-owned agent DID, funded from the owner's balance
 * and granted only submit/stats/leave on the room contract. The API key goes
 * back to the participant's browser and is not stored by the server.
 */
export async function mintParticipant() {
  const { sdk, t3n, contractName } = await ownerSession();
  const orgDid = process.env.ORG_DID;
  if (!orgDid) throw new Error("ORG_DID is not set (run scripts/t3-setup.mjs)");
  const name = `room-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
  const agent = await t3n.createAgent(orgDid, name);
  const agentDid = agent.agentDid.value;
  const credits = Number(process.env.FUND_CREDITS || 2);
  await t3n.fundAgent(agentDid, sdk.toBaseUnits(credits));
  await t3n.updateMemberDelegation(
    sdk.fanOutGrant({ grantee: agentDid, contract_id: contractName, scopes: [], allowed_hosts: [] }, ROOM_FUNCTIONS),
  );
  return { did: agentDid, apiKey: agent.apiKey, credits };
}

/** A participant's call, signed with that participant's own agent key. */
export async function participantCall(apiKey, functionName, input) {
  const { sdk, tenantDid, contractName } = await ownerSession();
  const contractVersion = await sdk.getContractVersion(sdk.getNodeUrl(), contractName);
  return sdk.invoke({
    baseUrl: sdk.getNodeUrl(),
    apiKey,
    request: {
      contract_id: contractName,
      contract_version: contractVersion,
      function_name: functionName,
      pii_did: tenantDid, // the documented delegated path; the contract keys entries by the agent DID
      input,
    },
  });
}

/** What a browser needs to call the node itself, so the value never touches this server. */
export async function directTarget() {
  const { sdk, tenantDid, contractName } = await ownerSession();
  return {
    baseUrl: sdk.getNodeUrl(),
    contract_id: contractName,
    contract_version: await sdk.getContractVersion(sdk.getNodeUrl(), contractName),
    pii_did: tenantDid,
  };
}
