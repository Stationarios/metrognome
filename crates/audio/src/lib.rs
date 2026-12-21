//! CPAL output adapter. Only Output::start opens a stream. No input or mixer API.
mod callback;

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

pub struct Output {
    device: Device,
    id: DeviceId,
    config: SupportedStreamConfig,
    routing: Routing,
}

impl Output {
    /// No fallback for an explicit endpoint. Keep the default handle intact
    /// so WASAPI's default-device monitor can invalidate a running stream.
    pub fn select(key: Option<&str>, channels: &[u16]) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = match key {
            None => host
                .default_output_device()
                .ok_or("没有可用的系统默认输出")?,
            Some(key) => host
                .output_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.id().is_ok_and(|i| i.to_string() == key))
                .ok_or("未找到指定输出。请用 devices 核对完整 ID，不会切换到默认设备")?,
        };
        let id = device.id().map_err(|e| format!("无法识别输出：{e}"))?;
        let config = device
            .default_output_config()
            .map_err(|e| format!("无法查询 {device}：{e}"))?;
        let routing = Routing::new(config.channels(), channels)?;
        Ok(Self {
            device,
            id,
            config,
            routing,
        })
    }

    pub fn description(&self) -> String {
        format!(
            "{} · {} · 输出 {:?}\n{}",
            self.device,
            format_config(&self.config),
            self.routing.channels,
            self.id
        )
    }

    fn validate(&self) -> Result<(), String> {
        if !self.device.id().is_ok_and(|id| id == self.id) {
            return Err("输出设备已改变，请重新选择".into());
        }
        Ok(())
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
        self.validate()?;
        let active = self
            .device
            .default_output_config()
            .map_err(|e| format!("重新查询输出失败：{e}"))?;
        if active.channels() != self.config.channels()
            || active.sample_rate() != self.config.sample_rate()
            || active.sample_format() != self.config.sample_format()
        {
            return Err("设备格式已改变，请重新确认监听路由".into());
        }
        let clock = Clock::starting_at(score, self.config.sample_rate(), repeat, from_bar)?;
        let state = Arc::new(Shared::default());
        let callback = Callback::new(
            Renderer::new(clock, Sound::Click),
            self.routing.clone(),
            warmup_ms,
            state.clone(),
        );
        let stream = match self.config.sample_format() {
            SampleFormat::F32 => self.build::<f32>(callback),
            SampleFormat::I16 => self.build::<i16>(callback),
            SampleFormat::U16 => self.build::<u16>(callback),
            SampleFormat::I32 => self.build::<i32>(callback),
            SampleFormat::I24 => self.build::<cpal::I24>(callback),
            SampleFormat::F64 => self.build::<f64>(callback),
            other => return Err(format!("尚未支持设备格式 {other}")),
        }
        .map_err(|e| format!("无法打开 {}。请检查连接、格式与设备占用：{e}", self.device))?;
        self.validate()?;
        state.check()?;
        stream.play().map_err(|e| format!("启动失败：{e}"))?;
        Ok(Playback {
            stream,
            state,
            watch: Watch::new(Instant::now()),
            drain: None,
        })
    }

    fn build<T: SizedSample + FromSample<f32>>(
        &self,
        mut cb: Callback,
    ) -> Result<Stream, cpal::Error> {
        let errors = cb.state.clone();
        self.device.build_output_stream(
            self.config.into(),
            move |out: &mut [T], info| cb.write(out, info.timestamp()),
            move |err| errors.on_error(err.kind()),
            None,
        )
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
    state: Arc<Shared>,
    watch: Watch,
    drain: Option<Instant>,
}

impl Playback {
    pub fn stop(&self) {
        self.state.stop.store(true, Release);
    }

    /// Latest submitted (not necessarily audible) bar, beat and tempo.
    pub fn progress(&self) -> Option<(u32, u32, u32)> {
        let p = self.state.tick.load(Acquire);
        (p != 0).then_some((
            (p >> 32) as u32,
            ((p >> 16) & 65535) as u32,
            (p & 65535) as u32,
        ))
    }

    pub fn diagnostics(&self) -> String {
        format!(
            "period {:?} frames · callbacks {} · xruns {} · realtime denied {}",
            self.stream.buffer_size().ok(),
            self.state.heartbeat.load(Relaxed),
            self.state.xruns.load(Relaxed),
            self.state.realtime_denied.load(Relaxed)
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
