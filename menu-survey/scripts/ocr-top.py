#!/usr/bin/env python3
"""What hearth's screen reading sees at the top of a window: the text rows of
its top 80 logical pixels and the menu bar it would find there, as JSON.

    ocr-top.py WINDOW_ID HEARTH_HELPERS_DIR [STRIP.png]
    ocr-top.py --buttons WINDOW_ID HEARTH_HELPERS_DIR

--buttons: the words of a first-run window's buttons (Skip, Later, OK...)
anywhere in it, with their centres in the window's logical pixels, as
{"buttons": [[label, x, y], ...]}: for windows without an accessibility tree,
which menu-probe.py then clicks through arbor (click-window).

STRIP.png: the window's top 120 logical pixels (greyscale) for a person to
look at (scripts/strips.py puts them on contact sheets).

Run inside a rig (arbor msg reaches the rig's arbor). The survey keeps it
with a no-tree app's result: a window whose top reads as words but holds no
menu bar has none; one that reads as noise (xfig's 10 px bitmap buttons)
proves nothing.
"""
import json
import sys

# hearth_ocr_menu.py lives beside this script since the helpers became Rust
# (helpers-rs/appmenu/src/ocr.rs is the one hearth runs).
sys.path.insert(0, sys.argv[2])
sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
import hearth_ocr_menu as o  # noqa: E402

BUTTONS = sys.argv[1] == "--buttons"
if BUTTONS:
    del sys.argv[1]
# Wizard and first-start words, as atspi-firstrun.py presses them: never
# Cancel, Quit, Exit, Install, Buy or a sign-in. Accept/Agree: the survey's
# throwaway rig (Ben's OK, 2026-12-01).
import re  # noqa: E402
BUTTON = re.compile(r"^(skip|skip onboarding|stay offline|later|not now|no thanks|close|ok|okay|continue|next|done|finish|get started|"
                    r"let's get started|start|got it|dismiss|accept|agree|i agree|let's go|maybe later|remind me later)$", re.I)

window = int(sys.argv[1])
s = o.Session(window)
try:
    p = s.shot()
    if not p:
        print(json.dumps({"error": "no capture"}))
        sys.exit(0)
    w, h, _ = o.read_png(p)
    ws = o.window_size(window)
    k = w / ws[0] if ws and ws[0] else 1.0
    if BUTTONS:
        found = []
        # A second pass with light greys darkened: grey-on-white button
        # labels ("Skip for now") are lost at the plain contrast.
        for r in o.ocr_rows(p, None) + o.ocr_rows(p, None, level=0.75):
            words = r.get("words") or []
            # One or two words of a row as a label ("Get Started", "Not now").
            for i in range(len(words)):
                for j in (i + 1, i + 2):
                    if j > len(words):
                        continue
                    label = " ".join(x["t"] for x in words[i:j]).strip(".!>:")
                    if BUTTON.match(label):
                        x0, x1 = words[i]["x0"], words[j - 1]["x1"]
                        y0 = min(x["y0"] for x in words[i:j])
                        y1 = max(x["y1"] for x in words[i:j])
                        found.append([label, round((x0 + x1) / 2 / k, 1), round((y0 + y1) / 2 / k, 1)])
        print(json.dumps({"buttons": found, "size": [w, h]}))
        sys.exit(0)
    rows = o.ocr_rows(p, (0, 0, w, min(h, int(80 * k))))
    bar = o.menu_bar(rows, k)
    if len(sys.argv) > 3:
        _, _, px = o.read_png(p)
        o.write_grey_png(sys.argv[3], w, min(h, int(120 * k)), px[:min(h, int(120 * k))])
    print(json.dumps({"rows": [r["text"] for r in sorted(rows, key=lambda r: r["y0"])],
                      "bar": [t for t, _ in bar], "size": [w, h]}))
finally:
    s.close()
