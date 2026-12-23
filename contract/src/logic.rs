//! Pure room logic: input validation, caller rules, bucketing, quartiles and
//! the refresh rule. Nothing here touches the host, so `cargo test` runs it
//! natively, and the local demo server (`src/bin/room_local.rs`) runs this
//! same code.
//!
//! Privacy rules this file enforces:
//! - a value is only ever compared, bucketed or counted — never returned;
//! - stats are refused below `k` entries and to callers who have not entered;
//! - stats are bucket lower bounds, not exact numbers;
//! - a published snapshot is reused until `step` more people have entered, so
//!   two reads straddling one join do not isolate that one person.
//! Error messages name the rule, never a value.

use core::fmt;

use serde::{Deserialize, Serialize};

pub const ROOMS_MAP_TAIL: &str = "rooms";
pub const ENTRIES_MAP_TAIL: &str = "entries";
pub const SNAPS_MAP_TAIL: &str = "snaps";

pub const MIN_K: u32 = 5;
pub const MAX_K: u32 = 50;
pub const MAX_ENTRIES: u32 = 1000;
pub const MIN_BUCKETS: i64 = 2;
pub const MAX_BUCKETS: i64 = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomConfig {
    pub room_id: String,
    pub title: String,
    pub unit: String,
    pub min: i64,
    pub max: i64,
    pub k: u32,
    pub bucket: i64,
    pub step: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomError {
    InvalidInput(&'static str),
    NoCallingUser,
    NoRoom,
    RoomExists,
    NotEntered,
    TooFew { have: u32, need: u32 },
    OutOfRange,
    RoomFull,
    CorruptState,
    NotAllowed,
}

impl fmt::Display for RoomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RoomError::InvalidInput(why) => write!(f, "invalid input: {why}"),
            RoomError::NoCallingUser => write!(f, "no calling user"),
            RoomError::NoRoom => write!(f, "no such room"),
            RoomError::RoomExists => write!(f, "room already exists"),
            RoomError::NotEntered => write!(f, "enter your own number first"),
            RoomError::TooFew { have, need } => write!(f, "room has {have} of {need} entries needed"),
            RoomError::OutOfRange => write!(f, "value outside the room's range"),
            RoomError::RoomFull => write!(f, "room is full"),
            RoomError::CorruptState => write!(f, "stored state unreadable"),
            RoomError::NotAllowed => write!(f, "not allowed for this caller"),
        }
    }
}

