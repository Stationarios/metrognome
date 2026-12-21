# Metrognome audio engine

**M0 status** Windows CLI prototype. Offline verification passed. Live playback remains untested. See the [CLI guide](../../README.md) and [M0.3.1 report](../testing/m0-3-1.md) for the current build.

## 1. Listening scenarios and requirements

With headphones connected to an FM3, the computer sends clicks to the chosen Windows playback endpoint. The FM3 handles guitar processing, monitoring and USB playback mixing. With a separate guitar amp, the player can send clicks to the computer speakers.

| Priority | Scenario | Acceptance criteria |
|---|---|---|
| P0 | Built-in speakers, FM3 USB and standard USB interfaces | Select, start and stop output on the intended device. |
| P0 | Browser, system sounds, music players and standalone amp simulators | Both sources remain audible when the driver allows sharing. Starting and closing Metrognome must leave other audio intact. |
| P0 | Lost or unavailable output | Stop advancing, explain the interruption and avoid unintended speaker output. Exclude fault time from any future training timer. |
| P1 | Studio One, Guitar Pro and other clients that may reserve a device | Coexist where possible. Report contention without taking over. Allow a retry once the device is free. |
| P1 | Bluetooth | Check playback, startup latency, reconnection and visual offset separately. |
| P2 | Native ASIO | Collect cases where shared output falls short before committing to another backend. |

Do not request recording access or change the system default, global sample rate, volume or another application's session. If a driver refuses sharing, preserve existing audio and report the failure. A graceful error still leaves a coexistence requirement unmet.

M0 covers output selection, play, stop, loop, bar and beat display, and the acceptance patterns below. Full scripting, training storage, DAW sync, plugins and achievements are outside this milestone.

## 2. Architecture

The Rust CLI uses CPAL 0.18.2 with WASAPI shared output and the default buffer configuration. Tauri, React and TypeScript are candidates for M0.4. Keep device-specific behavior out of the musical clock so another backend can be evaluated independently.

| Component | Responsibilities |
|---|---|
| [CLI](../../crates/cli/src/main.rs) and future UI | Edit stopped scores, send transport commands and display progress. Never trigger beats from UI timers. |
| [Score](../../crates/core/src/score.rs) | Parse meters, tempo changes, repeats and accents without holding device handles. |
| [Output control](../../crates/audio/src/lib.rs) | Enumerate endpoints, prepare voices and formats, own the stream and handle errors outside the data callback. |
| [Clock](../../crates/core/src/clock.rs) and [renderer](../../crates/core/src/render.rs) | Schedule by actual sample rate and buffer length. Keep callback work bounded and free of allocation, blocking locks, file I/O, logging and UI calls. |
| [Output callback](../../crates/audio/src/callback.rs) | Convert mono samples to the device format, route channels, apply startup silence and fade out on stop. Publish progress and errors through atomics. |

Submitted frames can lead audible playback. Measure that offset separately. A device format change requires rebuilding the clock and tones in the new frame domain.

### Continuous playback

Follow [ADR-001](../decisions/001-output-stream.md). Process boundaries within a buffer and keep a single stream across sections and passes. Add optional startup silence before musical time zero only. Default warm-up is 0 ms. Offline rendering starts on frame zero. Normal stops use a 3 ms fade. Interruptions should freeze immediately. Planned short rests should keep the stream open and emit silence, but training rests are not implemented.

### M13 click

Playback and WAV export share the [M13 sample loader](../../crates/core/src/m13.rs). Bar and group starts use the same strong hit. All other beats use the weak hit. The clock keeps separate bar and group markers for display.

The two [embedded samples](../../crates/core/assets) are original synthesized hits from the approved M13 audition. Each contains 6,000 mono signed 16-bit little-endian frames at 48 kHz, with no header or lead-in. Their absolute peak values are 9,557 and 4,750. Preserve their relative levels. At 48 kHz the WAV writer reproduces isolated hits sample for sample. At other rates the control thread resamples both hits once when constructing the renderer.

