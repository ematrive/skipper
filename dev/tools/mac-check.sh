#!/usr/bin/env bash
# Type-checks the macOS code (#[cfg(target_os = "macos")]: Touch ID, screen lock…) from Linux:
# `cargo check` does not link, so the C parts of the dependencies get a fake compiler that writes
# empty objects. Needs `rustup target add aarch64-apple-darwin`. Same memory limits as every build.
set -euo pipefail
cd "$(dirname "$0")/../../src-tauri"
CC=$(realpath ../dev/tools/fake-cc)
exec systemd-run --user --scope -p MemoryMax=3G -p MemorySwapMax=0 -p CPUQuota=150% -- nice -n 19 \
  env CARGO_BUILD_JOBS=1 CC_aarch64_apple_darwin="$CC" CXX_aarch64_apple_darwin="$CC" AR_aarch64_apple_darwin=ar \
  ~/.cargo/bin/cargo check --lib --target aarch64-apple-darwin "$@"