fn valid_room_id(id: &str) -> bool {
    (3..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn parse_room(bytes: &[u8]) -> Result<RoomConfig, RoomError> {
    let cfg: RoomConfig = serde_json::from_slice(bytes).map_err(|_| RoomError::InvalidInput("room config"))?;
    if !valid_room_id(&cfg.room_id) {
        return Err(RoomError::InvalidInput("room_id must be 3-32 of a-z 0-9 -"));
    }
    let title_len = cfg.title.chars().count();
    if title_len == 0 || title_len > 80 {
        return Err(RoomError::InvalidInput("title must be 1-80 characters"));
    }
    let unit_len = cfg.unit.chars().count();
    if unit_len == 0 || unit_len > 16 {
        return Err(RoomError::InvalidInput("unit must be 1-16 characters"));
    }
    if cfg.min < 0 || cfg.min >= cfg.max {
        return Err(RoomError::InvalidInput("need 0 <= min < max"));
    }
    if !(MIN_K..=MAX_K).contains(&cfg.k) {
        return Err(RoomError::InvalidInput("k must be 5-50"));
    }
    if cfg.bucket <= 0 {
        return Err(RoomError::InvalidInput("bucket must be positive"));
    }
    let buckets = (cfg.max - cfg.min + cfg.bucket - 1) / cfg.bucket;
    if !(MIN_BUCKETS..=MAX_BUCKETS).contains(&buckets) {
        return Err(RoomError::InvalidInput("range must split into 2-200 buckets"));
    }
    if cfg.step == 0 || cfg.step > cfg.k {
        return Err(RoomError::InvalidInput("step must be 1..=k"));
    }
    Ok(cfg)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitInput {
    room_id: String,
    value: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomRef {
    room_id: String,
}

pub fn parse_submit(bytes: &[u8]) -> Result<(String, i64), RoomError> {
    let s: SubmitInput = serde_json::from_slice(bytes).map_err(|_| RoomError::InvalidInput("expected {room_id, value}"))?;
    if !valid_room_id(&s.room_id) {
        return Err(RoomError::InvalidInput("room_id"));
    }
    Ok((s.room_id, s.value))
}

pub fn parse_room_ref(bytes: &[u8]) -> Result<String, RoomError> {
    let r: RoomRef = serde_json::from_slice(bytes).map_err(|_| RoomError::InvalidInput("expected {room_id}"))?;
    if !valid_room_id(&r.room_id) {
        return Err(RoomError::InvalidInput("room_id"));
    }
    Ok(r.room_id)
}

pub fn check_value(value: i64, cfg: &RoomConfig) -> Result<(), RoomError> {
    if value < cfg.min || value > cfg.max {
        Err(RoomError::OutOfRange)
    } else {
        Ok(())
    }
}

/// The DID an entry belongs to. Every participant gets a dedicated agent DID,
/// so the authenticated DID (the agent that signed the call) is the key; a
/// plain self call by a human falls back to the calling user.
pub fn caller_key(calling_user: Option<&[u8]>, authenticated: Option<&[u8]>) -> Result<Vec<u8>, RoomError> {
    authenticated.or(calling_user).map(|d| d.to_vec()).ok_or(RoomError::NoCallingUser)
}

/// `room_id 0x00 hex(did)` — one live entry per DID per room.
pub fn entry_key(room_id: &str, did: &[u8]) -> Vec<u8> {
    let mut k = room_id.as_bytes().to_vec();
    k.push(0);
    k.extend_from_slice(hex::encode(did).as_bytes());
    k
}

/// Half-open scan range covering every entry of one room.
pub fn room_range(room_id: &str) -> (Vec<u8>, Vec<u8>) {
    let mut start = room_id.as_bytes().to_vec();
    start.push(0);
    let mut end = room_id.as_bytes().to_vec();
    end.push(1);
    (start, end)
}

pub fn encode_value(v: i64) -> Vec<u8> {
    v.to_be_bytes().to_vec()
}

pub fn decode_value(b: &[u8]) -> Result<i64, RoomError> {
    let arr: [u8; 8] = b.try_into().map_err(|_| RoomError::CorruptState)?;
    Ok(i64::from_be_bytes(arr))
}

pub fn bucket_floor(v: i64, cfg: &RoomConfig) -> i64 {
    cfg.min + (v - cfg.min).div_euclid(cfg.bucket) * cfg.bucket
}

/// A published view of a room. Every number is a bucket lower bound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub n: u32,
    pub q1: i64,
    pub median: i64,
    pub q3: i64,
}

fn nearest_rank(sorted: &[i64], num: usize, den: usize) -> i64 {
    // smallest index i with (i+1)/n >= num/den
    let n = sorted.len();
    let rank = (num * n + den - 1) / den; // ceil(p*n)
    sorted[rank.max(1) - 1]
}

pub fn compute(values: &[i64], cfg: &RoomConfig) -> Snapshot {
    let mut b: Vec<i64> = values.iter().map(|v| bucket_floor(*v, cfg)).collect();
    b.sort_unstable();
    Snapshot {
        n: b.len() as u32,
        q1: nearest_rank(&b, 1, 4),
        median: nearest_rank(&b, 1, 2),
        q3: nearest_rank(&b, 3, 4),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refresh {
    Refuse { have: u32, need: u32 },
    Reuse,
    Recompute,
}

pub fn decide(n_now: u32, prev: Option<&Snapshot>, cfg: &RoomConfig) -> Refresh {
    if n_now < cfg.k {
        return Refresh::Refuse { have: n_now, need: cfg.k };
    }
    match prev {
        None => Refresh::Recompute,
        Some(s) if n_now >= s.n + cfg.step => Refresh::Recompute,
        Some(_) => Refresh::Reuse,
    }
}

/// Where the caller's own (bucketed) number sits in the published snapshot.
pub fn position(mine: i64, s: &Snapshot, cfg: &RoomConfig) -> &'static str {
    let b = bucket_floor(mine, cfg);
    if b < s.q1 {
        "below the lower quartile"
    } else if b < s.median {
        "between the lower quartile and the median"
    } else if b < s.q3 {
        "between the median and the upper quartile"
    } else {
        "at or above the upper quartile"
    }
}

/// `[low, high)` of the bucket that starts at `floor`.
pub fn bucket_span(floor: i64, cfg: &RoomConfig) -> (i64, i64) {
    (floor, (floor + cfg.bucket).min(cfg.max + 1))
}

/// Who may call what. Every call is a self call: the principal that signed it is
/// the one it acts for. A participant agent reaches `submit`, `stats` and `leave`
/// this way (no delegation, so nobody else's authority is involved and T3's limit
/// of ten delegatees per member does not cap the room). Only the owner's own call
/// opens a room, the owner cannot sit in one, and a call on someone's behalf is refused.
pub fn gate(owner_only: bool, calling: Option<&[u8]>, authenticated: Option<&[u8]>, tenant: &[u8]) -> Result<(), RoomError> {
    match (calling, authenticated) {
        (Some(c), Some(a)) if c == a && (c == tenant) == owner_only => Ok(()),
        _ => Err(RoomError::NotAllowed),
    }
}
