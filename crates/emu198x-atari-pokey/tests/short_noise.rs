//! The two short noise counters, heard through a channel that samples them.

use emu198x_atari_pokey::Pokey;

/// The first channel's output, once for each time its timer runs out, which
/// is every `count` + 4 cycles. The timer starts `delay` cycles late.
fn sampled(count: u8, control: u8, delay: u8, samples: usize) -> Vec<bool> {
    let mut pokey = Pokey::new(1_773_447);
    pokey.write(0x0f, 3);
    pokey.write(0x08, 0x40);
    pokey.write(0x00, count);
    pokey.write(0x01, control);
    for _ in 0..delay {
        pokey.tick_chip();
    }
    pokey.write(0x09, 0);
    let mut out = Vec::new();
    for _ in 0..samples {
        for _ in 0..u32::from(count) + 4 {
            pokey.tick_chip();
        }
        out.push(pokey.channel_levels()[0] != 0);
    }
    out.split_off(100)
}

/// The fewest samples after which the output repeats.
fn period(samples: &[bool]) -> usize {
    (1..samples.len() / 2)
        .find(|&by| samples.iter().zip(&samples[by..]).all(|(a, b)| a == b))
        .expect("the output repeats")
}

/// The counter's 15 steps show through whole, unless the timer's period has a
/// factor in common with them.
#[test]
fn the_four_bit_counter_repeats_after_fifteen_steps() {
    for (cycles, expected) in [(16, 15), (17, 15), (18, 5), (30, 1)] {
        let samples = sampled(cycles - 4, 0xcf, 0, 1000);
        assert_eq!(period(&samples), expected, "every {cycles} cycles");
    }
}

/// Sampling every tenth step only ever reaches three of them, and which three
/// depends on when the timer started. For one start in five, all are the same
/// and the channel is silent (*Altirra Hardware Reference Manual*, "Noise
/// sampling artifacts").
#[test]
fn one_start_in_five_can_be_silent() {
    let periods = (0..5).map(|delay| period(&sampled(25 - 4, 0xcf, delay, 1000)));
    let silent = periods.inspect(|by| assert!([1, 3].contains(by)));
    assert_eq!(silent.filter(|&by| by == 1).count(), 1);
}

/// The five-bit counter lets 15 of every 31 pulses through to a square wave.
/// That is an odd number, so the wave repeats after twice as many.
#[test]
fn the_five_bit_counter_repeats_after_thirty_one_steps() {
    let samples = sampled(28, 0x2f, 0, 1000);
    assert_eq!(period(&samples), 62);
    let changes = samples[..63].windows(2).filter(|it| it[0] != it[1]);
    assert_eq!(changes.count(), 30);
}
