//! `z:<tenant>:room` — Median Room. Everyone in a room enters one private
//! number (an hourly tutoring rate, an internship stipend, a monthly rent).
//! Once `k` people are in, anyone who has entered can read the room's bucketed
//! quartiles and where their own number sits. No function returns an entry.
//!
//! Maps (create before first use, readable and writable by this contract only):
//! - `rooms`:   room_id → RoomConfig JSON
//! - `entries`: room_id 0x00 hex(DID) → value (i64, big-endian)
//! - `snaps`:   room_id → last published Snapshot JSON

pub mod logic;

use logic::{bucket_span, position, RoomConfig, Snapshot};
use serde_json::{json, Value};

/// The `stats` reply, shared by the enclave build and the local demo server.
pub fn stats_reply(cfg: &RoomConfig, snap: &Snapshot, mine: i64, fresh: bool) -> Value {
    let span = |f: i64| {
        let (lo, hi) = bucket_span(f, cfg);
        json!([lo, hi])
    };
    json!({
        "status": "open",
        "room_id": cfg.room_id,
        "title": cfg.title,
        "unit": cfg.unit,
        "n": snap.n,
        "bucket": cfg.bucket,
        "q1": span(snap.q1),
        "median": span(snap.median),
        "q3": span(snap.q3),
        "you": position(mine, snap, cfg),
        "fresh": fresh,
        "next_refresh_at": snap.n + cfg.step,
        "custom": { "room_op": "stats", "fresh": if fresh { "true" } else { "false" } },
    })
}

/// `stats` before the room opens: an answer, not an error, so the browser can
/// show "waiting n of k" whatever the transport does to error text.
pub fn waiting_reply(have: u32, need: u32) -> Value {
    json!({ "status": "waiting", "have": have, "need": need, "custom": { "room_op": "stats", "fresh": "false" } })
}

/// `stats` from someone with no entry in the room yet.
pub fn not_entered_reply() -> Value {
    json!({ "status": "not_entered", "custom": { "room_op": "stats", "fresh": "false" } })
}

#[cfg(target_arch = "wasm32")]
mod guest {
    use serde_json::json;

    use super::logic::{self, Refresh, RoomConfig, RoomError, Snapshot};

    wit_bindgen::generate!({
        world: "median-room",
        path: "wit",
        generate_all,
    });

    use exports::z::median_room::contracts::{GenericInput, Guest};
    use host::interfaces::{kv_store, logging};
    use host::tenant::tenant_context;

    fn map(tail: &str) -> String {
        format!("z:{}:{}", hex::encode(tenant_context::tenant_did()), tail)
    }

    fn input(req: &GenericInput) -> Result<&[u8], String> {
        req.input.as_deref().ok_or_else(|| RoomError::InvalidInput("missing input").to_string())
    }

    fn reply(value: serde_json::Value) -> Result<Vec<u8>, String> {
        serde_json::to_vec(&value).map_err(|e| e.to_string())
    }

    fn caller() -> Result<Vec<u8>, String> {
        logic::caller_key(
            tenant_context::calling_user_did().as_deref(),
            tenant_context::authenticated_did().as_deref(),
        )
        .map_err(|e| e.to_string())
    }

    fn gate(owner_only: bool) -> Result<(), String> {
        logic::gate(
            owner_only,
            tenant_context::calling_user_did().as_deref(),
            tenant_context::authenticated_did().as_deref(),
            &tenant_context::tenant_did(),
        )
        .map_err(|e| e.to_string())
    }

    fn load_room(room_id: &str) -> Result<RoomConfig, String> {
        let bytes = kv_store::get(&map(logic::ROOMS_MAP_TAIL), room_id.as_bytes())?
            .ok_or_else(|| RoomError::NoRoom.to_string())?;
        serde_json::from_slice(&bytes).map_err(|_| RoomError::CorruptState.to_string())
    }

    fn count(room_id: &str) -> Result<u32, String> {
        let (start, end) = logic::room_range(room_id);
        let r = kv_store::range_count(&map(logic::ENTRIES_MAP_TAIL), &start, &end, logic::MAX_ENTRIES as u64 + 1)?;
        Ok(r.count as u32)
    }

    struct Component;

