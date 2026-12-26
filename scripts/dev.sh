#!/bin/sh
# Build and test in containers, so nothing has to be installed and the real desktop is not touched.
#   scripts/dev.sh images            build the two images (once)
#   scripts/dev.sh cargo ARGS        cargo in src/rust, e.g. `cargo test --release`
#   scripts/dev.sh pytest            the settings window's tests, on a virtual screen
#   scripts/dev.sh x11 MODE          the program on a virtual screen (src/rust/tests/x11_check.py)
#   scripts/dev.sh real MODE         the real eye there (src/rust/tests/real_check.py); needs build/eyes.pack
#   scripts/dev.sh deb               build/deb/stareback_<version>_amd64.deb; needs build/eyes.pack and,
#                                    on this PC, Python and dpkg-deb (Debian, Ubuntu)
# Everything it makes goes into build/, which Git ignores.
set -eu
R=$(dirname "$(dirname "$(readlink -f "$0")")")
mkdir -p "$R/build/out"
run() { docker run --rm -v "$R:/w" -v "$R/build:/cargo" -e CARGO_HOME=/cargo/home -e CARGO_TARGET_DIR=/cargo/target "$@"; }
own="chown -R $(id -u):$(id -g) /w/build /w/src/rust"
what=${1:-}; [ $# -gt 0 ] && shift
case $what in
  images) docker build -t stareback-x11 "$R/scripts/x11-check" && docker build -t stareback-rust "$R/scripts/rust" ;;
  cargo) run -w /w/src/rust stareback-rust sh -c 's=0; cargo "$@" || s=$?; '"$own"'; exit $s' sh "$@" ;;
  pytest) docker run --rm -v "$R:/w:ro" -w /tmp stareback-x11 sh -c \
    'cp -r /w/src /w/tests /w/scripts /w/pyproject.toml . && (Xvfb :9 >/dev/null 2>&1 &) ; sleep 1; DISPLAY=:9 python3 -m pytest -q -p no:cacheprovider tests' ;;
  x11) run -v "$R/build/out:/out" -e STAREBACK_EYES=/w/build/eyes.pack -e BIN=/cargo/target/release/stareback stareback-rust \
    sh -c 's=0; python3 -B /w/src/rust/tests/x11_check.py "$@" || s=$?; '"$own"'; exit $s' sh "$@" ;;
  real) run -v "$R/build/out:/out" -e STAREBACK_EYES=/w/build/eyes.pack -e BIN=/cargo/target/release/stareback stareback-rust \
    sh -c 's=0; python3 -B /w/src/rust/tests/real_check.py "$@" || s=$?; '"$own"'; exit $s' sh "$@" ;;
  deb) "$0" cargo build --release && python3 "$R/scripts/build-deb.py" "$R/build/target/release/stareback" "$R/build/eyes.pack" "$R/build/deb" ;;
  *) sed -n '2,10s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
