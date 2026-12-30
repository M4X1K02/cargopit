use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use cargopit_config::shaker_trace::{self, Stream};

const MAX_REPLY_BYTES: u64 = 1024 * 1024;
const STATUS_ROWS: u16 = 1;
const STREAM_ROWS: u16 = 4;

#[derive(Clone, Default)]
struct Snapshot {
    streams: Vec<Stream>,
    online: bool,
}

pub(crate) struct Monitor {
    request: Sender<Option<u32>>,
    result: Receiver<Option<Vec<Stream>>>,
    requested_slot: Option<u64>,
    pending: bool,
    live: Snapshot,
    frozen: Option<Snapshot>,
    selected: usize,
}

impl Monitor {
    pub(crate) fn rows(&self) -> u16 {
        if self.streams().is_empty() {
            STATUS_ROWS
        } else {
            STREAM_ROWS
        }
    }

    pub(crate) fn new(paused: bool) -> Self {
        let (request, work) = mpsc::channel();
        let (reply, result) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(pid) = work.recv() {
                if reply.send(read_trace(pid)).is_err() {
                    break;
                }
            }
        });
        Self {
            request,
            result,
            requested_slot: None,
            pending: false,
            live: Snapshot::default(),
            frozen: paused.then(Snapshot::default),
            selected: 0,
        }
    }

    pub(crate) fn update(&mut self, slot: u64, test_pid: Option<u32>) {
        if let Ok(result) = self.result.try_recv() {
            match result {
                Some(streams) => {
                    self.live = Snapshot {
                        streams,
                        online: true,
                    }
                }
                None => self.live.online = false,
            }
            self.pending = false;
        }
        if self.pending || self.requested_slot == Some(slot) {
            return;
        }
        self.requested_slot = Some(slot);
        self.pending = self.request.send(test_pid).is_ok();
    }

    pub(crate) fn set_paused(&mut self, paused: bool) {
        self.frozen = paused.then(|| self.live.clone());
    }

    fn displayed(&self) -> &Snapshot {
        self.frozen.as_ref().unwrap_or(&self.live)
    }

    pub(crate) fn streams(&self) -> &[Stream] {
        &self.displayed().streams
    }

    pub(crate) fn online(&self) -> bool {
        self.displayed().online
    }

    pub(crate) fn selection(&self) -> usize {
        let length = self.streams().len();
        self.selected.min(length.saturating_sub(1))
    }

    pub(crate) fn cycle(&mut self, forward: bool) {
        let length = self.streams().len();
        if length == 0 {
            return;
        }
        let index = self.selection();
        self.selected = if forward {
            (index + 1) % length
        } else {
            (index + length - 1) % length
        };
    }

    #[cfg(test)]
    pub(crate) fn set_test_streams(&mut self, streams: Vec<Stream>) {
        self.live = Snapshot {
            streams,
            online: true,
        };
    }
}

fn read_trace(test_pid: Option<u32>) -> Option<Vec<Stream>> {
    let stream = UnixStream::connect(shaker_trace::socket_path(test_pid)).ok()?;
    stream
        .set_read_timeout(Some(shaker_trace::SOCKET_TIMEOUT))
        .ok()?;
    serde_json::from_reader(stream.take(MAX_REPLY_BYTES)).ok()
}
