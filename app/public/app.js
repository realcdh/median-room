const $ = (id) => document.getElementById(id);
const fmt = (n) => Number(n).toLocaleString("en-US");
let ROOMS = [];
let current = null;

// On GitHub Pages the page has a fixed address but the API sits behind a relay whose address changes,
// so look the current one up, and look again when it stops answering. Elsewhere the API is same-origin.
const hosted = location.hostname.endsWith(".github.io");
let base = "";
async function findApi() {
  const r = await fetch("https://api.github.com/repos/realcdh/median-room/contents/url.txt?ref=live", { headers: { accept: "application/vnd.github.raw" }, cache: "no-store" });
  if (!r.ok) throw new Error("The trial server can't be found right now. Try again in a minute.");
  base = (await r.text()).trim();
}

async function api(path, payload, retried) {
  if (hosted && !base) await findApi();
  let r;
  try {
    r = await request(base + path, payload);
  } catch {
    if (!hosted || retried) throw new Error("The trial is offline right now. 지금은 서버가 꺼져 있습니다.");
    base = "";
    return api(path, payload, true);
  }
  const j = await r.json();
  if (!r.ok || j.error) throw new Error(j.error || r.statusText);
  return j;
}
const request = (url, payload) => fetch(url, payload ? { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(payload) } : {});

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

async function call(op, room_id, value) {
  const id = await me();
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
  history.replaceState(null, "", location.pathname);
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
  $("share-link").textContent = `${data.share || location.origin}/?room=${id}`;
  $("share").classList.remove("hidden");
  history.replaceState(null, "", `${location.pathname}?room=${id}`);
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
    $("result").innerHTML = `<div class="wait">Entering your number… this can take 30 seconds. 넣는 중입니다.</div>`;
    $("result").classList.remove("hidden");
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

const data = await api("/api/rooms").catch((e) => {
  $("mode").textContent = e.message;
  throw e;
});
if (data.share) $("trial").classList.remove("hidden");
ROOMS = data.rooms;
$("mode").textContent = data.mode === "t3" ? "Live · Terminal 3 testnet" : "Local demo · values in a plain file";
$("mode").className = `mode ${data.mode}`;
// tutor-math-hs was retired on 2026-12-24: it held one of our own test entries.
const want = new URLSearchParams(location.search).get("room")?.replace("tutor-math-hs", "tutor-math");
want ? openRoom(want) : showRooms();
