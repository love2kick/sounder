//! The numbers of the runs and their text.

use std::fmt;

use super::sound::Block;
use super::threads::Loads;

/// The names of the columns.
///
/// The block times are percent of the block length, the thread times percent of one core, the
/// step and the frame times ms. `high` has the median of the runs and the lowest and the
/// highest run. `swap` is the highest block that took a new graph. `cpu` is the highest CPU
/// time of the audio thread in a block. `over` counts the blocks of all runs that took longer
/// than their length.
pub(super) const HEADER: &str = "song block action | median p99 high (low-top) cpu swap over | \
     after: p99 high | builds swaps late | step: median high | frame: median high | \
     threads (during/after)";

/// Threads with a smaller load in both parts do not show, as a part of one core.
const SMALL_LOAD: f32 = 0.005;

/// The times of one part of a run.
pub(super) struct Part {
    pub(super) blocks: Vec<Block>,
    /// The times of the Sounder code of the frames in ms.
    frames: Vec<f32>,
    threads: Loads,
}

/// The times of an action in one run.
pub(super) struct Run {
    pub(super) during: Part,
    pub(super) after: Part,
    /// The times of the calls of the controller in ms.
    pub(super) steps: Vec<f32>,
    /// The graphs that the controller made.
    pub(super) builds: usize,
}

/// Give the value of `values` at `place` (0 is the lowest, 1 the highest), or 0 for no values.
fn quantile(values: impl IntoIterator<Item = f32>, place: f32) -> f32 {
    let mut values: Vec<f32> = values.into_iter().collect();
    values.sort_by(f32::total_cmp);
    let last = values.len().saturating_sub(1);
    let index = (last as f32 * place).round() as usize;
    values.get(index).copied().unwrap_or(0.0)
}

impl Part {
    pub(super) fn new(blocks: Vec<Block>, frames: Vec<f32>, threads: Loads) -> Self {
        Self {
            blocks,
            frames,
            threads,
        }
    }

    /// Give the time of the block at `place` in percent of the block length.
    fn wall(&self, place: f32) -> f32 {
        100.0 * quantile(self.blocks.iter().map(|block| block.wall), place)
    }

    /// Give the highest `value` of the blocks in percent.
    fn highest(&self, value: impl Fn(&Block) -> f32) -> f32 {
        100.0 * quantile(self.blocks.iter().map(value), 1.0)
    }
}

/// One line of the table: the runs of an action.
pub(super) struct Row<'a> {
    song: &'a str,
    block: u32,
    action: &'a str,
    runs: &'a [Run],
}

impl<'a> Row<'a> {
    pub(super) fn new(song: &'a str, block: u32, action: &'a str, runs: &'a [Run]) -> Self {
        Self {
            song,
            block,
            action,
            runs,
        }
    }

    /// Give the median of `value` over the runs.
    fn median(&self, value: impl Fn(&Run) -> f32) -> f32 {
        quantile(self.runs.iter().map(value), 0.5)
    }

    /// Give the mean load of the threads `name` in percent of one core.
    fn load(&self, name: &str, part: impl Fn(&Run) -> &Part) -> f32 {
        let loads = self.runs.iter().map(|run| part(run).threads.get(name));
        100.0 * loads.flatten().sum::<f32>() / self.runs.len() as f32
    }
}

impl fmt::Display for Row<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let highs = || self.runs.iter().map(|run| run.during.wall(1.0));
        let swap = |block: &Block| if block.swapped { block.wall } else { 0.0 };
        let blocks =
            || (self.runs.iter()).flat_map(|r| r.during.blocks.iter().chain(&r.after.blocks));
        write!(
            f,
            "{:<5} {:>3} {:<19} | {:>5.1} {:>5.1} {:>5.1} ({:.1}-{:.1}) {:>5.1} {:>5.1} {:>3}",
            self.song,
            self.block,
            self.action,
            self.median(|run| run.during.wall(0.5)),
            self.median(|run| run.during.wall(0.99)),
            self.median(|run| run.during.wall(1.0)),
            quantile(highs(), 0.0),
            quantile(highs(), 1.0),
            self.median(|run| run.during.highest(|block| block.cpu)),
            self.median(|run| run.during.highest(swap).max(run.after.highest(swap))),
            blocks().filter(|block| block.wall > 1.0).count(),
        )?;
        write!(
            f,
            " | {:>5.1} {:>5.1} | {:>4.0} {:>4.0} {:>5.1}",
            self.median(|run| run.after.wall(0.99)),
            self.median(|run| run.after.wall(1.0)),
            self.median(|run| run.builds as f32),
            blocks().filter(|block| block.swapped).count() as f32 / self.runs.len() as f32,
            self.median(|run| run.during.highest(|block| block.late)),
        )?;
        let times: [fn(&Run) -> &Vec<f32>; 2] = [|run| &run.steps, |run| &run.during.frames];
        for times in times {
            write!(
                f,
                " | {:>6.2} {:>6.2}",
                self.median(|run| quantile(times(run).iter().copied(), 0.5)),
                self.median(|run| quantile(times(run).iter().copied(), 1.0)),
            )?;
        }
        f.write_str(" |")?;
        let names =
            (self.runs.iter()).flat_map(|r| r.during.threads.keys().chain(r.after.threads.keys()));
        for name in names.collect::<std::collections::BTreeSet<_>>() {
            let during = self.load(name, |run| &run.during);
            let after = self.load(name, |run| &run.after);
            if during.max(after) >= 100.0 * SMALL_LOAD {
                write!(f, " {name}={during:.1}/{after:.1}")?;
            }
        }
        Ok(())
    }
}

/// A line has the median of the runs, the highest swap and the mean of the threads.
#[test]
fn a_row_tells_the_highest_block_and_the_threads() {
    let part = |walls: &[f32]| {
        let blocks = walls.iter().enumerate().map(|(n, &wall)| Block {
            wall,
            cpu: wall / 2.0,
            late: 0.0,
            swapped: n == 1,
        });
        let threads = Loads::from([("audio".to_owned(), 0.5), ("idle".to_owned(), 0.001)]);
        Part::new(blocks.collect(), vec![1.0, 3.0], threads)
    };
    let runs = [0.4, 1.2, 0.8].map(|high| Run {
        during: part(&[0.1, 0.3, high]),
        after: part(&[0.2, 0.2]),
        steps: vec![0.5],
        builds: 2,
    });
    let text = Row::new("made", 128, "undo", &runs).to_string();
    let words: Vec<&str> = text.split_whitespace().collect();
    assert_eq!(words[..4], ["made", "128", "undo", "|"]);
    assert_eq!(
        words[4..11],
        ["30.0", "80.0", "80.0", "(40.0-120.0)", "40.0", "30.0", "1"]
    );
    assert!(text.ends_with("| audio=50.0/50.0"), "{text}");
    assert_eq!(quantile([], 0.5), 0.0);
}
