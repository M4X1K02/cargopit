#!/usr/bin/env python3
"""Measure an exported shaker pair on a private, virtual-only Pulse server."""

import argparse
import array
import json
import math
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REQUIRED = (
    "dbus-run-session", "pipewire", "pipewire-pulse", "wireplumber",
    "pactl", "paplay", "parec",
)
SINK = "cargopit_pair_validation"
PCM_FULL_SCALE = 32768
PULSE_VOLUME_NORMAL = 65536
PERCENT_SCALE = 100
MARKER_FREQUENCY_HZ = 1000
MARKER_AMPLITUDE = 12000
MARKER_THRESHOLD_DIVISOR = 5
MIN_MARKER_THRESHOLD = 2
PULSE_VOLUME_EXPONENT = 3
MARKER_SECONDS = 0.1
GAP_SECONDS = 0.2
MONITOR_READY_SECONDS = 0.3
SERVER_TIMEOUT_SECONDS = 10
POLL_SECONDS = 0.05
WINDOW_SECONDS = 0.1
ACTIVE_RMS_THRESHOLD = 0.001
LATENCY_MS = 20
PROCESS_TIME_MS = 10
PCM_SAMPLE_BYTES = 2
SUPPORTED_CHANNEL_COUNTS = (1, 2)


def run(command, **kwargs):
    return subprocess.run(command, check=True, **kwargs)


