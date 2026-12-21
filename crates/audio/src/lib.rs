//! CPAL output adapter. Only Output::start opens a stream. No input or mixer API.
mod callback;
#[cfg(windows)]
mod monitor;

use callback::{Callback, Routing, Shared};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, DeviceId, FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfig,
};
use metrognome_core::{Clock, Renderer, Repeat, Score, Sound};
use std::sync::Arc;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::time::{Duration, Instant};

const STALL: Duration = Duration::from_millis(750);

/// Read-only listing. Unavailable devices are reported individually.
pub fn devices() -> Result<Vec<String>, String> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| d.id().ok());
    let outputs = host
        .output_devices()
        .map_err(|e| format!("无法枚举播放设备：{e}"))?;
    Ok(outputs
        .map(|d| {
            let id = d.id().ok();
            let mark = if default.is_some() && id == default {
                "默认"
            } else {
                "    "
            };
            let key = id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "无法读取 ID".into());
            let config = d
                .default_output_config()
                .map(|f| format_config(&f))
                .unwrap_or_else(|e| format!("格式不可用：{e}"));
            format!("[{mark}] {d} · {config}\n       {key}")
        })
        .collect())
}

fn format_config(f: &SupportedStreamConfig) -> String {
    format!(
        "{} Hz · {} ch · {}",
        f.sample_rate(),
        f.channels(),
        f.sample_format()
    )
}

/// The confirmation prompt holds a snapshot, never CPAL's cached audio client.
pub struct Output {
    name: String,
    endpoint: Endpoint,
    config: SupportedStreamConfig,
    routing: Routing,
}

#[derive(Clone)]
struct Endpoint {
    id: DeviceId,
    selected_by_default: bool,
}

fn default_id(host: &cpal::Host) -> Option<DeviceId> {
    host.default_output_device().and_then(|d| d.id().ok())
}

impl Endpoint {
    fn check_default(&self, current: Option<&DeviceId>) -> Result<(), String> {
        if self.selected_by_default && current != Some(&self.id) {
            return Err("系统默认输出已改变或不可用，请重新确认播放设备".into());
        }
        Ok(())
    }

    // Enumeration yields Specific handles on WASAPI. Never pass a virtual
    // default handle to the stream builder, even for an implicit selection.
    fn resolve(&self, host: &cpal::Host) -> Result<Device, String> {
        if self.selected_by_default {
            self.check_default(default_id(host).as_ref())?;
        }
        host.output_devices()
            .map_err(|e| format!("无法枚举播放设备：{e}"))?
            .find(|d| d.id().is_ok_and(|id| id == self.id))
            .ok_or_else(|| "所选输出不可用。请用 devices 核对完整 ID，不会切换到其他设备".into())
    }
}

fn check_format(
    expected: SupportedStreamConfig,
    active: SupportedStreamConfig,
) -> Result<(), String> {
    if active.channels() != expected.channels()
        || active.sample_rate() != expected.sample_rate()
        || active.sample_format() != expected.sample_format()
    {
        return Err("设备格式已改变，请重新确认监听路由".into());
    }
    Ok(())
}

impl Output {
    pub fn select(key: Option<&str>, channels: &[u16]) -> Result<Self, String> {
        let host = cpal::default_host();
        let id = match key {
            Some(value) => value
                .parse::<DeviceId>()
                .map_err(|_| "无效的设备 ID，请复制 devices 列出的完整 ID")?,
            None => default_id(&host).ok_or("没有可用的系统默认输出")?,
        };
        let endpoint = Endpoint {
            id,
            selected_by_default: key.is_none(),
        };
        let device = endpoint.resolve(&host)?;
        let config = device
            .default_output_config()
            .map_err(|e| format!("无法查询 {device}：{e}"))?;
        let routing = Routing::new(config.channels(), channels)?;
        Ok(Self {
            name: device.to_string(),
            endpoint,
            config,
            routing,
        })
    }

    pub fn description(&self) -> String {
        format!(
            "{} · {} · 输出 {:?} · {}\n{}",
            self.name,
            format_config(&self.config),
            self.routing.channels,
            if self.endpoint.selected_by_default {
                "默认端点已选定，切换时中断"
            } else {
                "固定端点"
            },
            self.endpoint.id
        )
    }

