#!/usr/bin/env python3
"""Exercise Hearth's installed multicall entry points without starting a desktop."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


def check(binary, root):
    env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root),
               WAYLAND_DISPLAY="missing", DISPLAY="", DBUS_SESSION_BUS_ADDRESS="disabled:",
               HEARTH_OPEN_HANDED_OVER="1", BEN_NO_CRASH_UI="1")
    for name in ("hearth", "hearth-helpers", "hearth-open", "xdg-open", "open"):
        (root / name).symlink_to(binary)

    def run(*args, status=0):
        result = subprocess.run([root / args[0], *args[1:]], env=env, timeout=5,
                                text=True, capture_output=True)
        if result.returncode != status:
            raise SystemExit(f"{args}: expected exit {status}, got {result.returncode}"
                             f"\n{result.stderr[:300]}")
        return result

    names = run("hearth", "hearth-helpers", "--list").stdout.splitlines()
    if len(names) != len(set(names)) or len(names) != 40 or "hearth-open" not in names:
        raise SystemExit(f"unexpected helper inventory: {names}")
    for prefix in (("hearth-helpers",), ("hearth", "hearth-helpers"),
                   ("hearth", str(root / "hearth-helpers"))):
        if run(*prefix, "--list").stdout.splitlines() != names:
            raise SystemExit(f"{prefix}: --list mismatch")
        if run(*prefix, status=2).stdout.splitlines() != names:
            raise SystemExit(f"{prefix}: missing helper should print the inventory")
        if "no helper named missing" not in run(*prefix, "missing", status=127).stderr:
            raise SystemExit(f"{prefix}: missing diagnostic")
        for name in ("hearth-open", "xdg-open", "open"):
            if run(*prefix, name, "--version").stdout.strip() != "hearth-open 1":
                raise SystemExit(f"{prefix}: failed to dispatch {name}")
    for name in ("hearth-open", "xdg-open", "open"):
        if run(name, "--version").stdout.strip() != "hearth-open 1":
            raise SystemExit(f"failed to dispatch {name} link")
    print(f"PASS: {len(names)} helpers, installed links, aliases, subcommands and exit codes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    with tempfile.TemporaryDirectory() as directory:
        check(parser.parse_args().binary.resolve(strict=True), Path(directory))
