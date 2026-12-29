//! An own phrase with three voices for both sets.

use sounder_mdrc::{Version, Waves};

use crate::player::{Player, key, voice};

/// An own phrase with bass, chords as fast arpeggios, a lead, and drums between the bass notes.
///
/// `each_frame` can change the output before each frame of 20 ms. It gets the number of the frame.
pub fn phrase(version: Version, each_frame: impl Fn(&mut Player, usize)) -> Player {
    /// The bass note and the three notes of the chord for each bar.
    const BARS: [(f64, [f64; 3]); 4] = [
        (38.0, [62.0, 65.0, 69.0]),
        (34.0, [62.0, 65.0, 70.0]),
        (41.0, [60.0, 65.0, 69.0]),
        (36.0, [60.0, 64.0, 70.0]),
    ];
    /// The lead in eighths, 0 is a rest.
    const LEAD: [f64; 32] = [
        74.0, 0.0, 77.0, 76.0, 0.0, 69.0, 72.0, 0.0, 70.0, 0.0, 74.0, 72.0, 70.0, 0.0, 65.0, 67.0,
        69.0, 0.0, 72.0, 0.0, 77.0, 76.0, 72.0, 0.0, 70.0, 72.0, 70.0, 67.0, 64.0, 0.0, 61.0, 64.0,
    ];
    /// The frames of 20 ms in an eighth.
    const FRAMES: usize = 11;
    let mut player = Player::new(version);
    for (step, lead) in LEAD.into_iter().enumerate() {
        let (bass, chord) = BARS[step / 8];
        let drum = step % 4 == 2;
        let mut low = voice(Waves::PULSE, bass + if step % 2 == 1 { 12.0 } else { 0.0 });
        low.decay = 7;
        low.sustain = 6;
        player.note(0, low);
        if lead > 0.0 {
            player.note(2, voice(Waves::TRIANGLE | Waves::PULSE, lead));
        } else {
            player.release(2);
        }
        if step % 8 == 0 {
            let mut arpeggio = voice(Waves::PULSE, chord[0]);
            arpeggio.sustain = 6;
            player.note(1, arpeggio);
        }
        for frame in 0..FRAMES {
            each_frame(&mut player, step * FRAMES + frame);
            let mut arpeggio = player.voices[1];
            arpeggio.frequency = key(chord[frame % 3]);
            arpeggio.pulse_width = 700 + ((step * FRAMES + frame) * 8) as u16;
            player.set(1, arpeggio);
            let mut bass = player.voices[0];
            // The drum: three frames of noise at the start of the bass note.
            let noise = drum && frame < 3;
            bass.waves = if noise { Waves::NOISE } else { Waves::PULSE };
            bass.frequency = if noise { key(96.0) } else { low.frequency };
            bass.pulse_width = 1_400;
            player.set(0, bass);
            player.wait(0.02);
        }
    }
    (0..3).for_each(|voice| player.release(voice));
    player.wait(0.4);
    player
}