    impl Guest for Component {
        fn create_room(req: GenericInput) -> Result<Vec<u8>, String> {
            gate(true)?;
            let cfg = logic::parse_room(input(&req)?).map_err(|e| e.to_string())?;
            let rooms = map(logic::ROOMS_MAP_TAIL);
            if kv_store::get(&rooms, cfg.room_id.as_bytes())?.is_some() {
                return Err(RoomError::RoomExists.to_string());
            }
            let bytes = serde_json::to_vec(&cfg).map_err(|e| e.to_string())?;
            kv_store::put(&rooms, cfg.room_id.as_bytes(), &bytes)?;
            logging::info("create-room: room opened")?;
            reply(json!({ "created": cfg.room_id, "custom": { "room_op": "create" } }))
        }

        fn submit(req: GenericInput) -> Result<Vec<u8>, String> {
            gate(false)?;
            let did = caller()?;
            let (room_id, value) = logic::parse_submit(input(&req)?).map_err(|e| e.to_string())?;
            let cfg = load_room(&room_id)?;
            logic::check_value(value, &cfg).map_err(|e| e.to_string())?;
            let entries = map(logic::ENTRIES_MAP_TAIL);
            let key = logic::entry_key(&room_id, &did);
            let replaced = kv_store::get(&entries, &key)?.is_some();
            if !replaced && count(&room_id)? >= logic::MAX_ENTRIES {
                return Err(RoomError::RoomFull.to_string());
            }
            kv_store::put(&entries, &key, &logic::encode_value(value))?;
            logging::info("submit: entry saved")?; // never log a value
            reply(json!({
                "entered": true,
                "replaced": replaced,
                "custom": { "room_op": "submit", "replaced": if replaced { "true" } else { "false" } },
            }))
        }

        fn stats(req: GenericInput) -> Result<Vec<u8>, String> {
            gate(false)?;
            let did = caller()?;
            let room_id = logic::parse_room_ref(input(&req)?).map_err(|e| e.to_string())?;
            let cfg = load_room(&room_id)?;
            let entries = map(logic::ENTRIES_MAP_TAIL);
            let Some(mine_bytes) = kv_store::get(&entries, &logic::entry_key(&room_id, &did))? else {
                return reply(super::not_entered_reply());
            };
            let mine = logic::decode_value(&mine_bytes).map_err(|e| e.to_string())?;

            let snaps = map(logic::SNAPS_MAP_TAIL);
            let prev: Option<Snapshot> = match kv_store::get(&snaps, room_id.as_bytes())? {
                Some(b) => Some(serde_json::from_slice(&b).map_err(|_| RoomError::CorruptState.to_string())?),
                None => None,
            };
            let n_now = count(&room_id)?;
            let (snap, fresh) = match logic::decide(n_now, prev.as_ref(), &cfg) {
                Refresh::Refuse { have, need } => return reply(super::waiting_reply(have, need)),
                Refresh::Reuse => (prev.expect("reuse implies a snapshot"), false),
                Refresh::Recompute => {
                    let (start, end) = logic::room_range(&room_id);
                    let rows = kv_store::scan(&entries, &start, &end, logic::MAX_ENTRIES)?;
                    let mut values = Vec::with_capacity(rows.len());
                    for (_, v) in rows {
                        values.push(logic::decode_value(&v).map_err(|e| e.to_string())?);
                    }
                    let s = logic::compute(&values, &cfg);
                    let bytes = serde_json::to_vec(&s).map_err(|e| e.to_string())?;
                    kv_store::put(&snaps, room_id.as_bytes(), &bytes)?;
                    (s, true)
                }
            };
            logging::info("stats: snapshot served")?;
            reply(super::stats_reply(&cfg, &snap, mine, fresh))
        }

        fn leave(req: GenericInput) -> Result<Vec<u8>, String> {
            gate(false)?;
            let did = caller()?;
            let room_id = logic::parse_room_ref(input(&req)?).map_err(|e| e.to_string())?;
            let deleted = kv_store::delete(&map(logic::ENTRIES_MAP_TAIL), &logic::entry_key(&room_id, &did))?;
            logging::info("leave: entry deleted")?;
            reply(json!({ "deleted": deleted, "custom": { "room_op": "leave" } }))
        }
    }

    export!(Component);
}
