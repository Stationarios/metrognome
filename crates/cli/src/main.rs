use clap::{Args, CommandFactory, Parser, Subcommand};
use metrognome_audio::{Output, devices};
use metrognome_core::{Clock, Renderer, Repeat, Score, Sound};
use std::{
    fs::File,
    io::{self, BufWriter, IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
    sync::mpsc,
    thread,
    time::Duration,
};

#[derive(Parser)]
#[command(
    name = "metrognome",
    version,
    about = "NEFS 节拍器 · M0  /  仅 play 会请求播放",
    after_help = "例：metrognome check \"4 * 7/4 + 8 * 4/4\" --bpm 120\n    metrognome check \"4*7/8 @140 [2+2+3] + 8*4/4 @120\" --ticks 12"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// 列出播放设备、默认格式和端点 ID，不创建音频流
    Devices,
    /// 离线核对节拍、时长及理论帧号
    Check {
        #[command(flatten)]
        music: Music,
        #[arg(long, default_value_t = 48_000)]
        rate: u32,
        /// 打印前 N 个事件
        #[arg(long, default_value_t = 0)]
        ticks: usize,
    },
    /// 离线导出单声道 16-bit PCM WAV，不覆盖已有文件
    Render {
        #[command(flatten)]
        music: Music,
        #[arg(long, default_value_t = 48_000)]
        rate: u32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// 在终端确认后播放，按回车停止
    Play {
        #[command(flatten)]
        music: Music,
        /// 省略时使用系统默认输出。指定 devices 显示的完整 ID 即锁定设备
        #[arg(long)]
        device: Option<String>,
        /// 输出声道，从 1 开始，例如 1,2。多声道设备必须指定
        #[arg(long, value_delimiter = ',')]
        channels: Vec<u16>,
        /// 无限循环
        #[arg(long = "loop", conflicts_with = "repeat")]
        continuous: bool,
        /// 音乐零点前的静音长度 (0–1000 ms)
        #[arg(long,default_value_t=0,value_parser=clap::value_parser!(u32).range(0..=1000))]
        warmup_ms: u32,
    },
}

#[derive(Args)]
struct Music {
    /// 例："4*7/4 + 8*4/4" 或 "7/8 @140 [2+2+3]"
    pattern: String,
    /// 全局四分音符速度，@ 仅覆盖所在段
    #[arg(long, default_value_t = 120)]
    bpm: u32,
    /// 第一轮从指定小节的第一拍开始，后续轮次从头开始
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u32).range(1..))]
    from_bar: u32,
    /// 播放轮数，含从指定小节开始的第一轮
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u32).range(1..))]
    repeat: u32,
}

impl Music {
    fn score(&self) -> Result<Score, String> {
        let score = Score::parse(&self.pattern, self.bpm)?;
        if self.from_bar > score.bars() {
            return Err(format!("起始小节不能超过 {}", score.bars()));
        }
        Ok(score)
    }
    fn offline(&self, rate: u32) -> Result<Clock, String> {
        let score = self.score()?;
        let clock = Clock::starting_at(&score, rate, Repeat::Times(self.repeat), self.from_bar)?;
        let frames = clock.total_frames().expect("finite offline timeline");
        println!(
            "全曲 {} 段 · {} 小节 · {} 拍位 · {} 轮 · 首轮从第 {} 小节开始",
            score.sections().len(),
            score.bars(),
            score.beats(),
            self.repeat,
            self.from_bar
        );
        println!(
            "共 {frames} 帧 @ {rate} Hz · {:.6} 秒",
            frames as f64 / rate as f64
        );
        Ok(clock)
    }
}

fn export(clock: Clock, path: PathBuf) -> Result<(), String> {
    let frames = clock.total_frames().expect("finite export");
    if frames > (u64::from(u32::MAX) - 44) / 2 {
        return Err("超过 PCM WAV 4 GiB 上限，请减少小节、轮次或采样率".into());
    }
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: clock.rate(),
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let file = File::create_new(&path).map_err(|e| format!("无法新建 {}：{e}", path.display()))?;
    let mut wav = hound::WavWriter::new(BufWriter::new(file), spec).map_err(|e| e.to_string())?;
    let mut renderer = Renderer::new(clock, Sound::Click);
    let mut block = [0.0; 4096];
    while !renderer.finished() {
        let n = renderer.render(&mut block);
        for &s in &block[..n] {
            wav.write_sample((s.clamp(-1.0, 1.0) * 32767.0).round() as i16)
                .map_err(|e| e.to_string())?;
        }
    }
    wav.finalize().map_err(|e| e.to_string())?;
    println!("已导出 {}", path.display());
    Ok(())
}

