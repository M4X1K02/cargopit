import json
import math
import struct
import subprocess
import sys
import tempfile
import unittest
import wave
from pathlib import Path

TOOL = Path(__file__).resolve().parents[1] / "tools/haptics/compare_captures.py"
RATE = 48000
DURATION = RATE // 2


def wav(path, frequency=44, start=0.1, end=0.3, channel=0):
    with wave.open(str(path), "wb") as output:
        output.setnchannels(2)
        output.setsampwidth(2)
        output.setframerate(RATE)
        for index in range(DURATION):
            value = round(16000 * math.sin(2 * math.pi * frequency * index / RATE)) if start <= index / RATE < end else 0
            samples = [0, 0]
            samples[channel] = value
            output.writeframesraw(struct.pack("<hh", *samples))


def run(reference, candidate, candidate_channel=1, threshold="0.1"):
    return subprocess.run([sys.executable, str(TOOL), str(reference), str(candidate),
                           "--reference-channel", "0", "--candidate-channel", str(candidate_channel),
                           "--tick-ms", "10", "--threshold", threshold],
                          capture_output=True, text=True, check=False)


class CaptureComparisonTest(unittest.TestCase):
    def test_detects_timing_and_frequency_failures_and_silent_channels(self):
        with tempfile.TemporaryDirectory() as directory:
            reference = Path(directory) / "reference.wav"
            candidate = Path(directory) / "candidate.wav"
            wav(reference)
            wav(candidate, channel=1, start=0.11, end=0.31)
            result = run(reference, candidate)
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertTrue(report["passed"])
            self.assertEqual(report["events"][0]["onset_delta_ms"], 10)
            self.assertAlmostEqual(report["events"][0]["reference_carrier_hz"], 44, delta=0.1)
            wav(candidate, channel=1, start=0.12, end=0.32)
            self.assertEqual(run(reference, candidate).returncode, 1)
            wav(candidate, frequency=47, channel=1)
            self.assertEqual(run(reference, candidate).returncode, 1)
            self.assertEqual(run(reference, candidate, candidate_channel=0).returncode, 2)
            self.assertEqual(run(reference, candidate, threshold="nan").returncode, 2)

    def test_rejects_misaligned_captures_and_too_short_carriers(self):
        with tempfile.TemporaryDirectory() as directory:
            reference = Path(directory) / "reference.wav"
            candidate = Path(directory) / "candidate.wav"
            wav(reference, start=0.1, end=0.11)
            wav(candidate, start=0.1, end=0.11, channel=1)
            self.assertEqual(run(reference, candidate).returncode, 2)
            with wave.open(str(candidate), "wb") as output:
                output.setnchannels(2)
                output.setsampwidth(2)
                output.setframerate(RATE)
                output.writeframes(b"\0" * 4)
            self.assertEqual(run(reference, candidate).returncode, 2)


if __name__ == "__main__":
    unittest.main()
