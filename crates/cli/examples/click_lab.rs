//! Offline listening test only. No device, mixer, or playback APIs.
use metrognome_core::{Accent, Clock, Repeat, Score};
use std::{
    error::Error,
    f64::consts::TAU,
    fs::{self, File},
    io::BufWriter,
    path::Path,
};

const RATE: u32 = 48000;
const LENGTH: usize = 1920; // 40 ms offline window, including decay
type Tone = [i16; LENGTH];

#[derive(Clone, Copy)]
enum Voice {
    Mechanical,
    Studio,
    Rim,
    Hollow,
    Strike,
    Pip,
    Quartz,
    Maple,
    Relay,
    Heel,
    Latch,
}

fn tone(voice: Voice, strong: bool, boost: f64) -> Tone {
    let mut seed = 0x4e454653u32;
    let mut last = 0.;
    let mut smooth = 0.;
    let mut wave = [0f64; LENGTH];
    for (i, x) in wave.iter_mut().enumerate() {
        // Milliseconds. Reuse the same impact for every attack.
        let t = 1000.0 * (i + 1) as f64 / f64::from(RATE);
        let mode = |hz: f64, decay: f64| (TAU * hz * t / 1000.).sin() * (-t / decay).exp();
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let white = f64::from(seed) / f64::from(u32::MAX) - 0.5;
        smooth += 0.60 * (white - smooth);
        last += 0.21 * (white - last);
        let attack = (smooth - last) * (-t / 0.45).exp();
        let pick = |high: f64, low: f64| if strong { high } else { low };
        let v = match voice {
            Voice::Pip => {
                // A short electronic pip with a fast onset and a pitched sustain.
                let f = pick(3100., 1960.);
                let gate = (t / 0.26).min(1.) * (-((t - 5.).max(0.)) / 2.4).exp();
                gate * (mode(f, 17.) + 0.19 * mode(2. * f, 3.5)) + 0.34 * mode(4900., 0.58)
            }
            Voice::Maple => {
                // A compact wood block with a paired midrange body and short edge.
                let f = pick(1430., 980.);
                let body = mode(f, 5.2) + 0.73 * mode(f * 1.31, 3.65) + 0.47 * mode(f * 0.74, 3.1);
                let edge = 0.72 * mode(pick(3150., 2440.), 1.42)
                    + 0.28 * mode(4760., 0.63)
                    + 1.45 * attack;
                body * (1. - (-t / 0.24).exp()) + edge
            }
            Voice::Relay | Voice::Latch => {
                // Two contact positions: a switch snap, armature landing and housing.
                let f = pick(1590., 1080.);
                let snap = 0.92 * mode(f * 1.84, 0.94) + 0.55 * mode(4380., 0.52) + 3.1 * attack;
                let body = 0.66 * mode(f, 3.15) + 0.54 * mode(f * 0.62, 3.8);
                let delay = t - pick(2.15, 3.25);
                let landing = if delay > 0. {
                    let hit = |hz: f64, decay: f64| {
                        (TAU * hz * delay / 1000.).sin() * (-delay / decay).exp()
                    };
                    1.16 * hit(f * 0.91, 2.42)
                        + 0.77 * hit(f * 1.44, 1.75)
                        + 0.47 * hit(3260., 0.58)
                } else {
                    0.
                };
                // Spring catch: a short metallic snap, then a brighter contact
                // at the original relay landing time. Keep both within one beat.
                let catch = if matches!(voice, Voice::Latch) {
                    let ring = if delay > 0. {
                        let freq = pick(4880., 3940.);
                        (TAU * freq * delay / 1000.).sin() * (-delay / 0.84).exp()
                    } else {
                        0.
                    };
                    0.94 * mode(pick(4250., 3490.), 1.32)
                        + 0.66 * mode(6610., 0.57)
                        + 0.86 * ring
                        + 0.65 * (white - smooth) * (-t / 0.36).exp()
                } else {
                    0.
                };
                snap + body + landing + catch
            }
            Voice::Quartz => {
                // Dry escapement: two short metallic resonances and a bright impact.
                let f = pick(3980., 2530.);
                mode(f, 1.22)
                    + 0.54 * mode(f * 1.39, 0.83)
                    + 0.29 * mode(7220., 0.38)
                    + 1.65 * attack
            }
            Voice::Hollow | Voice::Strike | Voice::Heel => {
                // A mallet excites a short, bright shell mode followed by
                // lower cavity resonance. The two sizes share the same attack.
                let bright = matches!(voice, Voice::Strike | Voice::Heel);
                let f = if bright {
                    pick(1630., 1070.)
                } else {
                    pick(1210., 810.)
                };
                let body_time = if bright { 4.4 } else { 7.8 };
                let bend = 0.09 * (1.0 - (-t / 0.72).exp());
                let body = (TAU * f * (t + bend) / 1000.).sin()
                    * (1.0 - (-t / 0.21).exp())
                    * (-t / body_time).exp();
                let shell = mode(f * 1.49, body_time * 0.51) * 0.56 + mode(f * 2.39, 1.65) * 0.43;
                let tap = if bright {
                    1.15 * mode(pick(3670., 3070.), 1.35) + 0.62 * mode(5340., 0.65) + 2.2 * attack
                } else {
                    0.37 * mode(3480., 0.91) + 1.35 * attack
                };
                // A hard point striking tile. Short, inharmonic partials
                // add an edge to the attack without extending the cavity tail.
                let edge = if matches!(voice, Voice::Heel) {
                    0.85 * mode(pick(4160., 3520.), 1.44)
                        + 0.72 * mode(5940., 0.83)
                        + 0.43 * mode(7620., 0.34)
                        + 1.15 * (white - smooth) * (-t / 0.53).exp()
                } else {
                    0.
                };
                body + shell + tap + edge
            }
            Voice::Mechanical => {
                let f = pick(2350., 1370.);
                mode(f, 0.85)
                    + 0.52 * mode(f * 1.76, 0.52)
                    + 0.38 * mode(6010., 0.33)
                    + 1.3 * attack
            }
            Voice::Studio => {
                let f = pick(2800., 1250.);
                mode(f, 1.38) + 0.29 * mode(f * 2., 0.63) + 0.12 * mode(f * 3., 0.4) + 0.40 * attack
            }
            Voice::Rim => {
                let f = pick(1860., 1040.);
                let rebound = if t > 0.62 {
                    0.48 * mode(f * 2.63, 1.35)
                } else {
                    0.
                };
                mode(f, 1.18)
                    + 0.78 * mode(f * 1.54, 0.84)
                    + 0.38 * mode(f * 2.71, 0.44)
                    + 2.7 * attack
                    + rebound
            }
        };
        let tail = match voice {
            Voice::Heel
            | Voice::Latch
            | Voice::Maple
            | Voice::Relay
            | Voice::Hollow
            | Voice::Strike => (40. - t) / 6.,
            Voice::Pip => (16. - t) / 3.,
            _ => (5. - t) / 0.65,
        };
        *x = v * (t / 0.06).min(1.) * tail.clamp(0., 1.);
    }
    // Match energy across candidates so a higher gain doesn't win by default.
    let norm = wave.iter().map(|v| v * v).sum::<f64>().sqrt();
    let gain = if strong { 0.95 } else { 0.37 };
    wave.map(|v| {
        let y = v * gain * boost / norm;
        assert!(y.abs() < 0.85);
        (y * 32767.).round() as i16
    })
}

