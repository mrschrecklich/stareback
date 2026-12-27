#!/usr/bin/env python3
"""Build the stareback Debian package with dpkg-deb (no debhelper, no build dependencies).

Usage: python3 scripts/build-deb.py PROGRAM EYES [OUT_DIR]
PROGRAM: the wallpaper, src/rust built with `cargo build --release` on Ubuntu 22.04, so that it
  runs there and on everything newer.
EYES: eyes.pack, the pictures of the real eye (docs/real-eye.md); too large for Git, so it hangs
  on the releases page.
OUT_DIR: build/deb if it is not given. Writes OUT_DIR/stareback_<version>_amd64.deb and prints
  its path.

The package: the wallpaper (Rust) and its pictures, the settings window (Python, in
/usr/lib/python3/dist-packages), the app-menu entry and icon, man pages, the copyright file (the
project's MIT licence, asciieye's notice, those of the Rust libraries) and a changelog. No maintainer scripts: installing and removing it touches nothing but
its own files.
"""
from __future__ import annotations

import gzip
import hashlib
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PKG = ROOT / "src" / "stareback"
ASSETS = ROOT / "src" / "packaging"
MAINTAINER = "Sven <mrschrecklich@users.noreply.github.com>"
DEPENDS = "libc6 (>= 2.35), libgcc-s1, fontconfig, python3 (>= 3.10), python3-tk, x11-xserver-utils"
RECOMMENDS = "fastfetch"
DATE = "Sun, 27 Dec 2026 12:00:00 +0000"     # the release date: the changelog's, and every
EPOCH = 1798372800                           # file's time in the package, so builds repeat
# what the changelog says of the versions before
BEFORE = (("1.0.1", "Nothing of a scene stays at the bottom edge of the screen any more.", "Sun, 27 Dec 2026 09:00:00 +0000"),
          ("1.0.0", "First public version.", "Sat, 26 Dec 2026 21:30:00 +0000"))

WRAPPER = """#!/usr/bin/python3
import sys

sys.dont_write_bytecode = True   # no __pycache__ in /usr/lib that dpkg would leave behind
from stareback.{module} import main  # noqa: E402

sys.exit(main())
"""


def version() -> str:
    text = (ROOT / "pyproject.toml").read_text()
    return re.search(r'^version = "([^"]+)"', text, re.M).group(1)


def write(path: Path, data: bytes | str, mode: int = 0o644) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(data, str):
        data = data.encode()
    path.write_bytes(data)
    path.chmod(mode)


def gz(data: str) -> bytes:
    return gzip.compress(data.encode(), compresslevel=9, mtime=0)


def check(program: Path, eyes: Path) -> None:
    """Refuse what would make a package that does not work."""
    said = subprocess.run([program, "--help"], capture_output=True, text=True).stdout
    if not said.startswith("usage: stareback ["):
        sys.exit(f"{program} is not the wallpaper")
    with eyes.open("rb") as f:
        if f.read(8) != b"FFEYES1\n":
            sys.exit(f"{eyes} is not a file of eyes")


def build(program: Path, eyes: Path, out: Path) -> Path:
    v = version()
    check(program, eyes)
    stage = out / f"stareback_{v}_amd64"
    if stage.exists():
        shutil.rmtree(stage)
    lib = stage / "usr/lib/python3/dist-packages/stareback"
    for f in sorted(PKG.rglob("*.py")):
        write(lib / f.relative_to(PKG), f.read_bytes())
    write(stage / "usr/bin/stareback", program.read_bytes(), 0o755)
    write(stage / "usr/share/stareback/eyes.pack", eyes.read_bytes())
    write(stage / "usr/bin/stareback-settings", WRAPPER.format(module="settings_tk"), 0o755)
    write(stage / "usr/share/applications/stareback-settings.desktop",
          (ASSETS / "stareback-settings.desktop").read_bytes())
    write(stage / "usr/share/icons/hicolor/scalable/apps/stareback.svg",
          (ASSETS / "stareback.svg").read_bytes())
    for page in ("stareback.1", "stareback-settings.1"):
        write(stage / f"usr/share/man/man1/{page}.gz", gz((ASSETS / page).read_text()))
    doc = stage / "usr/share/doc/stareback"
    write(doc / "copyright", (ASSETS / "copyright").read_bytes())
    write(doc / "rust-libraries.gz", gz((ASSETS / "rust-libraries").read_text()))
    write(doc / "changelog.gz", gz(
        f"stareback ({v}) unstable; urgency=low\n\n"
        "  * The settings window goes on when the clock is set back, asks about unsaved\n"
        "    changes at its close button too, and says why something did not start.\n"
        "  * A settings file that only you may read stays so.\n"
        "  * Scenes without the big eye cost less, and small eyes step aside at once.\n\n"
        f" -- {MAINTAINER}  {DATE}\n"
        + "".join(f"\nstareback ({old}) unstable; urgency=low\n\n  * {what}\n\n -- {MAINTAINER}  {when}\n" for old, what, when in BEFORE)))

    files = sorted(p for p in stage.rglob("*") if p.is_file())
    size_kib = (sum(p.stat().st_size for p in files) + 1023) // 1024
    control = f"""Package: stareback
Version: {v}
Section: x11
Priority: optional
Architecture: amd64
Maintainer: {MAINTAINER}
Installed-Size: {size_kib}
Depends: {DEPENDS}
Recommends: {RECOMMENDS}
Description: fastfetch's system info as an animated X11 desktop background
 Draws fastfetch's system info on one monitor at desktop level, below every
 window: an ASCII eye that follows the mouse cursor, beside a panel that morphs
 character by character between the fastfetch card, a hardware view and live
 statistics with a block-digit clock. It draws only while something moves and
 pauses while the screen is locked.
 .
 Switched on in its settings, odd things happen now and then: whispers,
 glitches, many small eyes, an eye that turns real, and comments on how you
 use the PC.
 .
 stareback-settings sets launch at login, the monitor, the views, the look
 and the frame rates. Needs an X11 session (not Wayland). Without fastfetch it
 shows a smaller fallback from /etc/os-release and /proc.
"""
    write(stage / "DEBIAN/control", control)
    sums = "".join(f"{hashlib.md5(p.read_bytes()).hexdigest()}  {p.relative_to(stage)}\n"
                   for p in files)
    write(stage / "DEBIAN/md5sums", sums)
    for d in [stage, *(p for p in stage.rglob("*") if p.is_dir())]:
        d.chmod(0o755)
    for p in [*stage.rglob("*"), stage]:
        os.utime(p, (EPOCH, EPOCH))
    deb = out / f"stareback_{v}_amd64.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", str(stage), str(deb)],
                   check=True, stdout=subprocess.DEVNULL,
                   env={**os.environ, "SOURCE_DATE_EPOCH": str(EPOCH)})
    return deb


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    program, eyes = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    out = Path(sys.argv[3]) if len(sys.argv) > 3 else (
        ROOT / "build" / "deb")
    out.mkdir(parents=True, exist_ok=True)
    print(build(program, eyes, out))
    return 0


if __name__ == "__main__":
    sys.exit(main())
