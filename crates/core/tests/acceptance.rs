use metrognome_core::{Accent, Clock, Renderer, Repeat, Score, Sound};

fn clock(text: &str, rate: u32, passes: u32) -> Clock {
    Clock::new(
        &Score::parse(text, 120).unwrap(),
        rate,
        Repeat::Times(passes),
    )
    .unwrap()
}

#[test]
fn documented_songs_have_exact_downbeats_and_no_extra_final_tick() {
    for (text, bars, beats, boundaries, seconds) in [
        ("4 * 7/4 + 8 * 4/4", 12, 60, vec![(28, 14, 5)], 30),
        (
            "4*4/4 + 4*6/4 + 8*7/4",
            16,
            96,
            vec![(16, 8, 5), (40, 20, 9)],
            48,
        ),
        ("4*4/4@120 + 4*7/4 @140", 8, 44, vec![(16, 8, 5)], 20),
    ] {
        for rate in [44_100u32, 48_000, 96_000] {
            let one_pass = u64::from(rate) * seconds;
            let c = clock(text, rate, 2);
            assert_eq!(c.total_frames(), Some(2 * one_pass));
            let ticks: Vec<_> = c.collect();
            assert_eq!(ticks.len(), 2 * beats);
            assert_eq!(ticks[beats - 1].bar, bars);
            assert_eq!(ticks[beats].frame, one_pass);
            assert_eq!(
                (ticks[beats].bar, ticks[beats].beat, ticks[beats].pass),
                (1, 1, 2)
            );
            for &(index, sec, bar) in &boundaries {
                let t = ticks[index];
                assert_eq!(
                    (t.frame, t.bar, t.beat, t.accent),
                    (sec * u64::from(rate), bar, 1, Accent::Bar)
                );
                assert_eq!(ticks[index + beats].frame, one_pass + t.frame);
            }
        }
    }
}

#[test]
fn groups_change_accents_only() {
    for (groups, expected) in [
        ("2+2+3", [0, 24_000, 48_000]),
        ("3 + 2 + 2", [0, 36_000, 60_000]),
    ] {
        let c = clock(&format!("7/8 @120 [{groups}]"), 48_000, 1);
        assert_eq!(c.total_frames(), Some(84_000));
        let accents: Vec<_> = c
            .filter(|t| t.accent != Accent::Beat)
            .map(|t| t.frame)
            .collect();
        assert_eq!(accents, expected);
    }
}

#[test]
fn full_day_at_137_bpm_stays_within_half_a_frame() {
    // Exactly 1,440 minutes * 137 quarters. Deliberately loop a one-beat pattern.
    for rate in [44_100u32, 48_000, 96_000] {
        let mut c = clock("1/4@137", rate, 197_280);
        let r = u64::from(rate);
        assert_eq!(c.total_frames(), Some(86_400 * r));
        for i in 0..197_280u64 {
            let t = c.next().unwrap();
            assert!(2 * (t.frame * 137).abs_diff(i * 60 * r) <= 137);
            assert_eq!(t.pass, i + 1);
        }
        assert!(c.next().is_none());
    }
}

#[test]
fn independent_cross_tempo_reference_including_nonintegral_loop() {
    // In 1/(2*137*113) seconds the two step lengths are 60*113 and 120*137.
    let a = 60u64 * 113;
    let b = 120u64 * 137;
    let pass = 7 * a + 4 * b;
    let denom = 2 * 137 * 113;
    let c = clock("7/8 @137 + 4/4 @113", 44100, 10_000);
    assert!(2 * (c.total_frames().unwrap() * denom).abs_diff(44100 * pass * 10_000) <= denom);
    for (idx, t) in c.enumerate() {
        let k = idx as u64;
        let beat = k % 11;
        let units = (k / 11) * pass + beat.min(7) * a + beat.saturating_sub(7) * b;
        assert!(2 * (t.frame * denom).abs_diff(units * 44100) <= denom);
    }
}

#[test]
fn half_frames_round_up_without_bias_accumulating() {
    let c = clock("1/8 @240", 44100, 4);
    assert_eq!(c.total_frames(), Some(22050));
    assert_eq!(
        c.map(|t| t.frame).collect::<Vec<_>>(),
        [0, 5513, 11025, 16538]
    );
}

