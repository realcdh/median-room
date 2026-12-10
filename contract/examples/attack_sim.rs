//! Core-claim experiment: how much does one read of a room's stats tell an
//! attacker about one target's number, under each defence the contract uses?
//!
//! Values are SIMULATED (log-normal, median 30,000 KRW/h, sigma 0.35, clipped
//! to 10,000–100,000 and rounded to 1,000) — this measures the mechanism, not
//! real rooms. Deterministic seed; run: `cargo run --release --example attack_sim`.
//!
//! Part A — planted room. The attacker opens a room, plants sybil entries at
//! the range ends, and the target joins. Arms:
//!   A0 exact median, no k gate            (sybils 0, target alone)
//!   A1 exact median, k = 5                 (4 sybils + target)
//!   A2 k = 5, 5,000-wide buckets           (4 sybils + target)
//!   A3 k = 10, buckets, sybil cap 5        (5 sybils + 4 honest + target)
//! Baseline: guess the population median without reading anything.
//!
//! Part B — honest room. n0 people (10–40) are in; an attacker inside reads
//! stats, the target joins, and the attacker reads the next fresh snapshot.
//! It guesses "target is above the old median" when the median rose.
//!   B1 exact, refresh on every join (step 1)
//!   B2 buckets, step 1
//!   B3 buckets, step 3 (next fresh read also holds 2 other new joiners)
//! Baseline: a coin flip, 50 %.

use median_room::logic::{compute, RoomConfig};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn normal(&mut self) -> f64 {
        let u1 = self.unit().max(1e-12);
        let u2 = self.unit();
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }
    fn value(&mut self) -> i64 {
        let v = 30000.0 * (0.35 * self.normal()).exp();
        let v = v.clamp(10000.0, 100000.0);
        ((v / 1000.0).round() * 1000.0) as i64
    }
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }
}

fn cfg(k: u32, bucket: i64, step: u32) -> RoomConfig {
    RoomConfig {
        room_id: "sim".into(),
        title: "sim".into(),
        unit: "KRW/h".into(),
        min: 10000,
        max: 100000,
        k,
        bucket,
        step,
    }
}

fn exact_median(v: &[i64]) -> i64 {
    let mut s = v.to_vec();
    s.sort_unstable();
    let n = s.len();
    s[(n + 1) / 2 - 1]
}

struct Tally {
    abs_err_pct: Vec<f64>,
}
impl Tally {
    fn new() -> Self {
        Tally { abs_err_pct: Vec::new() }
    }
    fn add(&mut self, target: i64, est: f64) {
        self.abs_err_pct.push(((est - target as f64).abs() / target as f64) * 100.0);
    }
    fn report(&self, name: &str) {
        let n = self.abs_err_pct.len() as f64;
        let mean = self.abs_err_pct.iter().sum::<f64>() / n;
        let exact = self.abs_err_pct.iter().filter(|e| **e < 1e-9).count() as f64 / n * 100.0;
        let within5 = self.abs_err_pct.iter().filter(|e| **e <= 5.0).count() as f64 / n * 100.0;
        println!("| {name} | {mean:.1} % | {exact:.1} % | {within5:.1} % |");
    }
}

fn main() {
    let trials = 20000;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);

    println!("Part A — planted room, {trials} trials (target error of the attacker's estimate)\n");
    println!("| arm | mean abs error | exact hit | within 5 % |");
    println!("|---|---|---|---|");
    let (mut base, mut a0, mut a1, mut a2, mut a3, mut a4) = (Tally::new(), Tally::new(), Tally::new(), Tally::new(), Tally::new(), Tally::new());
    let c5 = cfg(5, 5000, 3);
    let c10 = cfg(10, 5000, 3);
    for _ in 0..trials {
        let t = rng.value();
        base.add(t, 30000.0);
        // A0: target alone, exact median.
        a0.add(t, exact_median(&[t]) as f64);
        // A1/A2: two sybils at each end + target.
        let room = [10000, 10000, t, 100000, 100000];
        a1.add(t, exact_median(&room) as f64);
        let s = compute(&room, &c5);
        a2.add(t, (s.median + c5.bucket / 2) as f64);
        // A3: k = 10 with at most 5 sybils, so 4 honest people are in too.
        let mut room3 = vec![10000, 10000, 10000, 100000, 100000, t];
        for _ in 0..4 {
            room3.push(rng.value());
        }
        let s = compute(&room3, &c10);
        a3.add(t, (s.median + c10.bucket / 2) as f64);
        // A4: k = 10 when the attacker gets 9 sybils in (4 low, 5 high) and no one else joins.
        let room4 = [10000, 10000, 10000, 10000, t, 100000, 100000, 100000, 100000, 100000];
        let s = compute(&room4, &c10);
        a4.add(t, (s.median + c10.bucket / 2) as f64);
    }
    base.report("baseline: guess 30,000 without reading");
    a0.report("A0 exact, no k gate");
    a1.report("A1 exact, k = 5, 4 sybils");
    a2.report("A2 k = 5 + 5,000 buckets, 4 sybils");
    a3.report("A3 k = 10 + buckets, sybil cap 5");
    a4.report("A4 k = 10 + buckets, 9 sybils, no honest entries");

    println!("\nPart B — honest room of 10–40, attacker guesses the target's side of the old median, {trials} trials\n");
    println!("| arm | side guessed right | reads with no change |");
    println!("|---|---|---|");
    for (name, bucket, step) in [("B1 exact, step 1", 1i64, 1u32), ("B2 5,000 buckets, step 1", 5000, 1), ("B3 5,000 buckets, step 3", 5000, 3)] {
        let c = cfg(5, if bucket == 1 { 1000 } else { bucket }, step);
        let mut right = 0u32;
        let mut silent = 0u32;
        for _ in 0..trials {
            let n0 = rng.range(10, 40) as usize;
            let mut room: Vec<i64> = (0..n0).map(|_| rng.value()).collect();
            let before_exact = exact_median(&room);
            let before = if bucket == 1 { before_exact } else { compute(&room, &c).median };
            let t = rng.value();
            room.push(t);
            for _ in 1..step {
                room.push(rng.value());
            }
            let after = if bucket == 1 { exact_median(&room) } else { compute(&room, &c).median };
            let truth_above = t > before_exact;
            let guess_above = if after > before {
                true
            } else if after < before {
                false
            } else {
                silent += 1;
                rng.next() % 2 == 0
            };
            if guess_above == truth_above {
                right += 1;
            }
        }
        println!("| {name} | {:.1} % | {:.1} % |", right as f64 / trials as f64 * 100.0, silent as f64 / trials as f64 * 100.0);
    }
    println!("\nbaseline: coin flip 50.0 %");
}
