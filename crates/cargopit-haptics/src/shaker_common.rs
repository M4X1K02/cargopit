//! Limits and scales shared by every bass-shaker effect detector.
//!
//! Keeping these in one place avoids copy-pasting the same constant into each
//! detector module; every detector's settings validation reads them from here.

/// Highest carrier frequency any effect may request. Shaker tones stay inside
/// the audible sink range, so each detector rejects a configured frequency
/// above this ceiling.
pub(crate) const MAX_FREQUENCY_HZ: f64 = 20_000.0;

/// Divisor that turns a `*_percent` field (0..=100) into the 0..1 fraction the
/// effect math uses. Naming the scale keeps percent handling DRY across the
/// detectors that accept percent inputs (localization, sensitivity, ramp floor,
/// speed percent, curvature).
pub(crate) const PERCENT_SCALE: f64 = 100.0;
