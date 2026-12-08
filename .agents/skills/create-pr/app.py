#!/usr/bin/env python3
"""Usage: app.py <checkout> <out.png> <control command>...

Builds the app of <checkout>, starts it on an empty data folder, sends the control commands
(`Launcher::control` in app/src/main.rs lists them) and writes its front window to <out.png>.
Build output goes to this checkout's app/target, so a second checkout reuses the dependencies.
The app lists only /System/Applications, so the picture shows none of the apps installed here.
"""

import fcntl
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

WINDOW = """ObjC.import("CoreGraphics");
const windows = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0)));
(windows.find((w) => w.kCGWindowOwnerPID === Number("%d")) || {}).kCGWindowNumber"""


def main(checkout: Path, out: str, commands: list[str]) -> None:
    target = Path(__file__).resolve().parents[3] / "app/target"
    cargo = Path.home() / ".cargo/bin/cargo"
    subprocess.run([cargo, "build"], cwd=checkout / "app", env={**os.environ, "CARGO_TARGET_DIR": str(target)}, check=True)
    # The lock of make test in app/Makefile: the app registers the global shortcut.
    lock = open("/tmp/1search-e2e.lock", "w")
    fcntl.flock(lock, fcntl.LOCK_EX)
    home = Path(tempfile.mkdtemp())
    app = subprocess.Popen(
        [target / "debug/luacast"],
        env={
            **os.environ,
            "LUACAST_CONTROL": "1",
            "LUACAST_DATA_DIR": str(home),
            "LUACAST_LAUNCH_AGENTS_DIR": str(home / "LaunchAgents"),
            "LUACAST_BUILTIN_DIR": str(checkout / "app/extensions"),
            "LUACAST_APP_DIRS": "/System/Applications",
            "LUACAST_OPEN": str(checkout / "app/tests/support/open"),
        },
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )

    def snapshot() -> dict:
        app.stdin.write("snapshot\n")
        app.stdin.flush()
        return json.loads(app.stdout.readline())

    try:
        while snapshot()["status"] != "Ready":
            time.sleep(0.05)
        for command in commands:
            app.stdin.write(command + "\n")
        # Settled: nothing is searching and half a second changed nothing, icons included.
        before = None
        while (now := snapshot())["searching"] or now != before:
            before = now
            time.sleep(0.5)
        window = subprocess.run(
            ["osascript", "-l", "JavaScript", "-e", WINDOW % app.pid], capture_output=True, text=True, check=True
        ).stdout.strip()
        if not window:
            sys.exit(f"the app shows no window after: {commands}")
        subprocess.run(["screencapture", "-x", "-o", "-l", window, out], check=True)
    finally:
        app.kill()


main(Path(sys.argv[1]).resolve(), sys.argv[2], sys.argv[3:])
