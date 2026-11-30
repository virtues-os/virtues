"""dmgbuild settings for the Mac app's disk image.

`tauri build` lays the disk image's window out by asking Finder with
AppleScript, and skips that step when `CI` is set, so an image built in the
release workflow opened as a plain icon view with no background. dmgbuild
writes the window's `.DS_Store` itself and needs no Finder, so the release
builds the image again with it (tools/build-mac-dmg.sh).

The window size, the two icon positions and the background come from
`tauri.conf.json` (`bundle.macOS.dmg`), the one place they are set.

    dmgbuild -s settings.py -D app=<Virtues.app> -D conf=<tauri.conf.json> \
        "Virtues" out.dmg
"""

import json
import os

conf_path = defines["conf"]  # noqa: F821 (dmgbuild supplies `defines`)
app = defines["app"]  # noqa: F821
with open(conf_path) as f:
    dmg = json.load(f)["bundle"]["macOS"]["dmg"]
here = os.path.dirname(os.path.abspath(conf_path))
name = os.path.basename(app)

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = os.path.join(app, "Contents", "Resources", "icon.icns")
background = os.path.join(here, dmg["background"])

window_rect = ((200, 120), (dmg["windowSize"]["width"], dmg["windowSize"]["height"]))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
arrange_by = None
icon_size = 128
text_size = 14
icon_locations = {
    name: (dmg["appPosition"]["x"], dmg["appPosition"]["y"]),
    "Applications": (dmg["applicationFolderPosition"]["x"], dmg["applicationFolderPosition"]["y"]),
}
