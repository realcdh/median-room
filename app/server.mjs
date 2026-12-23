// Median Room web server.
//   MODE=local  — runs the contract's own Rust logic (contract/target/release/room_local)
//                 against a plain JSON file. For development and the demo only: NOT private.
//   MODE=t3     — every participant gets an agent DID on Terminal 3 and every call runs
//                 inside the registered TEE contract. Needs T3N_API_KEY and ORG_DID.
// No dependencies are needed for local mode.

import http from "node:http";
import { readFile } from "node:fs/promises";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const MODE = process.env.MODE === "t3" ? "t3" : "local";
const PORT = Number(process.env.PORT || 8787);
const ROOMS = JSON.parse(await readFile(path.join(here, "rooms.json"), "utf8"));
const LOCAL_BIN = process.env.ROOM_LOCAL_BIN || path.join(here, "..", "contract", "target", "release", "room_local");
const LOCAL_STATE = process.env.ROOM_LOCAL_STATE || path.join(here, ".local-state.json");
const OPS = new Set(["submit", "stats", "leave"]);

function localCall(op, did, input) {
  return new Promise((resolve, reject) => {
    const p = spawn(LOCAL_BIN, [LOCAL_STATE]);
    let out = "";
    p.stdout.on("data", (d) => (out += d));
    p.on("error", reject);
    p.on("close", () => {
      try {
        const r = JSON.parse(out);
        r.error ? reject(new Error(r.error)) : resolve(r.ok);
      } catch {
        reject(new Error("local contract failed"));
      }
    });
    p.stdin.end(JSON.stringify({ op, did, input }));
  });
}

let t3;
if (MODE === "t3") t3 = await import("./lib/t3.mjs");

// Open the seed rooms once (local mode; in t3 mode scripts/t3-setup.mjs does it).
if (MODE === "local") {
  for (const room of ROOMS) {
    await localCall("create-room", "did:local:owner", room).catch(() => {});
  }
}

// Every contract call costs the participant about 100 of their 500 credits, and a room's answer can only
// change when someone submits or leaves. Until then repeat the last answer from memory: the waiting count
// is the same for everyone, an opened result belongs to the key that asked for it.
const answers = new Map(); // room_id -> Map(key or "waiting" -> stats answer)
async function t3Call(op, key, input) {
  const room = answers.get(input.room_id);
  if (op === "stats") {
    const hit = room?.get("waiting") || room?.get(key);
    if (hit) return hit;
  }
  const out = await t3.participantCall(key, op, input);
  if (op !== "stats") answers.delete(input.room_id);
  else if (out.status === "waiting" || out.status === "open") {
    if (!answers.has(input.room_id)) answers.set(input.room_id, new Map());
    answers.get(input.room_id).set(out.status === "waiting" ? "waiting" : key, out);
  }
  return out;
}

// Join rate limit per address — makes planting sybil entries slower, not impossible (README "Limits").
const joins = new Map();
function allowJoin(ip) {
  const now = Date.now();
  const list = (joins.get(ip) || []).filter((t) => now - t < 3600_000);
  if (list.length >= Number(process.env.JOINS_PER_HOUR || 5)) return false;
  list.push(now);
  joins.set(ip, list);
  return true;
}

async function body(req) {
  let raw = "";
  for await (const c of req) {
    raw += c;
    if (raw.length > 4096) throw new Error("body too large");
  }
  return raw ? JSON.parse(raw) : {};
}

function send(res, code, obj) {
  res.writeHead(code, { "content-type": "application/json", "cache-control": "no-store" });
  res.end(JSON.stringify(obj));
}

const STATIC = { "/": "index.html", "/app.js": "app.js", "/style.css": "style.css" };
const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css" };

// SHARE_URL: a static copy of public/ on another origin that may call this API.
const PAGE_ORIGIN = process.env.SHARE_URL && new URL(process.env.SHARE_URL).origin;

const server = http.createServer(async (req, res) => {
  if (PAGE_ORIGIN) {
    res.setHeader("access-control-allow-origin", PAGE_ORIGIN);
    res.setHeader("access-control-allow-headers", "content-type");
    if (req.method === "OPTIONS") return res.writeHead(204).end();
  }
  const url = new URL(req.url, "http://x");
  try {
    if (req.method === "GET" && STATIC[url.pathname]) {
      const f = STATIC[url.pathname];
      res.writeHead(200, { "content-type": TYPES[path.extname(f)] });
      return res.end(await readFile(path.join(here, "public", f)));
    }
    if (req.method === "GET" && url.pathname === "/api/rooms") {
      const rooms = ROOMS.map(({ room_id, title, unit, min, max, k }) => ({ room_id, title, unit, min, max, k }));
      return send(res, 200, { mode: MODE, share: process.env.SHARE_URL, rooms });
    }
    if (req.method === "POST" && url.pathname === "/api/join") {
      // Behind a proxy every visitor shares the proxy's address. CLIENT_IP_HEADER names the one header
      // that proxy overwrites itself (Cloudflare: cf-connecting-ip), so a visitor cannot forge it.
      const fwd = process.env.CLIENT_IP_HEADER && req.headers[process.env.CLIENT_IP_HEADER];
      if (!allowJoin(fwd || req.socket.remoteAddress)) return send(res, 429, { error: "too many joins from this address" });
      if (MODE === "local") return send(res, 200, { did: `did:local:${randomBytes(10).toString("hex")}`, key: null });
      const p = await t3.mintParticipant();
      return send(res, 200, { did: p.did, key: p.apiKey });
    }
    if (req.method === "POST" && url.pathname === "/api/call") {
      const { op, room_id, value, did, key } = await body(req);
      if (!OPS.has(op)) return send(res, 400, { error: "unknown op" });
      const input = op === "submit" ? { room_id, value: Number(value) } : { room_id };
      // The testnet node answers no cross-origin browser requests, so the value passes
      // through this process in memory on its way to the enclave. It is never logged or stored.
      const out = MODE === "local" ? await localCall(op, did, input) : await t3Call(op, key, input);
      return send(res, 200, out);
    }
    send(res, 404, { error: "not found" });
  } catch (e) {
    send(res, 400, { error: String(e.message || e) });
  }
});

server.listen(PORT, process.env.HOST, () => console.log(`Median Room (${MODE}) on http://localhost:${PORT}`));
