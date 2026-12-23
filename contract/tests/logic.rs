use median_room::logic::*;
use median_room::stats_reply;

fn room() -> RoomConfig {
    parse_room(br#"{"room_id":"tutor-math","title":"Math tutoring, KRW per hour","unit":"KRW/h","min":10000,"max":100000,"k":5,"bucket":5000,"step":3}"#)
        .unwrap()
}

#[test]
fn rejects_bad_rooms() {
    let bad = [
        r#"{"room_id":"AB","title":"t","unit":"u","min":0,"max":10,"k":5,"bucket":1,"step":1}"#,
        r#"{"room_id":"abc","title":"t","unit":"u","min":0,"max":10,"k":4,"bucket":1,"step":1}"#,
        r#"{"room_id":"abc","title":"t","unit":"u","min":0,"max":10,"k":5,"bucket":10,"step":1}"#,
        r#"{"room_id":"abc","title":"t","unit":"u","min":0,"max":10000,"k":5,"bucket":1,"step":1}"#,
        r#"{"room_id":"abc","title":"t","unit":"u","min":0,"max":10,"k":5,"bucket":1,"step":6}"#,
        r#"{"room_id":"abc","title":"t","unit":"u","min":0,"max":10,"k":5,"bucket":1,"step":1,"extra":1}"#,
    ];
    for b in bad {
        assert!(parse_room(b.as_bytes()).is_err(), "accepted {b}");
    }
}

#[test]
fn refuses_below_k() {
    let cfg = room();
    for n in 0..cfg.k {
        assert_eq!(decide(n, None, &cfg), Refresh::Refuse { have: n, need: 5 });
    }
    assert_eq!(decide(5, None, &cfg), Refresh::Recompute);
}

#[test]
fn reuses_snapshot_until_step_new_entries() {
    let cfg = room();
    let s = compute(&[20000, 25000, 30000, 35000, 40000], &cfg);
    assert_eq!(decide(5, Some(&s), &cfg), Refresh::Reuse);
    assert_eq!(decide(6, Some(&s), &cfg), Refresh::Reuse);
    assert_eq!(decide(7, Some(&s), &cfg), Refresh::Reuse);
    assert_eq!(decide(8, Some(&s), &cfg), Refresh::Recompute);
    // people leaving never forces a fresh read
    assert_eq!(decide(5, Some(&s), &cfg), Refresh::Reuse);
}

#[test]
fn quartiles_are_bucket_floors() {
    let cfg = room();
    let s = compute(&[21999, 26001, 33333, 38000, 47500], &cfg);
    assert_eq!(s, Snapshot { n: 5, q1: 25000, median: 30000, q3: 35000 });
}

#[test]
fn reply_never_contains_an_exact_entry() {
    let cfg = room();
    let values = [21999_i64, 26001, 33333, 38001, 47501, 52999, 61111];
    let s = compute(&values, &cfg);
    let out = stats_reply(&cfg, &s, 33333, true).to_string();
    for v in values {
        assert!(!out.contains(&v.to_string()), "{v} leaked into {out}");
    }
}

#[test]
fn one_entry_per_did_and_key_layout() {
    let a = entry_key("tutor-math", &[0x11; 20]);
    let b = entry_key("tutor-math", &[0x11; 20]);
    let c = entry_key("tutor-math", &[0x22; 20]);
    assert_eq!(a, b);
    assert_ne!(a, c);
    let (start, end) = room_range("tutor-math");
    assert!(a >= start && a < end);
    // a room whose id extends another's never falls in its range
    let other = entry_key("tutor-math-2", &[0x11; 20]);
    assert!(!(other >= start && other < end));
}

#[test]
fn caller_rules() {
    assert_eq!(caller_key(None, None), Err(RoomError::NoCallingUser));
    assert_eq!(caller_key(Some(b"owner"), Some(b"agent-1")).unwrap(), b"agent-1".to_vec());
    assert_ne!(caller_key(Some(b"owner"), Some(b"agent-1")), caller_key(Some(b"owner"), Some(b"agent-2")));
    assert_eq!(caller_key(Some(b"human"), None).unwrap(), b"human".to_vec());
}

#[test]
fn range_and_errors_hide_values() {
    let cfg = room();
    assert_eq!(check_value(9999, &cfg), Err(RoomError::OutOfRange));
    assert_eq!(check_value(100001, &cfg), Err(RoomError::OutOfRange));
    assert!(check_value(10000, &cfg).is_ok());
    assert!(!RoomError::OutOfRange.to_string().contains("9999"));
}

#[test]
fn position_against_snapshot() {
    let cfg = room();
    let s = Snapshot { n: 8, q1: 25000, median: 30000, q3: 40000 };
    assert_eq!(position(12000, &s, &cfg), "below the lower quartile");
    assert_eq!(position(27000, &s, &cfg), "between the lower quartile and the median");
    assert_eq!(position(31000, &s, &cfg), "between the median and the upper quartile");
    assert_eq!(position(99000, &s, &cfg), "at or above the upper quartile");
}

#[test]
fn value_roundtrip() {
    for v in [0_i64, 1, 123456789, i64::MAX] {
        assert_eq!(decode_value(&encode_value(v)).unwrap(), v);
    }
    assert_eq!(decode_value(&[1, 2, 3]), Err(RoomError::CorruptState));
}

#[test]
fn gate_lets_only_self_calls_in() {
    let owner: &[u8] = b"owner-did-20-bytes!!";
    let agent: &[u8] = b"agent-did-20-bytes!!";
    // participant agent calling for itself: allowed for room calls, not for create-room
    assert!(gate(false, Some(agent), Some(agent), owner).is_ok());
    assert!(gate(true, Some(agent), Some(agent), owner).is_err());
    // anyone acting on someone else's behalf: refused everywhere
    assert!(gate(false, Some(owner), Some(agent), owner).is_err());
    assert!(gate(true, Some(owner), Some(agent), owner).is_err());
    assert!(gate(false, Some(agent), Some(owner), owner).is_err());
    // owner's own call: may open rooms, may not submit as a participant
    assert!(gate(true, Some(owner), Some(owner), owner).is_ok());
    assert!(gate(false, Some(owner), Some(owner), owner).is_err());
    // no session: refused
    assert!(gate(false, None, None, owner).is_err());
    assert!(gate(false, Some(agent), None, owner).is_err());
}
