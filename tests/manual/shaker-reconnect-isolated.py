#!/usr/bin/env python3
"""Run the shaker reconnect integration test on an isolated, virtual-only PipeWire."""

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

COMMANDS = ("cargo", "dbus-run-session", "pipewire", "pipewire-pulse", "wireplumber", "pactl")
TEST = "transport::tests::isolated_shaker_reconnects_only_to_its_configured_sink"
SCRIPT = r'''
set -euo pipefail
pipewire >"$XDG_RUNTIME_DIR/pipewire.log" 2>&1 & p1=$!
wireplumber --profile policy >"$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 & p2=$!
pipewire-pulse >"$XDG_RUNTIME_DIR/pulse.log" 2>&1 & p3=$!
trap 'kill "$p3" "$p2" "$p1" 2>/dev/null || true; wait 2>/dev/null || true' EXIT
for attempt in {1..100}; do
    if pactl info >/dev/null 2>&1; then
        cargo test -p cargopit-devices "$CARGOPIT_ISOLATED_TEST" -- --ignored --exact --nocapture
        cargo test -p cargopit-devices transport::tests::isolated_mixed_playback_reconnects_to_configured_sink -- --ignored --exact --nocapture
        cargo test -p cargopit-haptics haptics_replay::live::tests::isolated_live_mix_renders_through_pulse -- --ignored --exact --nocapture
        cargo test -p cargopit-haptics haptics_live_buses::tests::isolated_buses_reconcile_independently -- --ignored --exact --nocapture
        pactl load-module module-null-sink sink_name=cargopit_isolated_playback >/dev/null
        CARGOPIT_TEST_SINK=cargopit_isolated_playback cargo test -p cargopit-devices shaker_stream_ -- --ignored --nocapture
        cargo test -p cargopit-devices adapters::tests::isolated_profile_retains_a_missing_sink_until_it_returns -- --ignored --exact --nocapture
        exit
    fi
    sleep 0.1
done
cat "$XDG_RUNTIME_DIR/pipewire.log" "$XDG_RUNTIME_DIR/wireplumber.log" "$XDG_RUNTIME_DIR/pulse.log" >&2
exit 1
'''


def main():
    missing = [command for command in COMMANDS if not shutil.which(command)]
    if missing:
        print(f"Missing required commands: {', '.join(missing)}", file=sys.stderr)
        return 2
    root = Path(__file__).resolve().parents[2]
    with tempfile.TemporaryDirectory(prefix="cargopit-pulse-") as runtime:
        env = os.environ.copy()
        for name in ("PIPEWIRE_RUNTIME_DIR", "PIPEWIRE_REMOTE", "PIPEWIRE_CONFIG_DIR", "PIPEWIRE_CONFIG_NAME"):
            env.pop(name, None)
        env.update(
            XDG_RUNTIME_DIR=runtime,
            XDG_CONFIG_HOME=str(Path(runtime) / "config"),
            XDG_STATE_HOME=str(Path(runtime) / "state"),
            GIO_USE_VFS="local",
            PULSE_SERVER=f"unix:{runtime}/pulse/native",
            CARGOPIT_ISOLATED_PULSE="1",
            CARGOPIT_ISOLATED_TEST=TEST,
        )
        return subprocess.run(["dbus-run-session", "--", "bash", "-c", SCRIPT], env=env, cwd=root, check=False).returncode


if __name__ == "__main__":
    raise SystemExit(main())
