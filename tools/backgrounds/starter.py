#!/usr/bin/env python3
"""Cut the starter set of a built style, the part of it the app ships.

A style of pictures is downloaded by the server the first time its owner
picks it (package.py, virtues-core/src/api/backgrounds.rs). The catalog it
downloads from answers only a server whose account pays, which a new server
during Setup is not yet. So the app ships a small part of one style, the
first picture of each collection, and shows it until the server has the
whole style (agents/build/backgrounds.md, "The starter set").

Reads a style folder that build.py wrote and writes:

  apps/web/static/backgrounds/<style>/...         every file the starter names,
                                                  at its path in the full style
  apps/web/src/lib/backgrounds/<style>-starter.json  the starter's manifest

The paths match the full style's, so a setting that names a starter picture
names the same picture once the full style is installed.

    python3 tools/backgrounds/starter.py --style ~/virtues-backgrounds/watercolors

Run it again after rebuilding the style, and commit both outputs.
"""

from __future__ import annotations

import argparse
import json
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STATIC = ROOT / "apps" / "web" / "static" / "backgrounds"
MANIFESTS = ROOT / "apps" / "web" / "src" / "lib" / "backgrounds"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--style", type=Path, required=True, help="a style folder build.py wrote")
    parser.add_argument("--per-collection", type=int, default=1, help="pictures taken from each collection")
    args = parser.parse_args()

    folder = args.style.expanduser().resolve()
    manifest = json.loads((folder / "manifest.json").read_text())
    if manifest.get("renderer") != "image":
        print(f"{folder} is not a style of pictures", file=sys.stderr)
        return 1
    style = manifest["style"]

    collections = []
    files: list[str] = []
    for c in manifest["collections"]:
        pictures = c["pictures"][: args.per_collection]
        if not pictures:
            continue
        collections.append({**c, "pictures": pictures})
        for p in pictures:
            for appearance in ("light", "dark"):
                variant = p.get(appearance)
                if not variant:
                    continue
                for sizes in variant["files"].values():
                    files.extend(sizes.values())

    out = STATIC / style
    if out.exists():
        shutil.rmtree(out)
    total = 0
    for rel in files:
        src = folder / rel
        if not src.is_file():
            print(f"the manifest names {rel}, which is not in {folder}", file=sys.stderr)
            return 1
        dest = out / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dest)
        total += src.stat().st_size

    starter = {**manifest, "collections": collections}
    (MANIFESTS / f"{style}-starter.json").write_text(json.dumps(starter, indent="\t") + "\n")
    count = sum(len(c["pictures"]) for c in collections)
    print(f"{style}: {count} pictures, {len(files)} files, {total / 1e6:.2f} MB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
