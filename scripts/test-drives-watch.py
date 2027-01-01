#!/usr/bin/env python3
"""Check the real UDisks2 snapshot from an isolated Hearth multicall build."""
import argparse
import json
from pathlib import Path
import subprocess


def snapshot(binary):
    # A watcher normally blocks after emitting the initial JSON. A deadline
    # alone cannot distinguish success from a hung monitor or a dead helper.
    with subprocess.Popen(
        [binary, "hearth-helpers", "hearth-drives", "watch"],
        stdout=subprocess.PIPE, text=True,
    ) as watcher:
        try:
            output, _ = watcher.communicate(timeout=4)
        except subprocess.TimeoutExpired:
            watcher.terminate()
            try:
                output, _ = watcher.communicate(timeout=2)
            except subprocess.TimeoutExpired:
                watcher.kill()
                watcher.communicate()
                raise SystemExit("drive watcher ignored SIGTERM")
        else:
            raise SystemExit(f"drive watcher exited early with status {watcher.returncode}")
    if not output.strip():
        raise SystemExit("drive watcher produced no snapshot")
    return json.loads(output.splitlines()[0])["devices"]


def check(devices, expected):
    if not isinstance(devices, list):
        raise SystemExit("devices must be an array")
    paths = set()
    for device in devices:
        path = device["path"]
        if path in paths:
            raise SystemExit(f"duplicate drive {path}")
        paths.add(path)
        actual = subprocess.check_output(["lsblk", "-nbdo", "SIZE", "--", path], text=True)
        if device["size"] != int(actual):
            raise SystemExit(f"incorrect capacity for {path}")
        for volume in device["filesystems"]:
            mount = volume.get("mountpoint")
            if mount:
                targets = subprocess.check_output(
                    ["findmnt", "--json", "--output", "TARGET", "--source", volume["path"]],
                    text=True,
                )
                if mount not in {row["target"] for row in json.loads(targets)["filesystems"]}:
                    raise SystemExit(f"incorrect mount for {volume['path']}")
    if expected and expected not in paths:
        raise SystemExit(f"expected {expected} in drive snapshot")
    print(f"Validated {len(paths)} drives")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--expect", help="require a particular disk, for example /dev/sdb")
    args = parser.parse_args()
    check(snapshot(args.binary.resolve(strict=True)), args.expect)
