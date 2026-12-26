# The real eye

Now and then the big character eye turns real: an eye rendered in 3D, shown only as faint light on the wallpaper, that follows the
cursor, blinks and looks at you as the character eye does. The eye is an invented one; no photo of a person is in it. Only the Rust
program has it.

| Scene (`--scene`) | What happens | From level |
|---|---|---|
| `real-glitch` | it breaks through the characters in surges, stays a while, has to go back | subtle |
| `real-changing` | the characters thin out from the iris outwards; it stays, has to go back | subtle |
| `real-birth` | something presses against a slit, the slit wins (12 s) | odd |
| `real-hatching` | the eye becomes an egg, an iris looks out for ten seconds (21 s) | odd |

- **How often:** from one beginning to the next on average 2 h at `subtle`, 30 min at `odd`, 12 min at `haunted`, 5 min at `unhinged`; never at `off` or with
  the setting `real_eyes` off. It waits until a running scene is over, so it can be a little later.
- **Stay:** 25 to 90 s, with one to three moments: narrowed lids (up to `odd`), from `odd` a flinch, from `haunted` soreness.
- **Way back:** a short glitch at `subtle`; about 8 s of struggle at `odd` and `haunted`; 26 s in five stages at `unhinged`.
- **Which eye:** amber, blue, dark brown, or (from `odd`, rarely) black. Cold light from 7 to 19 h, warm light at night; from `odd` sometimes
  night vision. The settings *Colour* and *Light* on the page Advanced
  (`real_colour`, `real_light`; for one run `--real-colour black --real-light infrared`) pick one for good.
- **Company:** at `unhinged` one or two smaller eyes open where there is room, clear of the big one's light and the panel, only while the
  big one lives. They are computed with half the pixels each way. With large characters there may be no room for any.
- **How it moves:** on the character eye's own spring, so both glide alike. Until 2026-12-26 it followed as a living eye does, in jumps with pauses; with a fast
  cursor it stood still in 46 % of the frames, which looked like lost ones. Only when the cursor rests and it looks at you does it make its small jumps.
- **Clicks:** a click makes it flinch, a second one again, more narrow the lids; from `haunted` on it gets sore. It stays long enough for that.
  Clicks do nothing while it comes or goes. The company squeezes its lids.
- **Panel:** the light fades to nothing before the panel begins; no light and no character of these scenes lies on it.
- **Screens:** the light needs a screen of 24 bits. On another one no eye turns real and the wallpaper runs as without the file.

## Flicker

The glitch flickers on purpose: about 6.5 weak swings a second while it is at its wildest (measured on the clips); single cells change faster,
also in the birth. Swings of a tenth of full white, which the general flash limit of WCAG 2.3.1 counts, stayed below a quarter of its test
window in glitch, birth and hatching, measured twice (two separate counts; torn rows and the company not included).
`src/rust/tests/real.rs::the_light_never_flashes` guards this roughly: it sees jumps from one frame to the next, not slow swings, and only the light. This is not a medical assurance: whoever is sensitive to flicker should switch
**Eyes may turn real** off.

## Cost

Measured on a Ryzen 5 3600, otherwise quiet, 3440x1440, virtual X server, with a cursor that never rests; `src/rust/tests/real_check.py cost` (12 s, two to four runs, several
at once) and `visit` (from its beginning to its end). The spread is what happens in these seconds: a flinch or soreness renews the whole picture 30 times a second:

| | Program, % of one core | X server | Memory | Before 2026-12-26 |
|---|---|---|---|---|
| character eye | 0.3 | 0.3 | 6 MiB | 0.3 |
| real eye | 15 to 29 | 6 | 89 MiB | 54 |
| real eye, cursor at rest | 12 to 21 | 6 | 84 MiB | not measured |
| real eye with company (`unhinged` only) | 32 to 35 | 8 | 102 MiB | 66 |
| a whole visit: one eye / `unhinged` | 12 to 21 / 15 to 21 | | | |
| a real eye under a window | 0.05 | | | as if seen |

The longest time between two frames was mostly 17 to 27 ms (60 frames a second are 16.7 ms apart); before, single frames took up to 150 ms. Single hangs
were seen: one of 138 ms in a container while the PC compiled, and one of 274 ms on a real desktop. The likely cause, not proven: the first frame of a
visit read the file's header and light maps from the disk, 222 to 376 ms with a cold and slowed one, 19 ms since. Now a thread reads both once at the start, and another
saves the state file, for which the drawing thread waited up to 23 ms. The program says when it ends: `longest frame`, `longest gap`, and how many
pictures it showed, how many of these lacked a stored one that was late (about one in ten, a little less exact), and how many it held back. Without the file, or switched off, it costs nothing.

How it is kept low: only the 448x290 pixels that are ever lit are computed. Between two whole pictures, 12 a second while it lives, only
the eyeball is, at up to 60 a second and only if it moved; the grain stays the same meanwhile. While the lids move, all of it is drawn each time, for the
skin moves with them and a border would show. Pictures are decoded by two
threads ahead of the gaze, which is a tenth of a second late anyway; the thread that draws never waits for one. If one is late, the others
around it stand in for it, or the nearest one there is: the ball is moved to the wanted gaze anyway. With a very fast cursor that is so in about half of the frames; against
the exact picture they were off by 0.05 of 255 on average (played at a third of the speed), and 3 of 1933 were not shown at all.

## The file of pictures

`eyes.pack` holds about 3100 pictures (gaze, lids, pupil, soreness) and the approved clips' movements. It is looked for at `$STAREBACK_EYES`, beside the
binary, then at `/usr/share/stareback/eyes.pack`. Without it, no eye turns real and everything else works. It is not in Git: it hangs on the releases page and is part of the Debian package.

Layout: `FFEYES1\n`, the header's length (u32, little endian), the header (JSON), then the data.

| Header | Holds |
|---|---|
| `crop` | the pictures' size, always 640x416 |
| `pictures` | key (whole steps of yaw, pitch, lid, low, squeeze, pupil, soreness; `step` is their size), place and length of the colour JPEG and of the mask JPEG |
| `box` | the part of the 640x416 picture where the eyeball can be; the mask covers it: above the iris, below it the white |
| `yaw pitch lid shut` | the grid of gazes and lids a free gaze is mixed from |
| `clips` | per 1/30 s: pictures to average, yaw, pitch, lid, pupil, sway, 1 where the eye follows the cursor instead |
| `looks` | per other eye and light: a coarse light map (three factors a pixel), six rings of iris colour |
| `blink` | a blink's curve, a value every 12.5 ms |

It was rendered in Blender from Blender's Human Base Meshes (CC0). `src/rust/tests/eyes-small.pack` is a small one for the tests.

## In the program

`src/rust/src/real/`: `pack.rs` reads the file and keeps up to 56 decoded pictures while a visit lasts; `gaze.rs` moves the eye; `lens.rs` mixes, recolours and
develops a picture into a tile at half size, whole or the eyeball alone (between stored gazes the eyeball itself is moved under the lids, so the iris has one rim); `turn.rs` plays the
scenes, says what is due and which pictures come next. `paint.rs` lays the tile under the characters; covered cells hide it. The torn rows are only copies on the window, not in what is kept.
Checks: `src/rust/tests/real.rs`; `src/rust/tests/real_check.py` on a virtual screen; `examples/film.rs` writes a scene as pictures on an exact clock.