fn play(
    music: Music,
    device: Option<String>,
    channels: Vec<u16>,
    continuous: bool,
    warmup: u32,
) -> Result<(), String> {
    let score = music.score()?;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("播放需要交互式终端。离线检查请用 check 或 render".into());
    }
    let output = Output::select(device.as_deref(), &channels)?;
    println!(
        "{}\n全曲 {} 小节 · 从第 {} 小节开始 · 预热 {warmup} ms",
        output.description(),
        score.bars(),
        music.from_bar
    );
    println!("确认监听设备后，输入 play 并回车开始。其他输入取消。播放中回车停止。");
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if line.trim() != "play" {
        println!("已取消");
        return Ok(());
    }
    let repeat = if continuous {
        Repeat::Forever
    } else {
        Repeat::Times(music.repeat)
    };
    let mut handle = output.start(&score, repeat, music.from_bar, warmup)?;
    // The CLI runs a single playback per process. Both controls request
    // the same fade and drain on the control thread, never in the handler.
    let (tx, rx) = mpsc::sync_channel(1);
    let interrupt = tx.clone();
    if let Err(err) = ctrlc::set_handler(move || {
        let _ = interrupt.try_send(());
    }) {
        eprintln!("无法接管 Ctrl+C，请用回车正常停止：{err}");
    }
    thread::spawn(move || {
        let _ = io::stdin().read_line(&mut String::new());
        let _ = tx.try_send(());
    });
    let mut last = None;
    let result = loop {
        if rx.try_recv().is_ok() {
            handle.stop();
        }
        match handle.finished() {
            Ok(true) => break Ok(()),
            Err(e) => break Err(e),
            Ok(false) => {}
        }
        let current = handle.progress();
        if current != last
            && let Some(metrognome_audio::Progress {
                bar,
                beat,
                bpm,
                loop_token,
            }) = current
        {
            print!(
                "\r{} 小节 {bar:>7}/{}  ·  拍 {beat:>2}  ·  {bpm:>3} BPM    ",
                if loop_token % 2 == 1 { "●" } else { "○" },
                score.bars()
            );
            io::stdout().flush().map_err(|e| e.to_string())?;
            last = current;
        }
        thread::sleep(Duration::from_millis(16));
    };
    println!("\n{}", handle.diagnostics());
    if result.is_err()
        && let Some(metrognome_audio::Progress { bar, beat, .. }) = handle.progress()
    {
        eprintln!(
            "最后提交到第 {bar} 小节第 {beat} 拍。请确认设备后用 --from-bar {bar} 从该小节重练。"
        );
    }
    result
}

fn run() -> Result<(), String> {
    match Cli::parse().command {
        None => Cli::command().print_help().map_err(|e| e.to_string())?,
        Some(Command::Devices) => {
            let devices = devices()?;
            if devices.is_empty() {
                return Err("没有可用的播放设备".into());
            }
            for name in devices {
                println!("{name}");
            }
        }
        Some(Command::Check { music, rate, ticks }) => {
            let clock = music.offline(rate)?;
            for t in clock.take(ticks) {
                println!(
                    "{:>12}  轮 {}  段 {}  小节 {}  拍 {}  @{}  {:?}",
                    t.frame, t.pass, t.section, t.bar, t.beat, t.bpm, t.accent
                );
            }
        }
        Some(Command::Render {
            music,
            rate,
            output,
        }) => export(music.offline(rate)?, output)?,
        Some(Command::Play {
            music,
            device,
            channels,
            continuous,
            warmup_ms,
        }) => play(music, device, channels, continuous, warmup_ms)?,
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Metrognome · {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_arguments_parse_without_starting_a_stream() {
        Cli::command().debug_assert();
        assert!(
            Cli::try_parse_from(["metrognome", "play", "4/4", "--loop", "--channels", "1,2"])
                .is_ok()
        );
        assert!(
            Cli::try_parse_from(["metrognome", "play", "4/4", "--loop", "--repeat", "2"]).is_err()
        );
    }
}
