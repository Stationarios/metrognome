use crate::{Accent, Clock, Tick};

#[derive(Clone, Copy)]
pub enum Sound {
    Click,
    /// One non-zero sample per beat for offline signal tests.
    Impulse,
}

struct Voice {
    tone: usize,
    offset: usize,
}

/// Mono, linear f32 signal. Device adaptation and startup silence live outside.
pub struct Renderer {
    clock: Clock,
    next: Option<Tick>,
    last: Option<Tick>,
    position: u64,
    tones: [Vec<f32>; 2],
    voices: Vec<Voice>,
}

impl Renderer {
    pub fn new(mut clock: Clock, sound: Sound) -> Self {
        let rate = clock.rate();
        let tones = match sound {
            Sound::Click => crate::m13::tones(rate),
            Sound::Impulse => [vec![0.24], vec![0.12]],
        };
        // At 600 BPM in 1/64, attacks are at least floor(rate / 160)
        // frames apart. Reserve all overlapping voices before playback.
        let capacity = tones[0].len().div_ceil((rate / 160) as usize);
        Self {
            voices: Vec::with_capacity(capacity),
            next: clock.next(),
            last: None,
            clock,
            position: 0,
            tones,
        }
    }

    pub fn rate(&self) -> u32 {
        self.clock.rate()
    }
    pub fn last_tick(&self) -> Option<Tick> {
        self.last
    }
    pub fn position(&self) -> u64 {
        self.position
    }
    pub fn finished(&self) -> bool {
        self.clock.total_frames() == Some(self.position)
    }

    /// Cancel future attacks, letting active tones ring out.
    /// The caller owns the short fade and stops requesting frames afterwards.
    pub fn release(&mut self) {
        self.next = None;
    }

    /// Fills [position, position + len), zero-padding past the exclusive end.
    /// Returns the number of musical frames (excluding any padding).
    pub fn render(&mut self, output: &mut [f32]) -> usize {
        output.fill(0.0);
        let end = self
            .position
            .saturating_add(output.len() as u64)
            .min(self.clock.total_frames().unwrap_or(u64::MAX));
        let start = self.position;
        while self.position < end {
            if let Some(next) = self.next
                && next.frame == self.position
            {
                self.voices.push(Voice {
                    tone: match next.accent {
                        Accent::Bar | Accent::Group => 0,
                        Accent::Beat => 1,
                    },
                    offset: 0,
                });
                self.last = Some(next);
                self.next = self.clock.next();
            }
            let until = self.next.map_or(end, |t| t.frame.min(end));
            let dest = &mut output[(self.position - start) as usize..(until - start) as usize];
            self.voices.retain_mut(|voice| {
                let tone = &self.tones[voice.tone];
                let remaining = &tone[voice.offset..];
                for (sample, tail) in dest.iter_mut().zip(remaining) {
                    *sample += tail;
                }
                voice.offset += dest.len();
                voice.offset < tone.len()
            });
            self.position = until;
        }

        let n = (end - start) as usize;
        // Keep the exact score length. Fade only a tail cut by the final
        // boundary, never the transitions between sections or loop passes.
        if let (Some(total), Some(last)) = (self.clock.total_frames(), self.last)
            && total - last.frame < self.tones[0].len() as u64
        {
            let fade = u64::from(self.rate()) * 3 / 1000;
            for (i, sample) in output[..n].iter_mut().rev().enumerate() {
                let left = total - end + i as u64;
                if left >= fade {
                    break;
                }
                *sample *= left as f32 / fade as f32;
            }
        }
        for sample in &mut output[..n] {
            *sample = sample.clamp(-1.0, 1.0);
        }
        n
    }
}
