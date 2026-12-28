//! [`ThreadClipboard`] — the [`ClipboardAccess`] adapter: the clipboard on its
//! own threads (`ADR-0019`, `ADR-0033`).
//!
//! Reading and writing have a thread and a clipboard each, so that a program
//! which never answers a read holds up later pastes and nothing else.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use clipboard::{Clipboard, ClipboardError, ClipboardText};
use ui::{CutRequest, EditTicket};

use crate::application::clipboard_access::{ClipboardAccess, ClipboardReply};

/// How long closing waits for each thread: enough to hand the text over to a
/// clipboard manager, short enough that a silent program cannot hold Alloy open.
const CLOSING_WAIT: Duration = Duration::from_millis(500);

/// What the writing thread is asked to do.
enum Write {
    Copy(ClipboardText),
    Cut(CutRequest),
}

/// The clipboard behind two worker threads.
pub struct ThreadClipboard {
    // The reader is declared first and so closed first: the writer's clipboard
    // must be the last one alive for `arboard` to hand its text over on X11.
    reader: Worker<EditTicket>,
    writer: Worker<Write>,
    replies: Receiver<ClipboardReply>,
}

impl ThreadClipboard {
    /// Runs `reader` and `writer`, two handles on the same clipboard.
    ///
    /// # Errors
    ///
    /// [`std::io::Error`] when a thread cannot be started.
    pub fn spawn(
        mut reader: Box<dyn Clipboard>,
        mut writer: Box<dyn Clipboard>,
    ) -> std::io::Result<Self> {
        let (answer, replies) = channel();
        let written = answer.clone();
        let reader = Worker::spawn("alloy-clipboard-read", move |ticket| {
            let outcome = reader.read_text();
            // A closed inbox means the session ended.
            let _ = answer.send(ClipboardReply::Paste { ticket, outcome });
        })?;
        let writer = Worker::spawn("alloy-clipboard-write", move |job| match job {
            Write::Copy(text) => {
                if let Err(error) = writer.write_text(&text) {
                    tracing::warn!(%error, "the clipboard did not take the copied text");
                }
            }
            Write::Cut(cut) => {
                let outcome = writer.write_text(cut.text());
                let _ = written.send(ClipboardReply::Cut { cut, outcome });
            }
        })?;
        Ok(Self {
            reader,
            writer,
            replies,
        })
    }
}

impl ClipboardAccess for ThreadClipboard {
    fn copy(&self, text: ClipboardText) -> Result<(), ClipboardError> {
        self.writer.send(Write::Copy(text))
    }

    fn request_cut(&self, cut: CutRequest) -> Result<(), ClipboardError> {
        self.writer.send(Write::Cut(cut))
    }

    fn request_paste(&self, ticket: EditTicket) {
        if let Err(error) = self.reader.send(ticket) {
            tracing::warn!(%error, "the clipboard cannot be read");
        }
    }

    fn next_reply(&self) -> Option<ClipboardReply> {
        self.replies.try_recv().ok()
    }
}

/// One thread taking jobs in order. Dropping it lets the thread finish what it
/// holds, waiting [`CLOSING_WAIT`] at most.
struct Worker<J> {
    jobs: Option<Sender<J>>,
    finished: Receiver<()>,
}

impl<J: Send + 'static> Worker<J> {
    fn spawn(name: &str, mut run: impl FnMut(J) + Send + 'static) -> std::io::Result<Self> {
        let (jobs, queue) = channel::<J>();
        let (done, finished) = channel();
        thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                queue.into_iter().for_each(&mut run);
                // The clipboard must be gone before closing is reported.
                drop(run);
                let _ = done.send(());
            })?;
        Ok(Self {
            jobs: Some(jobs),
            finished,
        })
    }

    fn send(&self, job: J) -> Result<(), ClipboardError> {
        let gone = || ClipboardError::Unavailable {
            reason: "the clipboard thread ended".to_owned(),
        };
        let jobs = self.jobs.as_ref().ok_or_else(gone)?;
        jobs.send(job).map_err(|_| gone())
    }
}

impl<J> Drop for Worker<J> {
    fn drop(&mut self) {
        self.jobs = None;
        if self.finished.recv_timeout(CLOSING_WAIT) == Err(RecvTimeoutError::Timeout) {
            tracing::warn!("a clipboard thread did not finish in time");
        }
    }
}

#[cfg(test)]
mod tests;
