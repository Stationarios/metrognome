//! Original synthesized M13 one-shots. Mono signed 16-bit LE, 125 ms each.
//! Prepare both at the negotiated rate before entering the audio callback.
use std::f64::consts::PI;

const RATE: u32 = 48_000;
const BYTES: usize = 6_000 * 2;

pub(super) fn tones(rate: u32) -> [Vec<f32>; 2] {
    let pcm: [&[u8; BYTES]; 2] = [
        include_bytes!("../assets/m13-strong.pcm"),
        include_bytes!("../assets/m13-weak.pcm"),
    ];
    pcm.map(|bytes| {
        let source: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32767.0)
            .collect();
        if rate == RATE {
            source
        } else {
            resample(&source, rate)
        }
    })
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

// Center the Lanczos kernel on the requested instant (no startup delay).
// Widen it when downsampling to filter partials above the new Nyquist limit.
fn resample(source: &[f32], rate: u32) -> Vec<f32> {
    const LOBES: f64 = 12.0;
    let ratio = f64::from(rate) / f64::from(RATE);
    let cutoff = ratio.min(1.0);
    let radius = LOBES / cutoff;
    let len = (source.len() * rate as usize).div_ceil(RATE as usize);
    (0..len)
        .map(|i| {
            let center = i as f64 / ratio;
            let start = (center - radius).ceil() as usize;
            let end = ((center + radius).ceil() as usize).min(source.len());
            let mut sum = 0.0;
            for (j, &sample) in source[start..end].iter().enumerate() {
                let x = (center - (start + j) as f64) * cutoff;
                sum += f64::from(sample) * sinc(x) * sinc(x / LOBES);
            }
            (sum * cutoff) as f32
        })
        .collect()
}
