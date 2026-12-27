#!/bin/sh
# Builds the Rust core as build/lib/libgba.a (and macgba-cli).
#   scripts/build-core.sh              this Mac's architecture
#   PROFILE=quick scripts/build-core.sh  the same, in seconds, and a little slower to run
#   UNIVERSAL=1 scripts/build-core.sh  Apple silicon and Intel
set -e
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=26.0
mkdir -p build/lib build/bin
if [ -n "$UNIVERSAL" ]; then
    for t in aarch64-apple-darwin x86_64-apple-darwin; do cargo build --release --target $t -p gba-ffi -p macgba-cli; done
    lipo -create target/aarch64-apple-darwin/release/libgba.a target/x86_64-apple-darwin/release/libgba.a -output build/lib/libgba.new
    lipo -create target/aarch64-apple-darwin/release/macgba-cli target/x86_64-apple-darwin/release/macgba-cli -output build/bin/macgba-cli
else
    PROFILE=${PROFILE:-release}
    cargo build --profile "$PROFILE" -p gba-ffi -p macgba-cli
    cp "target/$PROFILE/libgba.a" build/lib/libgba.new
    cp "target/$PROFILE/macgba-cli" build/bin/
fi
# SwiftPM doesn't notice when a library it links changes, so make it link again.
if cmp -s build/lib/libgba.new build/lib/libgba.a; then
    rm build/lib/libgba.new
else
    mv build/lib/libgba.new build/lib/libgba.a
    rm -f .build/out/Products/*/MacGba .build/out/Products/*/macgba-mcp
    rm -rf .build/out/Products/*/*.xctest
fi
