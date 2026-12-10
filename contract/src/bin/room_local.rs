//! Local stand-in for the enclave, for the demo server and the tests only.
//! It runs the same `logic` and `stats_reply` code as the contract against a
//! JSON file instead of T3N's sealed maps. It is NOT private: the state file
//! holds plain values. The real deployment is the WASM contract on T3N.
//!
//! Usage: echo '{"op":"submit","did":"did:local:1","input":{...}}' | room_local state.json

use std::collections::BTreeMap;
use std::io::Read;

use median_room::logic::{self, Refresh, RoomConfig, RoomError, Snapshot};
use median_room::{not_entered_reply, stats_reply, waiting_reply};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Default, Serialize, Deserialize)]
struct State {
    rooms: BTreeMap<String, RoomConfig>,
    entries: BTreeMap<String, BTreeMap<String, i64>>,
    snaps: BTreeMap<String, Snapshot>,
}

#[derive(Deserialize)]
struct Request {
    op: String,
    did: String,
    input: Value,
}

fn run(state: &mut State, req: Request) -> Result<Value, RoomError> {
    if req.did.is_empty() {
        return Err(RoomError::NoCallingUser);
    }
    let input = serde_json::to_vec(&req.input).map_err(|_| RoomError::InvalidInput("input"))?;
    match req.op.as_str() {
        "create-room" => {
            let cfg = logic::parse_room(&input)?;
            if state.rooms.contains_key(&cfg.room_id) {
                return Err(RoomError::RoomExists);
            }
            let id = cfg.room_id.clone();
            state.rooms.insert(id.clone(), cfg);
            Ok(json!({ "created": id }))
        }
        "submit" => {
            let (room_id, value) = logic::parse_submit(&input)?;
            let cfg = state.rooms.get(&room_id).ok_or(RoomError::NoRoom)?;
            logic::check_value(value, cfg)?;
            let room = state.entries.entry(room_id).or_default();
            let replaced = room.contains_key(&req.did);
            if !replaced && room.len() as u32 >= logic::MAX_ENTRIES {
                return Err(RoomError::RoomFull);
            }
            room.insert(req.did, value);
            Ok(json!({ "entered": true, "replaced": replaced }))
        }
        "stats" => {
            let room_id = logic::parse_room_ref(&input)?;
            let cfg = state.rooms.get(&room_id).ok_or(RoomError::NoRoom)?.clone();
            let room = state.entries.get(&room_id).cloned().unwrap_or_default();
            let Some(&mine) = room.get(&req.did) else { return Ok(not_entered_reply()) };
            let prev = state.snaps.get(&room_id).cloned();
            let (snap, fresh) = match logic::decide(room.len() as u32, prev.as_ref(), &cfg) {
                Refresh::Refuse { have, need } => return Ok(waiting_reply(have, need)),
                Refresh::Reuse => (prev.expect("reuse implies a snapshot"), false),
                Refresh::Recompute => {
                    let values: Vec<i64> = room.values().copied().collect();
                    let s = logic::compute(&values, &cfg);
                    state.snaps.insert(room_id.clone(), s.clone());
                    (s, true)
                }
            };
            Ok(stats_reply(&cfg, &snap, mine, fresh))
        }
        "leave" => {
            let room_id = logic::parse_room_ref(&input)?;
            let deleted = state.entries.get_mut(&room_id).map(|r| r.remove(&req.did).is_some()).unwrap_or(false);
            Ok(json!({ "deleted": deleted }))
        }
        "rooms" => {
            // Public listing: config and live headcount only, never values.
            let list: Vec<Value> = state
                .rooms
                .values()
                .map(|c| {
                    let n = state.entries.get(&c.room_id).map(|r| r.len()).unwrap_or(0);
                    json!({ "room_id": c.room_id, "title": c.title, "unit": c.unit, "min": c.min, "max": c.max, "k": c.k, "n": n })
                })
                .collect();
            Ok(json!({ "rooms": list }))
        }
        _ => Err(RoomError::InvalidInput("unknown op")),
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: room_local <state.json>");
    let mut raw = String::new();
    std::io::stdin().read_to_string(&mut raw).expect("stdin");
    let mut state: State = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let out = match serde_json::from_str::<Request>(&raw) {
        Err(_) => json!({ "error": "invalid request" }),
        Ok(req) => match run(&mut state, req) {
            Ok(v) => {
                std::fs::write(&path, serde_json::to_vec(&state).unwrap()).expect("write state");
                json!({ "ok": v })
            }
            Err(e) => json!({ "error": e.to_string() }),
        },
    };
    println!("{out}");
}
