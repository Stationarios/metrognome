//! Dry modal synthesis from measured resonances. No recording or device access.
use std::{
    error::Error,
    f64::consts::TAU,
    fs::{self, File},
    io::BufWriter,
    path::Path,
};
const RATE: usize = 48000;

fn strike(voice: usize, strong: bool) -> Vec<i16> {
    let pick = |a, b| if strong { a } else { b };
    let mut wave = Vec::new();
    // Reset per strike to keep repeated beats identical.
    let mut seed = 0x4e454653u32;
    let (mut fast, mut slow) = (0., 0.);
    for i in 0..RATE / 8 {
        let t = (i + 1) as f64 / 48.;
        let sin = |f: f64| (TAU * f * t / 1000.).sin();
        let env = |rise: f64, hold: f64, decay: f64| {
            (1. - (-t / rise).exp()) * (-(t - hold).max(0.) / decay).exp()
        };
        let x = match if voice >= 3 { 1 } else { voice } {
            0 => {
                // Same principal mode at both dynamics, with a lower shell.
                let main = sin(1850.) * env(0.49, 1.94, 2.38);
                let shell = pick(0.13, 0.28) * sin(486.) * env(1.6, 3.2, 2.7);
                main + shell + 0.18 * sin(3660.) * env(0.13, 0.4, 0.78)
            }
            1 if strong => {
                // A persistent, almost pitched accent. No codec overload.
                sin(2390.) * env(0.18, 9.4, 14.2) + 0.12 * sin(7170.) * env(0.08, 2.8, 4.7)
            }
            1 => {
                sin(714.) * env(2.5, 5.45, 7.3)
                    + 0.28 * sin(1944.) * env(0.46, 2.3, 5.3)
                    + 0.15 * sin(4075.) * env(0.12, 0.6, 1.8)
                    + 0.12 * sin(1285.) * env(0.6, 2., 3.)
            }
            _ => {
                // Give the quiet beats a shared midrange resonance too.
                sin(pick(2120., 1080.)) * env(0.52, 3.85, 5.2)
                    + pick(0.41, 0.71) * sin(1850.) * env(0.32, 2.1, 3.2)
                    + 0.33 * sin(pick(906., 675.)) * env(1.15, 2.3, 5.5)
                    + 0.18 * sin(4090.) * env(0.07, 0.44, 1.32)
            }
        };
        let x = if voice >= 3 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = f64::from(seed) / f64::from(u32::MAX) - 0.5;
            fast += 0.62 * (noise - fast);
            slow += 0.14 * (noise - slow);
            let grain = (fast - slow) * env(0.055, 0.55, 1.2);
            let wood = sin(pick(1580., 1210.)) * env(0.16, 0.72, 2.6)
                + 0.54 * sin(pick(3720., 2870.)) * env(0.11, 0.38, 1.75);
            let depth = if voice == 3 { 0.5 } else { 1. };
            let hit = x + depth * (2.4 * grain + 0.46 * wood);
            // Softly compress the initial impact, leaving the pitched tail alone.
            let drive = depth * 1.65 * (-t / 4.2).exp();
            hit + drive * ((hit * 1.6).tanh() - hit) * 0.52
        } else {
            x
        };
        wave.push(x * ((125. - t) / 8.).clamp(0., 1.));
    }
    let norm = wave.iter().map(|v| v * v).sum::<f64>().sqrt();
    let gain = pick(4.4, 1.86) / norm;
    wave.iter()
        .map(|x| {
            let v = x * gain;
            assert!(v.abs() < 0.91);
            (v * 32767.).round() as i16
        })
        .collect()
}

