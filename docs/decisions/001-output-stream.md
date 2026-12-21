# ADR-001 · Keep one output stream across musical boundaries

**Status** Implemented for sections and loops. See the [offline results](../testing/m0-offline.md). Hardware behavior and training breaks still need validation.

Opening a device at every section boundary can add gaps or weaken the first click. Keeping an idle stream open for the lifetime of the app can interfere with other applications.

## Decision

Keep the stream open for each continuous playback run. While the device remains valid and selected, changes of pattern, session, meter, tempo or loop must not reopen it. Apply any startup silence before musical time zero. Release the stream after a normal stop. Device loss or deliberate switching may require a new stream and explicit user action to resume.

## Consequences

The renderer must handle section changes inside a single buffer. Compare a continuous score with the same music split into sections as described in the [audio design](../design/audio-engine.md). An open stream cannot guarantee that hardware stays awake during silence. The release policy for long rests and pauses remains open.