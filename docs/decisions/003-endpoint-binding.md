# ADR-003 · Bind each playback run to a specific Windows endpoint

**Status** Implemented in M0.3.1. [Verification](../testing/m0-3-1.md) covers offline behavior. Hardware routing remains open.

## Risk

CPAL 0.18.2 can activate the virtual Windows default output. Windows supports [automatic stream routing](https://learn.microsoft.com/en-us/windows/win32/coreaudio/automatic-stream-routing) on this path. An error notification cannot retract audio already handed to the system. Reusing the handle from a confirmation prompt can also reuse a cached audio client.

## Decision

Use the system console render default to choose an ID only. Resolve that ID through active output enumeration, just as for an explicit device. The confirmation prompt retains a name, endpoint ID, format and channel selection. It releases the device handle.

On confirmation, subscribe to Windows endpoint changes, enumerate again and open only a specific handle matching the confirmed ID. Reject a change of sample rate, sample format or channel count. For implicit selection, recheck the default before playback and interrupt on a console render default change. An explicitly pinned output ignores unrelated default changes. Loss of the selected endpoint interrupts both modes. Fail closed on monitoring or verification errors. Never fall back or restart automatically.

The [monitor](../../crates/audio/src/monitor.rs) uses the Windows-only wasapi crate for notifications. CPAL still manages audio streams. The control thread performs a CPAL default lookup to initialize COM on that thread before subscription. Recheck this assumption on CPAL upgrades. The notification registration lives with its stream. Callbacks signal that run's shared state only.

## Limits

A fault observed by the final callback check silences the entire current buffer. Already submitted buffers, notification timing, and routing changes inside a driver, virtual mixer or headset jack are outside this guarantee. Validate H4 under controlled conditions. See the [hardware matrix](../design/audio-engine.md).
