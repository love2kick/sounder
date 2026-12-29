//! The worker thread of the archive: it makes the texts, writes the versions and thins them.
//!
//! The thread that owns the project gives an [`Order`] and never waits for the disk. The orders
//! run one after the other. The end of the program waits for them with a time limit.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use sounder_core::wake::Wake;
use sounder_model::project_file::ProjectId;

use super::facts::{Facts, Reason, clean_name, unix_now};
use super::files::{Archive, read_file};
use super::thinning::thin;

/// The work that gives a project file text on another thread.
pub type TextMaker = Box<dyn FnOnce() -> Result<String, String> + Send>;

/// A state of a project for the archive.
pub struct Snapshot {
    /// The ID of the project.
    pub id: ProjectId,
    /// What the version tells about itself. The writer sets `unsaved`.
    pub facts: Facts,
    /// Makes the text of the project with the paths for the folder of its file.
    pub text: TextMaker,
    /// The text of the last save or open.
    pub saved: Arc<str>,
    /// The text that this Sounder makes of the same state, if the text of the version is the
    /// text of a file that an older Sounder wrote.
    pub same: Option<Arc<str>>,
    /// The size limit of the archive in bytes.
    pub limit: u64,
}

/// A piece of work for the archive.
pub enum Order {
    /// Write a version if the project changed since its newest version.
    Write(Snapshot),
    /// Give a version this name, or take its name away.
    Rename(PathBuf, String),
    /// Delete a version.
    Delete(PathBuf),
    /// Delete all versions of all projects.
    Empty,
}

/// What the archive did with an [`Order`].
#[derive(Debug)]
pub struct Done {
    /// The reason of a version, or `None` for another order.
    pub reason: Option<Reason>,
    /// The version of a [`Snapshot`]: the new one, or the one that has the same state. `None`: the
    /// order needs no version.
    pub result: Result<Option<PathBuf>, String>,
}

/// The last state that is in the archive.
struct Known {
    id: ProjectId,
    file: Option<PathBuf>,
    text: Arc<str>,
    /// The version with this state.
    path: PathBuf,
}

/// Runs the orders on the thread that it lives on.
struct Clerk {
    archive: Archive,
    known: Option<Known>,
}

/// The way to the [`Clerk`].
enum Place {
    /// The calling thread runs the orders: the tests need no wait.
    Here(Clerk),
    /// The worker thread runs them. It ends with this value.
    Worker(Sender<(Order, Sender<Done>)>),
}

/// The archive with its worker thread.
pub struct ArchiveWriter {
    place: Place,
    replies: (Sender<Done>, Receiver<Done>),
    /// The orders without an answer that [`Self::poll`] gave.
    open: usize,
}

impl ArchiveWriter {
    /// Start the worker of `archive`. It calls `wake` after each order. With `here`, the calling
    /// thread runs the orders.
    pub fn new(archive: Archive, wake: Wake, here: bool) -> Self {
        let clerk = Clerk {
            archive,
            known: None,
        };
        let place = if here {
            Place::Here(clerk)
        } else {
            Place::Worker(start(clerk, wake))
        };
        Self {
            place,
            replies: mpsc::channel(),
            open: 0,
        }
    }

    /// Give an order. [`Self::poll`] gives its answer later.
    pub fn send(&mut self, order: Order) {
        self.open += 1;
        let reply = self.replies.0.clone();
        self.order(order, reply);
    }

    /// Give an order and wait for its answer, at most `limit`.
    pub fn send_and_wait(&mut self, order: Order, limit: Duration) -> Done {
        let (reply, answer) = mpsc::channel();
        self.order(order, reply);
        answer.recv_timeout(limit).unwrap_or_else(|_| Done {
            reason: None,
            result: Err("the write takes too long".to_owned()),
        })
    }

    fn order(&mut self, order: Order, reply: Sender<Done>) {
        match &mut self.place {
            Place::Here(clerk) => {
                let _ = reply.send(clerk.run(order));
            }
            Place::Worker(orders) => {
                if let Err(mpsc::SendError((_, reply))) = orders.send((order, reply)) {
                    let result = Err("the worker of the archive stopped".to_owned());
                    let _ = reply.send(Done {
                        reason: None,
                        result,
                    });
                }
            }
        }
    }