def stop(process):
    if process.poll() is None:
        process.send_signal(signal.SIGINT)
    try:
        process.wait(timeout=SERVER_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


def pulse_volume(metadata):
    return int(PULSE_VOLUME_NORMAL * metadata["volume_percent"] / PERCENT_SCALE)


def marker_samples(rate, active):
    count = round(rate * MARKER_SECONDS)
    result = array.array("h")
    for frame in range(count):
        value = round(MARKER_AMPLITUDE * math.sin(2 * math.pi * MARKER_FREQUENCY_HZ * frame / rate))
        result.extend(value if enabled else 0 for enabled in active)
    return result


def prepare_pcm(data, rate, channels, active):
    samples = array.array("h")
    samples.frombytes(data)
    if len(samples) % channels:
        raise ValueError("PCM has an incomplete frame")
    for channel, enabled in enumerate(active):
        if not enabled:
            samples[channel::channels] = array.array("h", [0]) * (len(samples) // channels)
    marker = marker_samples(rate, active)
    silence = array.array("h", [0]) * (round(rate * GAP_SECONDS) * channels)
    return (marker + silence + samples + silence).tobytes(), len(samples) // channels


def wait_for_monitor(path, rate, channels, process):
    minimum = round(rate * MONITOR_READY_SECONDS) * channels * array.array("h").itemsize
    deadline = time.monotonic() + SERVER_TIMEOUT_SECONDS
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError("monitor recorder exited before playback")
        if path.stat().st_size >= minimum:
            return
        time.sleep(POLL_SECONDS)
    raise RuntimeError("monitor recorder did not become ready")


def capture(data, path, metadata):
    rate = metadata["sample_rate"]
    channels = metadata["channels"]
    active = metadata["active_channels"]
    payload, frames = prepare_pcm(data, rate, channels, active)
    volume = pulse_volume(metadata)
    stream = [
        "--raw", "--format=s16le", f"--rate={rate}", f"--channels={channels}",
        f"--latency-msec={LATENCY_MS}", f"--process-time-msec={PROCESS_TIME_MS}",
    ]
    record = ["parec", *stream, f"--device={SINK}.monitor"]
    playback = ["paplay", *stream, f"--device={SINK}", f"--volume={volume}"]
    with path.open("xb") as output:
        process = subprocess.Popen(record, stdout=output, stderr=subprocess.PIPE)
        try:
            wait_for_monitor(path, rate, channels, process)
            run(playback, input=payload, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            time.sleep(MONITOR_READY_SECONDS)
        finally:
            stop(process)
        error = process.stderr.read().decode(errors="replace")
    if process.returncode not in (0, -signal.SIGINT):
        raise RuntimeError(f"monitor recorder failed: {error}")
    return frames


def aligned_capture(path, metadata, frames):
    samples = array.array("h")
    samples.frombytes(path.read_bytes())
    channels = metadata["channels"]
    active = metadata["active_channels"]
    channel = active.index(True)
    volume = pulse_volume(metadata)
    factor = (volume / PULSE_VOLUME_NORMAL) ** PULSE_VOLUME_EXPONENT
    threshold = max(MIN_MARKER_THRESHOLD, round(MARKER_AMPLITUDE * factor / MARKER_THRESHOLD_DIVISOR))
    marker = marker_samples(metadata["sample_rate"], active)
    expected = next((i // channels for i in range(channel, len(marker), channels)
                     if abs(marker[i] * factor) >= threshold), None)
    observed = next((i // channels for i in range(channel, len(samples), channels)
                     if abs(samples[i]) >= threshold), None)
    if expected is None or observed is None:
        raise ValueError("monitor did not capture the synchronization marker")
    start = observed - expected + round(metadata["sample_rate"] * (MARKER_SECONDS + GAP_SECONDS))
    end = start + frames
    if start < 0 or end * channels > len(samples):
        raise ValueError("monitor capture is too short for the paired audio")
    return samples[start * channels : end * channels]


def measure(legacy, candidate, metadata):
    channels = metadata["channels"]
    window = round(metadata["sample_rate"] * WINDOW_SECONDS)
    if len(legacy) != len(candidate) or len(legacy) % channels or window == 0:
        raise ValueError("paired captures have incompatible frame counts or sample rates")
    frame_count = len(legacy) // channels
    active_frames = 0
    windows = {"both": 0, "legacy_only": 0, "candidate_only": 0}
    totals = [[0] * channels for _ in range(2)]
    peaks = [[0] * channels for _ in range(2)]
    for start in range(0, frame_count, window):
        end = min(start + window, frame_count)
        blocks = [samples[start * channels : end * channels] for samples in (legacy, candidate)]
        energies = [
            [sum(value * value for value in block[c::channels]) for c in range(channels)]
            for block in blocks
        ]
        for index, block in enumerate(blocks):
            for channel in range(channels):
                peak = max(map(abs, block[channel::channels]), default=0)
                peaks[index][channel] = max(peaks[index][channel], peak)
        present = [
            any(math.sqrt(value / (end - start)) / PCM_FULL_SCALE > ACTIVE_RMS_THRESHOLD
                for value in values)
            for values in energies
        ]
        if present[0] and present[1]:
            windows["both"] += 1
        elif present[0]:
            windows["legacy_only"] += 1
        elif present[1]:
            windows["candidate_only"] += 1
        if not present[0]:
            continue
        active_frames += end - start
        for index in range(len(totals)):
            for channel in range(channels):
                totals[index][channel] += energies[index][channel]
    if not active_frames:
        raise ValueError("legacy monitor capture has no active window")
    result = []
    for channel, enabled in enumerate(metadata["active_channels"]):
        if not enabled:
            continue
        values = []
        for index in range(len(totals)):
            rms = math.sqrt(totals[index][channel] / active_frames) / PCM_FULL_SCALE
            peak = peaks[index][channel] / PCM_FULL_SCALE
            values.append((rms, peak))
        result.append({
            "channel": channel,
            "legacy_rms": values[0][0], "candidate_rms": values[1][0],
            "legacy_peak": values[0][1], "candidate_peak": values[1][1],
        })
    inactive = [
        {"channel": channel, "legacy_peak": peaks[0][channel] / PCM_FULL_SCALE,
         "candidate_peak": peaks[1][channel] / PCM_FULL_SCALE}
        for channel, enabled in enumerate(metadata["active_channels"]) if not enabled
    ]
    return {
        "active_seconds": active_frames / metadata["sample_rate"],
        "windows": windows, "channels": result, "inactive_channels": inactive,
    }


def wait_for_server():
    deadline = time.monotonic() + SERVER_TIMEOUT_SECONDS
    while time.monotonic() < deadline:
        result = subprocess.run(["pactl", "info"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if result.returncode == 0:
            return
        time.sleep(POLL_SECONDS)
    raise RuntimeError("isolated Pulse server did not start")


def require_unused_runtime(runtime):
    # A caller invoking --inside directly must not attach to an existing
    # desktop server, even if PULSE_SERVER has the expected socket path.
    if any((runtime / socket).exists() for socket in ("pulse/native", "pipewire-0")):
        raise RuntimeError("refusing to use a runtime with an existing audio server")


def record_pair(pair, output, metadata):
    output.mkdir()
    measurements = []
    for name in ("legacy", "candidate"):
        path = output / f"{name}-monitor.raw"
        frames = capture((pair / f"{name}.raw").read_bytes(), path, metadata)
        measurements.append((aligned_capture(path, metadata, frames), frames))
    if measurements[0][1] != measurements[1][1]:
        raise ValueError("paired streams differ in duration")
    report = measure(measurements[0][0], measurements[1][0], metadata)
    report.update({
        "active_window_rms_threshold": ACTIVE_RMS_THRESHOLD,
        "window_seconds": WINDOW_SECONDS,
        "sink": SINK,
        "stream": metadata,
        "alignment": "marker-based, approximate",
        "migration_eligible": False,
        "limitations": "Isolated virtual sink only; no physical output, combined effects, synthetic ceilings or reference parity.",
    })
    (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def inside(pair, output):
    metadata = json.loads((pair / "metadata.json").read_text())
    if metadata["bytes_per_sample"] != PCM_SAMPLE_BYTES or sys.byteorder != "little":
        raise ValueError("requires little-endian 16-bit PCM")
    if not 0 < metadata["volume_percent"] <= PERCENT_SCALE or not any(metadata["active_channels"]):
        raise ValueError("an audible configured stream is required")
    if (len(metadata["active_channels"]) != metadata["channels"]
            or metadata["channels"] not in SUPPORTED_CHANNEL_COUNTS):
        raise ValueError("this isolated experiment supports mono and stereo only")
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    if os.environ.get("PULSE_SERVER") != f"unix:{runtime}/pulse/native":
        raise RuntimeError("refusing to use a non-isolated Pulse server")
    require_unused_runtime(runtime)
    processes = []
    with (runtime / "server.log").open("wb") as log:
        try:
            for command in (("pipewire",), ("wireplumber", "--profile", "policy"), ("pipewire-pulse",)):
                processes.append(subprocess.Popen(command, stdout=log, stderr=log))
            wait_for_server()
            run([
                "pactl", "load-module", "module-null-sink", f"sink_name={SINK}",
                f"rate={metadata['sample_rate']}", f"channels={metadata['channels']}",
            ], stdout=subprocess.DEVNULL)
            record_pair(pair, output, metadata)
        finally:
            for process in reversed(processes):
                stop(process)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pair", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.inside:
        inside(args.pair, args.output)
        return
    missing = [command for command in REQUIRED if not shutil.which(command)]
    if missing:
        raise RuntimeError(f"missing commands: {', '.join(missing)}")
    with tempfile.TemporaryDirectory(prefix="cargopit-pair-pulse-") as runtime:
        env = os.environ.copy()
        for name in ("PIPEWIRE_RUNTIME_DIR", "PIPEWIRE_REMOTE", "PIPEWIRE_CONFIG_DIR", "PIPEWIRE_CONFIG_NAME"):
            env.pop(name, None)
        env.update(
            XDG_RUNTIME_DIR=runtime, XDG_CONFIG_HOME=f"{runtime}/config",
            XDG_STATE_HOME=f"{runtime}/state", GIO_USE_VFS="local",
            PULSE_SERVER=f"unix:{runtime}/pulse/native",
        )
        run([
            "dbus-run-session", "--", sys.executable, __file__,
            str(args.pair.resolve()), str(args.output.resolve()), "--inside",
        ], env=env)


if __name__ == "__main__":
    main()
