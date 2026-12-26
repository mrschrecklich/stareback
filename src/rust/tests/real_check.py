#!/usr/bin/env python3
"""Run inside the container: the real eye on a virtual screen, as x11_check.py does it.

Usage: real_check.py film SCENE LEVEL LOOK SECONDS,SECONDS,... [WxH] [FONTSIZE]    pictures in /out/real-SCENE-LEVEL-LOOK.png
       real_check.py visit SCENE LEVEL   the mean cost of a whole visit, with a cursor that never rests
       real_check.py depths   screens of 16, 24 and 30 bits
       real_check.py cost [CASE]  processor time, memory and the longest gap between two frames while a
                                  real eye follows a moving cursor (cases: plain, real, company, rest)
"""
import re
import subprocess
import sys
import time

sys.path.insert(0, "/w/src/rust/tests")
mode = sys.argv.pop(1)
import x11_check as x  # noqa: E402


def looks(look):
    colour, light = look.split("-")
    return ["--real-colour", colour, "--real-light", light]


def film():
    scene, level, look, times = sys.argv[1:5]
    size = sys.argv[5] if len(sys.argv) > 5 else "3440x1440"
    font = ["--font-size", sys.argv[6]] if len(sys.argv) > 6 else []
    d = x.Desk(100, size)
    d.do("xsetroot", "-solid", "#0b0e14")
    d.do("xdotool", "mousemove", "1560", "520")
    p = d.bg("--view", "card", "--scene", scene, "--weirdness", level, *font, *looks(look))
    log = f"real-{scene}-{level}-{look}"
    # the scene begins with the second in which 3 s have passed; the first dark lid tells it exactly enough
    time.sleep(1.0)
    t0 = time.monotonic() + 3.0
    names = []
    for t in map(float, times.split(",")):
        time.sleep(max(0.0, t0 + t - time.monotonic()))
        at = time.monotonic() - t0
        name = f"/tmp/{t}.png"
        d.do("import", "-window", "root", name)
        names += ["-label", f"{at:.1f} s", name]
    p.terminate()
    print((p.stderr.read() or "").strip()[-600:])
    w, h = map(int, size.split("x"))
    crop = f"{w * 44 // 100}x{h * 62 // 100}+{w * 20 // 100}+{h * 17 // 100}"
    if level == "unhinged":  # the others may be anywhere
        crop = f"{size}+0+0"
    subprocess.run(["montage", *names, "-crop", crop, "+repage", "-tile", "3x", "-geometry", "800x+4+4", "-background", "#202020", "-fill", "white", f"/out/{log}.png"])
    d.close()


def cost():
    d = x.Desk(100)
    real = ("--scene", "real-changing", "--weirdness")
    moving = ("--simulate-pointer",)
    cases = {
        "plain": ("character eye, moving", moving),
        "real": ("real eye", (*moving, *real, "subtle")),
        "company": ("real eye, company", (*moving, *real, "unhinged")),
        "rest": ("real eye, cursor rests", (*real, "subtle")),
    }
    for name, args in [cases[c] for c in sys.argv[1:] or cases]:
        p = d.bg("--view", "card", *args, *looks("blue-day"))
        time.sleep(4 + 14 * ("--scene" in args))
        a = x.busy(p.pid), x.busy(d.x), time.monotonic()
        time.sleep(12)
        b = x.busy(p.pid), x.busy(d.x), time.monotonic()
        mem = open(f"/proc/{p.pid}/smaps_rollup").read()
        rss = int(re.search(r"^Rss: +(\d+)", mem, re.M).group(1)) / 1024
        print(f"{name:<24} program {100 * (b[0] - a[0]) / (b[2] - a[2]):6.2f} %  Xvfb {100 * (b[1] - a[1]) / (b[2] - a[2]):6.2f} %  RSS {rss:.0f} MiB")
        p.terminate()
        said = p.communicate()[1].strip()
        print("   ", shown(said) if "--scene" in args else said[-330:])
        d.procs.remove(p)
    d.close()


def shown(said: str) -> str:
    """The program's last line. No smooth frame counts if the eye was not there to be seen."""
    made, short, held = map(int, re.search(r"(\d+) pictures, (\d+) incomplete, (\d+) held back", said).groups())
    if made < 100 or held > made / 50:
        sys.exit(f"the real eye was not there, or stood still: {said[-330:]}")
    return said[said.rindex("moving:"):]


def visit():
    scene, level = sys.argv[1:3]
    d = x.Desk(100)
    p = d.bg("--view", "card", "--simulate-pointer", "--scene", scene, "--weirdness", level)
    time.sleep(3)
    a, t = x.busy(p.pid), time.monotonic()
    rest, last = 0, a
    while rest < 3 and time.monotonic() - t < 150:  # over when the program costs next to nothing again
        time.sleep(1)
        b = x.busy(p.pid)
        rest = rest + 1 if b - last < 0.03 else 0
        last = b
    long = time.monotonic() - t - rest
    p.terminate()
    print(f"{scene} {level}: {long:.0f} s, {100 * (last - a) / long:.1f} % of a core;", shown(p.communicate()[1].strip()))
    d.close()


def depths():
    """Where the screen cannot show the light, the wallpaper goes on without it."""
    bad = 0
    for bits in ("16", "24", "30"):
        d = x.Desk(100, "1920x1080", bits)
        p = d.bg("--view", "card", "--scene", "real-glitch", "--weirdness", "subtle", "--duration", "7")
        said = p.communicate(timeout=40)[1].strip()
        print(f"{bits} bits: exit {p.returncode}; {said[-200:]}")
        bad += p.returncode != 0 or ("no eye turns real" in said) != (bits != "24")
        d.close()
    sys.exit(bad)


if __name__ == "__main__":
    {"film": film, "cost": cost, "depths": depths, "visit": visit}[mode]()