fn save(dir: &Path, name: &str, data: &[i16]) -> Result<(), Box<dyn Error>> {
    let path = dir.join(format!("{name}.wav"));
    let file = File::create_new(&path)?;
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut wav = hound::WavWriter::new(BufWriter::new(file), spec)?;
    for &sample in data {
        wav.write_sample(sample)?;
    }
    wav.finalize()?;
    let mut reader = hound::WavReader::open(&path)?;
    assert_eq!(reader.spec(), spec);
    assert!(
        reader
            .samples::<i16>()
            .map(Result::unwrap)
            .eq(data.iter().copied())
    );
    println!(
        "{name}: {} frames, peak {}",
        data.len(),
        data.iter().map(|s| s.abs()).max().unwrap()
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = std::env::args_os()
        .nth(1)
        .ok_or("supply a new output directory")?;
    let dir = Path::new(&dir);
    fs::create_dir_all(dir)?;
    let score = Score::parse("2*4/4 + 4*7/8[2+2+3]", 120)?;
    let mut comparison = Vec::new();
    let pad = vec![0i16; 12000];
    let set = std::env::args().nth(2);
    let bright = set.as_deref() == Some("bright");
    let wood = set.as_deref() == Some("wood");
    let mid = set.as_deref() == Some("mid");
    if set.as_deref() == Some("edge") {
        let mut pairs = pad.clone();
        let mut riff = pad.clone();
        let mut turn = pad.clone();
        for (name, voice) in [
            ("E-Strike", Voice::Strike),
            ("J-Heel", Voice::Heel),
            ("I-Relay", Voice::Relay),
            ("K-Latch", Voice::Latch),
        ] {
            let boost = 10_f64.powf(3. / 20.);
            let heavy = tone(voice, true, boost);
            let light = tone(voice, false, boost);
            let mut track = vec![0i16; 11 * RATE as usize];
            for event in Clock::new(&score, RATE, Repeat::Times(1))? {
                let pos = event.frame as usize;
                let sound = if event.accent == Accent::Beat {
                    &light
                } else {
                    &heavy
                };
                track[pos..pos + LENGTH].copy_from_slice(sound);
            }
            let mut single = pad.clone();
            single.extend_from_slice(&track);
            save(dir, name, &single)?;
            pairs.extend_from_slice(&track[..192000]);
            if matches!(voice, Voice::Relay | Voice::Latch) {
                for _ in 0..4 {
                    for sound in [&heavy, &light] {
                        turn.extend_from_slice(sound);
                        turn.resize(turn.len() + 32000 - LENGTH, 0);
                    }
                }
            }
            if matches!(voice, Voice::Heel | Voice::Latch) {
                for _ in 0..8 {
                    riff.extend_from_slice(&track[..96000]);
                }
            }
        }
        for (name, mut data) in [("EJIK", pairs), ("IK-Turn", turn), ("JK-Riff", riff)] {
            data.extend_from_within(pad.len()..);
            save(dir, name, &data)?;
        }
        return Ok(());
    }
    let boost = if bright || mid {
        10_f64.powf(3. / 20.)
    } else {
        1.
    };
    let voices = if mid {
        [
            ("E-Strike-Plus3", Voice::Strike),
            ("H-Maple", Voice::Maple),
            ("I-Relay", Voice::Relay),
        ]
    } else if bright {
        [
            ("E-Strike-Plus3", Voice::Strike),
            ("F-Pip", Voice::Pip),
            ("G-Quartz", Voice::Quartz),
        ]
    } else if wood {
        [
            ("C-Rim", Voice::Rim),
            ("D-Hollow", Voice::Hollow),
            ("E-Strike", Voice::Strike),
        ]
    } else {
        [
            ("A-Mechanical", Voice::Mechanical),
            ("B-Studio", Voice::Studio),
            ("C-Rim", Voice::Rim),
        ]
    };
    let mut riff = pad.clone();
    for (name, voice) in voices {
        let heavy = tone(voice, true, boost);
        let light = tone(voice, false, boost);
        let mut track = vec![0i16; 11 * RATE as usize];
        for event in Clock::new(&score, RATE, Repeat::Times(1))? {
            let pos = event.frame as usize;
            let sound = if event.accent == Accent::Beat {
                &light
            } else {
                &heavy
            };
            track[pos..pos + LENGTH].copy_from_slice(sound);
        }
        // Independent grid: eight quarters then 28 eighths, no extra attacks.
        for (i, block) in track.as_chunks::<12000>().0.iter().enumerate() {
            let expected = if i < 16 {
                if i % 2 == 1 { None } else { Some(i % 8 == 0) }
            } else {
                Some(matches!((i - 16) % 7, 0 | 2 | 4))
            };
            if let Some(accent) = expected {
                assert_eq!(&block[..LENGTH], if accent { &heavy } else { &light });
                assert!(block[LENGTH..].iter().all(|v| *v == 0));
            } else {
                assert!(block.iter().all(|v| *v == 0));
            }
        }
        if wood || bright || mid {
            // Eight bars of uninterrupted 4/4 per voice, no switching cue.
            for _ in 0..8 {
                riff.extend_from_slice(&track[..96000]);
            }
        }
        if matches!(voice, Voice::Relay) {
            let mut turn = pad.clone();
            for _ in 0..8 {
                for sound in [&heavy, &light] {
                    turn.extend_from_slice(sound);
                    turn.resize(turn.len() + 32000 - LENGTH, 0);
                }
            }
            save(dir, "I-Turn-Signal-90", &turn)?;
        }
        let mut single = pad.clone();
        single.extend_from_slice(&track);
        save(dir, name, &single)?;
        if !comparison.is_empty() {
            comparison.extend_from_slice(&vec![0; 48000]);
        }
        comparison.extend_from_slice(&single);
    }
    if wood || bright || mid {
        let pass = riff[pad.len()..].to_vec();
        riff.extend_from_slice(&pass);
        save(
            dir,
            if mid {
                "EHI-Riff"
            } else if bright {
                "EFG-Riff"
            } else {
                "CDE-Riff"
            },
            &riff,
        )?;
    }
    save(
        dir,
        if mid {
            "EHI"
        } else if bright {
            "EFG"
        } else if wood {
            "CDE"
        } else {
            "ABC"
        },
        &comparison,
    )
}