    pub fn start(
        self,
        score: &Score,
        repeat: Repeat,
        from_bar: u32,
        warmup_ms: u32,
    ) -> Result<Playback, String> {
        if warmup_ms > 1000 {
            return Err("预热不能超过 1000 ms".into());
        }
        let clock = Clock::starting_at(score, self.config.sample_rate(), repeat, from_bar)?;
        let state = Arc::new(Shared::default());
        let host = cpal::default_host();
        // CPAL 0.18.2 initializes COM on this thread during default lookup.
        // Subscribe before taking the final snapshot, so a change during
        // enumeration or stream construction also invalidates this run.
        #[cfg(windows)]
        let monitor = {
            let current = default_id(&host);
            self.endpoint.check_default(current.as_ref())?;
            monitor::subscribe(&self.endpoint, &state)?
        };
        let device = self.endpoint.resolve(&host)?;
        let active = device
            .default_output_config()
            .map_err(|e| format!("重新查询输出失败：{e}"))?;
        check_format(self.config, active)?;
        state.check()?;
        let callback = Callback::new(
            Renderer::new(clock, Sound::Click),
            self.routing.clone(),
            warmup_ms,
            state.clone(),
        );
        let stream = match self.config.sample_format() {
            SampleFormat::F32 => self.build::<f32>(&device, callback),
            SampleFormat::I16 => self.build::<i16>(&device, callback),
            SampleFormat::U16 => self.build::<u16>(&device, callback),
            SampleFormat::I32 => self.build::<i32>(&device, callback),
            SampleFormat::I24 => self.build::<cpal::I24>(&device, callback),
            SampleFormat::F64 => self.build::<f64>(&device, callback),
            other => return Err(format!("尚未支持设备格式 {other}")),
        }
        .map_err(|e| format!("无法打开 {}。请检查连接、格式与设备占用：{e}", self.name))?;
        if self.endpoint.selected_by_default {
            self.endpoint.check_default(default_id(&host).as_ref())?;
        }
        state.check()?;
        stream.play().map_err(|e| format!("启动失败：{e}"))?;
        Ok(Playback {
            stream,
            #[cfg(windows)]
            _monitor: monitor,
            state,
            watch: Watch::new(Instant::now()),
            drain: None,
        })
    }

    fn build<T: SizedSample + FromSample<f32>>(
        &self,
        device: &Device,
        mut cb: Callback,
    ) -> Result<Stream, cpal::Error> {
        let errors = cb.state.clone();
        device.build_output_stream(
            self.config.into(),
            move |out: &mut [T], info| cb.write(out, info.timestamp()),
            move |err| errors.on_error(err.kind()),
            None,
        )
    }
}

/// Coherent snapshot of the last submitted beat. The loop token wraps after
/// 2^27 passes and is for redraw detection, not a lifetime counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub bar: u32,
    pub beat: u32,
    pub bpm: u32,
    pub loop_token: u32,
}

impl Progress {
    // M0 limits: 20 bits for bar, 7 for beat, 10 for tempo.
    fn pack(t: metrognome_core::Tick) -> u64 {
        (t.pass << 37) | (u64::from(t.bar) << 17) | (u64::from(t.beat) << 10) | u64::from(t.bpm)
    }

    fn unpack(bits: u64) -> Option<Self> {
        (bits != 0).then_some(Self {
            bar: ((bits >> 17) & 0xfffff) as u32,
            beat: ((bits >> 10) & 0x7f) as u32,
            bpm: (bits & 0x3ff) as u32,
            loop_token: (bits >> 37) as u32,
        })
    }
}

struct Watch {
    heartbeat: u64,
    since: Instant,
}

impl Watch {
    fn new(now: Instant) -> Self {
        Self {
            heartbeat: 0,
            since: now,
        }
    }

    fn stalled(&mut self, now: Instant, heartbeat: u64) -> bool {
        if heartbeat != self.heartbeat {
            self.heartbeat = heartbeat;
            self.since = now;
        }
        let limit = if heartbeat == 0 {
            Duration::from_secs(3)
        } else {
            STALL
        };
        now.duration_since(self.since) >= limit
    }
}

/// One handle per stream. Drop releases the device. A fault is terminal:
/// re-enumeration and a new user action are required to start again.
pub struct Playback {
    stream: Stream,
    #[cfg(windows)]
    _monitor: wasapi::DeviceEventRegistration,
    state: Arc<Shared>,
    watch: Watch,
    drain: Option<Instant>,
}

impl Playback {
    pub fn stop(&self) {
        self.state.stop.store(true, Release);
    }

    /// Latest submitted (not necessarily audible) bar, beat and tempo.
    pub fn progress(&self) -> Option<Progress> {
        Progress::unpack(self.state.tick.load(Acquire))
    }

    pub fn diagnostics(&self) -> String {
        let period = self
            .stream
            .buffer_size()
            .map(|n| n.to_string())
            .unwrap_or_else(|_| "N/A".into());
        format!(
            "period {period} frames · callbacks {} · {}",
            self.state.heartbeat.load(Relaxed),
            self.state.diagnostics()
        )
    }

    /// Poll from the control thread. Allow the final submitted audio to drain.
    pub fn finished(&mut self) -> Result<bool, String> {
        self.state.check()?;
        let now = Instant::now();
        let ms = self.state.drain_ms.load(Acquire);
        if ms > 0 {
            let until = self
                .drain
                .get_or_insert_with(|| now + Duration::from_millis(ms));
            return Ok(now >= *until);
        }
        if self.watch.stalled(now, self.state.heartbeat.load(Relaxed)) {
            self.state.stall();
            self.state.check()?;
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests;