#[test]
fn render_impulses_at_block_edges_including_exclusive_end() {
    let mut r = Renderer::new(clock("2/4 + 1/4", 8000, 2), Sound::Impulse);
    let mut events = Vec::new();
    for size in [0, 1, 3999, 4000, 4001, 47, 9953, 3000] {
        let start = r.position();
        let mut buf = vec![f32::NAN; size];
        r.render(&mut buf);
        for (i, v) in buf.iter().enumerate() {
            if *v != 0.0 {
                events.push((start + i as u64, *v));
            }
        }
    }
    assert_eq!(
        events,
        [
            (0, 0.24),
            (4000, 0.12),
            (8000, 0.24),
            (12000, 0.24),
            (16000, 0.12),
            (20000, 0.24)
        ]
    );
    assert_eq!(r.position(), 24000);
    assert!(r.finished());
    assert_eq!(r.render(&mut [1.0; 32]), 0);
}

#[test]
fn click_is_invariant_under_chunking_and_splitting_sections() {
    let mut all = Renderer::new(clock("4*7/8 @137", 44100, 1), Sound::Click);
    let mut chunks = Renderer::new(clock("7/8 @137+3*7/8@137", 44100, 1), Sound::Click);
    let mut expected = vec![0.; 300_000];
    let actual = all.render(&mut expected);
    assert!(all.finished());
    assert!(expected[actual..].iter().all(|x| *x == 0.0));
    assert!(expected.iter().all(|x| x.abs() < 0.35));
    for i in 0..28usize {
        let f = (i * 44100 * 30 + 68) / 137;
        assert_ne!(expected[f], 0.0);
        assert!(expected[f + 240..f + 1000].iter().any(|v| v.abs() > 0.01));
        assert_eq!(expected[f + 5513], 0.0);
        if i > 0 {
            assert_eq!(expected[f - 1], 0.0);
        }
    }
    let mut buf = [0.0; 127];
    for block in expected.chunks(127) {
        chunks.render(&mut buf[..block.len()]);
        assert_eq!(block, &buf[..block.len()]);
    }
}

#[test]
fn forever_repeats_and_at_tempo_is_local() {
    let s = Score::parse("7/8@140 + 4/4", 99).unwrap();
    let mut c = Clock::new(&s, 48000, Repeat::Forever).unwrap();
    assert_eq!(c.total_frames(), None);
    assert_eq!(c.nth(7).unwrap().bpm, 99);
    assert_eq!(c.nth(3).unwrap().pass, 2);
}

#[test]
fn m13_uses_the_same_strong_hit_for_bars_and_groups() {
    let strong = include_bytes!("../assets/m13-strong.pcm");
    let weak = include_bytes!("../assets/m13-weak.pcm");
    let mut renderer = Renderer::new(clock("7/8[2+2+3]", 48_000, 1), Sound::Click);
    let mut beat = [0.0; 12_000];
    for hit in [strong, weak, strong, weak, strong, weak, weak] {
        assert_eq!(renderer.render(&mut beat), beat.len());
        for (&sample, &pair) in beat.iter().zip(hit.as_chunks::<2>().0) {
            assert_eq!((sample * 32767.0).round() as i16, i16::from_le_bytes(pair));
        }
        assert!(beat[6000..].iter().all(|&x| x == 0.0));
    }
}

#[test]
fn overlapping_hits_survive_sections_loops_and_release() {
    let mut source = Renderer::new(clock("2/4", 48_000, 1), Sound::Click);
    let mut hits = vec![0.0; 48_000];
    source.render(&mut hits);
    let mut renderer = Renderer::new(clock("2/64@600 + 1/64@600", 48_000, 4), Sound::Click);
    let mut out = [0.0; 2700];
    renderer.render(&mut out[..1200]);
    renderer.release();
    renderer.render(&mut out[1200..]);
    // Each 64th lasts 300 frames. Release exactly on the next attack.
    let mut expected = [0.0; 2700];
    for (frame, hit) in [(0, 0), (300, 24_000), (600, 0), (900, 0)] {
        for (sample, tail) in expected[frame..].iter_mut().zip(&hits[hit..]) {
            *sample += tail;
        }
    }
    assert_eq!(out, expected);
}

