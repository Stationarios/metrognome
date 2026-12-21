use crate::{Accent, Clock, Tick};

#[derive(Clone, Copy)]
pub enum Sound {
    Click,
    /// One non-zero sample per beat for offline signal tests.
    Impulse,
}

fn tone(rate: u32, hz: f32, level: f32, sound: Sound) -> Vec<f32> {
    if matches!(sound, Sound::Impulse) {
        return vec![level];
    }
    // A 5 ms, smoothly windowed tick fits inside even 1/64 at 600 BPM
    // (6.25 ms). No overlap, clipping or mid-tone truncation at M0 limits.
    let len = (rate / 200) as usize;
    (0..len)
        .map(|i| {
            let phase = std::f32::consts::TAU * hz * (i + 1) as f32 / rate as f32;
            let decay = 1.0 - i as f32 / (len - 1) as f32;
            level * phase.sin() * decay * decay
        })
        .collect()
}

/// Mono, linear f32 signal. Device adaptation and startup silence live outside.
pub struct Renderer {
    clock: Clock,
    next: Option<Tick>,
    last: Option<Tick>,
    position: u64,
    tones: [Vec<f32>; 3],
}

impl Renderer {
    pub fn new(mut clock: Clock, sound: Sound) -> Self {
        let rate = clock.rate();
        let tones = [
            tone(rate, 1760.0, 0.24, sound),
            tone(rate, 1320.0, 0.18, sound),
            tone(rate, 880.0, 0.12, sound),
        ];
        Self {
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

    /// Cancel future attacks, allowing only the current tone to ring out.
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
                self.last = Some(next);
                self.next = self.clock.next();
            }
            let until = self.next.map_or(end, |t| t.frame.min(end));
            if let Some(last) = self.last {
                let tone = &self.tones[match last.accent {
                    Accent::Bar => 0,
                    Accent::Group => 1,
                    Accent::Beat => 2,
                }];
                let offset = (self.position - last.frame) as usize;
                if offset < tone.len() {
                    let n = (tone.len() - offset).min((until - self.position) as usize);
                    let dest = (self.position - start) as usize;
                    output[dest..dest + n].copy_from_slice(&tone[offset..offset + n]);
                }
            }
            self.position = until;
        }
        (end - start) as usize
    }
}
