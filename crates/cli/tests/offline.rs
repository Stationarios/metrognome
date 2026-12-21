use std::{
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_metrognome"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn help_and_check_are_offline() {
    let help = cli(&[]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("check"));
    let out = cli(&["check", "4*7/4 + 8*4/4", "--ticks", "29"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success());
    assert!(text.contains("1440000"));
    assert!(text.lines().last().unwrap().contains("672000"));
    let bad = cli(&["check", "4/4+7/8[2+3]"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("第 2 段"));
    assert!(!cli(&["check", "4/4", "--repeat", "0"]).status.success());
}

#[test]
fn wav_export_has_correct_length_clicks_and_no_overwrite() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("test-{id}.wav"));
    let args = ["render", "4*7/4+8*4/4", "--output", path.to_str().unwrap()];
    let result = cli(&args);
    assert!(result.status.success(), "{:?}", result.stderr);
    assert!(
        !cli(&["render", "1/4", "--output", path.to_str().unwrap()])
            .status
            .success()
    );
    let mut wav = hound::WavReader::open(&path).unwrap();
    assert_eq!(
        (
            wav.spec().sample_rate,
            wav.spec().channels,
            wav.spec().bits_per_sample
        ),
        (48000, 1, 16)
    );
    assert_eq!(wav.duration(), 1440000);
    let samples: Vec<_> = wav.samples::<i16>().map(Result::unwrap).collect();
    for (n, block) in samples.chunks(24000).enumerate() {
        let strong = if n < 28 {
            n % 7 == 0
        } else {
            (n - 28) % 4 == 0
        };
        assert_ne!(block[0], 0);
        let peak = block.iter().map(|v| v.abs()).max().unwrap();
        assert_eq!(peak, if strong { 9557 } else { 4750 });
        assert!(block[6000..].iter().all(|&s| s == 0));
    }
    drop(wav);
    std::fs::remove_file(path).unwrap();
}
