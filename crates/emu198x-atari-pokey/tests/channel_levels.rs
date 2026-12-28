//! The level each channel puts out, read without any audio buffers.

use emu198x_atari_pokey::Pokey;

#[test]
fn a_volume_only_channel_holds_its_level() {
    let mut pokey = Pokey::new(1_773_447);
    for (channel, level) in [(0u8, 3u8), (1, 7), (2, 15), (3, 0)] {
        pokey.write(channel * 2 + 1, 0x10 | level);
    }
    pokey.tick_chip();
    assert_eq!(pokey.channel_levels(), [3, 7, 15, 0]);
    assert_eq!(pokey.buffer_len(), 0);
}

#[test]
fn a_pure_tone_alternates_between_silence_and_its_volume() {
    let mut pokey = Pokey::new(1_773_447);
    pokey.write(0x0f, 3);
    pokey.write(0x04, 9);
    pokey.write(0x05, 0xa8);
    // Ten base clocks of 28 cycles to each half of the wave.
    let mut edges = 0;
    let mut last = pokey.channel_levels()[2];
    for _ in 0..28 * 10 * 20 {
        pokey.tick_chip();
        let level = pokey.channel_levels()[2];
        assert!(level == 0 || level == 8);
        edges += u32::from(level != last);
        last = level;
    }
    assert_eq!(edges, 20);
}

#[test]
fn the_levels_are_what_the_chip_mixes() {
    let mut pokey = Pokey::new(48_000);
    for (register, value) in [
        (0, 1),
        (1, 0xa5),
        (2, 2),
        (3, 0x89),
        (4, 0),
        (5, 0xcf),
        (15, 3),
    ] {
        pokey.write(register, value);
    }
    let mut expected = Vec::new();
    for _ in 0..1000 {
        pokey.tick_chip();
        expected.push(pokey.channel_levels().map(|level| f32::from(level) / 15.0));
        pokey.sample_tick();
    }
    let channels = pokey.take_channel_buffers();
    for (at, levels) in expected.iter().enumerate() {
        for (channel, level) in levels.iter().enumerate() {
            assert!((channels[channel][at] - level).abs() < 1e-6);
        }
    }
}
