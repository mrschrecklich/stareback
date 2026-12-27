# stareback

An animated desktop background for Linux that looks back at you: an ASCII eye follows the mouse cursor, beside your system info from
[fastfetch](https://github.com/fastfetch-cli/fastfetch). If you let it, odd things happen now and then.

![The eye follows the cursor while the panel changes](docs/pictures/eye.gif)

> **Please note**
> - It needs an **X11 session**. On Wayland, the default of most newer desktops, it says so and stops.
> - The package is for **64-bit Intel or AMD PCs** with Ubuntu 22.04, Debian 12 or newer.
> - With *Weirdness* switched on, some scenes and the real eye **flicker**. It is off by default. This is not a medical assurance: if you are sensitive to flicker, leave it off.
> - *Watch* can count keys and clicks for the view about you. It is **off by default**, never reads which key it was, and sends nothing anywhere: see [What it knows about you](#what-it-knows-about-you).

stareback is a hobby project of its own. It is not made by or connected with the fastfetch team.

## Install

Download `stareback_1.0.1_amd64.deb` from the [releases page](https://github.com/mrschrecklich/stareback/releases), then:

```sh
sudo apt install ./stareback_1.0.1_amd64.deb
```

Open **stareback** from the app menu (the settings window), switch on *Launch at login* and press *Start*.

- **fastfetch** gives the panel its full content. Debian 13 and Ubuntu 25.04 or newer have it (`sudo apt install fastfetch`); for older ones see
  [its own page](https://github.com/fastfetch-cli/fastfetch#installation). Without it a smaller panel is shown.
- **Remove it:** switch off *Launch at login*, press *Stop*, then `sudo apt remove stareback`. Your settings stay in `~/.config/stareback/` and what it remembers in
  `~/.local/share/stareback/` until you delete them.
- The package is about 52 MB, because the pictures of the real eye are in it.

## What it shows

The panel changes every 60 seconds between its views, character by character:

- **card**: what `fastfetch` prints: title, every `Key: Value` line, the colour palette.
- **hardware**: host, displays, processor, graphics, memory, disks and battery, with a bar under each percentage.
- **stats**: a large clock, the date, CPU and memory with one-minute sparklines, load and uptime, updated every second.
- **you**: facts about you, true or invented. Off until you switch it on.

The eye turns on a damped spring, so it overshoots a little and settles. Its pupil narrows as the cursor comes near, it blinks, and it glances around when the
cursor rests. `--no-eye` shows your distro's logo instead.

## The weird part

Everything here is **off** until you switch it on, on the second page of the settings window
(F2). With it off the background is the one described above.

| Setting | Values |
|---|---|
| Weirdness | `off`, `subtle` (about every 15 minutes), `odd` (6), `haunted` (2.5), `unhinged` (about 1) |
| Tone | `mixed`, `creepy`, `sarcastic`, `chaos`, `narrator` |
| Eyes | `one`, `few` (8 small ones), `thousand` (the settings window says "many": about 40 on a 3440x1440 screen, fewer on a small one), `growing` (none at first; over a day they come one by one, and some grow), `random` (from none to as many as `thousand`: every few minutes another number, reached one eye at a time) |
| Moods, Glitches, Messages | on or off each |
| Eyes may turn real | on or off; on by default, comes only with weirdness on |
| Real eye: colour, light (page Advanced) | `auto`, `amber`, `blue`, `dark`, `black`; `auto`, `day`, `night`, `infrared` |
| References | `spongebob`, `films`, `memes`, `music`, `games`, `childhood`, `internet` |

The small eyes come in three sizes, from `(o)` to two shaded like the big one, and follow the cursor. The smallest are shy: they
shut while the cursor is near and open again a moment after it has gone. Some look at you instead of the cursor.

**Clicks:** with weirdness on, an eye you click on squeezes shut and stays narrowed for a moment, longer if you go on; a real one
flinches. For that the program is told when a mouse button is pressed, never a key. It looks whether the click hit an eye on the
bare desktop, and counts and keeps nothing of it.

What happens is a **scene**: a lie in the panel, a glitch, something the eye does, a biblically
accurate angel. Each scene rests before it comes again: the big ones a day or longer, the small
ones with many texts 10 minutes to a few hours. At `unhinged` none rests longer than two hours. The clock never
lies, and no scene but the real eye's below flashes more than three times a second.

**The real eye**: now and then the big eye turns into a realistic one that breaks through the
characters, follows the cursor for a while and has to go back; at `subtle` about every two hours, at `unhinged` every five
minutes. These scenes flicker weakly, some of them faster than three times a second. If you are sensitive to flicker, switch
*Eyes may turn real* off. A visit takes
12 to 21 % of a processor core on average, also with company; under a window next to nothing. Details: [docs/real-eye.md](docs/real-eye.md).

![The real eye](docs/pictures/real-eye.jpg)

```sh
stareback --list-scenes        # all of them, with the level each needs
stareback --scene angel        # play one over and over, whatever the settings say
stareback --weirdness odd --eyes thousand      # for one run
```

Everything is in English but for a few originals from German television.

Your own messages go into `~/.config/stareback/lines.txt`, one a line; `{user}` becomes your
name and `#` starts a comment.

### What it knows about you

A fourth view, `you` (switch it on under Views), shows facts about you. With **Watch** `off`,
the default, nothing is counted and all of them are invented.

- `basic` counts key presses and mouse clicks, and the time each program was in front. X tells
  a listener which key was pressed; this program does not read that, only that there was one.
- `full` also takes the website or file name out of the title of the window in front: the last
  part of a browser title, which is usually the site, or a word that looks like a file. It can
  appear on the wallpaper, where anyone near the screen can read it, and is never written to disk.
- **Private windows:** Firefox marks them in the title, so their name, title and time are left out. Chrome
  and other browsers do not mark them, so their titles are never used: no website is shown for
  them, but an Incognito window still counts as time in Chrome.
- To tell such windows, `basic` looks at the title as well. It stays inside the small helper
  process that watches.
- What is typed while the screen is locked is not counted. The lock is noticed within about 5
  seconds, so keys typed right after locking can still be.
- Programs and words under *Never mention* get no name, title or time either; password managers
  are there from the start.
- **Key presses and clicks are counted in every window,** in private windows and password managers too.
  They only add to the day's two totals, which do not say where, and never which key.

**Facts** `mixed` shows true and invented lines side by side and does not say which is which.
Totals, achievements and the eye's age are kept in `~/.local/share/stareback/state.json`,
readable only by you. Nothing is sent anywhere. *Forget everything* deletes the file. It is
created once anything on this page is switched on or a scene is played.

## Settings

![The settings window, page Weirdness](docs/pictures/settings.png)

`stareback-settings` (the app-menu entry) is a small window in the background's own look:
the settings as `Key: value` lines that scramble into their new value when they change, and
above them a live miniature of the background on the chosen monitor, whose eye follows the cursor
across the window.

| Group | Settings |
|---|---|
| Startup | launch at login (an entry in `~/.config/autostart`), start and stop |
| Where and what | monitor (`primary` by default), the views and seconds per view, the eye or the distro logo |
| Look | font, font size (`auto` fits the monitor), background and accent colour (accent `auto`: the distro logo's) |
| Weirdness (page 2) | see *The weird part*; there you can also try each scene: pick one, *Play*, and after *Stop* the background goes on as before |
| Advanced (page 3) | the fastfetch program, the distro logo and the lines of the card (each `auto` until you type something), how often fastfetch runs again, frame rates of the text and the eye, colour and light of the real eye |

Every setting of the file is in the window. Keys: F2 turns the page, ↑↓ select, ←→ change, Space toggles, Enter types a value (font, colours), Ctrl+S or
*Apply* saves and restarts a running background. The settings live in
`~/.config/stareback/config.ini`; the command-line options override them for one run.

## Options

```sh
stareback                            # the primary monitor, all views; Ctrl+C stops it
stareback --stop                     # stops the running one
stareback --replace                  # restarts it
stareback --monitor DP-4 --view stats
stareback --structure title:separator:os:host:kernel:uptime:cpu:gpu:memory
stareback --help                     # all of them
```

`--structure` is fastfetch's `-s`; list `title:separator:` first, or the card has no title line.
`--font-size auto` (the default) picks the size at which the content fills at most 45 % of the
monitor's width and 40 % of its height (15 pt on a 3440x1440 monitor; the pixels a point
covers depend on the screen's DPI). Where that would make characters smaller than 8x16 pixels,
the share grows just enough for that size, up to 95 % x 90 %, so on a 1920x1080 monitor the text
fills about 62 % of the width.

The settings file and the options accept the same values: `stareback --fps 1000` is refused
as the file would refuse `fps = 1000`. A line of the file that cannot be read is skipped with a
warning; the rest still counts.

### fastfetch

The info comes from the `fastfetch` binary on `PATH`, or the one given with `--fastfetch PATH`.
It runs once at start and every 10 minutes (`--info-refresh`), through your login shell, so its
`Shell:` line names your shell. The `Terminal` lines are dropped, because a wallpaper has no
terminal. If fastfetch is missing or fails, one line goes to stderr and a small fallback reads
`/etc/os-release` and `/proc`, with a small Tux logo; the eye still gets a box of at least 32x15
characters.

Current fastfetch needs gcc 13 or newer. On Ubuntu 22.04 (gcc 12), build release 2.66.0:

```sh
git clone --depth 1 --branch 2.66.0 https://github.com/fastfetch-cli/fastfetch.git ff-src
CC=gcc-12 cmake -S ff-src -B ff-build -DCMAKE_BUILD_TYPE=Release
cmake --build ff-build -j"$(nproc)" --target fastfetch    # binary: ff-build/fastfetch
```

## How it sits on the desktop

Tried with GNOME 42 and its desktop icons on a real PC, and with openbox, xfwm4 (XFCE), metacity and marco (MATE) on a virtual screen.

A window marked `_NET_WM_WINDOW_TYPE_DESKTOP` covers the chosen monitor (geometry from
`xrandr --listmonitors`). The window manager keeps it below every normal window. Every 5 seconds
it lowers itself beneath DING's own desktop windows, so the icons stay on top.

Not yet tried: desktops that draw their own full-screen desktop window, such as KDE Plasma,
XFCE's xfdesktop, or Nemo and Caja showing desktop icons. There the background may end up
behind that window and stay hidden; the window-manager checks above ran without one.

The animation is timed on the monotonic clock, so a wall-clock change does not stall it. That
happens on a PC whose clock chip keeps local time (usual with Windows on the same disk) and is an
hour off: network time sync sets the clock back an hour about half a minute after boot. To fix the clock itself, set the
chip once with `sudo hwclock --systohc --localtime`. Linux never writes a local-time chip, so it
is an hour off again after each daylight-saving change until Windows next corrects it; keeping
the chip in UTC (Windows' `RealTimeIsUniversal`, then `timedatectl set-local-rtc 0`) ends that.

## Cost

A background runs all day, so it does nothing while nothing moves. It rests while the screen is locked and where windows cover it. In percent of one core of a
Ryzen 5 3600 at 3440x1440, the program alone:

| | |
|---|---|
| at rest, one eye | about 0.1 |
| the eye follows the cursor | about 0.3 |
| a scene in which something moves | 1 to 6 |
| the real eye, while it is there | 12 to 21 |

Measured on a virtual screen with `scripts/dev.sh x11 cost`, `scripts/dev.sh x11 moving` and `scripts/dev.sh real visit real-glitch odd`.

## Build it yourself

The background is a Rust program in `src/rust`, the settings window is Python with tkinter in `src/stareback`. With Docker no compiler has to be installed, and your desktop is not touched. Only the last step needs Debian or Ubuntu with Python:

```sh
scripts/dev.sh images                # once
scripts/dev.sh cargo test --release  # the background's tests
scripts/dev.sh pytest                # the settings window's tests
scripts/dev.sh deb                   # the package; needs build/eyes.pack from the releases page
```

`src/rust/tests/oracle*.json` are pictures of the first version, which was written in Python: the tests compare with them cell by cell.

## Licence and thanks

MIT, see [LICENSE](LICENSE).

- The eye comes from [asciieye](https://github.com/excepterr/asciieye) by excepterr (MIT): each character cell is shaded as a point on a turning eyeball. `src/stareback/eye.py`
  and `src/rust/src/eye.rs` say which parts are translated from it and carry its notice.
- The real eye was rendered in [Blender](https://www.blender.org) from its Human Base Meshes (CC0).
- The panel's content comes from [fastfetch](https://github.com/fastfetch-cli/fastfetch) (MIT), which is not part of the package.
- Some scenes quote films, series, games and memes in a line or two. All names and quotes belong to their owners, who have nothing to do with this project.

This program was written with Claude, an AI by Anthropic.
