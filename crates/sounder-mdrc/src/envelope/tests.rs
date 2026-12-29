use super::*;

/// The attack times of the data sheet in cycles at 1 MHz. The decay takes three times as long.
const ATTACK_TIMES: [f64; 16] = [
    2e3, 8e3, 16e3, 24e3, 38e3, 56e3, 68e3, 80e3, 100e3, 250e3, 500e3, 800e3, 1e6, 3e6, 5e6, 8e6,
];

/// A converter that gives the level itself.
fn numbers() -> [f32; 256] {
    std::array::from_fn(|level| level as f32)
}

fn envelope(attack: u8, decay: u8, sustain: u8, release: u8) -> Envelope {
    let mut envelope = Envelope::new();
    envelope.set_rates(Rates {
        attack,
        decay,
        sustain,
        release,
    });
    envelope
}

/// Give the cycles until the level is `target`.
fn cycles_until(envelope: &mut Envelope, target: u8) -> u32 {
    let mut cycles = 0;
    while envelope.level != target {
        let wait = envelope.cycles_to_match();
        let mut levels = vec![0.0; wait as usize];
        envelope.render(&mut levels, &numbers());
        cycles += wait;
        assert!(cycles < 40_000_000, "the level {target} does not come");
    }
    cycles
}

/// Check a time: 2 %, and one cycle for each of `matches`. The data sheet rounds 2 ms.
fn check_time(cycles: u32, time: f64, matches: f64) {
    let error = (f64::from(cycles) - time).abs();
    assert!(error <= time * 0.02 + matches, "{cycles} cycles for {time}");
}

#[test]
fn the_periods_follow_from_the_attack_times() {
    let periods = ATTACK_TIMES.map(|time| (time / 256.0).round_ties_even() as u32 + 1);
    assert_eq!(periods, PERIODS);
}

#[test]
fn the_times_are_those_of_the_data_sheet() {
    for (rate, time) in (0..16).zip(ATTACK_TIMES) {
        let mut envelope = envelope(rate, rate, 0, rate);
        envelope.set_gate(true);
        check_time(cycles_until(&mut envelope, 255), time, 255.0);
        check_time(cycles_until(&mut envelope, 0), 3.0 * time, 756.0);
        envelope.set_gate(true);
        cycles_until(&mut envelope, 255);
        envelope.set_gate(false);
        check_time(cycles_until(&mut envelope, 0), 3.0 * time, 756.0);
    }
}

#[test]
fn the_decay_is_near_an_exponential_curve() {
    let mut envelope = envelope(0, 4, 0, 0);
    envelope.set_gate(true);
    cycles_until(&mut envelope, 255);
    let start = cycles_until(&mut envelope, 254);
    let mut time = f64::from(start);
    let points: Vec<(f64, f64)> = (8..254)
        .rev()
        .map(|level| {
            time += f64::from(cycles_until(&mut envelope, level));
            (time, f64::from(level))
        })
        .collect();
    // The time constant of the best curve: 100 to 200 matches.
    let error = |tau: f64| {
        let errors = points.iter().map(|(time, level)| {
            let curve = 255.0 * (-time / tau).exp();
            (20.0 * (level / curve).log10()).abs()
        });
        errors.fold(0.0, f64::max)
    };
    let best = (100..200).map(|matches| error(f64::from(matches * PERIODS[4])));
    let best = best.fold(f64::MAX, f64::min);
    assert!(best < 3.0, "{best} dB");
}

#[test]
fn the_sustain_level_holds_and_moves_only_down() {
    for sustain in 0..16 {
        let mut envelope = envelope(0, 0, sustain, 0);
        envelope.set_gate(true);
        let mut levels = vec![0.0; 20_000];
        envelope.render(&mut levels, &numbers());
        assert_eq!(envelope.level, sustain * 17);
        envelope.rates.sustain = 15;
        envelope.render(&mut levels, &numbers());
        assert_eq!(envelope.level, sustain * 17);
        envelope.rates.sustain = 0;
        envelope.render(&mut levels, &numbers());
        assert_eq!(envelope.level, 0);
    }
}

#[test]
fn the_fault_delays_a_fast_attack_after_a_slow_release() {
    for (fault, wait) in [(true, COUNTER_STATES - 1_000 + 9), (false, 9)] {
        let mut envelope = envelope(0, 0, 15, 15);
        envelope.set_fault(fault);
        envelope.set_gate(true);
        cycles_until(&mut envelope, 255);
        envelope.set_gate(false);
        // The counter runs 1000 cycles: the period of the release is 31,251.
        envelope.counter = 0;
        envelope.render(&mut vec![0.0; 1_000], &numbers());
        envelope.level = 200;
        envelope.set_gate(true);
        assert_eq!(cycles_until(&mut envelope, 201), wait);
    }
}

#[test]
fn a_faster_rate_acts_at_once_without_the_fault() {
    let mut envelope = envelope(15, 0, 15, 0);
    envelope.set_gate(true);
    envelope.render(&mut vec![0.0; 1_000], &numbers());
    envelope.rates.attack = 0;
    assert_eq!(cycles_until(&mut envelope, 1), 1);
}

#[test]
fn a_new_attack_starts_from_the_present_level() {
    let mut envelope = envelope(0, 0, 15, 5);
    envelope.set_gate(true);
    cycles_until(&mut envelope, 255);
    envelope.set_gate(false);
    cycles_until(&mut envelope, 100);
    envelope.set_gate(true);
    assert_eq!(cycles_until(&mut envelope, 101), PERIODS[0]);
    // At the top the attack ends without a step over the end.
    cycles_until(&mut envelope, 255);
    envelope.set_gate(true);
    envelope.render(&mut vec![0.0; 100], &numbers());
    assert_eq!((envelope.level, envelope.stage), (255, Stage::Decay));
}

#[test]
fn a_closed_envelope_rests_as_it_renders() {
    for fault in [false, true] {
        for counter in [0, 31, 32, 33, 32_767] {
            for cycles in [1, 4, 31, 128, 40_000] {
                let mut rendered = envelope(0, 0, 0, 1);
                rendered.set_fault(fault);
                rendered.counter = counter;
                let mut rested = rendered;
                rendered.render(&mut vec![0.0; cycles as usize], &numbers());
                rested.rest(cycles);
                assert_eq!(rendered.counter, rested.counter, "{counter} {cycles}");
            }
        }
    }
}

#[test]
fn render_tells_when_the_envelope_closes() {
    let mut envelope = envelope(0, 0, 0, 0);
    envelope.level = 1;
    let mut levels = [9.0; 1_000];
    let open = envelope.render(&mut levels, &numbers());
    assert_eq!(open, 30 * 9);
    assert!(levels[..open].iter().all(|x| *x == 1.0));
    assert!(levels[open..].iter().all(|x| *x == 0.0));
    assert!(envelope.is_closed());
}
