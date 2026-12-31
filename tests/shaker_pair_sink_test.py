#!/usr/bin/env python3
"""Deterministic checks for the manual virtual-sink measurement helpers."""

import array
import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).parent / "manual" / "shaker-pair-sink-isolated.py"
spec = importlib.util.spec_from_file_location("shaker_pair_sink", SCRIPT)
sink = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sink)


class ShakerPairSinkTest(unittest.TestCase):
    def test_isolation_rejects_an_existing_audio_server(self):
        with tempfile.TemporaryDirectory() as directory:
            runtime = Path(directory)
            sink.require_unused_runtime(runtime)
            for name in ("pulse/native", "pipewire-0"):
                path = runtime / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
                with self.assertRaisesRegex(RuntimeError, "existing audio server"):
                    sink.require_unused_runtime(runtime)
                path.unlink()

    def test_alignment_and_channel_mask(self):
        rate = 48000
        channels = 2
        metadata = {"sample_rate": rate, "channels": channels, "active_channels": [False, True], "volume_percent": 40}
        source = array.array("h", [4000, -4000] * rate)
        payload, frames = sink.prepare_pcm(source.tobytes(), rate, channels, metadata["active_channels"])
        simulated = array.array("h", [0] * (rate // 4 * channels))
        pcm = array.array("h")
        pcm.frombytes(payload)
        factor = (metadata["volume_percent"] / sink.PERCENT_SCALE) ** 3
        simulated.extend(round(value * factor) for value in pcm)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "capture.raw"
            path.write_bytes(simulated.tobytes())
            actual = sink.aligned_capture(path, metadata, frames)
        self.assertEqual(len(actual), len(source))
        self.assertTrue(all(value == 0 for value in actual[::channels]))
        self.assertTrue(all(value == round(-4000 * factor) for value in actual[1::channels]))

    def test_alignment_rejects_missing_marker_and_truncated_capture(self):
        rate = 48000
        metadata = {"sample_rate": rate, "channels": 1, "active_channels": [True], "volume_percent": 100}
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "capture.raw"
            path.write_bytes(array.array("h", [0] * rate).tobytes())
            with self.assertRaisesRegex(ValueError, "synchronization marker"):
                sink.aligned_capture(path, metadata, rate)
            path.write_bytes(sink.marker_samples(rate, [True]).tobytes())
            with self.assertRaisesRegex(ValueError, "too short"):
                sink.aligned_capture(path, metadata, rate)

    def test_measure_uses_legacy_active_windows_and_checks_full_peak(self):
        rate = 100
        metadata = {"sample_rate": rate, "channels": 1, "active_channels": [True]}
        active = round(rate * sink.WINDOW_SECONDS)
        legacy = array.array("h", [1000] * active + [0] * active)
        candidate = array.array("h", [500] * active + [3000] * active)
        report = sink.measure(legacy, candidate, metadata)
        self.assertAlmostEqual(report["active_seconds"], active / rate)
        self.assertEqual(report["windows"], {"both": 1, "legacy_only": 0, "candidate_only": 1})
        self.assertAlmostEqual(report["channels"][0]["candidate_rms"], 500 / sink.PCM_FULL_SCALE)
        self.assertAlmostEqual(report["channels"][0]["candidate_peak"], 3000 / sink.PCM_FULL_SCALE)
        with self.assertRaisesRegex(ValueError, "no active window"):
            sink.measure(array.array("h", [0] * len(legacy)), candidate, metadata)


if __name__ == "__main__":
    unittest.main()
