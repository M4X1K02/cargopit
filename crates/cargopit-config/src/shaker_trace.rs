//! Read-only shaker diagnostics shared by the host and Telemetry view.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{keys, paths};

pub const SAMPLE_MS: u64 = 250;
pub const WINDOW_SECONDS: u64 = 20;
pub const WINDOW_SLOTS: u64 = Duration::from_secs(WINDOW_SECONDS).as_millis() as u64 / SAMPLE_MS;
pub const COMMAND_AMPLITUDE_UNITY: u32 = 100;
pub const SOCKET_TIMEOUT: Duration = Duration::from_millis(100);
const SOCKET_NAME: &str = "cargopit-shaker.sock";
const TEST_SOCKET_PREFIX: &str = "cargopit-shaker-test-";
const SOCKET_SUFFIX: &str = ".sock";

pub fn socket_path(test_pid: Option<u32>) -> PathBuf {
    let dir = std::env::var_os(keys::ENV_XDG_RUNTIME_DIR)
        .filter(|value| !value.is_empty())
        .map_or_else(
            || paths::cache_home().join(keys::CACHE_DIR_NAME),
            PathBuf::from,
        );
    let name = match test_pid {
        Some(pid) => format!("{TEST_SOCKET_PREFIX}{pid}{SOCKET_SUFFIX}"),
        None => SOCKET_NAME.to_owned(),
    };
    dir.join(name)
}

/// Both processes use the same OS clock so graph columns line up.
pub fn current_slot() -> u64 {
    let ms = crate::clock::system_monotonic().as_millis() as u64;
    ms / SAMPLE_MS
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub slot: u64,
    pub hz: f64,
    pub amplitude: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stream {
    pub node: String,
    pub sink: String,
    pub volume_percent: i64,
    pub connected: bool,
    pub points: Vec<Point>,
}

pub struct Peaks(VecDeque<Point>);

impl Default for Peaks {
    fn default() -> Self {
        Self(VecDeque::with_capacity(WINDOW_SLOTS as usize))
    }
}

impl Peaks {
    pub fn record(&mut self, slot: u64, hz: f64, amplitude: u32) {
        let (hz, amplitude) = if hz.is_finite() && hz > 0.0 && amplitude > 0 {
            (hz, amplitude)
        } else {
            (0.0, 0)
        };
        let point = Point {
            slot,
            hz,
            amplitude,
        };
        if let Some(last) = self.0.back_mut().filter(|last| last.slot == slot) {
            if amplitude >= last.amplitude {
                *last = point;
            }
            return;
        }
        let oldest = oldest_slot(slot);
        while self.0.front().is_some_and(|point| point.slot < oldest) {
            self.0.pop_front();
        }
        self.0.push_back(point);
    }

    pub fn points(&self, slot: u64) -> Vec<Point> {
        let oldest = oldest_slot(slot);
        self.0
            .iter()
            .filter(|point| point.slot >= oldest)
            .copied()
            .collect()
    }
}

pub fn oldest_slot(end: u64) -> u64 {
    end.saturating_sub(WINDOW_SLOTS - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_hit_keeps_its_peak_and_frequency_after_the_tone_ends() {
        let mut peaks = Peaks::default();
        peaks.record(1, 0.0, 0);
        peaks.record(1, 45.0, 50);
        peaks.record(1, 70.0, 30);
        peaks.record(1, 0.0, 0);
        peaks.record(2, 0.0, 0);
        assert_eq!(
            peaks.points(2),
            [
                Point {
                    slot: 1,
                    hz: 45.0,
                    amplitude: 50
                },
                Point {
                    slot: 2,
                    hz: 0.0,
                    amplitude: 0
                },
            ]
        );
        assert!(peaks.points(WINDOW_SLOTS + 2).is_empty());
    }
}