#[test]
fn fastest_clicks_mix_across_blocks_and_end_on_time() {
    for rate in [8_000, 16_000, 44_100, 48_000, 96_000, 384_000] {
        let c = clock("64/64@600[63+1]", rate, 1);
        let frames = (rate * 64 / 160) as usize;
        let mut buf = vec![f32::NAN; frames + 32];
        let mut render = Renderer::new(c, Sound::Click);
        for block in buf.chunks_mut(37) {
            render.render(block);
        }
        for i in 0..64 {
            let first = (rate * i + 80) / 160;
            let end = (rate * (i + 1) + 80) / 160;
            let click = &buf[first as usize..end as usize];
            assert!(click.iter().any(|v| v.abs() > 0.01));
            assert!(click.iter().all(|v| v.abs() < 1.0));
        }
        assert!(buf[frames - 1..].iter().all(|&v| v == 0.0));
        assert!(render.finished());
        assert_eq!(render.last_tick().unwrap().accent, Accent::Group);
        let mut whole = Renderer::new(clock("64/64@600[63+1]", rate, 1), Sound::Click);
        let mut expected = vec![f32::NAN; buf.len()];
        assert_eq!(whole.render(&mut expected), frames);
        assert_eq!(buf, expected);
    }
}

#[test]
fn all_tempos_30_to_300_pass_exact_reference() {
    for rate in [44100, 48000, 96000] {
        for bpm in 30..=300u64 {
            let c = clock(&format!("4/4@{bpm}"), rate, 250);
            for (i, t) in c.enumerate() {
                assert_eq!(t.frame, (i as u64 * 60 * u64::from(rate) + bpm / 2) / bpm);
            }
        }
    }
}

#[test]
fn oversized_finite_timelines_are_rejected() {
    let s = Score::parse("1000000*64/1@1", 120).unwrap();
    assert!(Clock::new(&s, 384000, Repeat::Times(u32::MAX)).is_err());
}

#[test]
fn resume_in_the_middle_of_a_section_then_loop_the_whole_piece() {
    let score = Score::parse("4*7/4 + 8*4/4 @60", 120).unwrap();
    assert!(Clock::starting_at(&score, 48000, Repeat::Forever, 0).is_err());
    assert!(Clock::starting_at(&score, 48000, Repeat::Times(1), 13).is_err());
    let c = Clock::starting_at(&score, 48000, Repeat::Times(2), 10).unwrap();
    // The first pass contains only bars 10..12 (12s), then one 46s pass.
    assert_eq!(c.total_frames(), Some(58 * 48000));
    let ticks: Vec<_> = c.collect();
    assert_eq!(ticks.len(), 12 + 60);
    let t = ticks[0];
    assert_eq!(
        (t.bar, t.beat, t.frame, t.bpm, t.section, t.accent),
        (10, 1, 0, 60, 2, Accent::Bar)
    );
    let t = ticks[12];
    assert_eq!((t.bar, t.frame, t.bpm, t.pass), (1, 12 * 48000, 120, 2));
    let c = Clock::starting_at(&score, 48000, Repeat::Forever, 5).unwrap();
    assert_eq!(c.take(33).last().unwrap().bar, 1);
}

#[test]
fn resume_rebases_fractional_time_exactly() {
    let score = Score::parse("2*7/8 @137 + 3*4/4 @113", 120).unwrap();
    let a = Clock::starting_at(&score, 44100, Repeat::Times(1), 2).unwrap();
    let b = clock("7/8 @137 + 3*4/4 @113", 44100, 1);
    assert_eq!(a.total_frames(), b.total_frames());
    assert!(a.map(|t| t.frame).eq(b.map(|t| t.frame)));
}

#[test]
fn reject_bad_input_with_section_number() {
    for invalid in [
        "",
        "0*7/4",
        "3/0",
        "4/",
        "4/4@",
        "3/4@601",
        "7/8[2+2]",
        "7/8[2+2+4]",
        "7/8[0+7]",
        "7/8[7",
        "7/8[7+]",
        "1 2/4",
        "3/4é",
        "4/4@12.5",
        "99999999999999999*4/4",
        "65/4",
        "4/65",
    ] {
        let err = Score::parse(&format!("1/4 + {invalid}"), 120).unwrap_err();
        assert!(err.starts_with("第 2 段"), "{invalid} -> {err}");
    }
    assert!(Score::parse("", 120).is_err());
    assert!(Score::parse("4/4", 0).is_err());
    assert!(Score::parse("1000000*4/4+1/4", 120).is_err());
    let s = Score::parse("1/4", 120).unwrap();
    assert!(Clock::new(&s, 0, Repeat::Times(1)).is_err());
    assert!(Clock::new(&s, 44100, Repeat::Times(0)).is_err());
}