    /// Give the answer of a finished order.
    pub fn poll(&mut self) -> Option<Done> {
        let done = self.replies.1.try_recv().ok()?;
        self.open -= 1;
        Some(done)
    }

    /// Wait until all orders are done, at most `limit`. Give their answers. An answer that is
    /// missing did not come in time.
    pub fn finish(&mut self, limit: Duration) -> Vec<Done> {
        let start = Instant::now();
        let mut answers = Vec::new();
        while self.open > 0 {
            let rest = limit.saturating_sub(start.elapsed());
            let Ok(done) = self.replies.1.recv_timeout(rest) else {
                break;
            };
            self.open -= 1;
            answers.push(done);
        }
        answers
    }

    /// Tell if an order is not done.
    pub fn is_busy(&self) -> bool {
        self.open > 0
    }
}

/// Start the thread that runs the orders with `clerk`.
fn start(mut clerk: Clerk, wake: Wake) -> Sender<(Order, Sender<Done>)> {
    let (orders, receiver) = mpsc::channel::<(Order, Sender<Done>)>();
    let work = move || {
        for (order, reply) in receiver {
            // The program can have ended its wait.
            let _ = reply.send(clerk.run(order));
            wake.wake();
        }
    };
    let thread = thread::Builder::new().name("sounder-archive".into());
    if let Err(error) = thread.spawn(work) {
        tracing::warn!(%error, "No thread for the archive");
    }
    orders
}

impl Clerk {
    fn run(&mut self, order: Order) -> Done {
        let none = |result: io::Result<()>| Done {
            reason: None,
            result: result.map(|()| None).map_err(|e| e.to_string()),
        };
        match order {
            Order::Write(snapshot) => Done {
                reason: Some(snapshot.facts.reason),
                result: self.write(snapshot),
            },
            Order::Rename(path, name) => none(self.archive.rename(&path, clean_name(&name))),
            Order::Delete(path) => none(self.archive.delete(&path)),
            Order::Empty => none(self.archive.empty()),
        }
    }

    /// Write a version, or give the newest version if it has the same state.
    fn write(&mut self, snapshot: Snapshot) -> Result<Option<PathBuf>, String> {
        let Snapshot {
            id,
            mut facts,
            text,
            saved,
            same,
            limit,
        } = snapshot;
        let text: Arc<str> = text()?.into();
        let reason = facts.reason;
        // A person or a replace needs its own version, also of the same state.
        let own = matches!(reason, Reason::ByHand | Reason::BeforeReplace);
        if facts.file.is_none() && !own && *text == *saved {
            // A new project, a template or an opened version that nobody changed.
            return Ok(None);
        }
        facts.unsaved = reason == Reason::Close && *text != *saved;
        facts.name = facts.name.as_deref().and_then(clean_name);
        if !own && let Some(path) = self.version_with(id, &facts, &text) {
            self.keep(id, &facts, same.unwrap_or(text), path.clone());
            return Ok(Some(path));
        }
        let written = self.archive.write(id, &facts, &text);
        let path = written.map_err(|e| {
            let folder = self.archive.dir().display();
            format!("Cannot write into {folder}: {e}")
        })?;
        self.keep(id, &facts, same.unwrap_or(text), path.clone());
        thin(&self.archive, id, &path, limit, unix_now());
        Ok(Some(path))
    }

    /// Give the newest version of the project file if it has the state `text`. A version from
    /// before does not tell that the person closed the project without a save: then `None`.
    fn version_with(&self, id: ProjectId, facts: &Facts, text: &Arc<str>) -> Option<PathBuf> {
        if !facts.unsaved
            && let Some(known) = &self.known
            && known.id == id
            && known.file == facts.file
            && known.text == *text
            && known.path.is_file()
        {
            return Some(known.path.clone());
        }
        let entries = self.archive.entries_of(id);
        let newest = entries.into_iter().find(|entry| {
            let known = entry.facts.as_ref();
            known.is_some_and(|known| known.is_of(facts.file.as_deref()))
        })?;
        let (old, old_text) = read_file(&newest.path).ok()?;
        ((old.unsaved || !facts.unsaved) && *old_text == **text).then_some(newest.path)
    }

    fn keep(&mut self, id: ProjectId, facts: &Facts, text: Arc<str>, path: PathBuf) {
        self.known = Some(Known {
            id,
            file: facts.file.clone(),
            text,
            path,
        });
    }
}
