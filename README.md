# Metrognome · First Click

**English** · [简体中文](README.zh-CN.md)

Metrognome is a Windows x64 command-line metronome prototype. Write a sequence of meters, tempos and accents, then check the beat positions, export a WAV or play the sequence. Most CLI messages are currently in Chinese. Running without arguments prints help. The app leaves system volume, mute, default device and global sample rate unchanged.

## Check a rhythm silently

Open PowerShell in the project root. If you haven't built the executable yet, run `cargo build --release --locked`. See the [offline report](docs/testing/m0-offline.md) for the tested toolchain.

```powershell
$metro = '.\target\release\metrognome.exe'
& $metro check '4 * 7/4 + 8 * 4/4' --bpm 120 --ticks 29
& $metro check '4*7/8 @140 [2+2+3] + 8*4/4 @120' --from-bar 5
& $metro devices
```

The first pattern lasts 12 bars or 30 seconds. At the default 48 kHz, event 29 lands on frame 672000, the downbeat of bar 5. The second check starts at bar 5. Listing outputs does not open a playback stream.

Export a mono 16-bit PCM WAV to a new file. The command refuses to overwrite an existing file and does not start playback.

```powershell
& $metro render '4*4/4 + 4*6/4 + 8*7/4' --rate 44100 --output .\practice.wav
```

## Listen manually

**Stop playback before unplugging headphones where speaker output would disturb others.** Metrognome binds to one endpoint for each run. A driver or device can still change routing internally. Hardware behavior is unverified.

When ready to listen, run one command below. Check the displayed output and your monitor routing. **Type play and press Enter** to open the stream. Any other input cancels. During playback, press Enter to stop. Ctrl+C requests the same fade and stop when the terminal delivers it to the app.

```powershell
& $metro play '4*7/4 + 8*4/4' --loop
& $metro play '4*7/8 @140 [2+2+3] + 8*4/4' --repeat 2 --warmup-ms 20
```

- With no ID, the CLI selects the current Windows default output and interrupts playback if notified that the default changed. To keep using an FM3 even when the default changes, append `--device 'FULL ENDPOINT ID'` using the complete `wasapi:` string from `devices`. Neither mode falls back to another device.
- After confirmation, the CLI looks up the endpoint again and checks the sample rate, format and channel count. If verification fails, run `devices` and reselect. The filled and hollow dots alternate between passes, including one-beat loops.
- For more than two channels, specify the monitor channel numbers explicitly, for example `--channels 1,2`. Numbering starts at 1. Verify the hardware routing first.
- If a stream fails, the CLI exits and reports the last submitted bar when available. Check the device again and rerun with, for example, `--from-bar 5` to resume on the downbeat of bar 5. Submitted audio can be ahead of what you hear. There is no automatic reconnection.
- If the first click sounds incomplete, compare `--warmup-ms 0`, 10, 20, 50 and 100. This adds silence only at startup. The default is 0. Cold starts, disconnects and rerouting still need hardware tests.

WASAPI output reports `xruns N/A` because the backend does not count output underruns. The standard build leaves priority elevation disabled. See the [M0.3.1 verification notes](docs/testing/m0-3-1.md) for the optional realtime build and pending hardware checks.

## M0 syntax

Quote the whole pattern. Join sections with `+`. Each section takes the form `bars * numerator/denominator @tempo [groups]`. The bar count defaults to 1. Omitting tempo uses the global `--bpm` (default 120 quarter notes per minute). Without grouping, only the downbeat is accented. Group lengths must be positive integers that sum to the numerator.

Playback and WAV export use the same built-in M13 click. Bar and group starts share one strong hit. All other beats use the weak hit. For example, `7/8[2+2+3]` accents beats 1, 3 and 5.

- `--repeat N` plays N passes in total. Only `play` accepts `--loop` for continuous playback. The starting bar affects only the first pass.
- M0 accepts integer tempos from 1 to 600, meter components from 1 to 64, up to 4096 sections and one million bars per pass. Offline rates range from 8000 to 384000 Hz. Playback uses the device format.
- Desktop UI, training plans, rests and tempo ramps are outside this prototype. See [test coverage](docs/testing/m0-3-1.md) for hardware status.

## Development

[Contributor instructions](AGENTS.md) · [Documentation](docs/README.md) · [Audio design](docs/design/audio-engine.md)

- [core](crates/core/src/lib.rs) parses patterns, schedules beats and renders mono samples without device access.
- [audio](crates/audio/src/lib.rs) manages CPAL endpoints, format conversion and stream lifetime.
- [cli](crates/cli/src/main.rs) handles terminal interaction, timing checks and export.
