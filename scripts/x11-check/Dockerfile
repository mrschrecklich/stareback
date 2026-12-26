# A throwaway X11 desktop for checking stareback without touching the real one: a virtual
# X server (Xvfb), several window managers, Python with Tk, xprop/xwd for inspection, and
# libfaketime to move the wall clock under a running program (clock_jump.py).
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends \
      python3 python3-tk python3-pytest fonts-dejavu-core xvfb x11-utils x11-xserver-utils \
      imagemagick openbox xfwm4 metacity marco xdotool libfaketime \
      dbus-x11 xfconf mate-desktop-common mate-settings-daemon-common >/dev/null \
    && rm -rf /var/lib/apt/lists/*
