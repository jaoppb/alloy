//! [`HistoryKeeper`] on a thread of its own, so that a slow disk never holds up
//! the event loop (ADR-0019).

use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use browser::SessionHistory;
use platform::StateStorage;

use crate::application::ports::HistoryKeeper;
use crate::infrastructure::history_file::HistoryFile;

enum Message {
    Keep(SessionHistory),
    /// The session ended normally.
    Close(SessionHistory),
}

/// Writes the latest history it was given. Dropped without
/// [`HistoryKeeper::close`], the session stays marked as running.
pub struct ThreadHistoryWriter {
    sender: Option<Sender<Message>>,
    worker: Option<JoinHandle<()>>,
}

impl ThreadHistoryWriter {
    /// Begins a session on `file` and starts the writer.
    ///
    /// # Errors
    ///
    /// The session could not be marked, or there is no thread.
    pub fn spawn<S>(mut file: HistoryFile<S>) -> io::Result<Self>
    where
        S: StateStorage + Send + 'static,
    {
        file.begin_session()?;
        let (sender, inbox) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("history".to_owned())
            .spawn(move || write(&mut file, &inbox))?;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
        })
    }

    fn send(&self, message: Message) {
        let sent = self.sender.as_ref().map(|sender| sender.send(message));
        if !matches!(sent, Some(Ok(()))) {
            tracing::warn!("the history writer is gone; nothing was saved");
        }
    }
}

impl HistoryKeeper for ThreadHistoryWriter {
    fn keep(&self, history: SessionHistory) {
        self.send(Message::Keep(history));
    }

    fn close(self: Box<Self>, history: SessionHistory) {
        self.send(Message::Close(history));
    }
}

/// Waits for what was sent to be written.
impl Drop for ThreadHistoryWriter {
    fn drop(&mut self) {
        drop(self.sender.take());
        if self
            .worker
            .take()
            .is_some_and(|worker| worker.join().is_err())
        {
            tracing::error!("the history writer panicked");
        }
    }
}

fn write<S: StateStorage>(file: &mut HistoryFile<S>, inbox: &Receiver<Message>) {
    while let Ok(first) = inbox.recv() {
        // Only the newest of what is waiting is worth writing; nothing follows
        // a close.
        let message = inbox.try_iter().last().unwrap_or(first);
        let (history, closing) = match message {
            Message::Keep(history) => (history, false),
            Message::Close(history) => (history, true),
        };
        report(file.save(history));
        if closing {
            report(file.end_session());
        }
    }
}

fn report(outcome: io::Result<()>) {
    if let Err(error) = outcome {
        tracing::warn!(%error, "the history was not saved");
    }
}
