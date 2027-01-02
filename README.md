# atari-pokey

The Atari POKEY sound and input/output chip, as a Rust crate you can use on
its own.

| Crate | Registry |
|---|---|
| [`emu198x-atari-pokey`](https://github.com/emu198x/atari-pokey/tree/main/crates/emu198x-atari-pokey) | [crates.io](https://crates.io/crates/emu198x-atari-pokey) |

Part of [Emu198x](https://emu198x.github.io/), a family of cycle-accurate
retro-computing emulators. The Atari 5200, the Atari 7800 (for POKEY on a
cartridge) and the 8-bit computers use it.

## What it models

POKEY puts several functions on one die. They are separable: a program that
only wants the sound need not drive the keyboard or serial side.

- **Audio:** four channels with 8-bit and linked 16-bit dividers, the three
  base clocks, the polynomial noise counters and distortion settings,
  volume-only output and the high-pass filter option, mixed to 48 kHz. The
  crate adds a DC-blocking filter to the mono mix.
- **Timers and interrupts:** the timer IRQs, IRQEN and IRQST.
- **Potentiometers:** POTGO and the POT0-7 and ALLPOT registers, driven by
  target values the machine sets. Slow and fast scans, reads while the
  counter is running, the clock held by initialisation mode, and the charge
  a restarted scan keeps.
- **Keyboard:** KBCODE, SKSTAT, and a physical keyboard scanner.
- **Serial:** SEROUT, SERIN and SKCTL, enough to drive an SIO bus.
- **Random numbers:** the RANDOM register.

The crate owns no bus. The machine steps it on the chip clock, sets its pins
between ticks, and drains the audio buffers.

It models one POKEY at the NTSC or PAL clock and makes no distinction between
silicon revisions. I have not checked whether any revision behaves
differently.

## Using it

```rust
use emu198x_atari_pokey::Pokey;

// The NTSC clock; use 1_773_447 for PAL.
let mut pokey = Pokey::new(1_789_772);
pokey.write(0x0F, 3);    // SKCTL
pokey.write(0x08, 0);    // AUDCTL
pokey.write(0x00, 0x28); // AUDF1
pokey.write(0x01, 0xAF); // AUDC1
pokey.write(0x09, 0);    // STIMER: start the timers

for _ in 0..60_000 {
    pokey.tick();
}
let samples = pokey.take_buffer();
println!("{} samples at 48 kHz", samples.len());
```

The [API documentation](https://docs.rs/emu198x-atari-pokey) is on docs.rs.

## How it is checked

Each row is a group of tests in
[`tests/`](https://github.com/emu198x/atari-pokey/tree/main/crates/emu198x-atari-pokey/tests)
or in the crate's source files. Altirra is an emulator and its author also
wrote the manual, so a check against either is a check against precedent,
not an independent measurement of hardware.

| Area | Checked against |
|---|---|
| Timer periods, including the extra clocks at the direct chip clock | Frozen output of Altirra's `RecomputeTimerPeriod`, recorded in `timer-periods.txt`; *Altirra Hardware Reference Manual*, p105 |
| Pot scan | *Altirra Hardware Reference Manual*, § 5.9, and a frozen capture of every clock of 28 scans from unchanged Altirra, in `pot-scan.txt` |
| Keyboard scanner | Frozen event captures from unchanged Altirra, in `keyboard-scan.csv`. The test header says these are implementation precedent, not an independent hardware capture. The code also cites the *Atari CX5200 Field Service Manual* (Rev. 4, 1983) for the circuit |
| Output inversion with the high-pass filter disabled | *Altirra Hardware Reference Manual*, p108 |
| Poly-5 gating of the audio clock | *Altirra Hardware Reference Manual*, pp106-107 |
| Serial clock selection, and the SIO bit rate | *Altirra Hardware Reference Manual*, Table 10 and the rate "the manual states" |
| Noise sampling, filter latches, the rest of the timer and serial code | No source is named in the tests |

No test here compares the crate with a recording from a real Atari.

## Known accuracy bugs

Every Emu198x chip shares one issue tracker, in the
[emulator's repository](https://github.com/emu198x/emu198x/issues?q=is%3Aissue%20is%3Aopen%20label%3Achip%3Aatari-pokey),
where this chip's issues carry the `chip:atari-pokey` label. This list was
last checked against it on 10 December 2026. I have not re-run the probes
for the issue below, which was last edited on 27 October 2026.

- **Active high-pass filter timing.** The issue reports that the filter is
  not yet qualified and lists faults: all its synchronized active-filter
  cases go silent after warm-up; linked channels emit their final low and
  high events together instead of three clocks apart; a changed divider
  written one clock before a pending event takes effect too early; STIMER
  resets IRQs that should survive and restarts four clocks early; STIMER
  does not preset the audio flip-flops; and whole-clock output cannot
  represent the half-cycle pulses the manual describes.
  ([emu198x#192](https://github.com/emu198x/emu198x/issues/192))

## Uncertainties

These are places where I don't know that the crate is right.

- **Altirra is the only reference.** The tests follow Altirra's code and
  manual, which share an author. Nothing recorded is an independent
  hardware measurement.
- **Active-filter pulse timing.** The polarity test says it does not qualify
  it. Issue #192 above covers the same ground.
- **Phases.** The sampled noise matches the supplied timer and polynomial
  inputs, but the issue records that polynomial tap and reset phases,
  timer-to-audio propagation and CPU write phase are not established.
  ([emu198x#192](https://github.com/emu198x/emu198x/issues/192))
- **Pot calibration.** Which knob angle gives which count, and the exact
  clock on which an SKCTL write reaches the scanner, are not established.
  ([emu198x#191](https://github.com/emu198x/emu198x/issues/191))

## Not modelled

- **The pots' analogue side.** An input is the number of scan lines its
  capacitor takes to charge from empty. An input that changes position
  during a scan is judged as if it had always been there, capacitors empty at
  once instead of over about 100 clocks, and an input with nothing plugged
  in behaves like one held to ground.
  ([emu198x#191](https://github.com/emu198x/emu198x/issues/191))

## Reporting a difference from real hardware

Open an issue on
[emu198x/emu198x](https://github.com/emu198x/emu198x/issues/new/choose),
whether you use this crate on its own or inside the emulator. This
repository takes pull requests but not issues, so that every report is in
one place and nobody has to know which chip is at fault before filing.

The most useful reports name the Atari model and its POKEY revision, include
the program or register sequence, and say what real hardware does and how
you know: a manual page, a recording, or a test from a suite.

## Contributing

See the [contributing guide](https://github.com/emu198x/.github/blob/main/CONTRIBUTING.md).
A fix should cite the hardware source it follows and come with a test that
fails without it.

## Releases and licence

The crate is versioned on its own and bumps only when it changes; see the
[changelog](https://github.com/emu198x/atari-pokey/blob/main/crates/emu198x-atari-pokey/CHANGELOG.md). Releases go
through release-plz: merging its release pull request tags the crate and
publishes it.

Licensed GPL-2.0-or-later.
