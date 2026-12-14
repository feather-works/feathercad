#!/bin/sh
# Gera o .deb do Linux dentro do Ubuntu 22.04 (glibc 2.35): compilado na máquina de
# desenvolvimento (glibc 2.43) o binário não abria em Debian 12, Ubuntu 22.04/24.04, Mint…
# Uso: scripts/deb-linux.sh   →   src-tauri/target-glibc/release/bundle/deb/*.deb
set -e
cd "$(dirname "$0")/.."
npm run build   # interface (dist/) e ponte wasm no hospedeiro; não dependem da glibc
mkdir -p "$HOME/.cache/feathercad-deb/cargo" "$HOME/.cache/feathercad-deb/rustup"
podman run --rm -v "$PWD:/src" -w /src \
  -v "$HOME/.cache/feathercad-deb/cargo:/root/.cargo" \
  -v "$HOME/.cache/feathercad-deb/rustup:/root/.rustup" \
  -e CARGO_TARGET_DIR=/src/src-tauri/target-glibc \
  docker.io/library/ubuntu:22.04 sh -ec '
    export DEBIAN_FRONTEND=noninteractive PATH=/root/.cargo/bin:$PATH
    apt-get update -qq
    apt-get install -y -qq build-essential curl file pkg-config libssl-dev \
      libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev xz-utils >/dev/null
    [ -x /root/.cargo/bin/cargo ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    curl -sSfL https://nodejs.org/dist/v22.22.1/node-v22.22.1-linux-x64.tar.xz | tar -xJ -C /opt
    export PATH=/opt/node-v22.22.1-linux-x64/bin:$PATH
    npx tauri build --bundles deb --config "{\"build\":{\"beforeBuildCommand\":\"\"}}"
    objdump -T $CARGO_TARGET_DIR/release/feathercad | grep -o "GLIBC_[0-9.]*" | sort -uV | tail -1'
ls src-tauri/target-glibc/release/bundle/deb/*.deb
