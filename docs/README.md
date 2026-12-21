# Engineering documentation

Start with the [CLI guide](../README.md) and [project instructions](../AGENTS.md). M0 has passed offline checks. Live playback still needs hardware validation.

| Question | Reference |
|---|---|
| What should the engine do? | [Audio architecture and hardware acceptance tests](design/audio-engine.md) |
| What has been measured? | [M0.3.1 verification](testing/m0-3-1.md) · [M0 baseline](testing/m0-offline.md) |
| Why keep a stream open across sections? | [ADR-001 · Output stream lifetime](decisions/001-output-stream.md) |
| How is the output device pinned? | [ADR-003 · Endpoint binding](decisions/003-endpoint-binding.md) |
| How do tempo changes preserve fractional frames? | [ADR-002 · Musical clock](decisions/002-musical-clock.md) |

Update the design in place when behavior changes. Record consequential trade-offs in numbered decisions and link any superseding decision. Keep reproducible results and their limitations in testing reports.