//! The output of a session: the scrollback and the live stream.
//!
//! The two belong together. A chunk is recorded in the scrollback *before*
//! it is published, so a client that connects at that very moment cannot
//! miss it. The rule lives here, next to the code that obeys it, and the
//! handlers ask this module for a snapshot instead of reaching into the
//! history of the session.
//!
//! The interface is small: record, subscribe, snapshot, recover.

use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::sync::broadcast;

/// A piece of output, with the sequence that orders it.
#[derive(Clone, Debug)]
pub struct OutputChunk {
    pub seq: u64,
    pub data: Vec<u8>,
}

/// The scrollback of a session.
pub struct SessionHistory {
    pub data: VecDeque<u8>,
    pub last_seq: u64,
}

/// The output of a session.
#[derive(Clone)]
pub struct SessionOutput {
    history: Arc<Mutex<SessionHistory>>,
    tx: broadcast::Sender<OutputChunk>,
}

impl SessionOutput {
    /// A new output with an empty scrollback.
    ///
    /// The receiver comes with it: the reader of the PTY needs the stream
    /// before the session exists.
    pub fn new() -> (Self, broadcast::Receiver<OutputChunk>) {
        let (tx, rx) = broadcast::channel(4096);
        let output = Self {
            history: Arc::new(Mutex::new(SessionHistory {
                data: VecDeque::with_capacity(crate::session::MAX_HISTORY_BYTES),
                last_seq: 0,
            })),
            tx,
        };
        (output, rx)
    }

    /// Records a chunk in the scrollback and publishes it.
    ///
    /// The order is the invariant of the whole protocol: the chunk is in the
    /// scrollback before it reaches the stream, so the history of a session
    /// is always a superset of what its clients have seen.
    pub fn record(&self, chunk: OutputChunk) {
        {
            let mut history = self.history.lock();
            history.data.extend(&chunk.data);
            history.last_seq = chunk.seq;
            if history.data.len() > crate::session::MAX_HISTORY_BYTES {
                let trim = history.data.len() - crate::session::MAX_HISTORY_BYTES;
                history.data.drain(0..trim);
            }
        }

        let _ = self.tx.send(chunk);
    }

    /// Pre-populates the scrollback buffer (e.g. from a restored session snapshot)
    /// before the new PTY begins streaming live output.
    pub fn seed_history(&self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let mut history = self.history.lock();
        history.data.extend(data);
        if history.data.len() > crate::session::MAX_HISTORY_BYTES {
            let trim = history.data.len() - crate::session::MAX_HISTORY_BYTES;
            history.data.drain(0..trim);
        }
        history.last_seq = history.last_seq.saturating_add(1);
    }

    /// Returns the last recorded sequence number so restarted PTY instances
    /// continue monotonically instead of resetting to 0.
    pub fn last_seq(&self) -> u64 {
        self.history.lock().last_seq
    }

    /// Subscribes to the live stream.
    pub fn subscribe(&self) -> broadcast::Receiver<OutputChunk> {
        self.tx.subscribe()
    }

    /// The scrollback and the sequence it ends at.
    ///
    /// This is what a client receives when it connects: the history first,
    /// the live stream after it.
    pub fn snapshot(&self) -> (Vec<u8>, u64) {
        let mut history = self.history.lock();
        (history.data.make_contiguous().to_vec(), history.last_seq)
    }

    /// The payload that brings a client that missed chunks back in line.
    ///
    /// The screen is cleared first: the history is the whole truth, and the
    /// client has to start from it.
    pub fn recovery(&self) -> (Vec<u8>, u64) {
        let (data, seq) = self.snapshot();
        let mut payload = Vec::with_capacity(data.len() + 7);
        payload.extend_from_slice(b"\x1b[2J\x1b[H");
        payload.extend_from_slice(&data);
        (payload, seq)
    }

    /// The raw scrollback, for the export.
    pub fn raw(&self) -> Vec<u8> {
        let mut history = self.history.lock();
        history.data.make_contiguous().to_vec()
    }

    /// The lock of the scrollback.
    ///
    /// Only for the tests that hold the scrollback to prove the order of the
    /// protocol: nothing else may look inside.
    #[cfg(test)]
    pub fn history_lock(&self) -> parking_lot::MutexGuard<'_, SessionHistory> {
        self.history.lock()
    }
}
