//! The measure of the CPU spikes: what a person does while a song plays.
//!
//! The tool runs the real window, controller and engine without an audio device. A thread
//! calls the engine in the rhythm of a device, with the worker threads. For each action it
//! prints the times of the audio blocks, the CPU time of each thread, the number of graph
//! builds and swaps, and the times of the window thread. The text has one line for each
//! action in a fixed order, so that `diff` or a script can compare two builds. See
//! "CPU spikes" in `docs/development.md`.

use super::*;

mod actions;
mod songs;
mod sound;
mod table;
mod threads;

use actions::{Action, Stage};
use sound::Sound;
use table::{Part, Row, Run};
use threads::ThreadClock;

/// The sample rate of the measures in Hz.
const RATE: u32 = 48_000;

/// The time of one window frame.
const FRAME: Duration = Duration::from_micros(16_667);

/// The frames before an action, with an action in each and after it.
#[derive(Debug, Clone, Copy)]
struct Length {
    warm_up: usize,
    during: usize,
    after: usize,
}

/// The length of a measure: 1 s, 2 s and 1.5 s.
const LENGTH: Length = Length {
    warm_up: 60,
    during: 120,
    after: 90,
};

/// Read the value of the environment variable `name`, or give `default`.
fn choice(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}

/// Tell if `name` has one of the parts of `filter` (with commas between them). An empty
/// filter takes all.
fn is_chosen(filter: &str, name: &str) -> bool {
    filter.is_empty() || filter.split(',').any(|part| name.contains(part))
}

/// Run `count` frames in the rhythm of a screen with 60 Hz. `step` runs before each frame.
/// Give the times of the steps and of the Sounder code of each frame in ms.
fn paced_frames(
    stage: &mut Stage,
    count: usize,
    mut step: impl FnMut(&mut Stage, usize) -> bool,
) -> (Vec<f32>, Vec<f32>) {
    let (mut steps, mut frame_times) = (Vec::new(), Vec::new());
    let mut next = Instant::now();
    for n in 0..count {
        let start = Instant::now();
        if step(stage, n) {
            steps.push(start.elapsed().as_secs_f32() * 1_000.0);
        }
        frames(&mut stage.harness, 1);
        let ui = stage.harness.state().frame_times.last_ui();
        frame_times.push(ui.as_secs_f32() * 1_000.0);
        next = (next + FRAME).max(Instant::now());
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    (steps, frame_times)
}

/// Play the song from its start place, do `action` in the middle part and give the times.
fn measure(
    stage: &mut Stage,
    sound: &mut Sound,
    clock: &ThreadClock,
    action: &Action,
    length: Length,
) -> Run {
    let nothing = |_: &mut Stage, _: usize| false;
    (action.prepare)(stage);
    let depth = stage.live().history_depth();
    let position = stage.position;
    stage.live().locate(position);
    stage.live().play();
    paced_frames(stage, length.warm_up, nothing);
    sound.take_blocks();

    let builds = stage.live().graph_builds();
    let start = clock.now();
    let (steps, during_ui) = paced_frames(stage, length.during, |stage, n| (action.step)(stage, n));
    let middle = clock.now();
    let during = Part::new(sound.take_blocks(), during_ui, start.until(&middle));
    let (_, after_ui) = paced_frames(stage, length.after, nothing);
    let end = clock.now();
    let after = Part::new(sound.take_blocks(), after_ui, middle.until(&end));
    let builds = stage.live().graph_builds() - builds;

    stage.live().stop();
    stage.rest();
    while stage.live().history_depth() > depth {
        stage.live().undo().expect("the edits of the action undo");
    }
    stage.rest();
    Run {
        during,
        after,
        steps,
        builds,
    }
}

/// Measure the chosen actions with `song` in blocks of `block` frames and print their lines.
fn measure_song(song: &songs::Song, block: u32, filter: &str, repeats: usize) {
    let mut stage = Stage::open(song);
    let threads = crate::settings::suggested_threads();
    stage
        .live()
        .set_threads(threads)
        .expect("the workers start");
    let engine = stage.live().start_bare_engine(RATE, block);
    let mut sound = Sound::start(engine, RATE, block);
    let clock = ThreadClock::start();
    stage.rest();
    let actions = actions::all(&stage);
    let chosen: Vec<&Action> = (actions.iter())
        .filter(|action| is_chosen(filter, action.name))
        .collect();
    let mut runs: Vec<Vec<Run>> = chosen.iter().map(|_| Vec::new()).collect();
    // Each round has all actions: a slow time of the computer does not hit one action only.
    for _ in 0..repeats {
        for (action, runs) in chosen.iter().zip(&mut runs) {
            runs.push(measure(&mut stage, &mut sound, &clock, action, LENGTH));
        }
    }
    for (action, runs) in chosen.iter().zip(&runs) {
        println!("{}", Row::new(song.name, block, action.name, runs));
    }
    drop(sound.stop());
    stage.live().stop_bare_engine();
}

/// Print the times of each action. `SOUNDER_SPIKES_SONG`, `SOUNDER_SPIKES_ACTION` and
/// `SOUNDER_SPIKES_BLOCK` choose songs, actions and block sizes, `SOUNDER_SPIKES_REPEATS`
/// sets the number of runs.
#[test]
#[ignore = "a timing: cargo test --release -- --ignored spikes_of_each_action --nocapture"]
fn spikes_of_each_action() {
    let repeats = choice("SOUNDER_SPIKES_REPEATS", "3");
    let repeats = repeats.parse().expect("the repeats are a number");
    let dir = sounder_test_dir::TestDir::new("spikes");
    println!("{}", table::HEADER);
    for song in songs::all(&dir) {
        if !is_chosen(&choice("SOUNDER_SPIKES_SONG", ""), song.name) {
            continue;
        }
        for block in choice("SOUNDER_SPIKES_BLOCK", "128,256").split(',') {
            let block = block.parse().expect("the block size is a number");
            measure_song(&song, block, &choice("SOUNDER_SPIKES_ACTION", ""), repeats);
        }
    }
}

/// Each action works in the made song, and the measure sees its blocks, graphs and threads.
#[test]
fn each_action_gives_its_times() {
    let dir = sounder_test_dir::TestDir::new("spikes-check");
    let song = songs::made(&dir);
    let mut stage = Stage::open(&song);
    stage.pause = 1;
    stage.live().set_threads(1).unwrap();
    let engine = stage.live().start_bare_engine(RATE, 512);
    let mut sound = Sound::start(engine, RATE, 512);
    let clock = ThreadClock::start();
    stage.rest();
    let length = Length {
        warm_up: 2,
        during: 3,
        after: 2,
    };
    let actions = actions::all(&stage);
    assert_eq!(actions.len(), actions::COUNT, "an action has no place");
    for action in actions {
        let run = measure(&mut stage, &mut sound, &clock, &action, length);
        assert!(!run.during.blocks.is_empty(), "{}", action.name);
        let has_steps = !matches!(action.name, "play" | "play-again");
        assert_eq!(!run.steps.is_empty(), has_steps, "{}", action.name);
        if action.name == "device-add-remove" {
            assert!(run.builds > 0);
        }
    }
    let engine = sound.stop();
    assert!(engine.graph().latency() < RATE);
    stage.live().stop_bare_engine();
}
