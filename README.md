# Median Room

Everyone in a room types one number they would never post in a group chat: a tutoring rate, an internship stipend, a monthly rent. Once ten people are in, each of them sees the room's median and quartiles and where their own number falls. No other participant, no visitor and no AI sees a single entry, and when the browser can reach the T3 node directly, this site's web server never receives one. The one party T3 itself says it cannot fully lock out is the account that owns the contract; that is spelled out under Limits.

The room is a Rust contract running inside a Terminal 3 (T3N) hardware enclave. Each participant gets their own agent: a narrow `did:t3n` identity that holds its own credits, can call three functions on one contract, and acts for that one person. There is no LLM in the loop. The agent DID is the only key the entry is stored under, and the contract hands out bucketed aggregates and nothing else.

> Status, 2026-12-10: the contract builds and passes its tests, and the web app runs end to end in local mode. **The testnet deployment is waiting on the T3N API key** (one sign-in on the Terminal 3 claim page). Until it runs there, every number below comes from local runs. No usage figures exist yet.

## Why this needs an enclave and not a spreadsheet

Pay and rent are where people guess the most and ask the least. In one large firm, employees misjudged their peers' pay by 11.5 % on average, and many said they would give up days of salary to know the real figure (Cullen & Perez-Truglia, NBER w24841). The usual fixes all have someone holding the raw column. A Google Form has the form owner. Glassdoor's give-to-get has Glassdoor's servers.

On T3N the entries sit in a private map that only the room contract reads and writes. The contract has no network access: its WIT world imports logging, its own key-value maps and the caller's identity, and nothing else, so no code path in it can send an entry out. There is no spreadsheet column on a server for anyone to export.

## Traction (80 %) — how usage is counted

- **One participant = one DID.** When someone joins, the server's organisation creates an agent for them (`createAgent`), funds it with 2 credits from the owner's balance (`fundAgent`), and grants it `submit`, `stats` and `leave` on the room contract (`updateMemberDelegation`). The contract checks the call path itself: those three functions answer only a participant agent acting through that delegation, and only the owner's own call can open a room. The agent's API key goes to that participant's browser and is not stored on our side.
- **Every call is that participant's call.** In live mode the browser sends the request straight to the T3 node with its own agent key (`@terminal3/t3n-client`). Credits get charged to the participant's agent DID, and the call shows up in the organisation's tamper-evident activity log with that DID as `actor`.
- **Proof.** `npm run dids` pages through the activity log from 2026-11-10 06:00 UTC and writes `results/traction.md` and `results/traction.csv`: unique participant DIDs, how many of them entered a number, calls per function, and first and last call per DID. It counts only rows from the room contract that carry its labels, so refused calls are not counted. The DoraHacks field "List all the DIDs involved" gets filled from this output.
- **Why people come back.** A room only opens at ten people, so anyone who wants their answer has a reason to share the link. The result also refreshes as the room grows (see below), so returning later shows a newer picture.

Seed rooms (`app/rooms.json`): high-school math tutoring per hour (KRW), internship pay per month (만원), Seoul studio rent per month (만원), freelance developer day rate (USD).

## Visibility (20 %)

Each room has one share link (`/?room=<id>`), and the result card is made to be screenshotted. Launch posts on X tag @terminal3io and go to the T3 Developer TG group. They are drafted and posted by the maintainer, not by code.

## What the contract does

| Function | Who | What |
|---|---|---|
| `create-room` | the owner account, own call | opens a room: title, unit, range, `k` (5–50), bucket width, refresh step |
| `submit` | a participant agent, delegated | stores or replaces their one number; out-of-range values are refused without echoing them |
| `stats` | a participant agent that has entered | `waiting` with n of k below `k`; otherwise bucketed Q1 / median / Q3 plus "you are between …" |
| `leave` | a participant agent | deletes their own entry |

Rules in `contract/src/logic.rs`, all covered by native tests:

- an entry is keyed by the agent DID that signed the call, so it is one live number per participant;
- `stats` needs at least `k` entries and an entry from the caller (give to get);
- a reply gives bucket bounds, so it tells you which bucket the quartiles fall in and nothing finer (an entry that sits exactly on a bound, say 30,000, is indistinguishable from the rest of its bucket);
- `gate` lets a participant reach `submit` / `stats` / `leave` only through their delegated agent, and `create-room` only through the owner's own call;
- a published snapshot is reused until `step` more people have entered, and people leaving never forces a fresh read;
- logs and errors name the rule and never the value.

## Measured (local, 2026-12-10)

| check | result | file |
|---|---|---|
| contract unit tests (`cargo test --test logic`) | 11 / 11 pass | `results/cargo_test.txt` |
| end-to-end over HTTP, local mode, 13 joiners + 1 outsider | 16 / 16 pass | `results/smoke_local.txt` |
| WASM component build (`wasm32-wasip2`, release) | 203,164 bytes, sha256 `1a99617b…80529a`; imports `host:tenant/tenant-context@2.0.0`, `host:interfaces/logging@2.4.0`, `host:interfaces/kv-store@2.4.0` plus the same `wasi:*` set as Terminal 3's own `agent-vault-starter` build, no `wasi:http` | `results/wasm_build.txt` |

