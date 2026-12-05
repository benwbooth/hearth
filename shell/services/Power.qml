pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// Sleep & power (Settings > Sleep & Power). Under arbor hearth runs the
// idle daemon itself: hearth-idle with the values from settings.json `power`
// (display off, lock, sleep after N seconds idle, lock before sleep),
// restarted whenever they change. arbor only reports idle time when no app
// holds an idle inhibitor (a playing video, a game, a presentation), so
// those keep the screen on by themselves.
//
// The power button runs `hearth-ipc call power button`, which does what
// "When I press the power button" says.
Singleton {
    id: root

    readonly property var p: Settings.power
    readonly property bool active: Compositor.isArbor && Settings.loaded

    // hearth-idle (ext-idle-notify + logind, in process): lock, screens off
    // (on again on input), sleep after N seconds idle, and lock before sleep
    // (holding sleep until the lock screen is up). One per Wayland display.
    readonly property var command: ["hearth-idle", JSON.stringify({
        lock: Number(p.lock) || 0, displayOff: Number(p.displayOff) || 0,
        sleep: Number(p.sleep) || 0, lockOnSleep: !!p.lockOnSleep })]
    readonly property var idleArgs: command.slice(1)

    onCommandChanged: restart.restart()
    onActiveChanged: restart.restart()
    Timer {
        id: restart
        interval: 400
        onTriggered: {
            idle.running = false;
            if (root.active) idle.running = true;
        }
    }
    Process {
        id: idle
        command: root.command
        stderr: SplitParser { onRead: l => console.warn("hearth-idle:", l) }
        onExited: code => { if (root.active && code !== 0 && code !== 143 && code !== 15) retry.start(); }
    }
    Timer { id: retry; interval: 5000; onTriggered: if (root.active && !idle.running) idle.running = true }

    function powerButton() {
        switch (p.powerButton) {
        case "sleep": Session.run("suspend"); break;
        case "lock": Session.run("lock"); break;
        case "poweroff": Session.request("poweroff"); break;
        case "displayoff": Compositor.arborAction("PowerOffMonitors", {}); break;
        case "nothing": break;
        default: Session.menu(); break;
        }
    }

    IpcHandler {
        target: "power"
        function button(): void { root.powerButton(); }
        function running(): bool { return idle.running; }
        function idleCommand(): string { return JSON.stringify(root.idleArgs); }
    }
}
