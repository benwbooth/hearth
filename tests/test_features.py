#!/usr/bin/env python3
"""Repeatable end-to-end feature test suite for hearth-ben.

Exercises CLI flags, multicall helpers, headless shell MenuBar (Desktop, live
sparklines, clock), 25-icon Dock pill with zero bounding-box overlaps,
interactive clicks on MenuBar indicators / Search / Control Center / System
Menu / Dock, and Greeter mode using isolated XDG directories.

NEVER touches ~/.local/bin/hearth or the live compositor.
"""

from __future__ import annotations

import json
import os
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

REPO = Path(__file__).resolve().parent.parent
BIN = REPO / "out" / "hearth_ben"


def make_isolated_env(td: str, extra: dict[str, str] | None = None) -> dict[str, str]:
    cfg = os.path.join(td, "config")
    data = os.path.join(td, "data")
    cache = os.path.join(td, "cache")
    state = os.path.join(td, "state")
    os.makedirs(os.path.join(cfg, "hearth"), exist_ok=True)
    os.makedirs(data, exist_ok=True)
    os.makedirs(cache, exist_ok=True)
    os.makedirs(state, exist_ok=True)

    env = os.environ.copy()
    env.update(
        {
            "XDG_CONFIG_HOME": cfg,
            "XDG_DATA_HOME": data,
            "XDG_CACHE_HOME": cache,
            "XDG_STATE_HOME": state,
            "BEN_NO_CRASH_UI": "1",
            "BEN_UI_PERF": "1",
        }
    )
    if extra:
        env.update(extra)
    return env


def run_cmd(
    args: list[str],
    env: dict[str, str],
    timeout: int = 30,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(BIN), *args],
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
    )


def run_probe(
    args: list[str],
    script_lines: list[str],
    timeout: int = 45,
) -> tuple[subprocess.CompletedProcess[str], dict[str, Any], dict[str, tuple[int, int]]]:
    """Run hearth_ben with UIPROBE_SCRIPT in an isolated temp dir.

    Returns (CompletedProcess, parsed JSON dumps by stem, PNG dimensions by stem).
    """
    with tempfile.TemporaryDirectory(prefix="hearth-ben-test-") as td:
        probe_out = os.path.join(td, "probe_out")
        os.makedirs(probe_out, exist_ok=True)
        script_path = os.path.join(td, "probe.script")
        with open(script_path, "w", encoding="utf-8") as f:
            f.write("\n".join(script_lines) + "\n")

        env = make_isolated_env(
            td,
            {
                "UIPROBE_SCRIPT": script_path,
                "UIPROBE_OUT": probe_out,
            },
        )
        proc = run_cmd(args, env=env, timeout=timeout)

        dumps: dict[str, Any] = {}
        pngs: dict[str, tuple[int, int]] = {}
        for entry in sorted(Path(probe_out).iterdir()):
            if entry.suffix == ".json":
                dumps[entry.stem] = json.loads(entry.read_text(encoding="utf-8"))
            elif entry.suffix == ".png":
                data = entry.read_bytes()
                assert data[:8] == b"\x89PNG\r\n\x1a\n", f"Invalid PNG header: {entry}"
                w, h = struct.unpack(">II", data[16:24])
                pngs[entry.stem] = (w, h)
        return proc, dumps, pngs


def walk_nodes(node: dict[str, Any], path: str = ""):
    t = node.get("t", "")
    idn = node.get("id", "")
    cur_path = f"{path}/{t}" + (f"#{idn}" if idn else "")
    yield cur_path, node
    for child in node.get("c", []):
        yield from walk_nodes(child, cur_path)


def rects_overlap(a: tuple[float, float, float, float], b: tuple[float, float, float, float], eps: float = 0.5) -> bool:
    ax, ay, aw, ah = a
    bx, by, bw, bh = b
    if aw <= 0 or ah <= 0 or bw <= 0 or bh <= 0:
        return False
    return (ax + aw > bx + eps) and (bx + bw > ax + eps) and (ay + ah > by + eps) and (by + bh > ay + eps)


def find_overlaps(boxes: list[tuple[str, tuple[float, float, float, float]]]) -> list[str]:
    overlaps: list[str] = []
    for i in range(len(boxes)):
        name_a, rect_a = boxes[i]
        for j in range(i + 1, len(boxes)):
            name_b, rect_b = boxes[j]
            if rects_overlap(rect_a, rect_b):
                overlaps.append(f"{name_a} {rect_a} overlaps {name_b} {rect_b}")
    return overlaps


