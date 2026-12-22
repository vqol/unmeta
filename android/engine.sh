#!/bin/bash
# builds the normal unmeta cli for phones. needs ANDROID_NDK_HOME, prints where the program is
set -e
cd "$(dirname "$0")/.."
bin=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin); t=aarch64_linux_android
export CC_$t="$bin/aarch64-linux-android26-clang" CXX_$t="$bin/aarch64-linux-android26-clang++" AR_$t="$bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$bin/aarch64-linux-android26-clang"
export CMAKE_TOOLCHAIN_FILE_$t="$PWD/android/toolchain.cmake"
export BINDGEN_EXTRA_CLANG_ARGS_$t="--sysroot=$bin/../sysroot --target=aarch64-linux-android26"
export CARGO_PROFILE_RELEASE_STRIP=symbols
# unicorn asks for libpthread, android has that inside libc. so give it an empty one
fake=$(mktemp -d); trap 'rm -rf "$fake"' EXIT
"$bin/llvm-ar" rc "$fake/libpthread.a"
# and rust leaves out clang's own helpers, the emulator needs one
helpers=$("$bin/clang" --target=aarch64-linux-android26 -print-libgcc-file-name)
# newer phones use 16 KB pages
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-L $fake -C link-arg=$helpers -C link-arg=-Wl,-z,max-page-size=16384"
cargo build --release --locked --target aarch64-linux-android >&2
echo "${CARGO_TARGET_DIR:-target}/aarch64-linux-android/release/unmeta"
