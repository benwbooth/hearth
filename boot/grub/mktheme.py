#!/usr/bin/env python3
"""Build hearth's GRUB theme: one theme per screen height, plus the script
that picks a video mode and the theme drawn for it.

Usage: mktheme.py OUT LOGO_SVG ICON_DIR INTER_TTC MONO_TTF

GRUB can't scale fonts or pick a theme by resolution, and its "auto" gfxmode
falls back to 800x600 whenever the monitor's preferred mode is 4096 px or
wider (a 5K panel), which drew the 3840x1600 theme zoomed in with its text
overlapping. So every height in HEIGHTS gets its own theme in OUT/h<height>/
(all pixel sizes are baked for it), fonts go to OUT/fonts/, and
OUT/select-mode.cfg tries the modes in MODES from the largest down, keeps the
first the firmware has and switches to that height's theme. OUT/theme.txt is
the 1600 px theme, for configs that don't source the script.
Needs resvg and grub-mkfont on PATH.
"""
import os
import re
import shutil
import textwrap
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

out, logo_svg, icon_dir, inter, mono = sys.argv[1:6]

# Theme heights, and the modes to try (largest first) with the theme each one
# uses. A mode between two heights takes the smaller theme so nothing runs off
# the screen. Widths don't matter: the layout is centred and sized by height.
HEIGHTS = (2160, 1600, 1440, 1200, 1080, 1024, 900, 768, 600)
MODES = (
    ("5120x2160", 2160), ("3840x2160", 2160), ("3840x1600", 1600),
    ("2560x1600", 1600), ("3440x1440", 1440), ("2560x1440", 1440),
    ("1920x1200", 1200), ("2560x1080", 1080), ("1920x1080", 1080),
    ("1680x1050", 1024), ("1280x1024", 1024), ("1600x900", 900),
    ("1440x900", 900), ("1280x800", 768), ("1366x768", 768),
    ("1024x768", 768), ("1280x720", 600), ("800x600", 600),
)
assert {h for _, h in MODES} == set(HEIGHTS)
os.makedirs(f"{out}/fonts", exist_ok=True)


# --- fonts ------------------------------------------------------------------
# Latin, Latin-1/Extended-A, general punctuation, arrows, ⌘ and ⏎. Keeping the
# range small keeps the pf2 files (copied to the ESP) small.
RANGE = "0x20-0x7E,0xA0-0x17F,0x2000-0x206F,0x2190-0x21FF,0x2318-0x2318,0x23CE-0x23CE"


def pf2_name(path):
    # The theme must name a font exactly as its NAME chunk does, and
    # grub-mkfont builds that itself ("<-n> <style> <size>").
    with open(path, "rb") as f:
        data = f.read(512)
    i = data.index(b"NAME") + 4
    length = int.from_bytes(data[i:i + 4], "big")
    return data[i + 4:i + 4 + length].rstrip(b"\0").decode()


def mkfont(name, index, size, src, fname):
    # Themes of nearby heights share sizes; GRUB loads every .pf2 in the
    # theme, so each (face, size) is made once.
    dst = f"{out}/fonts/{fname}"
    if not os.path.exists(dst):
        cmd = ["grub-mkfont", "-s", str(size), "-n", name, "-r", RANGE,
               "-o", dst, src]
        if index is not None:
            cmd[1:1] = ["-i", str(index)]
        subprocess.run(cmd, check=True)
    return pf2_name(dst)


