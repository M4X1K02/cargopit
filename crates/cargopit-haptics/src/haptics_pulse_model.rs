//! Offline model of the configured Pulse stream's software gain and channel mask.
//!
//! This is not a sink capture: server mixing, rounding, remixing, resampling,
//! and downstream sink volume or DSP may change the actual PCM. Migration must
//! independently verify the final output, including quantization and peaks.

use std::io;

use cargopit_devices::transport::{shaker_software_factors, ShakerRequest};

const PCM_BYTES_PER_SAMPLE: usize = 2;
const PCM_SIGNED_FULL_SCALE: f64 = 32_768.0;
const MAX_PERCENT: i64 = 100;

/// Apply Pulse's software amplitude factors to interleaved little-endian i16
/// samples, returning normalized floating-point samples in the same order.
/// Request metadata is validated before any samples are processed.
pub fn apply_stream_volume(request: &ShakerRequest, pcm: &[u8]) -> io::Result<Vec<f64>> {
    if !(0..=MAX_PERCENT).contains(&request.volume_percent) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid stream volume",
        ));
    }
    let factors = shaker_software_factors(request)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid channel count"))?;
    let frame_bytes = factors.len() * PCM_BYTES_PER_SAMPLE;
    if !pcm.len().is_multiple_of(frame_bytes) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "incomplete PCM frame",
        ));
    }
    let mut output = Vec::with_capacity(pcm.len() / PCM_BYTES_PER_SAMPLE);
    for frame in pcm.chunks_exact(frame_bytes) {
        for (sample, factor) in frame
            .as_chunks::<PCM_BYTES_PER_SAMPLE>()
            .0
            .iter()
            .zip(&factors)
        {
            let value = i16::from_le_bytes([sample[0], sample[1]]);
            output.push(f64::from(value) / PCM_SIGNED_FULL_SCALE * factor);
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(mask: u32, volume: i64) -> ShakerRequest {
        ShakerRequest {
            sink: "test".into(),
            node: "test".into(),
            stream_name: "test".into(),
            effect_name: "engine".into(),
            tyre_name: None,
            volume_percent: volume,
            channels: 2,
            mask,
            gear: false,
        }
    }

    #[test]
    fn pulse_volume_and_mask_apply_without_assuming_linear_percent() {
        let pcm: Vec<u8> = [i16::MIN, i16::MAX, 10_000, -10_000]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        let result = apply_stream_volume(&request(2, 40), &pcm).unwrap();
        let factors = shaker_software_factors(&request(2, 40)).unwrap();
        assert_eq!(factors[0], 0.0);
        assert!(factors[1] > 0.063 && factors[1] < 0.065);
        assert_eq!(result[0], 0.0);
        assert_eq!(
            result[1],
            f64::from(i16::MAX) / PCM_SIGNED_FULL_SCALE * factors[1]
        );
        assert_eq!(result[2], 0.0);
        assert_eq!(result[3], -10_000.0 / PCM_SIGNED_FULL_SCALE * factors[1]);
    }

    #[test]
    fn full_volume_zero_mask_and_invalid_frames() {
        let pcm: Vec<u8> = [i16::MIN, i16::MAX]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        let output = apply_stream_volume(&request(0, 100), &pcm).unwrap();
        assert_eq!(output, [-1.0, f64::from(i16::MAX) / PCM_SIGNED_FULL_SCALE]);
        assert_eq!(
            apply_stream_volume(&request(3, 0), &pcm).unwrap(),
            [0.0, 0.0]
        );
        assert!(apply_stream_volume(&request(3, 100), &pcm[..3]).is_err());
        assert!(apply_stream_volume(&request(3, 101), &pcm).is_err());
        let mut bad = request(3, 100);
        bad.channels = 0;
        assert!(apply_stream_volume(&bad, &pcm).is_err());
        bad.channels = u8::MAX;
        assert!(apply_stream_volume(&bad, &pcm).is_err());
    }

    #[test]
    fn surround_mask_and_out_of_range_mask_follow_live_fallback() {
        const CHANNELS: u8 = 6;
        const REAR_LEFT: usize = 4;
        const REAR_LEFT_MASK: u32 = 1 << REAR_LEFT;
        const OUTSIDE_MASK: u32 = 1 << 10;
        let mut surround = request(REAR_LEFT_MASK, 100);
        surround.channels = CHANNELS;
        let pcm: Vec<u8> = [i16::MAX; CHANNELS as usize]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        let rendered = apply_stream_volume(&surround, &pcm).unwrap();
        for (index, sample) in rendered.iter().enumerate() {
            let expected = if index == REAR_LEFT {
                f64::from(i16::MAX) / PCM_SIGNED_FULL_SCALE
            } else {
                0.0
            };
            assert_eq!(*sample, expected);
        }
        surround.mask = OUTSIDE_MASK;
        let fallback = apply_stream_volume(&surround, &pcm).unwrap();
        assert!(fallback
            .iter()
            .all(|sample| *sample == f64::from(i16::MAX) / PCM_SIGNED_FULL_SCALE));
    }
}
