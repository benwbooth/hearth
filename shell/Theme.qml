pragma Singleton
import QtQuick
import Quickshell
import "services"

// Colours and sizes. Breeze Dark / Breeze Light, picked by Settings
// (appearance.mode: dark, light, or auto by time of day), with the accent
// from settings. The `glass*` colours are the translucent macOS-style
// surfaces (menu bar, dock, menus): the compositor blurs what's behind them
// (hypr/hyprland.lua layer rules, arbor/hearth-layer-rules.kdl); without blur
// they are still opaque enough to read.
Singleton {
    id: root

    readonly property var ap: Settings.appearance
    SystemClock { id: clock; precision: SystemClock.Hours }
    readonly property bool dark: ap.mode === "light" ? false
                               : ap.mode === "auto" ? (clock.hours < 7 || clock.hours >= 19)
                               : true

    readonly property color bg: dark ? "#202326" : "#eff0f1"
    readonly property color bgAlt: dark ? "#292c30" : "#fcfcfc"
    readonly property color bgRaised: dark ? "#31363b" : "#ffffff"
    readonly property color border: dark ? "#3f444a" : "#c9ced3"
    readonly property color fg: dark ? "#fcfcfc" : "#232629"
    readonly property color fgDim: dark ? "#a1a9b1" : "#6e7882"
    // macOS's system blue is a shade lighter in dark mode (#0a84ff): the
    // same blue the apps' menus use (shared/app-menus/MacMenuStyle.qml).
    readonly property color accent: {
        const a = String(ap.accent || "#007aff").toLowerCase()
        return a === "#007aff" && dark ? "#0a84ff" : a
    }
    readonly property color accentDim: Qt.rgba(accent.r, accent.g, accent.b, dark ? 0.35 : 0.25)
    readonly property color accentText: "#ffffff"
    readonly property color hover: dark ? Qt.rgba(1, 1, 1, 0.08) : Qt.rgba(0, 0, 0, 0.07)
    readonly property color pressed: dark ? Qt.rgba(1, 1, 1, 0.14) : Qt.rgba(0, 0, 0, 0.12)
    readonly property color selected: dark ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(0, 0, 0, 0.10)
    readonly property color good: "#27ae60"
    readonly property color warn: "#f67400"
    readonly property color bad: "#da4453"

    // --- glass ---
    // 0 (opaque) .. 1 (clearest); "reduce transparency" makes it solid.
    readonly property real glass: ap.reduceTransparency ? 0 : Math.max(0, Math.min(1, ap.glass))
    function glassColor(base, minAlpha) {
        const a = 1 - glass * (1 - minAlpha);
        return Qt.rgba(base.r, base.g, base.b, a);
    }
    readonly property color glassBar: glassColor(dark ? Qt.rgba(0.10, 0.11, 0.12, 1) : Qt.rgba(0.95, 0.95, 0.96, 1), 0.34)
    // The menu bar (Settings > Menu Bar > Style): "transparent" (macOS 26's
    // default: items float on the wallpaper over a faint shade), "glass"
    // (a liquid-glass strip, macOS's "Show menu bar background") or
    // "solid". Reduce transparency forces solid.
    readonly property string menuBarStyle: ap.reduceTransparency ? "solid" : (Settings.menubar.style || "transparent")
    // Glass strip opacity. Hyprland only blurs pixels above its
    // ignore_alpha (0.3, hypr/hyprland.lua), so it never goes below 0.32.
    readonly property real menuBarOpacity: Math.max(0.32, Math.min(0.95, Number(Settings.menubar.opacity) || 0.36))
    readonly property color menuBarTint: menuBarStyle === "solid" ? bg
        : dark ? Qt.rgba(0.19, 0.20, 0.23, menuBarOpacity) : Qt.rgba(0.97, 0.97, 0.98, menuBarOpacity)
    // The transparent menu bar's items flip between white and black with the
    // wallpaper under them, like macOS 26 (MenuBar.qml samples the top of
    // the wallpaper); glass and solid bars follow light/dark.
    property bool wallpaperLight: false
    readonly property bool barDark: menuBarStyle === "transparent" ? !wallpaperLight : dark
    readonly property color barFg: barDark ? "#ffffff" : "#1d1d1f"
    readonly property color barFgDim: barDark ? Qt.rgba(1, 1, 1, 0.55) : Qt.rgba(0, 0, 0, 0.45)
    // Specular light on glass edges (widgets/GlassFrame.qml, shaders/glass.frag):
    // lit from the top-left, reflected at the bottom-right.
    readonly property real specular: dark ? 0.42 : 0.9
    // Light gathered along the edges (lensing) and the sheen at the top.
    readonly property real glassGlow: dark ? 0.16 : 0.32
    readonly property real glassSheen: dark ? 0.05 : 0.16
    // Liquid glass "regular" (menus, popovers, tooltips) and the clearer
    // Dock glass. Tahoe's menus are fairly dense; the Dock is clearer.
    readonly property color glassMenu: glassColor(dark ? Qt.rgba(0.15, 0.155, 0.17, 1) : Qt.rgba(0.975, 0.975, 0.98, 1), 0.52)
    readonly property color glassDock: glassColor(dark ? Qt.rgba(0.21, 0.22, 0.25, 1) : Qt.rgba(0.98, 0.98, 0.99, 1), 0.26)
    readonly property color glassDockSolid: glassColor(dark ? Qt.rgba(0.16, 0.17, 0.19, 1) : Qt.rgba(0.97, 0.97, 0.98, 1), 0.85)
    readonly property color glassTip: glassColor(dark ? Qt.rgba(0.16, 0.165, 0.18, 1) : Qt.rgba(0.98, 0.98, 0.985, 1), 0.78)
    // Notification banners and Notification Center cards: a little clearer
    // than menus over real glass (macOS 26), near-opaque where nothing
    // blurs behind them (arbor without real glass: its layer-rule blur
    // covers a whole layer, so notifications get none).
    readonly property color glassNotification: (RealGlass.active || Compositor.isHyprland)
        ? glassColor(dark ? Qt.rgba(0.17, 0.175, 0.19, 1) : Qt.rgba(0.985, 0.985, 0.99, 1), dark ? 0.46 : 0.86)
        : glassColor(dark ? Qt.rgba(0.17, 0.175, 0.19, 1) : Qt.rgba(0.975, 0.975, 0.98, 1), 0.93)
    // Buttons on notifications: subtle glass pills.
    // Over real glass: light cards need a whiter frost than menus to stay
    // readable over a dark wallpaper (macOS's light notifications are near white).
    readonly property real notificationRealTint: dark ? realGlassTint : 0.82
    readonly property color glassPill: dark ? Qt.rgba(1, 1, 1, 0.10) : Qt.rgba(0, 0, 0, 0.055)
    readonly property color glassPillHover: dark ? Qt.rgba(1, 1, 1, 0.17) : Qt.rgba(0, 0, 0, 0.10)
    readonly property color glassPillPressed: dark ? Qt.rgba(1, 1, 1, 0.24) : Qt.rgba(0, 0, 0, 0.15)
    readonly property color glassPillRim: dark ? Qt.rgba(1, 1, 1, 0.10) : Qt.rgba(1, 1, 1, 0.7)
    readonly property int notificationWidth: Math.round(344 * pt)
    readonly property int notificationRadius: Math.round(18 * pt)
    // Banners: slide in from the right, fade out (macOS ~0.35 s / 0.25 s).
    readonly property int bannerInMs: 340
    readonly property int bannerOutMs: 260
    // The thin bright rim and darker outline that make glass read as a pane.
    readonly property color glassRim: dark ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(1, 1, 1, 0.75)
    readonly property color glassEdge: dark ? Qt.rgba(0, 0, 0, 0.55) : Qt.rgba(0, 0, 0, 0.16)
    // Under menu bar text: lifts it off busy wallpaper (a soft blurred
    // shade, MenuBar.qml), stronger on the transparent bar.
    readonly property color textHalo: menuBarStyle === "transparent"
        ? (dark ? Qt.rgba(0, 0, 0, 0.7) : Qt.rgba(1, 1, 1, 0.8))
        : (dark ? Qt.rgba(0, 0, 0, 0.45) : Qt.rgba(1, 1, 1, 0.6))
    readonly property color shadow: Qt.rgba(0, 0, 0, dark ? 0.45 : 0.22)
    // Drop shadows under glass (menus, popovers, Dock, tooltips): large,
    // soft and faint like macOS's window shadows. Peak opacity stays under
    // Hyprland's ignore_alpha (0.3) so the blur never spreads into them.
    readonly property real shadowOpacity: dark ? 0.27 : 0.17
    // hearth draws glass shadows itself where the compositor blurs only the
    // opaque pixels (Hyprland's ignore_alpha) or draws real glass under the
    // panes only (arbor's glass, services/RealGlass.qml). arbor's layer-rule
    // blur covers a layer's whole rectangle, so without real glass a drawn
    // shadow would get a blurred box around it: there the compositor draws
    // the shadow (arbor/hearth-layer-rules.kdl).
    readonly property bool glassShadows: Compositor.isHyprland || RealGlass.active
    // How much of a pane's tint the shell still draws over arbor's real
    // glass (which tints, saturates and lights the backdrop itself).
    readonly property real realGlassTint: 0.55
    readonly property real menuShadowBlur: 26
    readonly property real menuShadowY: 9

    // --- macOS 26 metrics (README "Look") ---
    // Logical px per macOS point. Apple's 5K at 2x is 109 pt/inch; Ben's
    // 34" 5120x2160 at 4/3 is ~122 logical px/inch, so 1 pt = 1.125 px
    // keeps everything the physical size it is on a Mac.
    readonly property real pt: 1.125
    readonly property int barHeight: 44
    readonly property int menuBarHeight: Math.round(24 * pt)          // 24 pt (HIG)
    readonly property int iconSize: 22
    readonly property int menuBarIconSize: 17                         // ~15 pt SF Symbol
    readonly property int menuBarItemWidth: 31                        // status item slot
    readonly property int taskIconSize: 32
    readonly property int radius: 6
    readonly property int popupRadius: Math.round(12 * pt)            // Tahoe menus: 12 pt
    readonly property int menuRadius: popupRadius
    readonly property int menuPadding: Math.round(4 * pt)             // around the rows
    readonly property int menuRowHeight: Math.round(24 * pt)          // 13 pt text + 2 x 4 pt
    readonly property int menuSelectionRadius: Math.round(8 * pt)     // 12 - 4: concentric
    readonly property int menuTextInset: Math.round(10 * pt)
    readonly property int menuGutter: Math.round(20 * pt)             // checkmark / icon column
    readonly property int spacing: 6
    // Selection and highlight colours (accent fill, white text in menus;
    // a translucent capsule behind open menu bar items).
    readonly property color menuBarHighlight: barDark ? Qt.rgba(1, 1, 1, 0.22) : Qt.rgba(0, 0, 0, 0.11)
    readonly property color menuSeparator: dark ? Qt.rgba(1, 1, 1, 0.13) : Qt.rgba(0, 0, 0, 0.11)
    readonly property color fgDisabled: dark ? Qt.rgba(1, 1, 1, 0.28) : Qt.rgba(0, 0, 0, 0.26)
    readonly property color fgSecondary: dark ? Qt.rgba(1, 1, 1, 0.55) : Qt.rgba(0, 0, 0, 0.5)

    // --- motion (README "Look": timings and their sources) ---
    // Menus: appear at once with a short fade/scale from the anchor, fade
    // out a little slower; switching between open menu bar menus is
    // instant, like macOS.
    readonly property int menuInMs: 160
    readonly property int menuOutMs: 180
    // Moving between menu bar menus: the old one fades out in this, then
    // the new one fades in in this (never two menus at once).
    readonly property int menuSwapMs: 90
    readonly property int submenuDelayMs: 40      // hover before a submenu opens (macOS: next to none)
    readonly property int tooltipDelayMs: 800      // macOS help tags: ~1 s
    readonly property int labelFadeMs: 120

    // --- fonts ---
    // macOS uses SF Pro, which is Apple-licensed: used when it is installed,
    // never shipped. Otherwise Inter, its closest open relative, which the
    // hearth wrapper hands over in HEARTH_FONT_DIR (nixpkgs `inter`) so it
    // works without a system-wide install. Settings > Appearance > Font.
    readonly property string fontDir: Quickshell.env("HEARTH_FONT_DIR") || ""
    FontLoader {
        id: interFile
        source: root.fontDir ? "file://" + root.fontDir + "/Inter.ttc" : ""
    }
    readonly property var families: { void interFile.status; return Qt.fontFamilies(); }
    function hasFamily(f) { return families.indexOf(f) >= 0; }
    readonly property string sfFamily: hasFamily("SF Pro") ? "SF Pro" : hasFamily("SF Pro Text") ? "SF Pro Text" : ""
    readonly property string interFamily: hasFamily("Inter") ? "Inter" : hasFamily("Inter Variable") ? "Inter Variable" : ""
    readonly property string fontChoice: ap.font || "auto"   // "auto" | "sf" | "inter" | "noto"
    readonly property string fontFamily: fontChoice === "noto" ? "Noto Sans"
        : fontChoice === "inter" ? (interFamily || "Noto Sans")
        : (sfFamily || interFamily || "Noto Sans")
    // Large titles: the Display cut where there is one.
    readonly property string displayFontFamily: fontFamily === "Inter" && hasFamily("Inter Display") ? "Inter Display"
        : fontFamily.startsWith("SF Pro") && hasFamily("SF Pro Display") ? "SF Pro Display" : fontFamily
    // Body text in hearth's own windows.
    readonly property real fontSize: 10
    readonly property real smallFontSize: 8.5
    // macOS's 13 pt menu font (menu bar, menus, Dock labels) at `pt` scale:
    // 14.6 px for SF Pro. Inter runs about 4% larger at the same size, so
    // it gets 12.5 pt's worth (14 px) to match SF's x-height and width.
    readonly property bool usingSF: fontFamily.startsWith("SF Pro")
    function macPt(points) { return points * pt * (usingSF ? 1 : 0.962) * 0.75; }
    readonly property real menuFontSize: macPt(13)
    readonly property real menuBarFontSize: menuFontSize
    readonly property real menuSmallFontSize: macPt(11)
    // SF Pro Text tracks 13 pt at -0.08 pt; Inter's dynamic metrics give
    // the same (-0.6%) at 14 px.
    readonly property real menuTracking: -0.09
    readonly property string monoFamily: "Hack"

    // AI model categories (hearth-ai: helpers-rs/ai/src/models.rs CATEGORIES): a
    // colour for the graphics memory bar and an icon for lists.
    function aiCategoryColor(cat) {
        return ({ llm: "#3daee9", embedding: "#1abc9c", stt: "#f39c1f", tts: "#e93a9a", image: "#9b59b6",
                  video: "#da4453", audio: "#fdbc4b", vision: "#27ae60" })[cat] || "#7f8c8d";
    }
    function aiCategoryIcon(cat) {
        return ({ llm: "dialog-messages", embedding: "code-context", stt: "audio-input-microphone",
                  tts: "audio-speakers", image: "image-x-generic", video: "video-x-generic",
                  audio: "audio-x-generic", vision: "camera-photo" })[cat] || "applications-science";
    }
}
