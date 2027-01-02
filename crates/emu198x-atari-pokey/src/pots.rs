//! The potentiometer scan: one counter, eight inputs that stop following it.
//!
//! POTGO clears the counter and lets the capacitor on each input charge. POT0
//! to POT7 follow the counter until their own capacitor passes the input
//! threshold, and ALLPOT holds a 1 for each that still does. From Avery Lee,
//! "Altirra Hardware Reference Manual", § 5.9.
//!
//! An input's position is given as the scan lines its capacitor takes to
//! charge from empty. All eight are charged and emptied together, so one
//! clock count says how far they have got. That count is the whole of the
//! analogue side here: capacitors empty at once instead of over about 100
//! clocks, and an input that changes position during a scan is judged as if
//! it had always been there.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

use super::{DIVIDER_15KHZ, NUM_POTS};

/// The count a slow scan stops at. An input here never charges.
pub(super) const POT_MAX: u8 = 228;

/// A fast scan runs on by one count before it notices that it has finished.
const FAST_MAX: u8 = 229;

/// Clocks before POTGO, or a new scan clock in SKCTL, takes effect.
const DELAY: u8 = 2;

/// As long as any input can take to charge. Counting further says nothing.
const FULL_CHARGE: u16 = POT_MAX as u16 * DIVIDER_15KHZ;

/// SKCTL bit 2: count machine clocks, and never empty the capacitors.
const FAST: u8 = 0x04;

/// SKCTL bits 0-1: both clear holds the 15 kHz clock in reset.
const RUNNING: u8 = 0x03;

/// The 15 kHz clock counts when the polynomial counters reach this, modulo its
/// period: 81 clocks after the SKCTL write that ends initialisation mode and
/// every 114 after that. Both restart on that write, the polynomials one clock
/// later. The polynomial counters wrap after about 40 minutes without another
/// such write, which moves one count by less than a scan line.
const LINE_PHASE: u32 = 80;

/// Marks a saved charge, in a field that used to hold a count below 114.
const SAVED_CHARGE: u16 = 0x8000;

pub(super) struct PotScan {
    /// Scan lines each input takes to charge, or 228 if it never does.
    targets: [u8; NUM_POTS],
    /// Where each register stopped.
    latches: [u8; NUM_POTS],
    scanning: bool,
    count: u8,
    /// ALLPOT: the inputs still below the threshold.
    below: u8,
    /// Clocks since the capacitors were last held empty.
    charge: u16,
    start_delay: u8,
    /// Clocks for which the scan still runs as `old_control` says.
    switch_delay: u8,
    old_control: u8,
    /// The charge at which the next input below the threshold passes it.
    /// Worked out from the rest, and not saved.
    next_crossing: u16,
}

/// The charge at which an input passes the threshold. Even a grounded knob
/// needs a moment, which is what lets it read 0.
fn threshold(target: u8) -> u16 {
    if target >= POT_MAX {
        u16::MAX
    } else {
        (u16::from(target) * DIVIDER_15KHZ).max(1)
    }
}

/// Whether the 15 kHz clock counts as the polynomial counters reach `poly`.
pub(super) fn line_clock(poly: u32) -> bool {
    poly % u32::from(DIVIDER_15KHZ) == LINE_PHASE
}

impl PotScan {
    pub(super) fn new() -> Self {
        Self {
            targets: [POT_MAX; NUM_POTS],
            latches: [0; NUM_POTS],
            scanning: false,
            count: 0,
            below: 0,
            charge: 0,
            start_delay: 0,
            switch_delay: 0,
            old_control: 0,
            next_crossing: u16::MAX,
        }
    }

    /// Whether a clock can change anything. With slow clocking selected and no
    /// scan running, the capacitors are held empty.
    pub(super) fn awake(&self, control: u8) -> bool {
        self.scanning || self.switch_delay != 0 || control & FAST != 0
    }

    /// Advance one machine clock. `line` is the 15 kHz clock.
    #[inline]
    pub(super) fn tick(&mut self, control: u8, line: bool) {
        // Nearly every clock of a slow scan only adds charge.
        let settled = self.scanning && self.start_delay | self.switch_delay == 0;
        let quiet = !line && control & FAST == 0 && self.count != POT_MAX;
        if settled && quiet && self.charge + 1 < self.next_crossing.min(FULL_CHARGE) {
            self.charge += 1;
        } else {
            self.step(control, line);
        }
    }

