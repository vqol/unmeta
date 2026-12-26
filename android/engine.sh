#!/bin/bash
# builds the normal unmeta cli for phones. needs ANDROID_NDK_HOME, prints where the program is
# ANDROID_ARCH=x86_64 is for virtual phones, real ones are all arm64
set -e
cd "$(dirname "$0")/.."
bin=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin); arch="${ANDROID_ARCH:-aarch64}"; t=${arch}_linux_android; T=$(echo $t | tr a-z A-Z)
export ANDROID_CHIP=$([ $arch = aarch64 ] && echo arm64-v8a || echo $arch)
export CC_$t="$bin/$arch-linux-android26-clang" CXX_$t="$bin/$arch-linux-android26-clang++" AR_$t="$bin/llvm-ar"
export "CARGO_TARGET_${T}_LINKER=$bin/$arch-linux-android26-clang"
export CMAKE_TOOLCHAIN_FILE_$t="$PWD/android/toolchain.cmake"
export BINDGEN_EXTRA_CLANG_ARGS_$t="--sysroot=$bin/../sysroot --target=$arch-linux-android26"
export CARGO_PROFILE_RELEASE_STRIP=symbols
# unicorn asks for libpthread, android has that inside libc. so give it an empty one
fake=$(mktemp -d); trap 'rm -rf "$fake"' EXIT
"$bin/llvm-ar" rc "$fake/libpthread.a"
# and rust leaves out clang's own helpers, the emulator needs one
helpers=$("$bin/clang" --target=$arch-linux-android26 -print-libgcc-file-name)
# newer phones use 16 KB pages
export "CARGO_TARGET_${T}_RUSTFLAGS=-L $fake -C link-arg=$helpers -C link-arg=-Wl,-z,max-page-size=16384"
cargo build --release --locked --target $arch-linux-android >&2
echo "${CARGO_TARGET_DIR:-target}/$arch-linux-android/release/unmeta"
