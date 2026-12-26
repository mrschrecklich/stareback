# Builds the wallpaper on Ubuntu 22.04's glibc, so the program runs on 22.04 and newer.
FROM stareback-x11
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends curl ca-certificates gcc libc6-dev fontconfig >/dev/null \
 && curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal -c clippy --default-toolchain 1.101.0 >/dev/null 2>&1
ENV PATH=/root/.cargo/bin:$PATH
