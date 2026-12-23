#!/usr/bin/env bash
# PROJECT KEPLER — build environment setup for a cloud Linux container.
# Idempotent: safe to run at the start of every session.
# Anything that fails is reported and skipped so the session can record it in BLOCKERS.md.

set -u
FAILED=()

note() { printf '\n== %s\n' "$1"; }
try()  { "$@" || FAILED+=("$*"); }

SUDO=""
if [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null 2>&1; then SUDO="sudo"; fi

note "System packages (C toolchain, Bevy build deps, software Vulkan, virtual display)"
if command -v apt-get >/dev/null 2>&1; then
  try $SUDO apt-get update -y
  try $SUDO apt-get install -y --no-install-recommends \
    build-essential pkg-config git curl ca-certificates clang lld \
    libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev libx11-dev \
    libxkbcommon-x11-0 libxcursor1 libxi6 libxrandr2 \
    mesa-vulkan-drivers libvulkan1 vulkan-tools xvfb
elif command -v dnf >/dev/null 2>&1; then
  try $SUDO dnf install -y \
    gcc gcc-c++ make pkgconf-pkg-config git curl clang lld \
    alsa-lib-devel systemd-devel wayland-devel libxkbcommon-devel libX11-devel \
    libxkbcommon-x11 libXcursor libXi libXrandr \
    mesa-vulkan-drivers vulkan-loader vulkan-tools xorg-x11-server-Xvfb
else
  FAILED+=("no supported package manager (apt-get or dnf)")
fi

note "Rust toolchain"
if ! command -v cargo >/dev/null 2>&1; then
  try sh -c "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal"
fi
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
if command -v rustup >/dev/null 2>&1; then
  try rustup toolchain install stable --profile minimal
  try rustup component add clippy rustfmt
fi

note "Cargo tools"
if command -v cargo >/dev/null 2>&1; then
  command -v cargo-nextest >/dev/null 2>&1 || try cargo install cargo-nextest --locked
  command -v cargo-deny    >/dev/null 2>&1 || try cargo install cargo-deny --locked
fi

note "Versions"
for t in rustc cargo git gh clang xvfb-run vulkaninfo; do
  if command -v "$t" >/dev/null 2>&1; then printf '  ok       %s\n' "$t"; else printf '  MISSING  %s\n' "$t"; fi
done

if [ "${#FAILED[@]}" -gt 0 ]; then
  note "Failed steps (copy into BLOCKERS.md)"
  printf '  - %s\n' "${FAILED[@]}"
  exit 1
fi
note "Setup complete"
