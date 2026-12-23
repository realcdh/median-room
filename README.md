# Median Room

Everyone in a room types one number they would never post in a group chat: a tutoring rate, an internship stipend, a monthly rent. Once ten people are in, each of them sees the room's median and quartiles and where their own number falls. No other participant, no visitor and no AI sees a single entry. Two parties are not locked out: this site's server, which passes each number on to the enclave without logging or storing it, and the account that owns the contract. Both are spelled out under Limits.

The room is a Rust contract running inside a Terminal 3 (T3N) hardware enclave. Each participant gets their own agent: a `did:t3n` identity that holds its own credits and makes every room call for that one person. There is no LLM in the loop. The agent DID is the only key the entry is stored under, and the contract hands out bucketed aggregates and nothing else.

> Status, 2026-12-24: contract 0.2.0 is registered on T3N testnet (contract id 1399) and the four rooms are open. `npm run smoke:live` passes against it. The only agents that have called it so far are the maintainer's own test agents, listed in `results/test_dids.json` and left out of the traction count.

**Try it:** https://realcdh.github.io/median-room/ (trial, online while the maker's laptop is)

## Why this needs an enclave and not a spreadsheet

Pay and rent are where people guess the most and ask the least. In one large firm, employees misjudged their peers' pay by 11.5 % on average, and many said they would give up days of salary to know the real figure (Cullen & Perez-Truglia, NBER w24841). The usual fixes all have someone holding the raw column. A Google Form has the form owner. Glassdoor's give-to-get has Glassdoor's servers.

On T3N the entries sit in a private map that only the room contract reads and writes. The contract has no network access: its WIT world imports logging, its own key-value maps and the caller's identity, and nothing else, so no code path in it can send an entry out. There is no spreadsheet column on a server for anyone to export.

## Traction (80 %) — how usage is counted

- **One participant = one DID.** When someone first enters a number, the server's organisation creates an agent for them (`createAgent`) and funds it with 500 credits from the owner's balance (`fundAgent`). The agent's API key goes to that participant's browser and is not stored on our side.
- **Every call is that participant's call.** The agent calls `submit`, `stats` and `leave` for itself, so credits are charged to its own DID and the call shows up in the organisation's tamper-evident activity log with that DID as `actor`. The contract refuses calls made on anyone else's behalf, and only the owner's own call can open a room.
- **Why there is no delegation.** Version 0.1.0 had the owner delegate three functions to each agent. On testnet that stopped at the tenth agent: `delegatees exceeds maximum of 10 entries`. A room needs ten people to open, so 0.2.0 uses self calls, which need no grant.
- **Proof.** `npm run dids` pages through the activity log from 2026-11-10 06:00 UTC and writes `results/traction.md` and `results/traction.csv`: unique participant DIDs, how many of them entered a number, calls per function, and first and last call per DID. It counts only rows from the room contract that carry its labels, so refused calls are not counted, and it leaves out the maintainer's test agents. The DoraHacks field "List all the DIDs involved" gets filled from this output.
- **Why people come back.** A room only opens at ten people, so anyone who wants their answer has a reason to share the link. The result also refreshes as the room grows (see below), so returning later shows a newer picture.

Seed rooms (`app/rooms.json`): high-school math tutoring per hour (KRW), internship pay per month (만원), Seoul studio rent per month (만원), freelance developer day rate (USD).

## Visibility (20 %)

Each room has one share link (`/?room=<id>`), and the result card is made to be screenshotted. Launch posts on X tag @terminal3io and go to the T3 Developer TG group. They are drafted and posted by the maintainer, not by code.

## What the contract does

| Function | Who | What |
|---|---|---|
| `create-room` | the owner account, own call | opens a room: title, unit, range, `k` (5–50), bucket width, refresh step |
| `submit` | a participant agent, own call | stores or replaces their one number; out-of-range values are refused without echoing them |
| `stats` | a participant agent that has entered | `waiting` with n of k below `k`; otherwise bucketed Q1 / median / Q3 plus "you are between …" |
| `leave` | a participant agent | deletes their own entry |

Rules in `contract/src/logic.rs`, all covered by native tests:

- an entry is keyed by the agent DID that signed the call, so it is one live number per participant;
- `stats` needs at least `k` entries and an entry from the caller (give to get);
- a reply gives bucket bounds, so it tells you which bucket the quartiles fall in and nothing finer (an entry that sits exactly on a bound, say 30,000, is indistinguishable from the rest of its bucket);
- `gate` accepts self calls only: a participant agent reaches `submit` / `stats` / `leave`, the owner reaches `create-room`, and neither can do the other's part;
- a published snapshot is reused until `step` more people have entered, and people leaving never forces a fresh read;
- logs and errors name the rule and never the value.

## Measured (local 2026-12-10 and 2026-12-24, testnet 2026-12-24)

| check | result | file |
|---|---|---|
| contract unit tests (`cargo test --test logic`) | 11 / 11 pass | `results/cargo_test.txt` |
| end-to-end over HTTP, local mode, 13 joiners + 1 outsider | 16 / 16 pass | `results/smoke_local.txt` |
| live on T3N testnet: enter, read, two refusals, leave | 5 / 5 pass | `results/smoke_live.txt` |
| WASM component build (`wasm32-wasip2`, release) | 203,129 bytes, sha256 `90ca699b…f6f0ab`; imports `host:tenant/tenant-context@2.0.0`, `host:interfaces/logging@2.4.0`, `host:interfaces/kv-store@2.4.0` plus the same `wasi:*` set as Terminal 3's own `agent-vault-starter` build, no `wasi:http` | `results/wasm_build.txt` |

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

- **Planted entries.** Getting a DID costs nothing, so someone can plant fakes. The server allows 5 joins per client address per hour by default, which an attacker can wait out or route around. With 9 fakes a `k` = 10 room leaks the target's bucket (the last row of the planted-room table); buckets are the only floor.
- **The owner account.** T3's docs say a contract-only map is not tamper-proof against its owner: the owner key could read an entry by key or point the map at a new contract version. That key also sits on the web server, because it mints participant agents, so a server breach would expose it. What we commit to: the registered build is the one in `results/wasm_build.txt` (sha256 above) for version 0.2.0; 0.1.0 was replaced before any participant joined.
- **Credits.** One call costs more than 100 credits: an agent funded with 300 ran out after two. We fund 500, which is about five calls. The server repeats a room's last answer from memory until someone enters or leaves, so reloading the page costs nothing. The free claim is 20,000 credits, so the balance left after setup and tests is enough for about 18 participants until Terminal 3 adds more. A participant who runs out gets an error.
- **Self-reported numbers.** Nothing checks that a typed number is true. A Median Room result reflects what people chose to enter.
- **The number passes through our server.** The testnet node does not accept requests from a browser on another origin, so the browser cannot call it directly. The value goes through server memory on its way to the enclave. It is not logged or stored, and you have to take our word for that or run the server yourself.
- **The public trial runs on a laptop.** https://realcdh.github.io/median-room/ links to a copy on the maker's machine behind a localhost.run tunnel. It is offline when the laptop is, the tunnel ends TLS at the relay, so the relay could read a number or a participant key in transit, and it gives us no client address, so that copy caps joins at 20 per hour for everyone together. The page itself is served by GitHub Pages and looks up the relay address, which changes every few minutes, so a call can fail for some seconds in between. A real deployment needs its own host.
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
npm run smoke:live                # one test agent, about 500 credits
npm run live                      # web app; a visitor gets an agent DID at their first submit
                                  # behind a PaaS proxy: CLIENT_IP_HEADER=cf-connecting-ip (or your proxy's) so the join limit sees client addresses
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
