use crate::{Progress, STALL};
use cpal::{ErrorKind, FromSample, OutputStreamTimestamp, Sample, StreamInstant};
use metrognome_core::Renderer;
use std::sync::{
    Arc,
    atomic::{
        AtomicBool, AtomicU8, AtomicU64,
        Ordering::{Acquire, Relaxed, Release},
    },
};

#[derive(Clone)]
pub(crate) struct Routing {
    width: usize,
    pub channels: Vec<u16>,
}

impl Routing {
    pub fn new(width: u16, channels: &[u16]) -> Result<Self, String> {
        let channels = match (width, channels) {
            (0, _) => return Err("设备未提供声道".into()),
            (1, []) => vec![1],
            (2, []) => vec![1, 2],
            (_, []) => {
                return Err(format!(
                    "设备有 {width} 路输出，请确认监听路由后指定 --channels，例如 --channels 1,2"
                ));
            }
            (_, v)
                if v.len() > 2
                    || v.iter().any(|&c| c == 0 || c > width)
                    || (v.len() == 2 && v[0] == v[1]) =>
            {
                return Err(format!("请选择一个或两个不同声道，范围 1–{width}"));
            }
            (_, v) => v.to_vec(),
        };
        Ok(Self {
            width: usize::from(width),
            channels,
        })
    }
}

#[derive(Default)]
pub(crate) struct Shared {
    pub stop: AtomicBool,
    pub tick: AtomicU64,
    pub heartbeat: AtomicU64,
    pub drain_ms: AtomicU64,
    pub xruns: AtomicU64,
    pub realtime_denied: AtomicBool,
    fault: AtomicU8,
}

const DEVICE: u8 = 1;
const BUSY: u8 = 2;
const STALLED: u8 = 3;
const OTHER: u8 = 4;
const CLOCK_REVERSED: u8 = 5;
impl Shared {
    pub fn on_error(&self, kind: ErrorKind) {
        let fault = match kind {
            ErrorKind::Xrun => {
                self.xruns.fetch_add(1, Relaxed);
                return;
            }
            ErrorKind::RealtimeDenied => {
                self.realtime_denied.store(true, Relaxed);
                return;
            }
            ErrorKind::DeviceNotAvailable
            | ErrorKind::DeviceChanged
            | ErrorKind::StreamInvalidated => DEVICE,
            ErrorKind::DeviceBusy => BUSY,
            _ => OTHER,
        };
        self.fail(fault);
    }
    // Control thread only. WASAPI output in CPAL 0.18.2 does not emit Xrun.
    pub fn diagnostics(&self) -> String {
        let realtime = if self.realtime_denied.load(Relaxed) {
            "denied"
        } else if cfg!(feature = "realtime") {
            "requested (unverified)"
        } else {
            "disabled"
        };
        let xruns = if cfg!(windows) {
            "N/A (WASAPI output)".to_string()
        } else {
            self.xruns.load(Relaxed).to_string()
        };
        format!("xruns {xruns} · realtime {realtime}")
    }

    pub fn stall(&self) {
        self.fail(STALLED);
    }
    fn fail(&self, fault: u8) {
        let _ = self.fault.compare_exchange(0, fault, Release, Relaxed);
    }
    pub fn check(&self) -> Result<(), String> {
        let reason = match self.fault.load(Acquire) {
            0 => return Ok(()),
            DEVICE => "设备已改变或音频流失效",
            BUSY => "输出设备被占用",
            STALLED => "音频回调停止推进",
            CLOCK_REVERSED => "音频设备回调时间戳倒退",
            _ => "音频流异常",
        };
        Err(format!("{reason}。已中断，请检查设备后重新播放"))
    }
}

pub(crate) struct Callback {
    renderer: Renderer,
    routing: Routing,
    pub state: Arc<Shared>,
    last: Option<StreamInstant>,
    warmup: usize,
    fade: Option<usize>,
    #[cfg(test)]
    pub after_block: Option<fn(&Shared)>,
}

impl Callback {
    pub fn new(renderer: Renderer, routing: Routing, warmup_ms: u32, state: Arc<Shared>) -> Self {
        let warmup = (renderer.rate() * warmup_ms + 500) / 1000;
        Self {
            renderer,
            routing,
            state,
            last: None,
            warmup: warmup as usize,
            fade: None,
            #[cfg(test)]
            after_block: None,
        }
    }

    pub fn write<T: Sample + FromSample<f32>>(
        &mut self,
        output: &mut [T],
        ts: OutputStreamTimestamp,
    ) {
        output.fill(T::EQUILIBRIUM);
        if self.state.drain_ms.load(Relaxed) != 0
            || self.state.fault.load(Acquire) != 0
            || output.is_empty()
        {
            return;
        }
        if let Some(last) = self.last {
            match ts.callback.checked_duration_since(last) {
                None => {
                    self.state.fail(CLOCK_REVERSED);
                    return;
                }
                Some(gap) if gap >= STALL => {
                    self.state.stall();
                    return;
                }
                _ => {}
            }
        }
        self.last = Some(ts.callback);
        let width = self.routing.width;
        let frames = output.len() / width;
        if frames == 0 || !output.len().is_multiple_of(width) {
            self.state.fail(OTHER);
            return;
        }
        self.state.heartbeat.fetch_add(1, Relaxed);
        let rate = self.renderer.rate();
        let fade_len = (rate * 3 / 1000) as usize;
        if self.state.stop.load(Acquire) && self.fade.is_none() {
            if self.renderer.position() == 0 {
                // No audible data was queued. One is the minimum nonzero
                // completion signal, independent of the device latency.
                self.state.drain_ms.store(1, Release);
                return;
            }
            self.renderer.release();
            self.fade = Some(fade_len);
        }
        let skip = self.warmup.min(frames);
        self.warmup -= skip;
        let mut mono = [0.0f32; 512];
        for block in output[skip * width..].chunks_mut(mono.len() * width) {
            if self.state.fault.load(Acquire) != 0 {
                break;
            }
            let n = (block.len() / width).min(self.fade.unwrap_or(usize::MAX));
            if n == 0 {
                break;
            }
            self.renderer.render(&mut mono[..n]);
            for (frame, &sample) in block.chunks_exact_mut(width).zip(&mono[..n]) {
                let gain = if let Some(left) = self.fade.as_mut() {
                    *left -= 1;
                    *left as f32 / fade_len as f32
                } else {
                    1.0
                };
                let value = T::from_sample(sample * gain);
                for &channel in &self.routing.channels {
                    frame[usize::from(channel) - 1] = value;
                }
            }
            #[cfg(test)]
            if let Some(hook) = self.after_block {
                hook(&self.state);
            }
        }
        // A concurrent endpoint notification can arrive during any block,
        // including the last. Never publish progress for discarded data.
        if self.state.fault.load(Acquire) != 0 {
            output.fill(T::EQUILIBRIUM);
            return;
        }
        if let Some(t) = self.renderer.last_tick() {
            self.state.tick.store(Progress::pack(t), Release);
        }
        if self.fade == Some(0) || self.renderer.finished() {
            let queued = ts
                .playback
                .duration_since(ts.callback)
                .as_millis()
                .min(2000) as u64;
            let period = (frames as u64 * 1000).div_ceil(u64::from(rate));
            self.state.drain_ms.store(queued + period + 10, Release);
        }
    }
}
