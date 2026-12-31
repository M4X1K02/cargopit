//! Offline level gate for matched legacy and candidate PCM.
//!
//! This is only a measurement primitive: passing it does not authorize or
//! perform profile migration. Callers must supply representative cases and,
//! for new events, an appropriate synthetic legacy ceiling.

const MIN_RMS_RATIO: f64 = 0.891_250_938_133_745_6;
const MAX_RMS_RATIO: f64 = 1.122_018_454_301_963_3;

/// Select complete and final partial windows in which any channel's RMS is
/// above the supplied threshold. The returned mask has one value per PCM frame.
/// This describes activity only; callers still choose representative cases.
pub fn active_windows(
    interleaved: &[f64],
    channels: usize,
    window_frames: usize,
    rms_threshold: f64,
) -> Option<Vec<bool>> {
    if channels == 0
        || window_frames == 0
        || !interleaved.len().is_multiple_of(channels)
        || !rms_threshold.is_finite()
        || !(0.0..=1.0).contains(&rms_threshold)
        || interleaved
            .iter()
            .any(|sample| !sample.is_finite() || sample.abs() > 1.0)
    {
        return None;
    }
    let frames = interleaved.len() / channels;
    let mut mask = vec![false; frames];
    for (index, selected) in mask.chunks_mut(window_frames).enumerate() {
        let start = index * window_frames * channels;
        let samples = &interleaved[start..start + selected.len() * channels];
        selected.fill(window_active(
            samples,
            channels,
            selected.len(),
            rms_threshold,
        ));
    }
    Some(mask)
}

fn window_active(samples: &[f64], channels: usize, frames: usize, threshold: f64) -> bool {
    (0..channels).any(|channel| {
        let power: f64 = samples
            .iter()
            .skip(channel)
            .step_by(channels)
            .map(|sample| sample * sample)
            .sum();
        (power / frames as f64).sqrt() > threshold
    })
}

/// A matched channel of normalized PCM in [-1, 1]. The mask selects active
/// RMS samples; the peak ceiling applies to the whole case.
pub struct ChannelCase<'a> {
    pub legacy: &'a [f64],
    pub candidate: &'a [f64],
    pub active: &'a [bool],
}

pub struct ValidationCase<'a> {
    pub channels: &'a [ChannelCase<'a>],
}

/// A new event has no corresponding legacy active window. Its peak must stay
/// below a synthetic test of the same legacy effect on the same channel.
pub struct CeilingChannel<'a> {
    pub synthetic_legacy: &'a [f64],
    pub candidate: &'a [f64],
}

pub struct CeilingCase<'a> {
    pub channels: &'a [CeilingChannel<'a>],
}

#[derive(Debug, PartialEq, Eq)]
pub enum GateFailure {
    NoCases,
    MissingChannels { case: usize },
    ChannelCountMismatch { case: usize },
    InvalidSamples { case: usize, channel: usize },
    MissingBaseline { case: usize, channel: usize },
    SilentCandidate { case: usize, channel: usize },
    Infeasible { channel: usize },
    RmsMismatch { case: usize, channel: usize },
    PeakIncrease { case: usize, channel: usize },
}

struct Bounds {
    lower: f64,
    upper: f64,
}

/// Measurements from actual rendered output, after any trim and limiting.
#[derive(Debug, PartialEq)]
pub struct ChannelMeasurement {
    pub case: usize,
    pub channel: usize,
    pub rms_delta_db: f64,
    pub legacy_peak: f64,
    pub candidate_peak: f64,
}

