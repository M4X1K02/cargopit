//! A passive socket for reading the last 20 seconds of shaker commands.

use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use cargopit_config::shaker_trace::{self as wire, Stream};
use cargopit_devices::sound::SharedShaker;
use cargopit_devices::transport::ShakerRequest;

use crate::control::{self, ControlStart};

pub struct Source {
    pub request: ShakerRequest,
    pub voice: SharedShaker,
}

pub struct Server {
    path: PathBuf,
    listener: Arc<UnixListener>,
    sources: Arc<Mutex<Vec<Source>>>,
    worker: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(test_pid: Option<u32>) -> Option<Self> {
        Self::bind(wire::socket_path(test_pid))
    }

    fn bind(path: PathBuf) -> Option<Self> {
        std::fs::create_dir_all(path.parent()?).ok()?;
        let ControlStart::Ready(listener) = control::start(path.to_str()?) else {
            return None;
        };
        listener.set_nonblocking(false).ok()?;
        let listener = Arc::new(listener);
        let sources = Arc::new(Mutex::new(Vec::new()));
        let acceptor = Arc::clone(&listener);
        let shared = Arc::clone(&sources);
        let worker = thread::spawn(move || serve(&acceptor, &shared));
        Some(Self {
            path,
            listener,
            sources,
            worker: Some(worker),
        })
    }

    pub fn set_sources(&self, sources: Vec<Source>) {
        *self.sources.lock().unwrap_or_else(|err| err.into_inner()) = sources;
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        // Wake accept even if the runtime directory has already been removed.
        // The listener owns the descriptor until after the worker exits.
        let _ = unsafe { libc::shutdown(self.listener.as_raw_fd(), libc::SHUT_RDWR) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn serve(listener: &UnixListener, sources: &Mutex<Vec<Source>>) {
    while let Ok((mut client, _)) = listener.accept() {
        let streams = snapshot(sources);
        let _ = client.set_write_timeout(Some(wire::SOCKET_TIMEOUT));
        if let Ok(bytes) = serde_json::to_vec(&streams) {
            let _ = client.write_all(&bytes);
        }
    }
}

fn snapshot(sources: &Mutex<Vec<Source>>) -> Vec<Stream> {
    let slot = wire::current_slot();
    let sources = sources.lock().unwrap_or_else(|err| err.into_inner());
    sources
        .iter()
        .map(|source| {
            let voice = source.voice.lock().unwrap_or_else(|err| err.into_inner());
            Stream {
                node: source.request.node.clone(),
                sink: source.request.sink.clone(),
                volume_percent: source.request.volume_percent,
                connected: voice.connected(),
                points: voice.command_trace(slot),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cargopit_devices::clock::VirtualClock;
    use cargopit_devices::haptic::{HapticSettings, VibrationEffect};
    use cargopit_devices::sound::ShakerVoice;
    use cargopit_devices::telemetry::Telemetry;
    use std::os::unix::net::UnixStream;

    #[test]
    fn socket_exposes_the_gear_command_and_clears_on_release() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trace.sock");
        let server = Server::bind(path.clone()).unwrap();
        let mut voice = ShakerVoice::new(
            HapticSettings {
                effect: VibrationEffect::GearShift,
                frequency: 45,
                amplitude: wire::COMMAND_AMPLITUDE_UNITY,
                duration: 0.125,
                ..HapticSettings::default()
            },
            2,
            0.0,
        );
        voice.enable_command_trace();
        let mut frame = Telemetry::new();
        frame.set_gear(2);
        voice.update(&frame, &VirtualClock::new()).unwrap();
        server.set_sources(vec![Source {
            request: ShakerRequest {
                sink: "fake-sink".into(),
                node: "cargopit.Gear".into(),
                stream_name: "Gear".into(),
                effect_name: "Gear".into(),
                tyre_name: None,
                volume_percent: 40,
                channels: 2,
                mask: 3,
                gear: true,
            },
            voice: Arc::new(Mutex::new(voice)),
        }]);
        let read = || -> Vec<Stream> {
            serde_json::from_reader(UnixStream::connect(&path).unwrap()).unwrap()
        };
        let trace = read();
        assert_eq!(trace[0].sink, "fake-sink");
        assert_eq!(trace[0].volume_percent, 40);
        assert_eq!(trace[0].points[0].hz, 45.0);
        assert!(trace[0].points[0].amplitude > 0);
        server.set_sources(Vec::new());
        assert!(read().is_empty());
        drop(server);
        assert!(!path.exists());
    }

    #[test]
    fn shutdown_wakes_the_listener_after_the_socket_is_unlinked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trace.sock");
        let server = Server::bind(path.clone()).unwrap();
        std::fs::remove_file(path).unwrap();
        drop(server);
    }
}