def test_cli_version() -> str:
    with tempfile.TemporaryDirectory(prefix="hearth-ver-") as td:
        r = run_cmd(["--version"], make_isolated_env(td))
        assert r.returncode == 0, f"rc={r.returncode}, stderr={r.stderr}"
        assert "hearth 0.1.0" in r.stdout, f"unexpected stdout: {r.stdout!r}"
        return r.stdout.strip()


def test_cli_help() -> str:
    with tempfile.TemporaryDirectory(prefix="hearth-help-") as td:
        r = run_cmd(["--help"], make_isolated_env(td))
        assert r.returncode == 0, f"rc={r.returncode}, stderr={r.stderr}"
        for tok in ("hearth", "--greeter", "--bar", "--dock", "--popup", "--with-dock", "hearth-helpers"):
            assert tok in r.stdout, f"missing {tok!r} in --help output"
        return f"{len(r.stdout.splitlines())} lines with all expected flags"


def test_helpers_list() -> str:
    with tempfile.TemporaryDirectory(prefix="hearth-helpers-") as td:
        env = make_isolated_env(td)
        r = run_cmd(["hearth-helpers", "--list"], env)
        assert r.returncode == 0, f"rc={r.returncode}, stderr={r.stderr}"
        helpers = [ln.strip() for ln in r.stdout.splitlines() if ln.strip()]
        assert len(helpers) >= 30, f"expected >= 30 helpers, got {len(helpers)}"
        required = [
            "hearth-accounts",
            "hearth-ai",
            "hearth-appmenu",
            "hearth-clipboard",
            "hearth-network",
            "hearth-sysinfo",
            "hearth-wallpaper",
            "hearth-search",
            "hearth-session",
        ]
        for h in required:
            assert h in helpers, f"missing helper {h!r}"

        # Unknown helper should fail cleanly with exit 127
        r_bad = run_cmd(["hearth-helpers", "__nonexistent_helper__"], env)
        assert r_bad.returncode == 127, f"expected rc=127 for unknown helper, got {r_bad.returncode}"
        return f"{len(helpers)} helpers listed; unknown helper exits 127"


def test_sysinfo_once() -> str:
    with tempfile.TemporaryDirectory(prefix="hearth-sysinfo-") as td:
        r = run_cmd(["hearth-helpers", "hearth-sysinfo", "--once"], make_isolated_env(td))
        assert r.returncode == 0, f"rc={r.returncode}, stderr={r.stderr}"
        payload = json.loads(r.stdout)
        assert isinstance(payload, dict), "sysinfo output must be JSON object"
        assert "cpu" in payload and payload["cpu"].get("cores", 0) > 0, f"invalid cpu: {payload.get('cpu')}"
        assert "memory" in payload and payload["memory"].get("total", 0) > 0, f"invalid memory: {payload.get('memory')}"
        assert "os" in payload and payload["os"].get("kernel"), f"invalid os: {payload.get('os')}"
        assert "machine" in payload and payload["machine"].get("hostname"), f"invalid machine: {payload.get('machine')}"
        return f"host={payload['machine']['hostname']}, cores={payload['cpu']['cores']}, kernel={payload['os']['kernel']}"


