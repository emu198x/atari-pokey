//! The pot scan against Avery Lee, "Altirra Hardware Reference Manual", § 5.9,
//! and a frozen capture of the unchanged Altirra source. The two share an
//! author: this is a check against precedent, not a hardware measurement.

use emu198x_atari_pokey::Pokey;

const POTGO: u8 = 0x0B;
const ALLPOT: u8 = 0x08;
const SKCTL: u8 = 0x0F;

/// Clocks the 15 kHz clock takes to count.
const LINE: u32 = 114;

fn ticks(chip: &mut Pokey, clocks: u32) {
    for _ in 0..clocks {
        chip.tick_chip();
    }
}

/// A chip running with `control` in SKCTL, `phase` clocks after the 15 kHz
/// clock last counted.
fn chip(control: u8, phase: u32) -> Pokey {
    let mut chip = Pokey::new(1_789_772);
    chip.write(SKCTL, control);
    ticks(&mut chip, 81 + LINE + phase);
    chip
}

/// Start a scan and return POT0 once it has finished.
fn scan(chip: &mut Pokey) -> u8 {
    chip.write(POTGO, 0);
    ticks(chip, 229 * LINE);
    assert_eq!(chip.read(ALLPOT), 0, "the scan has finished");
    chip.read(0)
}

#[test]
fn every_clock_matches_the_frozen_reference() {
    let mut cases = 0;
    for line in include_str!("data/pot-scan.txt").lines().skip(2) {
        let mut fields = line.split(' ');
        let mut number = || -> u32 {
            let field = fields.next().expect("case column");
            field.parse().expect("number")
        };
        let (old, new, phase, change) = (number(), number(), number(), number());
        let mut chip = chip(old as u8, phase);
        chip.write(POTGO, 0);
        let mut clock = 0;
        for run in fields {
            let (values, length) = run.split_once('x').expect("run");
            let (pot, allpot) = values.split_once(':').expect("registers");
            let expected: [u8; 2] = [pot, allpot].map(|value| value.parse().expect("register"));
            for _ in 0..length.parse::<u32>().expect("length") {
                // The reference works two clocks ahead when SKCTL is written,
                // so what it shows for those is not what a program would see.
                let ahead = change != 0 && (change..change + 3).contains(&clock);
                let actual = [chip.read(0), chip.read(ALLPOT)];
                assert!(
                    ahead || actual == expected,
                    "SKCTL {old} to {new}, phase {phase}, clock {clock}: {actual:?}, not {expected:?}"
                );
                if change != 0 && clock == change {
                    chip.write(SKCTL, new as u8);
                }
                chip.tick_chip();
                clock += 1;
            }
        }
        assert!(clock > 228 * LINE, "a whole scan");
        cases += 1;
    }
    assert_eq!(cases, 28);
}

#[test]
fn a_fast_scan_shows_shared_bits_and_finishes_after_231_clocks() {
    let mut chip = chip(7, 0);
    chip.write(POTGO, 0);
    let seen: Vec<u8> = (0..17)
        .map(|_| {
            chip.tick_chip();
            chip.read(0)
        })
        .collect();
    let printed = [0, 0, 0, 2, 0, 4, 4, 6, 0, 8, 8, 10, 8, 12, 12, 14, 0];
    assert_eq!(seen, printed, "the sequence printed in the manual");
    ticks(&mut chip, 230 - 17);
    assert_eq!(chip.read(ALLPOT), 0xFF);
    chip.tick_chip();
    assert_eq!((chip.read(0), chip.read(ALLPOT)), (229, 0));
}

#[test]
fn every_position_reads_back_from_a_slow_scan() {
    // Both ends and the middle matter most: an Atari 5200 stick rests at 114.
    for position in 0..=228 {
        let mut chip = chip(3, 20);
        chip.set_pot(0, position);
        assert_eq!(scan(&mut chip), position);
        assert_eq!(scan(&mut chip), position, "and again on the next scan");
    }
}

#[test]
fn inputs_stop_the_count_apart() {
    let mut chip = chip(3, 0);
    for (pot, position) in [0, 1, 50, 114, 200, 227, 228].into_iter().enumerate() {
        chip.set_pot(pot as u8, position);
    }
    chip.write(POTGO, 0);
    ticks(&mut chip, 120 * LINE);
    assert_eq!(chip.read(ALLPOT), 0b1111_0000);
    assert_eq!([0, 1, 2, 3].map(|pot| chip.read(pot)), [0, 1, 50, 114]);
    assert_eq!([4, 5, 6, 7].map(|pot| chip.read(pot)), [120; 4], "counting");
}

#[test]
fn a_new_chip_has_nothing_plugged_in() {
    let mut chip = chip(3, 0);
    assert_eq!(scan(&mut chip), 228);
}

#[test]
fn initialisation_holds_the_count_while_the_inputs_charge() {
    let mut chip = chip(3, 0);
    chip.set_pot(0, 30);
    chip.set_pot(1, 60);
    chip.write(POTGO, 0);
    ticks(&mut chip, 20 * LINE);
    chip.write(SKCTL, 0);
    ticks(&mut chip, 20 * LINE);
    // Pot 0 passed its threshold while the count stood still.
    assert_eq!((chip.read(0), chip.read(1)), (20, 20));
    assert_eq!(chip.read(ALLPOT), 0xFE);
    ticks(&mut chip, 300 * LINE);
    assert_eq!(chip.read(ALLPOT) & 0xFC, 0xFC, "the scan never finishes");
    chip.write(SKCTL, 3);
    ticks(&mut chip, 229 * LINE);
    assert_eq!(chip.read(ALLPOT), 0);
    assert_eq!([0, 1, 2].map(|pot| chip.read(pot)), [20, 20, 228]);
}

#[test]
fn restarting_a_scan_keeps_the_charge() {
    let mut chip = chip(3, 0);
    chip.set_pot(0, 200);
    chip.set_pot(1, 40);
    chip.write(POTGO, 0);
    ticks(&mut chip, 64 * LINE);
    // "restarting the scan after 64 scan lines will result in counts 64 lower"
    assert_eq!(scan(&mut chip), 136);
    assert_eq!(chip.read(1), 40, "already past the threshold");
    assert_eq!(chip.read(2), 228, "nothing plugged in, so nothing to keep");
    // The finished scan emptied the capacitors.
    assert_eq!(scan(&mut chip), 200);
    assert_eq!(chip.read(1), 40);
}

#[test]
fn a_fast_scan_never_empties_the_capacitors() {
    let mut chip = chip(3, 0);
    chip.set_pot(0, 1);
    chip.set_pot(1, 100);
    chip.write(SKCTL, 7);
    chip.write(POTGO, 0);
    ticks(&mut chip, 231);
    // Counts are 114 times higher, which puts most of a paddle out of reach.
    assert_eq!((chip.read(0), chip.read(1)), (114, 229));
    ticks(&mut chip, 100 * LINE);
    chip.write(POTGO, 0);
    assert_eq!(chip.read(ALLPOT), 0xFC, "both are charged by now");
    ticks(&mut chip, 231);
    // Selecting the slow clock empties them.
    chip.write(SKCTL, 3);
    ticks(&mut chip, 3);
    assert_eq!(scan(&mut chip), 1);
    assert_eq!(chip.read(1), 100);
}
