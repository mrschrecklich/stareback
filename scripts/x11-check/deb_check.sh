#!/bin/sh
# Run inside a clean Debian/Ubuntu container with the .deb at /deb/stareback.deb (OLD=1: and an
# older one at /deb/old.deb, which is installed and running when the new one comes):
# install it (apt pulls in the dependencies), run both commands on a virtual X screen, remove it,
# and check that nothing of it is left. LINT=1 also runs lintian.
set -eu
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq >/dev/null
apt-get install -y -qq xvfb ${LINT:+lintian} >/dev/null 2>&1
. /etc/os-release; echo "== $PRETTY_NAME, $(python3 --version 2>/dev/null || echo 'no python yet')"
if [ -n "${LINT:-}" ]; then echo "-- lintian:"; lintian /deb/stareback.deb || true; fi
cp /deb/stareback.deb /tmp/stareback.deb
if [ -n "${OLD:-}" ]; then
  cp /deb/old.deb /tmp/old.deb; apt-get install -y -qq /tmp/old.deb >/dev/null 2>&1
  Xvfb :98 -screen 0 1366x768x24 -nolisten tcp 2>/dev/null & sleep 1
  mkdir -p /tmp/h; HOME=/tmp/h DISPLAY=:98 XDG_SESSION_TYPE=x11 stareback 2>/dev/null & sleep 4
  echo "running before: $(tr '\0' ' ' < /proc/$(cat /tmp/stareback-0/stareback.pid)/cmdline)"
fi
apt-get install -y -qq /tmp/stareback.deb >/dev/null 2>&1
if [ -n "${OLD:-}" ]; then
  HOME=/tmp/h DISPLAY=:98 XDG_SESSION_TYPE=x11 stareback --replace 2>/dev/null & sleep 4
  echo "running after --replace: $(tr '\0' ' ' < /proc/$(cat /tmp/stareback-0/stareback.pid)/cmdline), $(pgrep -fc 'bin/stareback|^stareback') in all"
  python3 -B -c "import sys; from pathlib import Path; from stareback import control as c; p = c.default_pidfile(); print('the settings window finds it:', c.running_pid(p) is not None, 'and stops it:', c.stop_running(p, 3.0))"
fi
echo "installed: $(dpkg -s stareback | grep -E '^(Version|Status)' | tr '\n' ' ')"
stareback --help | head -1
Xvfb :99 -screen 0 1366x768x24 -nolisten tcp 2>/dev/null & sleep 1
export DISPLAY=:99 XDG_SESSION_TYPE=x11 HOME=/tmp/h; mkdir -p $HOME
stareback --duration 4 && echo "background ran: ok"
stareback --scene real-glitch --duration 7 2>&1 | sed 's/.*; real eye/real eye/'
rc=0; XDG_SESSION_TYPE=wayland stareback --duration 1 2>/tmp/w || rc=$?
echo "wayland: exit $rc: $(head -c 70 /tmp/w)"
rc=0; timeout 4 stareback-settings || rc=$?; [ $rc = 124 ] && echo "settings window opened: ok (closed by timeout)" || echo "settings exit $rc"
apt-get remove -y -qq stareback >/dev/null 2>&1
left=$(ls -d /usr/bin/stareback* /usr/share/stareback /usr/lib/python3/dist-packages/stareback 2>/dev/null | grep -v __pycache__ || true)
pyc=$(ls -d /usr/lib/python3/dist-packages/stareback 2>/dev/null || true)
echo "after removal: ${left:-nothing left}${pyc:+ (leftover dir: $pyc)}"
