#!/usr/bin/env python3
"""Compare constant-carrier captures using caller-selected RMS activity thresholds.

This is a measurement aid, not proof of equivalent output or migration eligibility.
Both inputs must be aligned, uncompressed 16-bit WAVs of identical length and rate.
"""

import argparse
import array
import json
import math
import sys
import wave
from pathlib import Path

PCM_SCALE = 32768.0
PCM_BYTES_PER_SAMPLE = 2
MILLISECONDS_PER_SECOND = 1000
MIN_CROSSINGS = 3
MAX_FREQUENCY_DELTA_HZ = 1.0


def read_channel(path, channel):
    with wave.open(str(path), "rb") as wav:
        channels = wav.getnchannels()
        if wav.getcomptype() != "NONE" or wav.getsampwidth() != PCM_BYTES_PER_SAMPLE:
            raise ValueError(f"{path}: expected uncompressed 16-bit PCM")
        if not 0 <= channel < channels:
            raise ValueError(f"{path}: channel index out of range")
        rate, frames = wav.getframerate(), wav.getnframes()
        raw = wav.readframes(frames)
    if len(raw) != frames * channels * PCM_BYTES_PER_SAMPLE:
        raise ValueError(f"{path}: truncated PCM")
    data = array.array("h")
    data.frombytes(raw)
    if sys.byteorder != "little":
        data.byteswap()
    return rate, data[channel::channels]


def event_regions(samples, block_size, threshold):
    """Return half-open sample ranges of consecutive above-threshold RMS blocks."""
    regions = []
    start = None
    for pos in range(0, len(samples), block_size):
        block = samples[pos:pos + block_size]
        rms = math.sqrt(sum((value / PCM_SCALE) ** 2 for value in block) / len(block))
        active = rms >= threshold
        if active and start is None:
            start = pos
        if not active and start is not None:
            regions.append((start, pos))
            start = None
    if start is not None:
        regions.append((start, len(samples)))
    return regions


def carrier_hz(samples, begin, end, rate):
    crossings = []
    for index in range(begin + 1, end):
        a, b = samples[index - 1], samples[index]
        if (a <= 0 < b) or (a > 0 >= b):
            crossings.append(index - 1 + (-a / (b - a)))
    if len(crossings) < MIN_CROSSINGS:
        raise ValueError("active event has too few zero crossings to measure a carrier")
    return (len(crossings) - 1) * rate / (2 * (crossings[-1] - crossings[0]))


def compare(reference, candidate, rate, tick_ms, threshold):
    if rate <= 0 or tick_ms <= 0 or rate * tick_ms % MILLISECONDS_PER_SECOND:
        raise ValueError("tick must be positive and contain a whole number of samples")
    if not math.isfinite(threshold) or not 0 < threshold <= 1:
        raise ValueError("threshold must be finite and in (0, 1]")
    if not reference or len(reference) != len(candidate):
        raise ValueError("captures must be nonempty and have identical durations")
    block_size = rate * tick_ms // MILLISECONDS_PER_SECOND
    reference_events = event_regions(reference, block_size, threshold)
    candidate_events = event_regions(candidate, block_size, threshold)
    if not reference_events or len(reference_events) != len(candidate_events):
        raise ValueError("event counts differ or no reference events exceed the threshold")
    events = []
    for (r_start, r_end), (c_start, c_end) in zip(reference_events, candidate_events):
        r_hz = carrier_hz(reference, r_start, r_end, rate)
        c_hz = carrier_hz(candidate, c_start, c_end, rate)
        onset_ms = (c_start - r_start) * MILLISECONDS_PER_SECOND / rate
        release_ms = (c_end - r_end) * MILLISECONDS_PER_SECOND / rate
        frequency_delta = c_hz - r_hz
        events.append({
            "reference_start_ms": r_start * MILLISECONDS_PER_SECOND / rate,
            "reference_end_ms": r_end * MILLISECONDS_PER_SECOND / rate,
            "onset_delta_ms": onset_ms,
            "release_delta_ms": release_ms,
            "reference_carrier_hz": r_hz,
            "candidate_carrier_hz": c_hz,
            "carrier_delta_hz": frequency_delta,
            "passed": abs(onset_ms) <= tick_ms and abs(release_ms) <= tick_ms
            and abs(frequency_delta) <= MAX_FREQUENCY_DELTA_HZ,
        })
    return {"passed": all(event["passed"] for event in events), "events": events}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--reference-channel", type=int, required=True)
    parser.add_argument("--candidate-channel", type=int, required=True)
    parser.add_argument("--tick-ms", type=int, required=True)
    parser.add_argument("--threshold", type=float, required=True,
                        help="normalized per-tick RMS activity threshold in (0, 1]")
    args = parser.parse_args()
    try:
        rate, reference = read_channel(args.reference, args.reference_channel)
        other_rate, candidate = read_channel(args.candidate, args.candidate_channel)
        if rate != other_rate:
            raise ValueError("capture sample rates differ")
        result = compare(reference, candidate, rate, args.tick_ms, args.threshold)
    except (OSError, EOFError, wave.Error, ValueError) as error:
        print(f"capture comparison: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, indent=2))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
