const $ = (id) => document.getElementById(id);
const fmt = (n) => Number(n).toLocaleString("en-US");
let ROOMS = [];
let current = null;

async function api(path, payload) {
  const r = await fetch(path, payload ? { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(payload) } : {});
  const j = await r.json();
  if (!r.ok || j.error) throw new Error(j.error || r.statusText);
  return j;
}

// One identity per browser. In live mode the key is an agent API key that only this browser keeps.
// It is created at the first submit, so looking at a room costs nothing and mints no DID.
const saved = () => JSON.parse(localStorage.getItem("median-room-id") || "null");
async function me() {
  let id = saved();
  if (!id) {
    id = await api("/api/join", {});
    localStorage.setItem("median-room-id", JSON.stringify(id));
  }
  return id;
}

let DIRECT = null; // live mode: { baseUrl, contract_id, contract_version, pii_did }
let client = null;
let relayed = false;

async function call(op, room_id, value) {
  const id = await me();
  const input = op === "submit" ? { room_id, value: Number(value) } : { room_id };
  if (DIRECT && id.key && !relayed) {
    try {
      client = client || (await import("/vendor/t3n-client.js"));
      // Browser → T3 node with this browser's own agent key; our server never sees the value.
      return await client.invoke({ baseUrl: DIRECT.baseUrl, apiKey: id.key, request: { ...DIRECT, function_name: op, input, baseUrl: undefined } });
    } catch (e) {
      // Only a transport failure (network/CORS: InvokeError without an HTTP status) falls back.
      if (!(e instanceof TypeError || (e.name === "InvokeError" && e.status === undefined))) throw e;
      relayed = true; // network/CORS: fall back to the server relay and say so
      $("mode").textContent += " · relayed";
    }
  }
  return api("/api/call", { op, room_id, value, did: id.did, key: id.key });
}

function showRooms() {
  current = null;
  $("room").classList.add("hidden");
  $("rooms").classList.remove("hidden");
  $("rooms").innerHTML = ROOMS.map(
    (r) => `<button class="card" data-id="${r.room_id}"><span class="t">${r.title}</span><span class="u">${r.unit} · opens at ${r.k} people</span></button>`,
  ).join("");
  for (const b of document.querySelectorAll(".card")) b.onclick = () => openRoom(b.dataset.id);
  history.replaceState(null, "", "/");
}

async function openRoom(id) {
  current = ROOMS.find((r) => r.room_id === id);
  if (!current) return showRooms();
  $("rooms").classList.add("hidden");
  $("room").classList.remove("hidden");
  $("room-title").textContent = current.title;
  $("unit").textContent = `(${current.unit}, ${fmt(current.min)}–${fmt(current.max)})`;
  $("value").min = current.min;
  $("value").max = current.max;
  $("room-meta").textContent = `Results open at ${current.k} people. Shown in buckets, never as anyone's exact number.`;
  $("result").classList.add("hidden");
  $("share-link").textContent = `${location.origin}/?room=${id}`;
  $("share").classList.remove("hidden");
  history.replaceState(null, "", `/?room=${id}`);
  await refresh().catch((e) => {
    $("result").innerHTML = `<div class="err">${e.message}</div>`;
    $("result").classList.remove("hidden");
  });
}

function span([lo, hi]) {
  return `${fmt(lo)}–${fmt(hi)}`;
}

async function refresh() {
  const box = $("result");
  if (!saved()) return box.classList.add("hidden"); // not in any room yet: nothing to ask
  const s = await call("stats", current.room_id);
  if (s.status === "not_entered") return box.classList.add("hidden");
  if (s.status === "waiting") {
    box.innerHTML = `<div class="wait">Waiting: ${s.have} of ${s.need} people are in. Share the link below.</div>`;
    return box.classList.remove("hidden");
  }
  box.innerHTML = `
      <div class="n">${s.n} people in this result${s.fresh ? "" : ` · updates at ${s.next_refresh_at}`}</div>
      <div class="bars">
        <div><span>lower quarter</span><b>${span(s.q1)}</b></div>
        <div class="mid"><span>median</span><b>${span(s.median)}</b></div>
        <div><span>upper quarter</span><b>${span(s.q3)}</b></div>
      </div>
      <div class="you">You are <b>${s.you}</b>.</div>
      <div class="unit">${s.unit}</div>`;
  box.classList.remove("hidden");
}

$("entry").onsubmit = async (ev) => {
  ev.preventDefault();
  $("go").disabled = true;
  try {
    await call("submit", current.room_id, $("value").value);
    $("value").value = "";
    await refresh();
  } catch (e) {
    $("result").innerHTML = `<div class="err">${e.message}</div>`;
    $("result").classList.remove("hidden");
  } finally {
    $("go").disabled = false;
  }
};
$("back").onclick = showRooms;

const data = await api("/api/rooms");
ROOMS = data.rooms;
DIRECT = data.direct;
$("mode").textContent = data.mode === "t3" ? "Live · Terminal 3 testnet" : "Local demo · values in a plain file";
$("mode").className = `mode ${data.mode}`;
const want = new URLSearchParams(location.search).get("room");
want ? openRoom(want) : showRooms();
