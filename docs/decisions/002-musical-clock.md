# ADR-002 · Carry fractional frames between beats

**Status** Implemented in M0 and verified offline.

Every event must land on the nearest frame to its absolute musical time. Exact ties go to the later frame. Tempo, meter and loop changes must preserve fractional time. The audio callback must not grow dynamic storage.

## Decision

On the control thread, the [clock](../../crates/core/src/clock.rs) computes the least common multiple G of all section values of BPM × meter denominator. At sample rate R, a beat lasts 240R / (BPM × denominator) frames. Split that interval into whole frames and a remainder measured in units of 1/G frame.

Start the first click at frame zero with a carry of floor(G/2). Each step adds its whole frames and remainder. When the carry reaches G, subtract G and advance one extra frame. Keep the carry across sections and passes. A manual restart from a bar establishes a new time origin.

## Bounds and trade-offs

M0 accepts integer BPM from 1 to 600 and denominators from 1 to 64. G divides lcm(1..600) × lcm(1..64), a 947-bit product. With at most 64 million beats per pass and 92,160,000 frames per beat, one pass fits in 1000 bits. We use bnum U1024 with alloc disabled. Finite repeats use checked arithmetic and must fit a u64 frame count. Memory scales with sections, independent of repeat count. Revisit these bounds before adding fractional tempos, subdivisions or wider ranges.

In the [offline comparison](../testing/m0-offline.md), absolute floating-point positions and fixed-point arithmetic also matched both constant-tempo references. Fractional carry gives an explicit rounding rule across mixed tempos. The cost is setup per section and fixed-width arithmetic per beat. The per-sample loop performs no wide division.
