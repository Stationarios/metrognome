use crate::Score;
use bnum::types::U1024 as Wide;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Times(u32),
    Forever,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    Bar,
    Group,
    Beat,
}

/// Zero-based frame, one-based musical coordinates. Bars restart each pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tick {
    pub frame: u64,
    pub pass: u64,
    pub section: u32,
    pub bar: u32,
    pub beat: u32,
    pub bpm: u32,
    pub accent: Accent,
}

struct Step {
    frames: u64,
    remainder: Wide,
    end_bar: u32,
    numerator: u32,
    bpm: u32,
    group_starts: u64,
}

fn wide(n: u32) -> Wide {
    Wide::try_from(n).expect("u32 fits in 1024 bits")
}

/// Compile the common denominator on the control thread. For M0 the LCM
/// divides lcm(1..600) * lcm(1..64), a 947-bit integer. Even the longest
/// single pass needs < 947 + 26 (beats) + 27 (frames/beat) bits.
fn resolution(score: &Score) -> Wide {
    let mut grid = wide(1);
    for section in score.sections() {
        let divisor = section.bpm * section.denominator;
        let mut a = divisor;
        let mut b = u32::try_from(grid % wide(a)).unwrap();
        while b != 0 {
            (a, b) = (b, a % b);
        }
        grid = grid.checked_mul(wide(divisor / a)).expect("M0 grid bound");
    }
    grid
}

/// Streaming, constant space per section. No allocation or division per tick.
pub struct Clock {
    rate: u32,
    steps: Vec<Step>,
    grid: Wide,
    carry: Wide,
    next: Tick,
    total_frames: Option<u64>,
    repeat: Repeat,
    done: bool,
}

impl Clock {
    pub fn new(score: &Score, rate: u32, repeat: Repeat) -> Result<Self, String> {
        Self::starting_at(score, rate, repeat, 1)
    }

    /// Start on a downbeat at frame zero. Only the first pass is shortened.
    pub fn starting_at(
        score: &Score,
        rate: u32,
        repeat: Repeat,
        from_bar: u32,
    ) -> Result<Self, String> {
        if !(1..=score.bars()).contains(&from_bar) {
            return Err(format!("起始小节应在 1–{} 之间", score.bars()));
        }
        if !(8_000..=384_000).contains(&rate) {
            return Err("采样率应在 8000–384000 Hz 之间".into());
        }
        let grid = resolution(score);
        let mut steps = Vec::with_capacity(score.sections().len());
        let mut end_bar = 0;
        let mut length = wide(0);
        let mut skipped = wide(0);
        for s in score.sections() {
            // One denominator note = 240 / (BPM * denominator) seconds.
            let n = rate * 240;
            let d = s.bpm * s.denominator;
            let unit = grid / wide(d);
            let bar_length = unit * wide(n) * wide(s.numerator);
            length += bar_length * wide(s.bars);
            skipped += bar_length * wide((from_bar - 1).saturating_sub(end_bar).min(s.bars));
            let mut group_starts = 0;
            let mut offset = 0;
            for group in &s.groups {
                group_starts |= 1u64 << offset;
                offset += group;
            }
            end_bar += s.bars;
            steps.push(Step {
                frames: u64::from(n / d),
                remainder: unit * wide(n % d),
                end_bar,
                numerator: s.numerator,
                bpm: s.bpm,
                group_starts,
            });
        }
        // Bias once for nearest frame, ties upwards. Never reset this carry.
        let carry = grid >> 1u32;
        let total_frames = match repeat {
            Repeat::Times(0) => return Err("播放次数必须大于 0".into()),
            Repeat::Times(count) => Some(
                length
                    .checked_mul(wide(count))
                    .and_then(|v| (v - skipped).checked_add(carry))
                    .and_then(|v| u64::try_from(v / grid).ok())
                    .ok_or("播放时长过长")?,
            ),
            Repeat::Forever => None,
        };
        let first = steps.partition_point(|s| s.end_bar < from_bar);
        let next = Tick {
            frame: 0,
            pass: 1,
            section: first as u32 + 1,
            bar: from_bar,
            beat: 1,
            bpm: steps[first].bpm,
            accent: Accent::Bar,
        };
        Ok(Self {
            rate,
            steps,
            grid,
            carry,
            next,
            total_frames,
            repeat,
            done: false,
        })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }
    /// Exclusive end. None means continuous playback.
    pub fn total_frames(&self) -> Option<u64> {
        self.total_frames
    }
}

impl Iterator for Clock {
    type Item = Tick;

    fn next(&mut self) -> Option<Tick> {
        if self.done {
            return None;
        }
        let event = self.next;
        let s = &self.steps[event.section as usize - 1];
        self.carry += s.remainder;
        let extra = self.carry >= self.grid;
        if extra {
            self.carry -= self.grid;
        }
        let t = &mut self.next;
        t.frame += s.frames + u64::from(extra);
        if t.beat < s.numerator {
            t.beat += 1;
            t.accent = if s.group_starts & (1 << (t.beat - 1)) != 0 {
                Accent::Group
            } else {
                Accent::Beat
            };
        } else {
            t.beat = 1;
            t.bar += 1;
            t.accent = Accent::Bar;
            if t.bar > s.end_bar {
                if t.section as usize == self.steps.len() {
                    self.done = matches!(self.repeat, Repeat::Times(n) if t.pass == u64::from(n));
                    t.pass += 1;
                    t.section = 1;
                    t.bar = 1;
                } else {
                    t.section += 1;
                }
                t.bpm = self.steps[t.section as usize - 1].bpm;
            }
        }
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worst_case_grid_fits() {
        let text = (1..=600)
            .map(|n| format!("1/1@{n}"))
            .chain((1..=64).map(|n| {
                // Highest power of each prime in 1..=600 paired with
                // its highest power in 1..=64 reaches the full LCM.
                let mut bpm = n;
                while n > 1 && bpm * n <= 600 {
                    bpm *= n;
                }
                while let Some(p) = (2..=n).find(|p| n % p == 0 && bpm * p <= 600) {
                    bpm *= p;
                }
                format!("1/{n}@{bpm}")
            }))
            .collect::<Vec<_>>()
            .join("+");
        let score = Score::parse(&text, 120).unwrap();
        let grid = resolution(&score);
        for bpm in 1..=600u32 {
            assert_eq!(grid % wide(bpm), wide(0));
        }
        assert!(grid >= (wide(1) << 946u32) && grid < (wide(1) << 947u32));
        assert!(Clock::new(&score, 384000, Repeat::Times(1)).is_ok());
    }
}