Each hit lasts 125 ms. At the shortest supported interval (6.25 ms), up to 20 hits overlap before frame rounding. The renderer reserves space using the shortest whole-frame interval, mixes tails across sections and passes, and clamps the final mix to full scale. If a finite score cuts a hit short, fade the final 3 ms within the score duration.

### Routing

Use the endpoint's shared format and convert internal f32 samples on output. Default to one channel on mono or both channels on stereo. For wider outputs, require one or two explicit monitor channels. Fill unused channels with the format's silence value. Do not infer hardware routing from channel count alone.

## 3. Device lifecycle

### Current CLI behavior and limitations

- Both modes open a specific active endpoint. Omit the ID to select the Windows console render default at confirmation time. A change to that default interrupts the run. Explicit ID selection ignores unrelated changes to the system default. Neither mode automatically migrates to another output. See [ADR-003](../decisions/003-endpoint-binding.md).
- The prompt retains a snapshot. After confirmation the control thread registers Windows endpoint notifications, enumerates active outputs again and checks the selected ID, rate, channel count and sample format using a fresh CPAL handle. The stream cannot start if monitoring or verification fails.
- A terminal device error or stalled callback interrupts playback. The initial watchdog allows 3 seconds, then 750 ms between callbacks. Validate these thresholds and timestamp behavior after sleep on real drivers.
- The CLI reports the last submitted bar and beat where available. It exits without auto-reconnecting. Recheck the device and pass `--from-bar` to restart at a downbeat. Only the first pass is shortened.
- A terminal fault observed before the final callback check silences the entire current buffer and suppresses its progress update. Frames already submitted cannot be recalled. Stopping during pre-roll bypasses the hardware drain estimate. Reversed timestamps and prolonged gaps have separate diagnostics.
- WASAPI output underruns are unavailable in CPAL 0.18.2. Priority elevation is an opt-in build feature. The CLI reports the request state without inferring success. A 27-bit wrapping pass token in the atomic progress snapshot distinguishes successive one-beat loops.

### Desktop target

Show the actual destination. Keep device state separate from playback intent. On disconnection, stream invalidation, sleep or deliberate output change, freeze the last reliable musical position and elapsed practice time. Late errors from an old stream must not interrupt a replacement.

Release the old stream on the control thread. Re-enumerate active endpoints, verify identity and format, then rebuild. Do not match by display name alone. If the default changes, pause and show the new destination before resuming. If a fixed endpoint disappears, preserve the selection and offer retry or reselection. A successful reconnect enters ready state and waits for explicit action.

Offer restart from the interrupted bar. Restarting a set or the whole routine and adding a count-in are later options. How repeated time affects logs remains open. Report observable errors without attributing a failure to a specific DAW without evidence.

## 4. Musical time and acceptance patterns

BPM counts quarter notes. In n/d, a bar lasts n × 4/d × 60/BPM seconds. Grouping changes accents only. A frame holds all channels at one instant. Without a count-in, the first downbeat is frame zero.

[ADR-002](../decisions/002-musical-clock.md) specifies nearest-frame rounding with ties going to the later frame. Carry the fractional remainder across sections and loops. A buffer includes its start and excludes its end. An event exactly at the end belongs to the next buffer, once.

| Pattern at 120 BPM | Expected result |
|---|---|
| `4 * 7/4 + 8 * 4/4` | 12 bars, 60 beats. Switch at 14 s and loop at 30 s. At 48 kHz these are frames 672000 and 1440000. |
| `4 * 4/4 + 4 * 6/4 + 8 * 7/4` | 16 bars, 96 beats. Switch at 8 and 20 s and loop at 48 s. At 48 kHz these are frames 384000, 960000 and 2304000. |
| `7/8` | 1.75 s per bar. Group starts for 2+2+3 occur at 0, 0.5 and 1 s. For 3+2+2 they occur at 0, 0.75 and 1.25 s. |

