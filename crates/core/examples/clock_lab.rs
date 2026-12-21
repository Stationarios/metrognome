//! Offline comparison only. Run with cargo run --release -p metrognome-core --example clock_lab
use metrognome_core::{Clock, Repeat, Score};
use std::time::Instant;

#[derive(Default)]
struct Errors {
    different: u64,
    max: u64,
}

impl Errors {
    fn record(&mut self, actual: u64, expected: u64) {
        let diff = actual.abs_diff(expected);
        self.different += u64::from(diff != 0);
        self.max = self.max.max(diff);
    }
}

fn main() {
    // Independent oracle for one day at 137 BPM, then stress the rounding
    // boundary with 48 kHz, BPM 511, denominator 64. No system clock or output.
    for (rate, bpm, d, count) in [
        (44_100u32, 137u64, 4u64, 197_280u64),
        (48_000, 511, 64, 11_773_440),
    ] {
        let n = 240 * u64::from(rate);
        let q = bpm * d;
        let step = n as f64 / q as f64;
        let fixed = ((u128::from(n) << 32) + u128::from(q / 2)) / u128::from(q);
        let mut sum = 0.0f64;
        let s = Score::parse(&format!("1/{d}@{bpm}"), 120).unwrap();
        let mut clock = Clock::new(&s, rate, Repeat::Forever).unwrap();
        let mut errors: [Errors; 5] = Default::default();
        for i in 0..=count {
            let oracle = (i * n + q / 2) / q;
            let positions = [
                i * step.round() as u64,
                sum.round() as u64,
                (step * i as f64).round() as u64,
                ((u128::from(i) * fixed + (1 << 31)) >> 32) as u64,
                clock.next().unwrap().frame,
            ];
            for (e, pos) in errors.iter_mut().zip(positions) {
                e.record(pos, oracle);
            }
            sum += step;
        }
        println!("{rate} Hz, @{bpm}, 1/{d}, {count} intervals");
        for (name, e) in [
            "round each",
            "add f64",
            "absolute f64",
            "32 fractional bits",
            "M0",
        ]
        .iter()
        .zip(errors)
        {
            println!("{name:20} {} mismatches, max {} frames", e.different, e.max);
        }
    }
    // Time only the streaming clock, including pass boundaries.
    let s = Score::parse("7/8@137[2+2+3] + 4/4@113", 120).unwrap();
    let c = Clock::new(&s, 48000, Repeat::Forever).unwrap();
    let start = Instant::now();
    for tick in c.take(1_000_000) {
        std::hint::black_box(tick);
    }
    println!("1M mixed-tempo ticks: {:?}", start.elapsed());
}
