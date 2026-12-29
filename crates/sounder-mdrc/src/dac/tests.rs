use super::*;

#[test]
fn the_even_ladder_is_straight() {
    let table = table::<12, 4096>(&Ladder::EVEN.weights());
    for (input, output) in table.iter().enumerate() {
        assert!((output - input as f32 / 4095.0).abs() < 1e-6, "{input}");
    }
}

#[test]
fn the_ladder_of_the_6581_has_small_steps_down() {
    let table = table::<12, 4096>(&Ladder::MOS_6581.weights());
    assert_eq!(table[0], 0.0);
    assert!((table[4095] - 1.0).abs() < 1e-6);
    // The largest step down is at the change of all bits.
    let steps = table.windows(2).map(|pair| pair[0] - pair[1]);
    let largest = steps.clone().fold(f32::MIN, f32::max);
    assert_eq!(largest, table[2047] - table[2048]);
    assert!((0.01..0.10).contains(&largest), "{largest}");
    // Far from the steps the curve still follows the input.
    for (input, output) in table.iter().enumerate() {
        assert!((output - input as f32 / 4095.0).abs() < 0.06, "{input}");
    }
}

#[test]
fn a_closed_envelope_gives_0_with_both_ladders() {
    for ladder in [Ladder::EVEN, Ladder::MOS_6581] {
        let table = table::<8, 256>(&ladder.weights());
        assert_eq!(table[0], 0.0);
        assert!((table[255] - 1.0).abs() < 1e-6);
    }
}