def build(height, tdir):
    s = height / 1600
    os.makedirs(f"{tdir}/icons", exist_ok=True)

    def px(v, lo=1):
        return max(lo, int(round(v * s)))

    # Metrics at 3840x1600 (1 px = 1 logical px of hearth at 4/3 on the 5K
    # panel). Text keeps a readable floor on small modes.
    ICON = px(112)
    ITEM_H = px(128)
    RADIUS = px(28)
    # GRUB draws the selection box's 9-slice borders *outside* the item, so
    # the gap between items has to hold two of them or the box covers its
    # neighbours.
    ITEM_PAD = 0
    ITEM_SPACE = 2 * RADIUS + px(12)
    ICON_SPACE = px(30)
    MENU_W = px(700, 340)
    SIZES = {  # name -> (Inter.ttc face, face index, px size)
        "item": ("Inter Medium", 10, px(30, 14)),
        "count": ("Inter Regular", 0, px(20, 12)),
        "hint": ("Inter Regular", 0, px(17, 11)),
    }
    MONO = px(22, 14)

    fonts = {}
    for key, (name, index, size) in SIZES.items():
        if key == "hint":
            continue
        fonts[key] = mkfont(name, index, size, inter,
                            f"inter-{key}-{size}.pf2")
    fonts["mono"] = mkfont("DejaVu Sans Mono", None, MONO, mono,
                           f"mono-{MONO}.pf2")

    # --- icons ------------------------------------------------------------------
    def render(svg, size, dst):
        subprocess.run(["resvg", "-w", str(size), "-h", str(size), svg, dst],
                       check=True)


    render(logo_svg, ICON, f"{tdir}/icons/benos.png")
    for name in ("windows", "efi", "submenu", "os"):
        render(f"{icon_dir}/{name}.svg", ICON, f"{tdir}/icons/{name}.png")
    # Other class names the same pictures should answer to.
    for alias, src in (("benos-main", "benos"), ("nixos", "benos"),
                       ("nixos-main", "benos"), ("uefi-firmware", "efi"),
                       ("recovery", "submenu"), ("gnu-linux", "os"),
                       ("linux", "os")):
        Image.open(f"{tdir}/icons/{src}.png").save(f"{tdir}/icons/{alias}.png")


    # --- background -------------------------------------------------------------
    # A dark, faintly cool radial wash (macOS's Startup Manager shows a dimmed
    # desktop; GRUB has no wallpaper to dim). Drawn small and stretched; the
    # ordered noise keeps the stretched gradient from banding.
    BW, BH = 960, 400
    bg = Image.new("RGB", (BW, BH))
    pix = bg.load()
    seed = 0x2545F491
    for y in range(BH):
        for x in range(BW):
            dx = (x - BW / 2) / (BW / 2)
            dy = (y - BH * 0.45) / (BH / 2)
            d = min(1.0, (dx * dx * 0.55 + dy * dy) ** 0.5)
            t = d * d * (3 - 2 * d)
            seed = (seed * 1103515245 + 12345) & 0x7FFFFFFF
            n = ((seed >> 16) % 3) - 1
            r = 34 - 24 * t + n
            g = 35 - 24 * t + n
            b = 41 - 27 * t + n
            pix[x, y] = (int(r), int(g), int(b))
    bg.save(f"{tdir}/background.png", optimize=True)


    # --- selection box (9-slice) -----------------------------------------------
    # Rounded glass: white 12% fill, a 1 px rim at 20% that brightens along the
    # top edge (light from above, as hearth's glass shader), drawn at 4x and
    # downsampled for smooth corners.
    def glass_box(radius, dst):
        SS = 4
        mid = 8
        side = 2 * radius + mid
        big = Image.new("RGBA", (side * SS, side * SS), (0, 0, 0, 0))
        d = ImageDraw.Draw(big)
        r = radius * SS
        d.rounded_rectangle([0, 0, side * SS - 1, side * SS - 1], r,
                            fill=(255, 255, 255, 31), outline=(255, 255, 255, 52),
                            width=SS)
        # Top sheen: a brighter rim on the upper third.
        sheen = Image.new("RGBA", big.size, (0, 0, 0, 0))
        ds = ImageDraw.Draw(sheen)
        ds.rounded_rectangle([0, 0, side * SS - 1, side * SS - 1], r,
                             outline=(255, 255, 255, 70), width=SS)
        mask = Image.new("L", big.size, 0)
        ImageDraw.Draw(mask).rectangle([0, 0, side * SS, radius * SS], fill=255)
        mask = mask.filter(ImageFilter.GaussianBlur(radius * SS / 3))
        big = Image.composite(Image.alpha_composite(big, sheen), big, mask)
        box = big.resize((side, side), Image.LANCZOS)

        R, M = radius, mid
        parts = {
            "nw": (0, 0, R, R), "n": (R, 0, R + M, R), "ne": (R + M, 0, side, R),
            "w": (0, R, R, R + M), "c": (R, R, R + M, R + M),
            "e": (R + M, R, side, R + M),
            "sw": (0, R + M, R, side), "s": (R, R + M, R + M, side),
            "se": (R + M, R + M, side, side),
        }
        for k, b in parts.items():
            box.crop(b).save(f"{dst}/select_{k}.png")
        # GRUB shifts an item's content by its box's top/left border, so with
        # only the selected item boxed it would jump down by the radius. A
        # transparent box of the same size on every item keeps them all on
        # one grid.
        clear = Image.new("RGBA", (side, side), (0, 0, 0, 0))
        for k, b in parts.items():
            clear.crop(b).save(f"{dst}/item_{k}.png")

    glass_box(RADIUS, tdir)

    # --- antialiased text --------------------------------------------------------
    # GRUB's fonts are 1-bit bitmaps (PF2 has no greys), and on a panel that
    # stretches GRUB's mode (the LG: 3440x1440 shown at 5120x2160) 1-bit text
    # turns ragged. Fixed text is drawn here instead and placed as images.
    def text_image(text, size, color, index=0):
        """(image, top): the text antialiased on transparent, and how far below
        the line's top its glyphs start (where a GRUB label would have them)."""
        font = ImageFont.truetype(inter, size, index=index)
        l, t, r_, b_ = font.getbbox(text)
        img = Image.new("RGBA", (r_ - l + 2, b_ - t + 2), color + (0,))
        d = ImageDraw.Draw(img)
        d.fontmode = "L"
        d.text((1 - l, 1 - t), text, font=font, fill=color + (255,))
        return img, t - 1

    # --- hint line ----------------------------------------------------------------
    # Menu entries and the countdown change at boot and stay fonts here.
    hint_img, hint_t = text_image(
        "↑ ↓  choose    ⏎  start    e  edit    c  command line",
        SIZES["hint"][2], (0x5f, 0x5f, 0x66))
    hint_img.save(f"{tdir}/hint.png")
    hint_w, hint_h = hint_img.size
    hint_top = px(72) - hint_t

    # --- theme.txt --------------------------------------------------------------
    row = ITEM_H + 2 * ITEM_PAD + ITEM_SPACE
    theme = f"""\
    # hearth GRUB theme, built for a {height} px tall gfxmode.
    # Generated by boot/grub/mktheme.py; edit that, not this.
    title-text: ""
    desktop-image: "background.png"
    desktop-image-scale-method: "stretch"
    desktop-color: "#0e0e10"
    terminal-font: "{fonts['mono']}"
    terminal-left: "0"
    terminal-top: "0"
    terminal-width: "100%"
    terminal-height: "100%"
    terminal-border: "0"

    + boot_menu {{
      left = 50%-{MENU_W // 2}
      top = 50%-{int(row * 1.75)}
      width = {MENU_W}
      height = {row * 5}
      item_font = "{fonts['item']}"
      selected_item_font = "{fonts['item']}"
      item_color = "#d1d1d6"
      selected_item_color = "#ffffff"
      icon_width = {ICON}
      icon_height = {ICON}
      item_icon_space = {ICON_SPACE}
      item_height = {ITEM_H}
      item_padding = {ITEM_PAD}
      item_spacing = {ITEM_SPACE}
      item_pixmap_style = "item_*.png"
      selected_item_pixmap_style = "select_*.png"
      scrollbar = false
    }}

    + label {{
      id = "__timeout__"
      text = "Starting in %d s"
      left = 0
      width = 100%
      top = 100%-{px(118)}
      align = "center"
      font = "{fonts['count']}"
      color = "#8e8e93"
    }}

    + image {{
      file = "hint.png"
      left = 50%-{hint_w // 2}
      top = 100%-{hint_top}
      width = {hint_w}
      height = {hint_h}
    }}
    """
    with open(f"{tdir}/theme.txt", "w") as f:
        f.write(textwrap.dedent(theme))

    build_picture(height, tdir, px, locals())
    build_list(height, tdir, px, locals())


