use super::*;
use crate::callback::Callback;
use cpal::{ErrorKind, OutputStreamTimestamp, StreamInstant};

fn callback(width: u16, channels: &[u16], warmup: u32) -> Callback {
    let score = Score::parse("7/8[2+2+3] + 4/4@140", 120).unwrap();
    let c = Clock::new(&score, 48000, Repeat::Times(1)).unwrap();
    Callback::new(
        Renderer::new(c, Sound::Click),
        Routing::new(width, channels).unwrap(),
        warmup,
        Arc::default(),
    )
}

fn ts(ms: u64) -> OutputStreamTimestamp {
    let at = StreamInstant::ZERO
        .checked_add(Duration::from_millis(ms))
        .unwrap();
    OutputStreamTimestamp {
        callback: at,
        playback: at.checked_add(Duration::from_millis(20)).unwrap(),
    }
}

#[test]
fn default_routing_is_conservative() {
    assert_eq!(Routing::new(1, &[]).unwrap().channels, [1]);
    assert_eq!(Routing::new(2, &[]).unwrap().channels, [1, 2]);
    for invalid in [&[][..], &[0], &[1, 1], &[5], &[1, 2, 3]] {
        assert!(Routing::new(4, invalid).is_err());
    }
}

#[test]
fn silence_is_format_correct_and_routes_only_to_selected_pair() {
    let mut cb = callback(6, &[3, 5], 0);
    let mut data = [0u16; 6 * 512];
    cb.write(&mut data, ts(0));
    assert_ne!(data[2], 32768);
    for frame in data.as_chunks::<6>().0 {
        assert_eq!(frame[2], frame[4]);
        for i in [0, 1, 3, 5] {
            assert_eq!(frame[i], 32768);
        }
    }
}

#[test]
fn pre_roll_moves_only_the_stream_origin() {
    let mut reference = callback(1, &[], 0);
    let mut baseline = vec![0f32; 200_000];
    reference.write(&mut baseline, ts(0));
    assert_ne!(baseline[0], 0.);
    assert_ne!(baseline[84000], 0.); // first click after the meter change
    for ms in [0, 10, 20, 50, 100] {
        let mut cb = callback(1, &[], ms);
        let skip = ms as usize * 48;
        let mut data = vec![f32::NAN; baseline.len() + skip];
        for (idx, block) in data.chunks_mut(211).enumerate() {
            cb.write(block, ts(idx as u64 * 4));
        }
        assert!(data[..skip].iter().all(|v| *v == 0.));
        assert_eq!(data[skip..], baseline);
        assert!(cb.state.drain_ms.load(Acquire) >= 20);
    }
}

#[test]
fn stop_fades_across_callbacks_and_suppresses_future_beats() {
    let mut cb = callback(1, &[], 0);
    let mut ref_cb = callback(1, &[], 0);
    let mut reference = [0f32; 200];
    ref_cb.write(&mut reference, ts(0));
    cb.write(&mut [0f32; 1], ts(0));
    cb.state.stop.store(true, Release);
    let mut tail = [f32::NAN; 180];
    for block in tail.chunks_mut(37) {
        cb.write(block, ts(1));
    }
    assert!(tail[0].abs() > 0.);
    for (s, v) in tail.iter().zip(&reference[1..]) {
        assert!(s.abs() <= v.abs());
    }
    assert!(tail[143..].iter().all(|v| *v == 0.));
    let mut later = [1i16; 13000];
    cb.write(&mut later, ts(10));
    assert!(later.iter().all(|&v| v == 0));
    assert!(cb.state.drain_ms.load(Acquire) > 0);
}

#[test]
fn stop_during_pre_roll_is_silent() {
    let mut cb = callback(2, &[], 20);
    cb.state.stop.store(true, Release);
    let mut buf = [1i16; 4096];
    cb.write(&mut buf, ts(0));
    assert!(buf.iter().all(|&s| s == 0));
    assert_eq!(cb.state.tick.load(Acquire), 0);
    assert_eq!(cb.state.drain_ms.load(Acquire), 1);
}

#[test]
fn disconnect_or_rebind_freezes_progress_and_is_terminal() {
    for error in [
        ErrorKind::DeviceNotAvailable,
        ErrorKind::DeviceBusy,
        ErrorKind::DeviceChanged,
        ErrorKind::StreamInvalidated,
    ] {
        let mut cb = callback(1, &[], 0);
        cb.write(&mut [0i16; 512], ts(0));
        let position = cb.state.tick.load(Acquire);
        assert_ne!(position, 0);
        cb.state.on_error(error);
        let mut data = [1i16; 13000];
        cb.write(&mut data, ts(10));
        assert!(data.iter().all(|&s| s == 0));
        assert_eq!(cb.state.tick.load(Acquire), position);
        assert!(cb.state.check().is_err());
        let next = callback(1, &[], 0);
        assert!(next.state.check().is_ok());
    }
}