### The core-claim experiment: what can an attacker learn from one read?

`cargo run --release --example attack_sim` runs 20,000 trials per arm on **simulated** values (log-normal, median 30,000 KRW/h). This tests the mechanism. It is not data from real rooms. Full output is in `results/attack_sim.txt`.

**Planted room.** The attacker opens a room and plants fake entries at both ends of the range, then the target joins.

| defence | mean error of the attacker's estimate | exact hit | within 5 % |
|---|---|---|---|
| no read at all (guess the population median) | 28.9 % | 3.8 % | 11.6 % |
| exact median, no `k` | 0.0 % | 100 % | 100 % |
| exact median, `k` = 5, 4 fake entries | 0.0 % | 100 % | 100 % |
| `k` = 5 + 5,000-wide buckets, 4 fake entries | 4.6 % | 0 % | 62.1 % |
| `k` = 10 + buckets, at most 5 fake entries | 24.0 % | 0 % | 17.0 % |
| `k` = 10 + buckets, 9 fake entries and nobody else | 4.6 % | 0 % | 62.1 % |

**Honest room of 10–40.** An attacker inside the room reads before and after the target joins and tries to guess which side of the median the target is on.

| defence | guessed right | reads that showed no change |
|---|---|---|
| exact median, refresh on every join | 67.0 % | 67.1 % |
| buckets, refresh on every join | 55.7 % | 88.4 % |
| buckets, refresh after 3 joins | 56.8 % | 82.9 % |

What we took from this:

1. **A `k` gate alone does nothing against planted entries.** With 4 fakes and `k` = 5, the median *is* the target. Buckets are what limit the damage. With 5 fakes against `k` = 10, the attacker does barely better than not reading at all (24.0 % error against a 28.9 % baseline). With 9 fakes and nobody else in the room, `k` = 10 is no better than `k` = 5: the attacker learns the target's bucket. The threshold only helps while fakes are scarce; the bucket width is the floor. Every seed room uses `k` = 10.
2. **Buckets cut the before/after side leak from 67 % to about 56 %** (a coin flip is 50 %).
3. **Batching refreshes in steps of 3 added nothing measurable in this attack** (56.8 % against 55.7 %). We kept it because it stops an attacker from comparing many consecutive reads. That benefit has not been measured yet.

## Limits

- **Planted entries.** Getting a DID costs nothing, so someone can plant fakes. The server allows 5 joins per client address per hour, which an attacker can wait out or route around. With 9 fakes a `k` = 10 room leaks the target's bucket (the last row of the planted-room table); buckets are the only floor.
- **The owner account.** T3's docs say a contract-only map is not tamper-proof against its owner: the owner key could read an entry by key or point the map at a new contract version. That key also sits on the web server, because it mints participant agents, so a server breach would expose it. What we commit to: the registered build is the one in `results/wasm_build.txt` (sha256 above) and it will not be re-registered during the grant.
- **Credits.** Each participant agent gets 2 credits. The per-call cost on testnet has not been measured yet, and there is no top-up path; a participant who runs out gets a generic error.
- **Self-reported numbers.** Nothing checks that a typed number is true. A Median Room result reflects what people chose to enter.
- **Relay fallback.** If the browser cannot reach the T3 node directly (CORS), calls fall back to a relay through our server. The value then passes through server memory. It is not logged or stored, and the page header shows "relayed". Direct calls have not been tested against testnet yet.
- **DID counting.** Participant DIDs are agents created by our organisation. Whether the grant counts those under "your set of unique DIDs" is a question for the Terminal 3 team and is not settled here.
- **Local mode is not private.** `room_local` runs the contract's logic against a plain JSON file so the app can be developed and filmed without a key. It is labelled on every page it serves.

## Run it

Local mode (no key needed; needs Rust and Node 20+):

```bash
cd contract && cargo test && cargo build --release --bin room_local && cd ..
cd app && npm run local          # http://localhost:8787
JOINS_PER_HOUR=100 npm run local & npm run smoke   # end-to-end check
```

Live mode on T3N testnet:

```bash
rustup target add wasm32-wasip2
cd contract && cargo build --target wasm32-wasip2 --release --lib && cd ..
cd app && npm install
export T3N_API_KEY=...            # from https://www.terminal3.io/claim-page
npm run setup                     # creates the organisation (prints ORG_DID), registers the contract, maps, rooms
export ORG_DID=did:t3n:...
npm run live                      # web app; a visitor gets an agent DID at their first submit
                                  # behind a PaaS proxy: TRUST_PROXY=1 so the join limit sees client addresses
npm run dids                      # results/traction.md + traction.csv from the activity log
```

## Layout

```
contract/   Rust TEE contract (src/logic.rs rules, src/lib.rs enclave glue, src/bin/room_local.rs local stand-in,
            tests/logic.rs, examples/attack_sim.rs, wit/ host interfaces vendored from Terminal 3)
app/        Node server (server.mjs), web page (public/), T3 calls (lib/t3.mjs), scripts/ setup · dids · smoke
results/    test and experiment output
```

## License

MIT. The WIT host interfaces in `contract/wit/deps/` are Terminal 3's, Apache-2.0 (see the NOTICE there).
