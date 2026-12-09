//@ pragma UseQApplication
//@ pragma NativeTextRendering
//@ pragma IconTheme breeze-dark
// Fixed id: state/cache dirs are otherwise keyed by the shell's path,
// which changes with every Nix build (losing pins, weather, wallpaper).
//@ pragma ShellId hearth
import QtQuick
import Quickshell
import "bar"
import "desktop"
import "lock"
import "popups"
import "services"

ShellRoot {
    // Touch singletons that own IPC targets (or start daemons): singletons
    // are created on first use, so e.g. `session` (Super+L) wouldn't exist.
    Component.onCompleted: { void Notifications; void Session; void AppMenu; void Help; void Mouse; void Power; void Keyboard; void InputMethods; void Lock; void Displays; void WindowRules; void Binds; void Clipboard; void Search; void Voice; void Ai; void About; void Benos; void ColorScheme; void TrayWindows; void DockMinimize; void Launchpad; void VolumeFeedback; void BehindNotice; }
    // Ignore Qt's nameless placeholder screen while all outputs are absent
    // (e.g. DisplayPort briefly dropping HPD on wake): creating bars/docks on
    // it fails to map and spams layer_shell errors.
    readonly property var realScreens: Quickshell.screens.filter(s => !!s.name)
    // The wallpaper (services/Wallpaper.qml): hearth's own background
    // surface on every screen.
    Variants {
        model: realScreens
        Background {}
    }
    // Layout "mac" (default): menu bar + dock; "panel": the classic bottom
    // panel. Settings > Layout, or settings.json `layout`.
    Variants {
        model: Settings.mac ? realScreens : []
        MenuBar {}
    }
    Variants {
        model: Settings.mac ? realScreens : []
        Dock {}
    }
    Variants {
        model: Settings.mac ? [] : realScreens
        Bar {}
    }

    // hearth's lock screen (services/Lock.qml): ext-session-lock surfaces.
    LockScreen {}
    Osd {}
    // "Touch the fingerprint reader" while sudo waits for a finger.
    FingerprintPrompt {}
    BtPairDialog {}
    // FanzyZones: arbor's own zones (services/ArborZones.qml).
    LazyLoader { active: Compositor.isArbor; ZoneOverlay {} }
    Switcher {}
    Overview {}
    WallpaperInfo {}
    Screenshot {}
    ScreenshotEditor {}
    ZoneEditorWindow {}
    SettingsWindow {}
    HotCorners {}
    DisplayConfirm {}
    SessionConfirm {}
    RestartNotice {}
    HelpWindow {}
    DockingTutorial {}
    SearchWindow {}
    LaunchpadWindow {}
    VoiceOverlay {}
    AboutWindow {}
    PolkitDialog {}
    // The keyring's password prompt (services/KeyringPrompter).
    KeyringDialog {}
    // What apps ask through the desktop portal (services/Portal.qml):
    // permissions, Open With, printing, adding web apps.
    PortalDialog {}
    NotificationBanners {}
    NotificationCenter {}
}
