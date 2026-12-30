//! Persistent telemetry calibration, independent of seat-response audio EQ.

use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::config;

const FORMAT_VERSION: u32 = 1;
const WHEEL_COUNT: usize = 4;
const DEFAULT_SENSITIVITY: f64 = 1.0;
pub const MAX_SENSITIVITY: f64 = 2.0;

/// The peak magnitude and number of valid observations for one telemetry signal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearnedRange {
    pub peak: f64,
    pub samples: u64,
}

impl LearnedRange {
    fn observe(&mut self, value: Option<f64>) {
        let Some(value) = value.filter(|value| value.is_finite()) else {
            return;
        };
        self.peak = self.peak.max(value.abs());
        self.samples = self.samples.saturating_add(1);
    }

    /// Returns None until a nonzero reference has been learned.
    pub fn normalize(&self, value: f64, sensitivity: f64) -> Option<f64> {
        if !value.is_finite()
            || !sensitivity.is_finite()
            || !self.peak.is_finite()
            || self.peak <= 0.0
        {
            return None;
        }
        Some((value.abs() / self.peak * sensitivity.clamp(0.0, MAX_SENSITIVITY)).clamp(0.0, 1.0))
    }

    fn valid(&self) -> bool {
        self.peak.is_finite() && self.peak >= 0.0 && (self.samples > 0 || self.peak == 0.0)
    }
}

#[derive(Clone, Debug, Default)]
pub struct CalibrationSample {
    pub wheel_speed: [Option<f64>; WHEEL_COUNT],
    pub slip: [Option<f64>; WHEEL_COUNT],
    pub suspension: [Option<f64>; WHEEL_COUNT],
    pub rpm: Option<f64>,
    pub roll: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    pub game: String,
    pub car: String,
    pub frozen: bool,
    pub sensitivity: f64,
    pub wheel_speed: [LearnedRange; WHEEL_COUNT],
    pub slip: [LearnedRange; WHEEL_COUNT],
    pub suspension: [LearnedRange; WHEEL_COUNT],
    pub rpm: LearnedRange,
    pub roll: LearnedRange,
}

impl Calibration {
    pub fn new(game: String, car: String) -> Self {
        Self {
            game,
            car,
            frozen: false,
            sensitivity: DEFAULT_SENSITIVITY,
            wheel_speed: [LearnedRange::default(); WHEEL_COUNT],
            slip: [LearnedRange::default(); WHEEL_COUNT],
            suspension: [LearnedRange::default(); WHEEL_COUNT],
            rpm: LearnedRange::default(),
            roll: LearnedRange::default(),
        }
    }

    pub fn observe(&mut self, sample: &CalibrationSample) {
        if self.frozen {
            return;
        }
        observe_wheels(&mut self.wheel_speed, &sample.wheel_speed);
        observe_wheels(&mut self.slip, &sample.slip);
        observe_wheels(&mut self.suspension, &sample.suspension);
        self.rpm.observe(sample.rpm);
        self.roll.observe(sample.roll);
    }

    pub fn reset(&mut self) {
        self.wheel_speed = [LearnedRange::default(); WHEEL_COUNT];
        self.slip = [LearnedRange::default(); WHEEL_COUNT];
        self.suspension = [LearnedRange::default(); WHEEL_COUNT];
        self.rpm = LearnedRange::default();
        self.roll = LearnedRange::default();
    }

    fn valid(&self) -> bool {
        !self.game.trim().is_empty()
            && !self.car.trim().is_empty()
            && self.sensitivity.is_finite()
            && (0.0..=MAX_SENSITIVITY).contains(&self.sensitivity)
            && self
                .wheel_speed
                .iter()
                .chain(&self.slip)
                .chain(&self.suspension)
                .all(LearnedRange::valid)
            && self.rpm.valid()
            && self.roll.valid()
    }
}

fn observe_wheels(ranges: &mut [LearnedRange; WHEEL_COUNT], values: &[Option<f64>; WHEEL_COUNT]) {
    for (range, value) in ranges.iter_mut().zip(values) {
        range.observe(*value);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationBook {
    version: u32,
    pub entries: Vec<Calibration>,
}

impl Default for CalibrationBook {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            entries: Vec::new(),
        }
    }
}

impl CalibrationBook {
    pub fn find(&self, game: &str, car: &str) -> Option<&Calibration> {
        self.entries
            .iter()
            .find(|entry| entry.game == game && entry.car == car)
    }

    pub fn find_mut(&mut self, game: &str, car: &str) -> Option<&mut Calibration> {
        self.entries
            .iter_mut()
            .find(|entry| entry.game == game && entry.car == car)
    }

    pub fn get_or_insert(&mut self, game: &str, car: &str) -> &mut Calibration {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.game == game && entry.car == car)
            .unwrap_or_else(|| {
                self.entries
                    .push(Calibration::new(game.to_owned(), car.to_owned()));
                self.entries.len() - 1
            });
        &mut self.entries[index]
    }

    fn validate(&self) -> Result<()> {
        if self.version != FORMAT_VERSION {
            bail!("unsupported telemetry calibration version {}", self.version);
        }
        for (index, entry) in self.entries.iter().enumerate() {
            if !entry.valid()
                || self.entries[..index]
                    .iter()
                    .any(|other| other.game == entry.game && other.car == entry.car)
            {
                bail!("invalid or duplicate telemetry calibration entry");
            }
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let contents = match std::fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default())
            }
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        };
        let book: Self = serde_json::from_str(&contents).context("parse telemetry calibration")?;
        book.validate()?;
        Ok(book)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        config::atomic_write(path, &serde_json::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_distinct_games_and_cars_freezes_resets_and_persists() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("calibration.json");
        let mut book = CalibrationBook::load(&path).unwrap();
        let entry = book.get_or_insert("game", "car");
        let sample = CalibrationSample {
            rpm: Some(8000.0),
            slip: [Some(0.5), None, None, None],
            ..CalibrationSample::default()
        };
        entry.observe(&sample);
        entry.observe(&CalibrationSample {
            rpm: Some(f64::NAN),
            ..CalibrationSample::default()
        });
        assert_eq!(entry.rpm.samples, 1);
        assert_eq!(entry.rpm.normalize(4000.0, entry.sensitivity), Some(0.5));
        assert_eq!(entry.slip[1].normalize(0.0, entry.sensitivity), None);
        entry.frozen = true;
        entry.observe(&CalibrationSample {
            rpm: Some(12000.0),
            ..CalibrationSample::default()
        });
        assert_eq!(entry.rpm.peak, 8000.0);
        book.get_or_insert("game", "other")
            .observe(&CalibrationSample {
                rpm: Some(6000.0),
                ..CalibrationSample::default()
            });
        book.save(&path).unwrap();
        let mut loaded = CalibrationBook::load(&path).unwrap();
        assert_eq!(loaded, book);
        let reset = loaded.get_or_insert("game", "car");
        reset.reset();
        assert!(reset.frozen);
        assert_eq!(reset.rpm, LearnedRange::default());
        assert_eq!(loaded.find("game", "other").unwrap().rpm.peak, 6000.0);
    }

    #[test]
    fn invalid_or_duplicate_entries_are_rejected_before_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calibration.json");
        let mut book = CalibrationBook::default();
        book.entries
            .push(Calibration::new("game".into(), "car".into()));
        book.entries.push(book.entries[0].clone());
        assert!(book.save(&path).is_err());
        assert!(!path.exists());
    }
}
