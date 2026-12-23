#!/usr/bin/env python3
"""Usage: app.py [--headless] <checkout> <out.png|out.gif> <control command>... [-- <control command>...]

Builds the app of <checkout>, starts it on an empty data folder, sends the control commands
(`Launcher::control` in app/src/main.rs lists them) and writes its front window to <out>.
A .png is the window once the commands settle. A .gif starts from where the commands before
`--` settled and records the window while the commands after it go one every 300 ms.
With --headless the app draws the .png itself, without a window, its corners or the test lock,
and writes its element tree beside it as .json.
Build output goes to this checkout's app/target, so a second checkout reuses the dependencies.
The app lists only /System/Applications, so the picture shows none of the apps installed here.
"""

import fcntl
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

WINDOW = """ObjC.import("CoreGraphics");
const windows = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0)));
JSON.stringify(windows.find((w) => w.kCGWindowOwnerPID === Number("%d")) || null)"""


def main(checkout: Path, out: str, commands: list[str], headless: bool) -> None:
    cut = commands.index("--") if "--" in commands else len(commands)
    setup, recorded = commands[:cut], commands[cut + 1 :]
    if headless and not out.endswith(".png"):
        sys.exit("--headless writes a .png")
    if out.endswith(".gif") and not recorded:
        sys.exit("a .gif needs the commands to record after --")
    if out.endswith(".gif") and not shutil.which("ffmpeg"):
        sys.exit("a .gif needs ffmpeg: brew install ffmpeg")
    target = Path(__file__).resolve().parents[3] / "app/target"
    cargo = Path.home() / ".cargo/bin/cargo"
    # Cargo rebuilds only for a source newer than its last build, and the other checkout's
    # build is newer than this one's files: without the touch, the other checkout's app runs.
    (checkout / "app/src/main.rs").touch()
    subprocess.run([cargo, "build"], cwd=checkout / "app", env={**os.environ, "CARGO_TARGET_DIR": str(target)}, check=True)
    # The lock of make test in app/Makefile: the app registers the global shortcut.
    if not headless:
        lock = open("/tmp/1search-e2e.lock", "w")
        fcntl.flock(lock, fcntl.LOCK_EX)
    home = Path(tempfile.mkdtemp())
    app = subprocess.Popen(
        [target / "debug/luacast", *(["--snap", out, "--tree", Path(out).with_suffix(".json"), "--settle"] if headless else [])],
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

    def send(command: str) -> None:
        app.stdin.write(command + "\n")
        app.stdin.flush()

    def snapshot() -> dict:
        send("snapshot")
        line = app.stdout.readline()
        # Any other line is the app refusing a command sent since the last snapshot.
        return json.loads(line) if line.startswith("{") else sys.exit(line.strip() or "the app quit")

    try:
        while snapshot()["status"] != "Ready":
            time.sleep(0.05)
        # Each command waits for the last to settle: ⌘K sent while a search runs opens no menu.
        # Settled: nothing is searching and half a second changed nothing, icons included.
        for command in setup:
            send(command)
            before = None
            while (now := snapshot())["searching"] or now != before:
                before = now
                time.sleep(0.5)
        if headless:
            send("capture")
            if app.wait(timeout=30) != 0:
                sys.exit(f"the app drew no picture and exited with {app.returncode}")
            return
        window = json.loads(
            subprocess.run(
                ["osascript", "-l", "JavaScript", "-e", WINDOW % app.pid], capture_output=True, text=True, check=True
            ).stdout
        )
        if not window:
            sys.exit(f"the app shows no window after: {setup}")
        if not out.endswith(".gif"):
            subprocess.run(["screencapture", "-x", "-o", "-l", str(window["kCGWindowNumber"]), out], check=True)
            return
        b = window["kCGWindowBounds"]
        video = home / "window.mov"
        seconds = 1 + 0.3 * len(recorded) + 1
        rect = f"-R{b['X']:.0f},{b['Y']:.0f},{b['Width']:.0f},{b['Height']:.0f}"
        recording = subprocess.Popen(["screencapture", "-x", "-v", "-V", str(seconds), rect, str(video)])
        start, sent = time.monotonic(), 0
        while recording.poll() is None:
            if sent < len(recorded) and time.monotonic() - start >= 1 + 0.3 * sent:
                send(recorded[sent])
                sent += 1
            # A scripted app draws only when a command arrives; a real user's keys and caret
            # keep it drawing. A snapshot every 15 ms stands in for them.
            snapshot()
            time.sleep(0.015)
        palette = "fps=50,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=none"
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", video, "-vf", palette, out], check=True)
    finally:
        app.kill()


args = sys.argv[1:]
headless = args[0] == "--headless"
checkout, out, *commands = args[headless:]
main(Path(checkout).resolve(), out, commands, headless)