A finite run must end without a phantom next downbeat. Compare each event with an independent exact reference within half a frame. Check for missing, doubled or misplaced accents. Verify impulses and rendered clicks, including leading silence, clipped tails and peaks. Cover 44.1, 48 and 96 kHz, 137 BPM, variable buffer lengths, exact boundaries and long loops. Offline checks cannot measure device clock drift, latency or driver stability.

## 5. Hardware acceptance

Only the user performs audible tests. For H4, first ensure that accidental speaker playback is acceptable. An application that never requests a switch can still experience system or hardware rerouting.

| ID | Procedure | Observe |
|---|---|---|
| H1 | Run both reference songs on built-in speakers, FM3 headphones and a second USB interface. Play guitar through the FM3 at the same time. | Destination, first click, accents, loops, gaps and unchanged guitar monitoring. |
| H2 | Start the browser or player before the metronome and repeat in reverse order. Include a system sound. | Both sources remain audible without volume or route changes. |
| H3 | Try both startup orders with a standalone amp simulator. | Record driver mode, monitoring continuity and reproducible conflicts. |
| H4 | Switch defaults during confirmation and playback, both with and without an explicit ID. Try loss, replug, sleep/wake and format changes separately. | Implicit selection stops on a default change. An unrelated default change leaves explicit selection alone. Loss of the selected endpoint stops either mode. Verify no speaker leakage or automatic restart. |
| H5 | Let Studio One or Guitar Pro occupy and release the device. | No takeover or crash. Retry after release. |
| H6 | Play through Bluetooth, disconnect and reconnect. | Distinguish startup latency from beat jitter. Verify routing. |

Record build ID, Windows version, device and driver versions, interface mode, sample rate, buffer information if available, other apps, startup order, expected and actual results, and reproduction count. Mark unknown or untested fields explicitly. Keep diagnostics local and export manually. For quantitative jitter, describe a loopback recording or external measurement method.

## 6. Verification plan

Check the [baseline](../testing/m0-offline.md) and [current results](../testing/m0-3-1.md) before repeating experiments. Prioritize H1 and H2, then controlled H4, followed by H3, H5 and H6. Live editing is deferred. Prearranged meter and tempo changes must remain continuous.

| Experiment | Comparison |
|---|---|
| Startup and stop | Repeat cold and warm starts with 0, 10, 20, 50 and 100 ms of silence. Compare first and later identical accents for onset, peak and response delay. Check fades and overlapping sounds for pops and clipping. |
| Continuous sections | Compare an uninterrupted score with an equivalent split into sections. Check the first attack after silence once rests are implemented. |
| Clock | Compare exact fractions, fixed point and absolute floating-point positions. Include overflow, half frames and long runs at 44.1 kHz and 137 BPM. |
| Mixed tempos | At 48 kHz, `4*4/4 @120 + 4*7/4 @140` switches at frame 384000 and loops at 960000. Check fractional beat positions inside the 140 BPM section. |
| Device failures | Check ID stability, replug behavior, endpoint notifications and the progress watchdog. Record missed signals, false alarms, rerouting and wake-up stalls. |
| Buffers and display | Compare CPU, latency and dropouts at available sizes. Test slow display polling and single-beat loops where successive positions look identical. |

## 7. References

- [Microsoft WASAPI](https://learn.microsoft.com/en-us/windows/desktop/CoreAudio/wasapi) and [CPAL](https://github.com/RustAudio/cpal) for shared output and backend capabilities.
- [Fractal USB troubleshooting](https://support.fractalaudio.com/en-US/usb-troubleshooting-and-testing-293683) for playback routing.
- [TaktDock clock](https://github.com/kalaylienes/taktdock/blob/HEAD/src-tauri/src/audio/clock.rs), [Yames engine](https://github.com/turutupa/yames/blob/HEAD/src-tauri/src/engine.rs) and [SH4DOWNOME audio engine](https://github.com/SH4DOWSIX/SH4DOWNOME/blob/HEAD/src/audioengine.cpp) for design comparisons. These links track moving revisions. Verify versions and licenses before reusing source. Performance claims have not been independently reproduced.