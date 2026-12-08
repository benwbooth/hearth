#!/usr/bin/env python3
"""Get an app past its first-run wizard in the survey's throwaway home
(PCSX2's Setup Wizard, puNES's folder wizard...), so its main window and
menus can be measured. Run by menu-probe.py inside the rig, with hearth's
Python (gi/Atspi).

Presses, over AT-SPI, a showing button of the app named like a wizard step:
Finish/Done/Skip first, then Next/Continue/Get Started, then Close/OK, then
No (a yes/no question: the answer that changes nothing). Never Cancel,
Quit or Exit. Accept/Agree only with --accept-licenses: the survey's
throwaway test rig, never a real home (Ben's OK, 2026-12-01: JetBrains'
user agreement, Synology's EULA stood in front of their windows); then a
checkbox saying the agreement was read is ticked first, and a data-sharing
question is answered "Don't Send". Up to ROUNDS presses, a second apart,
until none is left.

Usage: atspi-firstrun.py [--accept-licenses] PID [WINDOW_TITLE]
Prints one JSON object: {"pressed": [labels]}.
"""
import json
import re
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

ORDER = [re.compile(p, re.I) for p in (
    r"^(&)?(finish|done|skip( (this|setup|tour|for now|onboarding))?|stay offline|not now|maybe later|later|no,? thanks)\W*$",
    r"^(&)?(next|continue|(let'?s )?get started|start( using)?|let'?s go|begin)\W*[>›»]*$",
    r"^(&)?(close|ok|okay|got it|dismiss)\W*$",
    # A yes/no question in front (DOSBox-X: "use this folder as the working
    # directory?"): No, the answer that changes nothing.
    r"^(&)?no\W*$",
)]
NEVER = re.compile(r"accept|agree|cancel|quit|exit|delete|remove|install|buy|sign ?in|log ?in|register", re.I)
ACCEPT = "--accept-licenses" in sys.argv
if ACCEPT:
    sys.argv.remove("--accept-licenses")
    NEVER = re.compile(r"cancel|quit|exit|delete|remove|install|buy|sign ?in|log ?in|register|do not accept|don'?t accept|disagree|decline", re.I)
    ORDER = [re.compile(r"^(&)?(don'?t send|do not send)\W*$", re.I),
             re.compile(r"^(&)?(i )?(accept|agree)( (and|&) continue)?\W*$", re.I)] + ORDER
# A checkbox confirming the agreement was read (JetBrains: "I confirm that
# I have read and accept the terms"), ticked before Continue.
READ_BOX = re.compile(r"(have read|read and accept|i accept|i agree|accept the terms|agree to)", re.I)
ROUNDS = 8


def ancestors(pid):
    seen = []
    try:
        while pid > 1 and len(seen) < 32:
            seen.append(pid)
            with open(f"/proc/{pid}/stat") as f:
                pid = int(f.read().rsplit(")", 1)[1].split()[1])
    except (OSError, ValueError, IndexError):
        pass
    return seen


def app_of(pid, title=""):
    desk = Atspi.get_desktop(0)
    mine = set(ancestors(pid))
    for i in range(desk.get_child_count()):
        a = desk.get_child_at_index(i)
        try:
            if a and a.get_process_id() in mine:
                return a
        except Exception:
            continue
    # A Flatpak's X11 window: its pid is the sandbox's. By exact frame title.
    byname = []
    for i in range(desk.get_child_count()):
        a = desk.get_child_at_index(i)
        try:
            if title and a and any((a.get_child_at_index(k).get_name() or "") == title
                                   for k in range(min(a.get_child_count(), 20))):
                byname.append(a)
        except Exception:
            continue
    return byname[0] if len(byname) == 1 else None


CONTROLS = {"minimize", "maximize", "restore", "minimise", "maximise", "unmaximize"}


