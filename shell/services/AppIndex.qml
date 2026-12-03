pragma Singleton
import QtQuick
import Quickshell

// Every desktop entry as a plain JS object, rebuilt off any binding.
//
// Reading DesktopEntry properties inside a binding makes QML track each one
// (object, property) as a dependency, and adding a dependency scans the ones
// already tracked: a binding over ~600 apps × 6 properties spent seconds in
// QQmlJavaScriptExpression::needsPropertyChangeTrigger and froze the whole
// shell for ~3.5 s when Search opened (perf, 2026-12-02). Here the entries
// are read in a plain function (no tracking), so bindings that use `apps`
// depend on this one property only. Use it instead of looping over
// DesktopEntries.applications.values in any binding.
Singleton {
    id: root

    // [{ entry, id, name, genericName, comment, icon, keywords, noDisplay, startupClass }]
    property var apps: []

    function rebuild() {
        const out = [];
        const list = [];
        for (const e of DesktopEntries.applications.values) {
            list.push(e);
            out.push({
                entry: e, id: e.id, name: e.name || "", genericName: e.genericName || "", comment: e.comment || "",
                icon: e.icon || "", keywords: e.keywords || [], noDisplay: !!e.noDisplay, startupClass: e.startupClass || ""
            });
        }
        watch(list);
        apps = out;
    }

    // Entries can change in place (Quickshell updates them on a .desktop
    // edit without always emitting valuesChanged), so watch each one too.
    property var watched: []
    function schedule() { if (!timer.running) timer.start() }
    function watch(list) {
        const w = watched;
        if (w.length === list.length && w.every((e, i) => e === list[i])) return;
        for (const e of w) {
            try {
                e.nameChanged.disconnect(schedule);
                e.iconChanged.disconnect(schedule);
                e.noDisplayChanged.disconnect(schedule);
            } catch (err) {}
        }
        for (const e of list) {
            try {
                e.nameChanged.connect(schedule);
                e.iconChanged.connect(schedule);
                e.noDisplayChanged.connect(schedule);
            } catch (err) {}
        }
        watched = list;
    }

    Connections {
        target: DesktopEntries.applications
        function onValuesChanged() { root.schedule() }
    }
    Timer { id: timer; interval: 200; onTriggered: root.rebuild() }
    Component.onCompleted: rebuild()
}