    fn step(&mut self, control: u8, line: bool) {
        let mut mode = control;
        if self.switch_delay != 0 {
            self.switch_delay -= 1;
            mode = self.old_control;
        }
        let fast = mode & FAST != 0;
        let running = mode & RUNNING != 0;
        if self.scanning {
            if self.start_delay != 0 {
                self.start_delay -= 1;
                self.count += u8::from(!fast && running && line);
                return;
            }
            let finished = if fast {
                self.count = (self.count + 1).min(FAST_MAX);
                self.count == FAST_MAX
            } else if self.count == POT_MAX {
                running
            } else {
                self.count += u8::from(running && line);
                false
            };
            self.charge = (self.charge + 1).min(FULL_CHARGE);
            if self.charge >= self.next_crossing {
                self.latch(|threshold, charge| threshold <= charge);
            }
            if finished {
                self.latch(|_, _| true);
                self.scanning = false;
            }
        } else if fast {
            self.charge = (self.charge + 1).min(FULL_CHARGE);
        }
        let emptying = if self.switch_delay == 0 {
            control
        } else {
            mode
        } & FAST
            == 0;
        if !self.scanning && emptying {
            self.charge = 0;
        }
    }

    /// Stop the registers whose input meets `passed` at the present count.
    fn latch(&mut self, passed: impl Fn(u16, u16) -> bool) {
        for (pot, &target) in self.targets.iter().enumerate() {
            let bit = 1 << pot;
            if self.below & bit != 0 && passed(threshold(target), self.charge) {
                self.latches[pot] = self.count;
                self.below &= !bit;
            }
        }
        self.find_next_crossing();
    }

    fn find_next_crossing(&mut self) {
        self.next_crossing = self
            .targets
            .iter()
            .enumerate()
            .filter(|(pot, _)| self.below & 1 << pot != 0)
            .map(|(_, &target)| threshold(target))
            .min()
            .unwrap_or(u16::MAX);
    }

    /// POTGO. Charge survives it: an input already past the threshold keeps
    /// the count it stopped at, and the others pass it early.
    pub(super) fn start(&mut self) {
        self.scanning = true;
        self.count = 0;
        self.start_delay = DELAY;
        self.below = 0;
        for (pot, &target) in self.targets.iter().enumerate() {
            self.below |= u8::from(self.charge < threshold(target)) << pot;
        }
        self.find_next_crossing();
    }

    /// SKCTL changed from `old` to `new`.
    pub(super) fn write_control(&mut self, old: u8, new: u8) {
        let clock = |control: u8| (control & FAST, control & RUNNING != 0);
        if clock(old) != clock(new) {
            self.switch_delay = DELAY;
            self.old_control = old;
        }
    }

    pub(super) fn set_target(&mut self, pot: usize, target: u8) {
        if self.targets[pot] != target {
            self.targets[pot] = target;
            self.find_next_crossing();
        }
    }

    pub(super) fn target(&self, pot: usize) -> u8 {
        self.targets[pot]
    }

    /// Read POT0-POT7. `line_next` is whether the 15 kHz clock counts on the
    /// next machine clock.
    ///
    /// A register still following the counter is caught changing on the clock
    /// before each count, and shows only the bits that the old and new counts
    /// share.
    pub(super) fn read(&self, pot: usize, control: u8, line_next: bool) -> u8 {
        if self.below & 1 << pot == 0 {
            return self.latches[pot];
        }
        let counting = control & FAST != 0 || control & RUNNING != 0 && line_next;
        if counting && self.count < POT_MAX {
            self.count & (self.count + 1)
        } else {
            self.count
        }
    }

    /// Read ALLPOT.
    pub(super) fn below(&self) -> u8 {
        self.below
    }

    /// The part of the state the compact save format holds.
    pub(super) fn encode(&self) -> [u8; 17] {
        let mut data = [0; 17];
        data[..8].copy_from_slice(&self.targets);
        data[8..16].copy_from_slice(&self.latches);
        data[16] = u8::from(self.scanning);
        data
    }

    /// Restore from the compact save format. It has never recorded how far a
    /// scan had got, so one that was running starts again.
    pub(super) fn decode(data: &[u8; 17]) -> Self {
        let mut pots = Self::new();
        pots.targets.copy_from_slice(&data[..8]);
        pots.latches.copy_from_slice(&data[8..16]);
        if data[16] != 0 {
            pots.start();
        }
        pots
    }
}

/// The five fields of a saved scan: targets, latches, counters, whether it was
/// running, and a clock count.
///
/// Before the scan had one counter, each input had its own, and the clock
/// count was the part of a line counted so far. The shape is kept, so those
/// saves still load. [`SAVED_CHARGE`] tells the two apart.
type Saved = ([u8; NUM_POTS], [u8; NUM_POTS], [u8; NUM_POTS], bool, u16);