fn validate_cases(cases: &[ValidationCase<'_>]) -> Result<usize, GateFailure> {
    let first = cases.first().ok_or(GateFailure::NoCases)?;
    let channels = first.channels.len();
    if channels == 0 {
        return Err(GateFailure::MissingChannels { case: 0 });
    }
    for (index, case) in cases.iter().enumerate() {
        if case.channels.len() != channels {
            return Err(GateFailure::ChannelCountMismatch { case: index });
        }
    }
    Ok(channels)
}

/// Verify already-rendered PCM; unlike trim fitting this makes no linearity
/// assumption about quantization or limiting. Case selection, routing and
/// downstream sink-level evidence must still be verified by the caller.
pub fn verify_rendered(
    cases: &[ValidationCase<'_>],
) -> Result<Vec<ChannelMeasurement>, GateFailure> {
    validate_cases(cases)?;
    let mut measurements = Vec::new();
    for (case, input) in cases.iter().enumerate() {
        for (channel, channel_case) in input.channels.iter().enumerate() {
            let measured = measure(channel_case, case, channel)?;
            let ratio = (measured.candidate_power / measured.legacy_power).sqrt();
            if !(MIN_RMS_RATIO..=MAX_RMS_RATIO).contains(&ratio) {
                return Err(GateFailure::RmsMismatch { case, channel });
            }
            if measured.candidate_peak > measured.legacy_peak {
                return Err(GateFailure::PeakIncrease { case, channel });
            }
            measurements.push(ChannelMeasurement {
                case,
                channel,
                rms_delta_db: 20.0 * ratio.log10(),
                legacy_peak: measured.legacy_peak,
                candidate_peak: measured.candidate_peak,
            });
        }
    }
    Ok(measurements)
}

/// Fit one nonnegative trim per channel, shared by every case. A match must
/// be within 1 dB RMS over each case's selected samples and must not exceed the legacy
/// maximum absolute sample in any case. Missing/silent baselines block the
/// result instead of treating muting a new event as migration eligibility.
pub fn fit_channel_trims(cases: &[ValidationCase<'_>]) -> Result<Vec<f64>, GateFailure> {
    fit_channel_trims_with_ceilings(cases, &[])
}

/// Fit shared trims against matched RMS/peak cases and new-event peak ceilings.
/// Ceiling cases do not impose an RMS target. Their indices in errors follow
/// the matched cases. At least one matched case must provide an RMS baseline.
pub fn fit_channel_trims_with_ceilings(
    cases: &[ValidationCase<'_>],
    ceilings: &[CeilingCase<'_>],
) -> Result<Vec<f64>, GateFailure> {
    let channels = validate_cases(cases)?;
    validate_ceiling_channels(ceilings, channels, cases.len())?;
    let mut trims = Vec::with_capacity(channels);
    for channel in 0..channels {
        let mut bounds = Bounds {
            lower: 0.0,
            upper: f64::INFINITY,
        };
        for (case, input) in cases.iter().enumerate() {
            intersect(&mut bounds, &input.channels[channel], case, channel)?;
        }
        for (case, input) in ceilings.iter().enumerate() {
            let (baseline_peak, candidate_peak) =
                ceiling_peaks(&input.channels[channel], cases.len() + case, channel)?;
            if candidate_peak > 0.0 {
                bounds.upper = bounds
                    .upper
                    .min(safe_peak_trim(baseline_peak, candidate_peak));
            }
        }
        if bounds.lower > bounds.upper {
            return Err(GateFailure::Infeasible { channel });
        }
        // The modeled limits are inclusive, but the eventual renderer uses
        // quantized samples. Prefer the interior so rounding at either limit
        // does not needlessly reject an otherwise feasible fit.
        trims.push(bounds.lower + (bounds.upper - bounds.lower) / 2.0);
    }
    Ok(trims)
}

/// Check rendered new-event PCM after trimming and limiting against synthetic
/// legacy peaks. The caller must ensure each synthetic case is for the same
/// effect, route and downstream processing as its candidate.
pub fn verify_rendered_ceilings(
    ceilings: &[CeilingCase<'_>],
    channels: usize,
) -> Result<(), GateFailure> {
    if channels == 0 {
        return Err(GateFailure::MissingChannels { case: 0 });
    }
    validate_ceiling_channels(ceilings, channels, 0)?;
    for (case, input) in ceilings.iter().enumerate() {
        for (channel, input) in input.channels.iter().enumerate() {
            let (baseline, candidate) = ceiling_peaks(input, case, channel)?;
            if candidate > baseline {
                return Err(GateFailure::PeakIncrease { case, channel });
            }
        }
    }
    Ok(())
}

fn validate_ceiling_channels(
    cases: &[CeilingCase<'_>],
    channels: usize,
    offset: usize,
) -> Result<(), GateFailure> {
    for (index, case) in cases.iter().enumerate() {
        if case.channels.len() != channels {
            return Err(GateFailure::ChannelCountMismatch {
                case: offset + index,
            });
        }
    }
    Ok(())
}

fn ceiling_peaks(
    input: &CeilingChannel<'_>,
    case: usize,
    channel: usize,
) -> Result<(f64, f64), GateFailure> {
    if input.synthetic_legacy.is_empty() || input.candidate.is_empty() {
        return Err(GateFailure::InvalidSamples { case, channel });
    }
    let mut peaks = [0.0_f64; 2];
    for (index, samples) in [input.synthetic_legacy, input.candidate].iter().enumerate() {
        for &sample in *samples {
            if !sample.is_finite() || sample.abs() > 1.0 {
                return Err(GateFailure::InvalidSamples { case, channel });
            }
            peaks[index] = peaks[index].max(sample.abs());
        }
    }
    if peaks[0] == 0.0 {
        return Err(GateFailure::MissingBaseline { case, channel });
    }
    Ok((peaks[0], peaks[1]))
}

fn safe_peak_trim(baseline: f64, candidate: f64) -> f64 {
    let mut trim = baseline / candidate;
    if trim * candidate > baseline {
        trim = f64::from_bits(trim.to_bits() - 1);
    }
    trim
}

fn intersect(
    bounds: &mut Bounds,
    input: &ChannelCase<'_>,
    case: usize,
    channel: usize,
) -> Result<(), GateFailure> {
    let measured = measure(input, case, channel)?;
    let peak_trim = safe_peak_trim(measured.legacy_peak, measured.candidate_peak);
    bounds.upper = bounds.upper.min(peak_trim);
    let rms_ratio = (measured.legacy_power / measured.candidate_power).sqrt();
    bounds.lower = bounds.lower.max(rms_ratio * MIN_RMS_RATIO);
    bounds.upper = bounds.upper.min(rms_ratio * MAX_RMS_RATIO);
    Ok(())
}

struct Measured {
    legacy_power: f64,
    candidate_power: f64,
    legacy_peak: f64,
    candidate_peak: f64,
}

fn measure(input: &ChannelCase<'_>, case: usize, channel: usize) -> Result<Measured, GateFailure> {
    let len = input.legacy.len();
    if len == 0 || input.candidate.len() != len || input.active.len() != len {
        return Err(GateFailure::InvalidSamples { case, channel });
    }
    let mut legacy_power = 0.0;
    let mut candidate_power = 0.0;
    let mut legacy_peak: f64 = 0.0;
    let mut candidate_peak: f64 = 0.0;
    let mut active_count = 0_usize;
    for ((&legacy, &candidate), &active) in
        input.legacy.iter().zip(input.candidate).zip(input.active)
    {
        if !legacy.is_finite()
            || !candidate.is_finite()
            || legacy.abs() > 1.0
            || candidate.abs() > 1.0
        {
            return Err(GateFailure::InvalidSamples { case, channel });
        }
        legacy_peak = legacy_peak.max(legacy.abs());
        candidate_peak = candidate_peak.max(candidate.abs());
        if active {
            legacy_power += legacy * legacy;
            candidate_power += candidate * candidate;
            active_count += 1;
        }
    }
    if active_count == 0 || legacy_power == 0.0 {
        return Err(GateFailure::MissingBaseline { case, channel });
    }
    if candidate_power == 0.0 {
        return Err(GateFailure::SilentCandidate { case, channel });
    }
    Ok(Measured {
        legacy_power,
        candidate_power,
        legacy_peak,
        candidate_peak,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_windows_include_any_channel_and_the_last_partial_window() {
        let pcm = [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.25, 0.0];
        assert_eq!(
            active_windows(&pcm, 2, 2, 0.1).unwrap(),
            [false, false, true, true, true]
        );
        assert!(active_windows(&pcm, 0, 2, 0.1).is_none());
        assert!(active_windows(&pcm, 2, 0, 0.1).is_none());
        assert!(active_windows(&pcm[..9], 2, 2, 0.1).is_none());
        assert!(active_windows(&[f64::NAN], 1, 1, 0.1).is_none());
        assert!(active_windows(&pcm, 2, 2, f64::NAN).is_none());
    }

    fn channel<'a>(legacy: &'a [f64], candidate: &'a [f64], active: &'a [bool]) -> ChannelCase<'a> {
        ChannelCase {
            legacy,
            candidate,
            active,
        }
    }

    #[test]
    fn verifies_actual_rerendered_pcm_and_rejects_limiter_or_quantization_changes() {
        let active = [true, true, true, true];
        let legacy = [0.5, -0.5, 0.5, -0.5];
        let close = [0.49, -0.49, 0.49, -0.49];
        let valid = [channel(&legacy, &close, &active)];
        let measured = verify_rendered(&[ValidationCase { channels: &valid }]).unwrap();
        assert_eq!(measured.len(), 1);
        assert!(measured[0].rms_delta_db < 0.0 && measured[0].rms_delta_db > -1.0);
        let too_quiet = [channel(&legacy, &[0.3, -0.3, 0.3, -0.3], &active)];
        assert_eq!(
            verify_rendered(&[ValidationCase {
                channels: &too_quiet
            }]),
            Err(GateFailure::RmsMismatch {
                case: 0,
                channel: 0
            })
        );
        let peak = [channel(&legacy, &[0.51, -0.5, 0.5, -0.5], &active)];
        assert_eq!(
            verify_rendered(&[ValidationCase { channels: &peak }]),
            Err(GateFailure::PeakIncrease {
                case: 0,
                channel: 0
            })
        );
    }

    #[test]
    fn fits_independent_channel_trims_across_cases() {
        let active = [true, true];
        let a = [
            channel(&[0.5, -0.5], &[1.0, -1.0], &active),
            channel(&[0.8, -0.8], &[1.0, -1.0], &active),
        ];
        let b = [
            channel(&[0.25, -0.25], &[0.5, -0.5], &active),
            channel(&[0.4, -0.4], &[0.5, -0.5], &active),
        ];
        let trims = fit_channel_trims(&[
            ValidationCase { channels: &a },
            ValidationCase { channels: &b },
        ])
        .unwrap();
        assert!(trims[0] < 0.5 && trims[0] > 0.5 * MIN_RMS_RATIO);
        assert!(trims[1] < 0.8 && trims[1] > 0.8 * MIN_RMS_RATIO);
    }

    #[test]
    fn new_events_use_synthetic_peak_as_a_ceiling_without_an_rms_target() {
        let active = [true, true];
        let matched = [channel(&[0.5, -0.5], &[1.0, -1.0], &active)];
        let cases = [ValidationCase { channels: &matched }];
        let synthetic = [CeilingChannel {
            synthetic_legacy: &[0.4, -0.3, 0.1],
            candidate: &[0.0, -0.8],
        }];
        let ceilings = [CeilingCase {
            channels: &synthetic,
        }];
        let trim = fit_channel_trims_with_ceilings(&cases, &ceilings).unwrap()[0];
        assert!(trim < 0.5 && trim > 0.5 * MIN_RMS_RATIO);
        let rendered = [CeilingChannel {
            synthetic_legacy: &[0.4, -0.3, 0.1],
            candidate: &[0.0, -0.4],
        }];
        assert_eq!(
            verify_rendered_ceilings(
                &[CeilingCase {
                    channels: &rendered
                }],
                1
            ),
            Ok(())
        );
        let too_loud = [CeilingChannel {
            synthetic_legacy: &[0.4],
            candidate: &[0.4 + 2.0_f64.powi(-30)],
        }];
        assert_eq!(
            verify_rendered_ceilings(
                &[CeilingCase {
                    channels: &too_loud
                }],
                1
            ),
            Err(GateFailure::PeakIncrease {
                case: 0,
                channel: 0
            })
        );
        let conflict = [CeilingChannel {
            synthetic_legacy: &[0.3],
            candidate: &[0.8],
        }];
        assert_eq!(
            fit_channel_trims_with_ceilings(
                &cases,
                &[CeilingCase {
                    channels: &conflict
                }]
            ),
            Err(GateFailure::Infeasible { channel: 0 })
        );
    }

    #[test]
    fn synthetic_ceiling_rejects_missing_invalid_and_wrong_channel_evidence() {
        let active = [true];
        let matched = [channel(&[0.5], &[1.0], &active)];
        let cases = [ValidationCase { channels: &matched }];
        for synthetic_legacy in [&[][..], &[0.0][..], &[f64::NAN][..], &[1.1][..]] {
            let input = [CeilingChannel {
                synthetic_legacy,
                candidate: &[0.1],
            }];
            assert!(
                fit_channel_trims_with_ceilings(&cases, &[CeilingCase { channels: &input }])
                    .is_err()
            );
        }
        let silent = [CeilingChannel {
            synthetic_legacy: &[0.5],
            candidate: &[0.0],
        }];
        let trim = fit_channel_trims_with_ceilings(&cases, &[CeilingCase { channels: &silent }])
            .unwrap()[0];
        assert!(trim < 0.5 && trim > 0.5 * MIN_RMS_RATIO);
        assert_eq!(
            fit_channel_trims_with_ceilings(&cases, &[CeilingCase { channels: &[] }]),
            Err(GateFailure::ChannelCountMismatch { case: 1 })
        );
        assert_eq!(
            fit_channel_trims_with_ceilings(&[], &[CeilingCase { channels: &silent }]),
            Err(GateFailure::NoCases)
        );
    }

    #[test]
    fn rejects_conflicting_cases_and_out_of_window_peak_increase() {
        let active = [true, false];
        let first = [channel(&[0.05, 0.0], &[0.1, 0.8], &active)];
        assert_eq!(
            fit_channel_trims(&[ValidationCase { channels: &first }]),
            Err(GateFailure::Infeasible { channel: 0 })
        );
        let active = [true];
        let quiet = [channel(&[0.2], &[1.0], &active)];
        let loud = [channel(&[0.8], &[1.0], &active)];
        assert_eq!(
            fit_channel_trims(&[
                ValidationCase { channels: &quiet },
                ValidationCase { channels: &loud }
            ]),
            Err(GateFailure::Infeasible { channel: 0 })
        );
    }

    #[test]
    fn accepts_phase_shift_when_rms_and_peaks_match() {
        let active = [true, true];
        let shifted = [channel(&[0.5, 0.0], &[0.0, 0.5], &active)];
        let trim = fit_channel_trims(&[ValidationCase { channels: &shifted }]).unwrap()[0];
        assert!(trim < 1.0 && trim > MIN_RMS_RATIO);
    }

    #[test]
    fn amplifies_quiet_candidate_when_both_gates_allow_it() {
        let active = [true, true];
        let case = [channel(&[0.6, -0.6], &[0.2, -0.2], &active)];
        let trims = fit_channel_trims(&[ValidationCase { channels: &case }]).unwrap();
        assert!(trims[0] > 1.0);
        assert!(trims[0] < 3.0 && trims[0] > 3.0 * MIN_RMS_RATIO);
        assert!(trims[0] * 0.2 <= 0.6);
    }

    #[test]
    fn rejects_missing_or_invalid_evidence_instead_of_muting_new_events() {
        let active = [true];
        let silent = [channel(&[0.0], &[0.5], &active)];
        assert_eq!(
            fit_channel_trims(&[ValidationCase { channels: &silent }]),
            Err(GateFailure::MissingBaseline {
                case: 0,
                channel: 0
            })
        );
        let candidate_silent = [channel(&[0.5], &[0.0], &active)];
        assert_eq!(
            fit_channel_trims(&[ValidationCase {
                channels: &candidate_silent
            }]),
            Err(GateFailure::SilentCandidate {
                case: 0,
                channel: 0
            })
        );
        let invalid = [channel(&[f64::NAN], &[0.5], &active)];
        assert_eq!(
            fit_channel_trims(&[ValidationCase { channels: &invalid }]),
            Err(GateFailure::InvalidSamples {
                case: 0,
                channel: 0
            })
        );
        let out_of_range = [channel(&[0.5], &[1.01], &active)];
        assert_eq!(
            verify_rendered(&[ValidationCase {
                channels: &out_of_range
            }]),
            Err(GateFailure::InvalidSamples {
                case: 0,
                channel: 0
            })
        );
        assert_eq!(fit_channel_trims(&[]), Err(GateFailure::NoCases));
        assert_eq!(
            fit_channel_trims(&[
                ValidationCase { channels: &invalid },
                ValidationCase { channels: &[] }
            ]),
            Err(GateFailure::ChannelCountMismatch { case: 1 })
        );
    }
}