#[test]
fn transient_warnings_are_counted() {
    let cb = callback(1, &[], 0);
    cb.state.on_error(ErrorKind::Xrun);
    cb.state.on_error(ErrorKind::RealtimeDenied);
    assert_eq!(cb.state.xruns.load(Relaxed), 1);
    assert!(cb.state.realtime_denied.load(Relaxed));
    assert!(cb.state.check().is_ok());
}

#[test]
fn reversed_timestamp_is_distinct_from_a_stall() {
    let mut cb = callback(1, &[], 0);
    cb.write(&mut [0f32; 32], ts(30));
    let mut data = [1f32; 32];
    cb.write(&mut data, ts(29));
    assert_eq!(data, [0.; 32]);
    assert!(cb.state.check().unwrap_err().contains("时间戳倒退"));
}

#[test]
fn callback_gap_on_wake_blocks_first_buffer() {
    let mut cb = callback(1, &[], 0);
    cb.write(&mut [0f32; 16], ts(0));
    let mut buf = [1f32; 16];
    cb.write(&mut buf, ts(2000));
    assert_eq!(buf, [0.; 16]);
    assert!(cb.state.check().is_err());
}

#[test]
fn concurrent_fault_discards_the_entire_callback() {
    for len in [512, 1024] {
        let mut cb = callback(1, &[], 0);
        let mut data = vec![0u16; len];
        cb.after_block = Some(|state| state.on_error(ErrorKind::DeviceNotAvailable));
        cb.write(&mut data, ts(0));
        assert!(cb.state.check().is_err());
        assert!(data.iter().all(|&v| v == 32768));
        assert_eq!(cb.state.tick.load(Acquire), 0);
    }
}

#[test]
fn one_beat_loop_changes_the_display_snapshot() {
    let score = Score::parse("1/4", 120).unwrap();
    let c = Clock::new(&score, 48000, Repeat::Forever).unwrap();
    let mut cb = Callback::new(
        Renderer::new(c, Sound::Click),
        Routing::new(1, &[]).unwrap(),
        0,
        Arc::default(),
    );
    for i in 1..=3 {
        cb.write(&mut vec![0f32; 24000], ts(500 * (i - 1)));
        let p = Progress::unpack(cb.state.tick.load(Acquire)).unwrap();
        assert_eq!((p.bar, p.beat, p.bpm, p.loop_token), (1, 1, 120, i as u32));
    }
}

#[test]
fn snapshot_bounds_and_wrap_preserve_musical_coordinates() {
    use metrognome_core::{Accent, Tick};
    let t = Tick {
        bar: 1_000_000,
        beat: 64,
        bpm: 600,
        pass: 1 << 27,
        section: 1,
        frame: 0,
        accent: Accent::Beat,
    };
    let p = Progress::unpack(Progress::pack(t)).unwrap();
    assert_eq!(
        (p.bar, p.beat, p.bpm, p.loop_token),
        (t.bar, t.beat, t.bpm, 0)
    );
    assert_eq!(Progress::unpack(0), None);
}

#[test]
fn recheck_requires_same_format() {
    use cpal::SupportedBufferSize::Unknown;
    let config = |ch, hz, format| SupportedStreamConfig::new(ch, hz, Unknown, format);
    let expected = config(2, 48000, SampleFormat::F32);
    assert!(check_format(expected, expected).is_ok());
    for bad in [
        config(4, 48000, SampleFormat::F32),
        config(2, 44100, SampleFormat::F32),
        config(2, 48000, SampleFormat::I16),
    ] {
        assert!(check_format(expected, bad).is_err());
    }
}

#[cfg(windows)]
#[test]
fn confirmation_never_follows_a_replacement_default() {
    let mut route = Endpoint {
        id: DeviceId::new(cpal::HostId::Wasapi, "headset"),
        selected_by_default: true,
    };
    let replacement = DeviceId::new(cpal::HostId::Wasapi, "speakers");
    assert!(route.check_default(Some(&route.id)).is_ok());
    assert!(route.check_default(None).is_err());
    assert!(route.check_default(Some(&replacement)).is_err());
    route.selected_by_default = false;
    assert!(route.check_default(Some(&replacement)).is_ok());
}

#[test]
fn diagnostics_distinguish_unknown_from_zero() {
    let state = Shared::default();
    let msg = state.diagnostics();
    if cfg!(windows) {
        assert!(msg.contains("xruns N/A"));
    }
    assert!(msg.contains(if cfg!(feature = "realtime") {
        "requested (unverified)"
    } else {
        "disabled"
    }));
    state.on_error(ErrorKind::RealtimeDenied);
    assert!(state.diagnostics().contains("realtime denied"));
}

#[test]
fn watch_catches_missing_callbacks_even_without_an_error() {
    let now = Instant::now();
    let mut watch = Watch::new(now);
    assert!(!watch.stalled(now + Duration::from_secs(1), 0));
    assert!(watch.stalled(now + Duration::from_secs(3), 0));
    let mut watch = Watch::new(now);
    assert!(!watch.stalled(now, 1));
    assert!(!watch.stalled(now + STALL / 2, 1));
    assert!(watch.stalled(now + STALL, 1));
}