def build_picture(height, tdir, px, m):
    """The picture menu (tdir/picture/): every main-menu entry is one
    antialiased picture of its icon and name, chosen by the entry's GRUB
    class, and GRUB's own 1-bit text is kept off the screen. Only for menus
    whose every entry has a class below (hearth.boot.pictureMenu)."""
    pdir = f"{tdir}/picture"
    os.makedirs(f"{pdir}/icons", exist_ok=True)
    ICON, ICON_SPACE, MENU_W = m["ICON"], m["ICON_SPACE"], m["MENU_W"]
    # GRUB still draws each entry's own text after the picture: transparent,
    # and in a 4 px font, since the menu grows to fit the widest entry's text.
    tiny = mkfont("Inter Regular", 0, 4, inter, "inter-hidden-4.pf2")
    LABEL_W = MENU_W - px(130)
    item_size = m["SIZES"]["item"][2]
    labels = {  # class -> (icon png, name)
        "benos-main": ("benos", "benOS"),
        "benos": ("benos", "benOS"),
        "nixos-main": ("benos", "benOS"),
        "nixos": ("benos", "benOS"),
        "windows": ("windows", "Windows"),
        "efi": ("efi", "Firmware Settings"),
        "uefi-firmware": ("efi", "Firmware Settings"),
        "submenu": ("submenu", "All Configurations"),
        "recovery": ("submenu", "All Configurations"),
        "os": ("os", "Other System"),
        "gnu-linux": ("os", "Other System"),
        "linux": ("os", "Other System"),
    }
    for cls, (icon, name) in labels.items():
        pic = Image.new("RGBA", (LABEL_W, ICON), (0, 0, 0, 0))
        pic.alpha_composite(Image.open(f"{tdir}/icons/{icon}.png").convert("RGBA"))
        txt, _ = m["text_image"](name, item_size, (0xf2, 0xf2, 0xf7), index=10)
        pic.alpha_composite(txt, (ICON + ICON_SPACE, (ICON - txt.height) // 2))
        pic.save(f"{pdir}/icons/{cls}.png")
    for f in os.listdir(tdir):
        if f.endswith(".png"):
            shutil.copy(f"{tdir}/{f}", pdir)

    # The countdown as a thin bar (its number would be 1-bit text).
    BAR_W, BAR_H = px(240), px(4, 2)
    row = m["row"]
    theme = f"""\
    # hearth GRUB picture menu, built for a {height} px tall gfxmode.
    # Generated by boot/grub/mktheme.py; edit that, not this.
    title-text: ""
    desktop-image: "background.png"
    desktop-image-scale-method: "stretch"
    desktop-color: "#0e0e10"
    terminal-font: "{m['fonts']['mono']}"
    terminal-left: "0"
    terminal-top: "0"
    terminal-width: "100%"
    terminal-height: "100%"
    terminal-border: "0"

    + boot_menu {{
      left = 50%-{MENU_W // 2}
      top = 50%-{int(row * 1.75)}
      width = {MENU_W}
      height = {row * 5}
      item_font = "{tiny}"
      selected_item_font = "{tiny}"
      item_color = "#00000000"
      selected_item_color = "#00000000"
      icon_width = {LABEL_W}
      icon_height = {ICON}
      item_icon_space = {px(4)}
      item_height = {m['ITEM_H']}
      item_padding = {m['ITEM_PAD']}
      item_spacing = {m['ITEM_SPACE']}
      item_pixmap_style = "item_*.png"
      selected_item_pixmap_style = "select_*.png"
      scrollbar = false
    }}

    + progress_bar {{
      id = "__timeout__"
      left = 50%-{BAR_W // 2}
      top = 100%-{px(116)}
      width = {BAR_W}
      height = {BAR_H}
      show_text = false
      fg_color = "#8e8e93"
      bg_color = "#2c2c31"
      border_color = "#2c2c31"
    }}

    + image {{
      file = "hint.png"
      left = 50%-{m['hint_w'] // 2}
      top = 100%-{m['hint_top']}
      width = {m['hint_w']}
      height = {m['hint_h']}
    }}
    """
    with open(f"{pdir}/theme.txt", "w") as f:
        f.write(textwrap.dedent(theme))


def build_list(height, tdir, px, m):
    """The list theme (tdir/list/) for "All Configurations": a plain list,
    since each generation's name only exists at boot (GRUB's 1-bit fonts).
    The picture menu's grub.cfg hook switches to it inside that submenu."""
    ldir = f"{tdir}/list"
    os.makedirs(f"{ldir}/icons", exist_ok=True)
    ICON = px(44)
    RADIUS = px(12)
    ITEM_H = px(56)
    ITEM_SPACE = 2 * RADIUS + px(4)
    LIST_W = px(1240, 600)
    subprocess.run(["resvg", "-w", str(ICON), "-h", str(ICON), logo_svg,
                    f"{ldir}/icons/benos.png"], check=True)
    for alias in ("benos-main", "nixos", "nixos-main"):
        shutil.copy(f"{ldir}/icons/benos.png", f"{ldir}/icons/{alias}.png")
    m["glass_box"](RADIUS, ldir)
    shutil.copy(f"{tdir}/background.png", ldir)
    title, title_t = m["text_image"]("All Configurations", px(34, 16),
                                     (0xf2, 0xf2, 0xf7), index=10)
    title.save(f"{ldir}/title.png")
    hint, hint_t = m["text_image"]("↑ ↓  choose    ⏎  start    esc  back",
                                   m["SIZES"]["hint"][2], (0x5f, 0x5f, 0x66))
    hint.save(f"{ldir}/hint.png")
    row = ITEM_H + ITEM_SPACE
    rows = 8
    top = px(220)
    theme = f"""\
    # hearth GRUB list theme (All Configurations), {height} px tall gfxmode.
    # Generated by boot/grub/mktheme.py; edit that, not this.
    title-text: ""
    desktop-image: "background.png"
    desktop-image-scale-method: "stretch"
    desktop-color: "#0e0e10"
    terminal-font: "{m['fonts']['mono']}"
    terminal-left: "0"
    terminal-top: "0"
    terminal-width: "100%"
    terminal-height: "100%"
    terminal-border: "0"

    + image {{
      file = "title.png"
      left = 50%-{title.width // 2}
      top = {top - px(40) - title.height}
      width = {title.width}
      height = {title.height}
    }}

    + boot_menu {{
      left = 50%-{LIST_W // 2}
      top = {top}
      width = {LIST_W}
      height = {row * rows}
      item_font = "{m['fonts']['count']}"
      selected_item_font = "{m['fonts']['count']}"
      item_color = "#c7c7cc"
      selected_item_color = "#ffffff"
      icon_width = {ICON}
      icon_height = {ICON}
      item_icon_space = {px(18)}
      item_height = {ITEM_H}
      item_padding = 0
      item_spacing = {ITEM_SPACE}
      item_pixmap_style = "item_*.png"
      selected_item_pixmap_style = "select_*.png"
      scrollbar = false
    }}

    + image {{
      file = "hint.png"
      left = 50%-{hint.width // 2}
      top = 100%-{px(72) - hint_t}
      width = {hint.width}
      height = {hint.height}
    }}
    """
    with open(f"{ldir}/theme.txt", "w") as f:
        f.write(textwrap.dedent(theme))


for h in HEIGHTS:
    build(h, f"{out}/h{h}")
# The plain theme.txt: the 1600 px theme, with its paths into h1600/.
with open(f"{out}/h1600/theme.txt") as f:
    t = f.read()
t = re.sub(r'^(\s*(?:desktop-image|terminal-box)\s*:\s*"|'
           r'\s*(?:selected_)?item_pixmap_style\s*=\s*")',
           r"\1h1600/", t, flags=re.M)
with open(f"{out}/theme.txt", "w") as f:
    f.write(t)
shutil.copytree(f"{out}/h1600/icons", f"{out}/icons")  # GRUB looks in <theme dir>/icons

# Boot splash per mode: Plymouth's first frame (black, the white benOS logo at
# hearth.script's size and place), shown as gfxterm's background from the
# moment the mode is set. With the menu hidden it is all GRUB ever shows, and
# it stays up while GRUB reads the kernel and initrd and until Plymouth draws
# the same picture, so the hand-over is seamless. Keep in step with layout()
# in boot/plymouth/hearth.script.
os.makedirs(f"{out}/splash", exist_ok=True)
logos = {}
for m, _ in MODES:
    w, h = (int(v) for v in m.split("x"))
    size = min(max(int(h * 0.094 / 8 + 0.5) * 8, 48), 512)
    if size not in logos:
        dst = f"{out}/splash/logo-{size}.png"
        subprocess.run(["resvg", "-w", str(size), "-h", str(size), logo_svg,
                        dst], check=True)
        # Flat white silhouette, as mkassets.py makes Plymouth's.
        logos[size] = Image.open(dst).convert("RGBA").getchannel("A")
        os.remove(dst)
    img = Image.new("RGB", (w, h), (0, 0, 0))
    img.paste((255, 255, 255), (int((w - size) / 2), int(h * 0.46 - size / 2)),
              logos[size])
    img.save(f"{out}/splash/{m}.png", optimize=True)

modes = " ".join(f"{m}:{h}" for m, h in MODES)
with open(f"{out}/select-mode.cfg", "w") as f:
    f.write(f"""\
# hearth: pick a video mode and the GRUB theme drawn for it.
# Generated by boot/grub/mktheme.py. Source it after $theme is set to this
# theme's theme.txt and before the menu (NixOS: boot.loader.grub.extraConfig,
# with boot.loader.grub.font = null so nothing has set a mode yet).
#
# GRUB's own "auto" mode falls back to 800x600 on monitors whose preferred
# mode is 4096 px wide or more, so try real modes from the largest down and
# keep the first the firmware has. Linux keeps it (gfxpayload=keep), so the
# boot splash starts at the same size without a mode switch. The mode's
# splash (Plymouth's first frame) becomes gfxterm's background: the hidden
# menu's wait, the kernel and initrd loading and the theme's full-screen
# console all show it, so nothing else appears between firmware and Plymouth.
#
# gfxterm appends ";auto" to gfxmode, so a missing mode would quietly become
# "auto" and look like a success. The ",none" after it is not a mode: GRUB
# stops at it with an error instead of reaching "auto", and terminal_output
# fails as it should.
if [ "$grub_platform" = "efi" ]; then
  insmod efi_gop
  insmod efi_uga
else
  insmod vbe
fi
insmod gfxterm
insmod png
insmod regexp
regexp --set=1:hearth_dir '^(.*)/[^/]*$' "$theme"
set gfxpayload=keep
set hearth_height=""
for hearth_mode in {modes}; do
  regexp --set=1:hearth_wxh '^([^:]*):' "$hearth_mode"
  set gfxmode="$hearth_wxh,none"
  if terminal_output gfxterm; then
    set gfxmode="$hearth_wxh"
    background_image -m normal "$hearth_dir/splash/$hearth_wxh.png"
    # Paint it now: nothing else draws while the hidden menu waits.
    clear
    regexp --set=1:hearth_height ':(.*)$' "$hearth_mode"
    break
  fi
done
if [ -z "$hearth_height" ]; then
  set gfxmode=auto
  terminal_output gfxterm
  set hearth_height=600
fi
# hearth_menu=picture (hearth.boot.pictureMenu): the picture menu, and the
# plain list inside "All Configurations" (the grub.cfg hook sets theme to
# $hearth_list_theme there; leaving the submenu puts the menu's back).
if [ "$hearth_menu" = "picture" ]; then
  set theme="$hearth_dir/h$hearth_height/picture/theme.txt"
else
  set theme="$hearth_dir/h$hearth_height/theme.txt"
fi
set hearth_list_theme="$hearth_dir/h$hearth_height/list/theme.txt"
export theme
export hearth_list_theme
""")