def test_menubar_and_dock_layout() -> str:
    proc, dumps, pngs = run_probe(
        ["--with-dock"],
        [
            "wait 600",
            "dump initial",
            "clickables initial_click",
            "shot initial",
            "quit",
        ],
    )
    assert proc.returncode == 0, f"rc={proc.returncode}, stderr={proc.stderr[-400:]}"
    assert "initial" in dumps, "missing initial.json dump"
    assert "initial_click" in dumps, "missing initial_click.json"
    assert "initial" in pngs, "missing initial.png screenshot"
    assert pngs["initial"] == (1440, 900), f"unexpected screenshot dims: {pngs['initial']}"

    windows = dumps["initial"]
    assert len(windows) >= 1, "expected at least 1 window"
    root = windows[0]["root"]

    nodes = list(walk_nodes(root))

    # 1. MenuBar checks
    menubar_nodes = [(p, n) for p, n in nodes if n.get("t") == "MenuBar"]
    assert menubar_nodes, "MenuBar not found in UI tree"
    _, mb = menubar_nodes[0]
    assert mb["w"] == 1440 and mb["h"] > 0 and mb["y"] == 0, f"unexpected MenuBar geometry: {mb}"

    # Desktop label
    desktop_labels = [
        (p, n)
        for p, n in nodes
        if n.get("text") == "Desktop" and "/MenuBar#bar/" in p and n.get("w", 0) > 0 and n.get("h", 0) > 0
    ]
    assert desktop_labels, "MenuBar 'Desktop' label not found"

    # Live sparklines (CPU & MEM with Canvas#graph)
    cpu_labels = [(p, n) for p, n in nodes if n.get("text") == "CPU" and "/SysMonitor#root/" in p]
    mem_labels = [(p, n) for p, n in nodes if n.get("text") == "MEM" and "/SysMonitor#root/" in p]
    sparklines = [
        (p, n)
        for p, n in nodes
        if n.get("t") == "Canvas" and n.get("id") == "graph" and "/SysMonitor#root/" in p and n.get("w", 0) > 0 and n.get("h", 0) > 0
    ]
    assert cpu_labels, "CPU SysMonitor label missing"
    assert mem_labels, "MEM SysMonitor label missing"
    assert len(sparklines) >= 2, f"expected >= 2 sparkline canvases, got {len(sparklines)}"

    # Clock
    clock_labels = [
        (p, n)
        for p, n in nodes
        if "/Clock#root/" in p and n.get("text") and re.search(r"\d{2}:\d{2}", n["text"])
    ]
    assert clock_labels, "MenuBar Clock label with HH:MM missing"
    clock_text = clock_labels[0][1]["text"]

    # Zero bounding-box overlaps among visible MenuBar top-level items (left + statusRow)
    menubar_boxes: list[tuple[str, tuple[float, float, float, float]]] = []
    for p, n in nodes:
        if p.endswith("/RowLayout#left") or p.endswith("/RowLayout#statusRow"):
            for idx, ch in enumerate(n.get("c", [])):
                w, h = float(ch.get("w", 0)), float(ch.get("h", 0))
                if w > 0.5 and h > 0.5:
                    label = f"{ch.get('t', '?')}#{ch.get('id', idx)}@{ch.get('x')}"
                    menubar_boxes.append((label, (float(ch["x"]), float(ch["y"]), w, h)))
    assert len(menubar_boxes) >= 6, f"expected >= 6 visible MenuBar items, got {len(menubar_boxes)}"
    mb_overlaps = find_overlaps(menubar_boxes)
    assert not mb_overlaps, f"MenuBar bounding-box overlaps detected: {mb_overlaps}"

    # 2. 25-icon Dock pill checks
    dock_nodes = [(p, n) for p, n in nodes if n.get("t") == "Dock"]
    assert dock_nodes, "Dock not found in UI tree"
    _, dock = dock_nodes[0]
    assert dock["w"] == 1440 and dock["y"] > 600, f"unexpected Dock geometry: {dock}"

    clickables = dumps["initial_click"]
    dock_clickables = [c for c in clickables if "Dock#dockWin" in c.get("path", "")]
    assert len(dock_clickables) == 25, f"expected 25 clickable dock icons, got {len(dock_clickables)}"

    # Collect actual bounding boxes of all 25 dock icons (launcher + TaskButtons)
    dock_icon_boxes: list[tuple[str, tuple[float, float, float, float]]] = []
    for p, n in nodes:
        if "/Dock#dockWin/" in p and (n.get("t") == "TaskButton" or (n.get("t") == "MouseArea" and n.get("id") == "lp")):
            w, h = float(n.get("w", 0)), float(n.get("h", 0))
            if w > 0.5 and h > 0.5:
                dock_icon_boxes.append((f"{n.get('t')}@{n.get('x')}", (float(n["x"]), float(n["y"]), w, h)))
    assert len(dock_icon_boxes) == 25, f"expected 25 dock icon rects, got {len(dock_icon_boxes)}"

    for name, (x, y, w, h) in dock_icon_boxes:
        assert 0 <= x and x + w <= 1440, f"dock icon out of horizontal bounds: {name} {(x, y, w, h)}"
        assert y >= 800 and y + h <= 900, f"dock icon out of vertical dock pill bounds: {name} {(x, y, w, h)}"

    dock_overlaps = find_overlaps(dock_icon_boxes)
    assert not dock_overlaps, f"Dock icon bounding-box overlaps detected: {dock_overlaps}"

    return (
        f"MenuBar({len(menubar_boxes)} items, 0 overlaps, Desktop + {len(sparklines)} sparklines + Clock '{clock_text}'); "
        f"Dock(25 icons, 0 overlaps); PNG 1440x900"
    )


