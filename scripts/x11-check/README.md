# Checks on a virtual screen

`scripts/dev.sh images` builds the image. Pictures go to `build/out`. From the project's folder:

```sh
run="docker run --rm -v $PWD:/w:ro -v $PWD/build:/build:ro -v $PWD/build/out:/out -v $PWD/build/target/release/stareback:/usr/local/bin/stareback:ro -e BIN=/usr/local/bin/stareback stareback-x11"
$run python3 -B /w/scripts/x11-check/check.py            # four window managers
$run python3 -B /w/scripts/x11-check/settings_shots.py   # the settings window
$run python3 -B /w/scripts/x11-check/try_scene.py        # "Try a scene"
$run python3 -B /w/scripts/x11-check/clock_jump.py       # the clock is set back an hour, under the wallpaper and the settings window
```

`deb_check.sh` installs, runs and removes the package in a clean Debian or Ubuntu; its head says how.