def window_control(o):
    """A header bar's Close beside Minimize/Maximize: it would close the
    app's own window (LACT: its daemon dialog's Close, then the window's)."""
    try:
        p = o.get_parent()
        names = {(p.get_child_at_index(i).get_name() or "").strip().lower()
                 for i in range(min(p.get_child_count(), 12))}
        return bool(names & CONTROLS)
    except Exception:
        return False


def buttons(app):
    R = Atspi.Role
    roles = {R.PUSH_BUTTON, R.BUTTON} if hasattr(R, "BUTTON") else {R.PUSH_BUTTON}
    found, todo = [], [(app, 0)]
    while todo and len(found) < 200:
        o, d = todo.pop()
        try:
            if o.get_role() in roles:
                name = (o.get_name() or "").strip()
                st = o.get_state_set()
                if name and st.contains(Atspi.StateType.SHOWING) and st.contains(Atspi.StateType.SENSITIVE) \
                        and not window_control(o):
                    found.append((name, o))
                continue
            if d < 25:
                for i in range(min(o.get_child_count(), 200)):
                    c = o.get_child_at_index(i)
                    if c:
                        todo.append((c, d + 1))
        except Exception:
            continue
    return found


def tick_agreement(app):
    """Tick each showing, unticked agreement checkbox; True if any."""
    R, ticked, todo = Atspi.Role, False, [(app, 0)]
    while todo:
        o, d = todo.pop()
        try:
            if o.get_role() == R.CHECK_BOX:
                st = o.get_state_set()
                if READ_BOX.search(o.get_name() or "") and st.contains(Atspi.StateType.SHOWING) \
                        and not st.contains(Atspi.StateType.CHECKED):
                    ticked = press(o) or ticked
                continue
            if d < 25:
                for i in range(min(o.get_child_count(), 200)):
                    c = o.get_child_at_index(i)
                    if c:
                        todo.append((c, d + 1))
        except Exception:
            continue
    return ticked


def press(o):
    a = o.get_action_iface()
    if not a or not a.get_n_actions():
        return False
    names = [(a.get_action_name(i) or "").lower() for i in range(a.get_n_actions())]  # noqa
    idx = next((i for i, n in enumerate(names) if n in ("press", "click", "activate")), 0)
    return a.do_action(idx)


def main():
    pid = int(sys.argv[1])
    title = sys.argv[2] if len(sys.argv) > 2 else ""
    Atspi.init()
    pressed, last, same = [], None, 0
    app = None
    for _ in range(ROUNDS):
        # The same app as last round when its window changed title (PyCharm's
        # agreement, then its "Data Sharing" question).
        app = app_of(pid, title) or app
        if app is None:
            break
        try:
            app.clear_cache()
        except Exception:
            pass
        if ACCEPT and tick_agreement(app):
            pressed.append("[ticked agreement]")
            time.sleep(0.8)
        cands = [(n, o) for n, o in buttons(app) if not NEVER.search(n)]
        # Close dismisses a dialog in front of a window; with one window
        # left it would close the app itself (IntelliJ's own title bar's
        # Close, not recognised as a window control, after its agreement).
        try:
            windows = sum(1 for i in range(app.get_child_count())
                          if (app.get_child_at_index(i).get_state_set().contains(Atspi.StateType.SHOWING)))
        except Exception:
            windows = 1
        if windows <= 1:
            cands = [(n, o) for n, o in cands if not re.match(r"^(&)?(close|dismiss)\W*$", n, re.I)]
        pick = None
        for pat in ORDER:
            pick = next(((n, o) for n, o in cands if pat.search(n)), None)
            if pick:
                break
        if not pick:
            break
        # The same buttons after a press: it changed nothing (PCSX2's Next
        # without a BIOS only raises a warning). Stop after two of those.
        sig = tuple(sorted(n for n, _ in cands))
        same = same + 1 if sig == last else 0
        last = sig
        if same >= 2:
            break
        try:
            if not press(pick[1]):
                break
        except Exception:
            break
        pressed.append(pick[0])
        time.sleep(1.2)
    print(json.dumps({"pressed": pressed}))


if __name__ == "__main__":
    main()