fn save(dir: &Path, name: &str, data: &[i16]) -> Result<(), Box<dyn Error>> {
    let path = dir.join(format!("{name}.wav"));
    let mut w = hound::WavWriter::new(
        BufWriter::new(File::create_new(&path)?),
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for &s in data {
        w.write_sample(s)?;
    }
    w.finalize()?;
    let mut r = hound::WavReader::open(path)?;
    assert!(
        r.samples::<i16>()
            .map(Result::unwrap)
            .eq(data.iter().copied())
    );
    println!(
        "{name}: {} frames, peak {}",
        data.len(),
        data.iter().map(|v| v.abs()).max().unwrap()
    );
    Ok(())
}

fn beats(data: &mut Vec<i16>, sounds: &[Vec<i16>; 2], pattern: &[usize], interval: usize) {
    for &k in pattern {
        let end = data.len() + interval;
        data.extend_from_slice(&sounds[k]);
        data.resize(end, 0);
    }
}

fn blend_accent(id: usize) -> Vec<i16> {
    let base = strike(1, true);
    if id == 1 {
        return base;
    }
    let mut wave = Vec::new();
    for (i, s) in base.iter().enumerate() {
        let t = (i + 1) as f64 / 48.;
        let body = (1. - (-t / 0.52).exp())
            * (-t / 6.2).exp()
            * (0.12 * (TAU * 940. * t / 1000.).sin() + 0.055 * (TAU * 650. * t / 1000.).sin());
        wave.push(f64::from(*s) / 32767. + if id == 6 { body } else { 0. });
    }
    let scale = if id == 5 {
        10_f64.powf(1.5 / 20.)
    } else {
        4.4 / wave.iter().map(|s| s * s).sum::<f64>().sqrt()
    };
    wave.iter()
        .map(|s| {
            assert!((s * scale).abs() < 0.9);
            (s * scale * 32767.).round() as i16
        })
        .collect()
}

// Layer the actual weak strike at its original pitch and phase.
// The high bell acts as a short accent marker instead of carrying the attack.
fn impact(id: usize) -> Vec<i16> {
    let (body, bell, decay) = match id {
        7 => (1.25, 0.94, 32.),
        8 => (1.85, 0.72, 17.),
        _ => (2.18, 0.43, 9.),
    };
    let mut wave: Vec<f64> = strike(4, false)
        .into_iter()
        .zip(strike(1, true))
        .enumerate()
        .map(|(i, (w, a))| {
            let t = i as f64 / 48.;
            f64::from(w) * body + f64::from(a) * bell * (-t / decay).exp()
        })
        .collect();
    let scale = 4.4 * 32767. / wave.iter().map(|s| s * s).sum::<f64>().sqrt();
    wave.iter_mut()
        .map(|s| {
            let v = *s * scale;
            assert!(v.abs() < 29000.);
            v.round() as i16
        })
        .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let grain = std::env::args().nth(1).as_deref() == Some("grain");
    let blend = std::env::args().nth(1).as_deref() == Some("blend");
    let merged = std::env::args().nth(1).as_deref() == Some("impact");
    let dir = Path::new(if merged {
        "target/clicks/impact"
    } else if blend {
        "target/clicks/blend"
    } else if grain {
        "target/clicks/grain"
    } else {
        "target/clicks/modal"
    });
    fs::create_dir_all(dir)?;
    let mut all = Vec::new();
    let mut riff = vec![0; 12000];
    let voices = if merged {
        [(7, "M6-Layer"), (8, "M7-Punch"), (9, "M8-Knock")]
    } else if blend {
        [(1, "M3-Base"), (5, "M4-Plus"), (6, "M5-Body")]
    } else if grain {
        [(1, "M-Bell"), (3, "M1-Grain"), (4, "M2-Raw")]
    } else {
        [(0, "L-Block"), (1, "M-Bell"), (2, "N-Hybrid")]
    };
    for (id, name) in voices {
        let pair = if merged {
            [strike(4, false), impact(id)]
        } else if blend {
            [strike(4, false), blend_accent(id)]
        } else {
            [strike(id, false), strike(id, true)]
        };
        let mut track = vec![0; 12000];
        for _ in 0..2 {
            beats(&mut track, &pair, &[1, 0, 0, 0], 24000);
        }
        for _ in 0..4 {
            beats(&mut track, &pair, &[1, 0, 1, 0, 1, 0, 0], 12000);
        }
        assert_eq!(track.len(), 540000);
        save(dir, name, &track)?;
        all.extend_from_slice(&track);
        all.resize(all.len() + 36000, 0);
        for _ in 0..8 {
            beats(&mut riff, &pair, &[1, 0, 0, 0], 24000);
        }
    }
    riff.extend_from_within(12000..);
    save(
        dir,
        if merged {
            "Impact"
        } else if blend {
            "Blend"
        } else if grain {
            "M-Compare"
        } else {
            "LMN"
        },
        &all,
    )?;
    save(
        dir,
        if merged {
            "Impact-Riff"
        } else if blend {
            "Blend-Riff"
        } else if grain {
            "M-Riff"
        } else {
            "LMN-Riff"
        },
        &riff,
    )
}