impl Serialize for PotScan {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let state = [
            self.count,
            self.below,
            self.start_delay,
            self.switch_delay,
            self.old_control,
            0,
            0,
            0,
        ];
        let saved: Saved = (
            self.targets,
            self.latches,
            state,
            self.scanning,
            self.charge | SAVED_CHARGE,
        );
        saved.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PotScan {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (targets, latches, state, scanning, clocks) = Saved::deserialize(deserializer)?;
        let mut pots = Self {
            targets,
            latches,
            scanning,
            ..Self::new()
        };
        if clocks & SAVED_CHARGE != 0 {
            let [
                count,
                below,
                start_delay,
                switch_delay,
                old_control,
                0,
                0,
                0,
            ] = state
            else {
                return Err(D::Error::custom("invalid POKEY pot scan state"));
            };
            pots.count = count;
            pots.below = below;
            pots.start_delay = start_delay;
            pots.switch_delay = switch_delay;
            pots.old_control = old_control;
            pots.charge = clocks & !SAVED_CHARGE;
            if count > FAST_MAX
                || start_delay > DELAY
                || switch_delay > DELAY
                || pots.charge > FULL_CHARGE
                || !scanning && below != 0
            {
                return Err(D::Error::custom("invalid POKEY pot scan state"));
            }
        } else {
            if clocks >= DIVIDER_15KHZ || state.iter().any(|&count| count > POT_MAX) {
                return Err(D::Error::custom("invalid POKEY pot scan state"));
            }
            if scanning {
                pots.count = state.into_iter().max().unwrap_or(0);
                pots.charge = u16::from(pots.count) * DIVIDER_15KHZ + clocks;
                for (pot, (&count, &target)) in state.iter().zip(&targets).enumerate() {
                    pots.below |= u8::from(count < target) << pot;
                }
            }
            // An input nobody had set was 0, and read 228 all the same.
            for target in &mut pots.targets {
                if *target == 0 {
                    *target = POT_MAX;
                }
            }
        }
        pots.find_next_crossing();
        Ok(pots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(saved: &Saved) -> Vec<u8> {
        postcard::to_allocvec(saved).expect("encodes")
    }

    fn load(bytes: &[u8]) -> Result<PotScan, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    fn run(pots: &mut PotScan, clocks: u32) {
        for clock in 1..=clocks {
            pots.tick(RUNNING, clock % u32::from(DIVIDER_15KHZ) == 0);
        }
    }

    #[test]
    fn a_running_scan_resumes_from_its_own_save() {
        for (clocks, control) in [(0, 3), (1, 3), (500, 3), (20_000, 3), (100, 7), (100, 0)] {
            let mut pots = PotScan::new();
            for (pot, target) in [0, 20, 100, 227].into_iter().enumerate() {
                pots.set_target(pot, target);
            }
            pots.start();
            run(&mut pots, clocks);
            pots.write_control(RUNNING, control);
            let bytes = postcard::to_allocvec(&pots).expect("encodes");
            let mut restored = load(&bytes).expect("loads");
            assert_eq!(restored.next_crossing, pots.next_crossing);
            run(&mut pots, 30_000);
            run(&mut restored, 30_000);
            assert_eq!(restored.latches, pots.latches, "after {clocks}");
            assert_eq!(
                postcard::to_allocvec(&restored).expect("encodes"),
                postcard::to_allocvec(&pots).expect("encodes")
            );
        }
    }

    /// Saves from 0.1.4 and earlier, with a counter for each input.
    #[test]
    fn a_scan_saved_with_eight_counters_finishes() {
        let targets = [0, 10, 50, 114, 227, 228, 0, 0];
        let latches = [228, 10, 50, 228, 228, 228, 228, 228];
        let counters = [0, 10, 50, 60, 60, 60, 0, 0];
        let mut pots = load(&save(&(targets, latches, counters, true, 7))).expect("loads");
        assert_eq!(pots.below(), 0b0011_1000);
        assert_eq!(pots.read(3, RUNNING, false), 60, "counting");
        assert_eq!(pots.read(0, RUNNING, false), 228, "as it always read");
        // The save was seven clocks into a line.
        for clock in 8..=200 * 114 {
            pots.tick(RUNNING, clock % u32::from(DIVIDER_15KHZ) == 0);
        }
        assert!(!pots.scanning);
        assert_eq!(pots.latches, [228, 10, 50, 114, 227, 228, 228, 228]);
        pots.start();
        run(&mut pots, 229 * 114);
        assert_eq!(pots.latches, [228, 10, 50, 114, 227, 228, 228, 228]);
    }

    #[test]
    fn impossible_saves_are_refused() {
        let targets = [POT_MAX; NUM_POTS];
        let latches = [0; NUM_POTS];
        for (state, scanning, clocks) in [
            ([230, 0, 0, 0, 0, 0, 0, 0], true, SAVED_CHARGE),
            ([0, 0, 3, 0, 0, 0, 0, 0], true, SAVED_CHARGE),
            ([0, 0, 0, 3, 0, 0, 0, 0], true, SAVED_CHARGE),
            ([0, 0, 0, 0, 0, 1, 0, 0], true, SAVED_CHARGE),
            ([0, 1, 0, 0, 0, 0, 0, 0], false, SAVED_CHARGE),
            ([0; 8], true, SAVED_CHARGE | (FULL_CHARGE + 1)),
            ([0; 8], true, DIVIDER_15KHZ),
            ([229, 0, 0, 0, 0, 0, 0, 0], true, 0),
        ] {
            let bytes = save(&(targets, latches, state, scanning, clocks));
            assert!(load(&bytes).is_err(), "{state:?} {scanning} {clocks}");
        }
    }
}