def test_menubar_and_dock_interactions() -> str:
    # First discover exact coordinates of MenuBar indicators & Search / Settings / ControlCenter / Dock
    proc0, dumps0, _ = run_probe(
        ["--with-dock"],
        ["wait 400", "dump init", "quit"],
    )
    assert proc0.returncode == 0, f"discovery run failed: rc={proc0.returncode}"
    nodes0 = list(walk_nodes(dumps0["init"][0]["root"]))

    def center_of(predicate, desc: str) -> tuple[int, int]:
        for p, n in nodes0:
            if predicate(p, n) and float(n.get("w", 0)) > 1 and float(n.get("h", 0)) > 1:
                cx = int(round(float(n["x"]) + float(n["w"]) / 2.0))
                cy = int(round(float(n["y"]) + float(n["h"]) / 2.0))
                return cx, cy
        raise AssertionError(f"Could not locate {desc} in UI tree")

    targets = [
        ("sysmenu", center_of(lambda p, n: n.get("t") == "SystemMenu", "SystemMenu")),
        ("desktop", center_of(lambda p, n: n.get("text") == "Desktop" and "/MenuBar#bar/" in p, "GlobalMenu Desktop")),
        ("sysmon", center_of(lambda p, n: n.get("t") == "SysMonitor", "SysMonitor")),
        ("search", center_of(lambda p, n: n.get("t") == "SearchButton", "SearchButton")),
        ("settings_cc", center_of(lambda p, n: n.get("t") == "ControlCenter", "ControlCenter")),
        ("clock", center_of(lambda p, n: n.get("t") == "Clock", "Clock")),
        ("dock_launcher", center_of(lambda p, n: "/Dock#dockWin/" in p and n.get("id") == "lp", "Dock Launcher")),
        ("dock_task0", center_of(lambda p, n: "/Dock#dockWin/" in p and n.get("t") == "TaskButton", "Dock TaskButton")),
    ]

    script = ["wait 500", "dump before"]
    for name, (cx, cy) in targets:
        script.append(f"move {cx} {cy}")
        script.append(f"click {cx} {cy}")
        script.append("wait 150")
        script.append(f"dump after_{name}")
    script.extend(["shot after_all", "quit"])

    proc, dumps, pngs = run_probe(["--with-dock"], script)
    assert proc.returncode == 0, f"interaction run crashed: rc={proc.returncode}, stderr={proc.stderr[-500:]}"
    assert "after_all" in pngs and pngs["after_all"] == (1440, 900), f"bad final screenshot: {pngs}"

    for name, _ in targets:
        key = f"after_{name}"
        assert key in dumps and len(dumps[key]) >= 1, f"missing dump {key}"
        post_nodes = list(walk_nodes(dumps[key][0]["root"]))
        assert any(n.get("t") == "MenuBar" for _, n in post_nodes), f"MenuBar missing after clicking {name}"
        assert any(n.get("t") == "Dock" for _, n in post_nodes), f"Dock missing after clicking {name}"

    clicked_names = ", ".join(name for name, _ in targets)
    return f"clicked {len(targets)} targets cleanly ({clicked_names}) with 0 crashes"


def test_greeter_mode() -> str:
    proc, dumps, pngs = run_probe(
        ["--greeter"],
        [
            "wait 400",
            "dump greeter",
            "shot greeter",
            "quit",
        ],
    )
    assert proc.returncode == 0, f"greeter rc={proc.returncode}, stderr={proc.stderr[-400:]}"
    assert "greeter" in dumps and len(dumps["greeter"]) >= 1, "missing greeter dump"
    assert "greeter" in pngs and pngs["greeter"] == (1440, 900), f"unexpected greeter png: {pngs}"

    nodes = list(walk_nodes(dumps["greeter"][0]["root"]))
    texts = [n["text"] for _, n in nodes if n.get("text")]
    assert any(re.search(r"\d{2}:\d{2}", t) for t in texts), f"greeter clock missing in {texts}"
    for action in ("Sleep", "Restart", "Shut Down"):
        assert action in texts, f"greeter action {action!r} missing in {texts}"
    return f"rendered greeter clock + Sleep/Restart/Shut Down; PNG 1440x900"


TESTS = [
    ("CLI --version", test_cli_version),
    ("CLI --help", test_cli_help),
    ("Multicall hearth-helpers --list & error handling", test_helpers_list),
    ("hearth-sysinfo --once live telemetry JSON", test_sysinfo_once),
    ("Headless shell MenuBar + Sparklines + Clock + 25-icon Dock (0 overlaps)", test_menubar_and_dock_layout),
    ("Interactive MenuBar indicators / Search / ControlCenter / SystemMenu / Dock clicks", test_menubar_and_dock_interactions),
    ("Headless Greeter mode (--greeter)", test_greeter_mode),
]


def main() -> int:
    if not BIN.exists():
        print(f"FAIL: binary not found at {BIN}", file=sys.stderr)
        return 1

    passed = 0
    failed = 0
    print(f"=== hearth-ben Feature Test Suite ({BIN}) ===")
    for title, fn in TESTS:
        try:
            detail = fn()
            print(f"  [PASS] {title}: {detail}")
            passed += 1
        except Exception as exc:
            print(f"  [FAIL] {title}: {exc}")
            failed += 1

    total = passed + failed
    print(f"=== Summary: {passed}/{total} PASS, {failed} FAIL ===")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
