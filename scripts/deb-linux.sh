#!/bin/sh
# Compila no Ubuntu 22.04 (glibc 2.35) e empacota: compilado na máquina de desenvolvimento
# (glibc 2.43) o binário não abria em Debian 12, Ubuntu 22.04/24.04, Mint…
# Uso: scripts/deb-linux.sh [pasta-de-saída]   (padrão: pacotes/)
set -e
cd "$(dirname "$0")/.."
saida="${1:-pacotes}"
mkdir -p "$saida" "$HOME/.cache/feathercad-deb/cargo" "$HOME/.cache/feathercad-deb/rustup"
podman run --rm -v "$PWD:/src" -w /src \
  -v "$HOME/.cache/feathercad-deb/cargo:/root/.cargo" \
  -v "$HOME/.cache/feathercad-deb/rustup:/root/.rustup" \
  -e CARGO_TARGET_DIR=/src/crates/feathercad/target-glibc \
  docker.io/library/ubuntu:22.04 sh -ec "
    export DEBIAN_FRONTEND=noninteractive PATH=/root/.cargo/bin:\$PATH
    apt-get update -qq && apt-get install -y -qq build-essential curl git pkg-config >/dev/null
    [ -x /root/.cargo/bin/cargo ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    cargo build --release --manifest-path crates/feathercad/Cargo.toml
    objdump -T \$CARGO_TARGET_DIR/release/feathercad | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1
    sh scripts/empacotar-linux.sh '$saida'"
