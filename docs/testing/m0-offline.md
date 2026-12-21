# M0 offline verification

M0.1 passed offline tests. M0.2 compiled and passed CLI, WAV and device enumeration checks. M0.3 handled simulated faults. No playback stream was opened. Hardware compatibility remains unverified. M0.4 has not started.

## Environment and reproduction

Windows x64 26H2 build 26300.10251, Rust and Cargo 1.98.1, MSVC, CPAL 0.18.2. See [Cargo.lock](../../Cargo.lock). The tested release executable was 1,125,888 bytes with SHA-256 `6943D29B0B5FE101F9741CBC2B154FAD51CF615EB61789AC6D3063569A722F4F`.

Run from the project root. These checks do not play audio. Once dependencies are cached, Cargo builds and tests can run offline.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked --workspace --release
cargo run --locked --release -p metrognome-core --example clock_lab
cargo build --locked --release
.\target\release\metrognome.exe devices
```

Debug and Release each passed 27 tests with zero failures. Formatting and Clippy with warnings denied passed.

| Layer | Evidence |
|---|---|
| [Core](../../crates/core/tests/acceptance.rs) | 14 acceptance tests and one internal grid bound test. At 44.1, 48 and 96 kHz, checked 1000 beats per integer BPM from 30 to 300 and simulated 24 hours at 137 BPM. Also covered 110,000 mixed-tempo events, half frames, grouping, buffer boundaries, maximum density, restarts, parsing and overflow. |
| [Output adapter](../../crates/audio/src/tests.rs) | Nine in-memory tests covered six-channel routing, unsigned silence, fades across callbacks, device loss, stalls, wake-up gaps and warnings. Removing 0/10/20/50/100 ms of startup silence produced identical waveforms. Hardware warm-up requirements remain unknown. |
| [CLI](../../crates/cli/tests/offline.rs) | Two process tests and one argument test. A temporary WAV was written, read back and removed. Checked 1,440,000 frames, accents across 60 beats, silent regions and overwrite refusal. |
| Read-only enumeration | Realtek (default), VSX Systemwide and BYOM-Media reported stereo f32 at 48 kHz. FM3 was absent from the list. No driver conclusion follows from this. No input stream was requested and no system audio settings changed. |

## Clock comparison

[clock_lab](../../crates/core/examples/clock_lab.rs) derives reference frames directly from event indices using integer arithmetic. Each cell gives **mismatched positions / maximum frame error** over a simulated day including both endpoints. Both cases use constant tempos.

| Algorithm | 44.1 kHz, 137 BPM, 1/4, 197280 intervals | 48 kHz, 511 BPM, 1/64, 11773440 intervals |
|---|---:|---:|
| Round each interval | 197277 / 25920 | 11773439 / 2949120 |
| Repeated f64 addition | 948 / 1 | 126214 / 1 |
| Absolute index × f64 interval | 0 / 0 | 0 / 0 |
| Fixed point with 32 fractional bits | 0 / 0 | 0 / 0 |
| M0 fractional carry | 0 / 0 | 0 / 0 |

One release run advanced one million events in about 70 ms at 48 kHz alternating 7/8 @137 and 4/4 @113. This measures event iteration only. It excludes waveform generation, scheduling, device I/O and latency. See [ADR-002](../decisions/002-musical-clock.md).

## Open checks

All [H1–H6 hardware checks](../design/audio-engine.md) remain open. Follow the [CLI guide](../../README.md) to verify endpoint and monitor channels before H1 and H2. Only attempt H4 where unexpected speaker output is acceptable. Check cold starts, driver contention, Bluetooth and routing changes separately. The display reports submitted frames and has no measured latency compensation. Failed playback requires a manual restart. No progress is persisted.
