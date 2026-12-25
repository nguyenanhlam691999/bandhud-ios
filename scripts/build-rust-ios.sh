#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUST_DIR="$ROOT_DIR/rust/bandhud-core"
IOS_DIR="$ROOT_DIR/ios/BandHUD"
GEN_DIR="$IOS_DIR/Generated"
FW_DIR="$IOS_DIR/Frameworks"
HEADERS_DIR="$RUST_DIR/target/uniffi-headers"

echo "==> [1/4] Building host library & generating UniFFI Swift bindings"
cd "$RUST_DIR"
cargo build --lib --release
mkdir -p "$GEN_DIR" "$HEADERS_DIR" "$FW_DIR"

HOST_LIB=""
if [[ -f "target/release/libbandhud_core.dylib" ]]; then
  HOST_LIB="target/release/libbandhud_core.dylib"
elif [[ -f "target/release/libbandhud_core.so" ]]; then
  HOST_LIB="target/release/libbandhud_core.so"
else
  echo "ERROR: Could not find host dynamic library for uniffi-bindgen"
  exit 1
fi

cargo run --release --bin uniffi-bindgen -- generate \
  --library "$HOST_LIB" \
  --language swift \
  --out-dir "$GEN_DIR"

cp "$GEN_DIR/bandhud_coreFFI.h" "$HEADERS_DIR/bandhud_coreFFI.h"
cp "$GEN_DIR/bandhud_coreFFI.modulemap" "$HEADERS_DIR/module.modulemap"

echo "==> [2/4] Cross-compiling Rust core for iOS device (aarch64-apple-ios) & simulator (aarch64-apple-ios-sim)"
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
IPHONEOS_DEPLOYMENT_TARGET=16.0 cargo build --release --lib --target aarch64-apple-ios
IPHONEOS_DEPLOYMENT_TARGET=16.0 cargo build --release --lib --target aarch64-apple-ios-sim

echo "==> [3/4] Packaging BandHudCoreFFI.xcframework"
rm -rf "$FW_DIR/BandHudCoreFFI.xcframework"
xcodebuild -create-xcframework \
  -library "$RUST_DIR/target/aarch64-apple-ios/release/libbandhud_core.a" \
  -headers "$HEADERS_DIR" \
  -library "$RUST_DIR/target/aarch64-apple-ios-sim/release/libbandhud_core.a" \
  -headers "$HEADERS_DIR" \
  -output "$FW_DIR/BandHudCoreFFI.xcframework"

echo "==> [4/4] Done! XCFramework ready at $FW_DIR/BandHudCoreFFI.xcframework"
