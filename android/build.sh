#!/bin/bash
# makes unmeta.apk. no gradle, it's only a few java files. usage: build.sh out.apk [version name] [version code]. no name = the one in Cargo.toml + "-dev"
# needs ANDROID_NDK_HOME, BUILD_TOOLS (folder with aapt2, d8..), ANDROID_JAR and java 17+
# signs with KEYSTORE + KEYSTORE_PASS. without them it makes a throwaway test key
set -e
here="$(cd "$(dirname "$0")" && pwd)"; out="$(realpath -m "$1")"; name="$2"; code="${3:-1}"
[ -n "$name" ] || name="$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/../Cargo.toml" | head -1)-dev"
engine=$("$here/engine.sh"); chip=arm64-v8a; [ "${ANDROID_ARCH:-aarch64}" = aarch64 ] || chip="$ANDROID_ARCH"; cd "$here/.."; engine="$(realpath "$engine")"; cd "$here"
w=$(mktemp -d); trap 'rm -rf "$w"' EXIT
mkdir -p "$w/java" "$w/apk/lib/$chip"
"$BUILD_TOOLS/aapt2" compile --dir res -o "$w/res.zip"
"$BUILD_TOOLS/aapt2" link -I "$ANDROID_JAR" --manifest AndroidManifest.xml -A assets --java "$w/gen" --version-name "$name" --version-code "$code" -o "$w/app.apk" "$w/res.zip"
javac -nowarn --release 17 -cp "$ANDROID_JAR" -d "$w/java" $(find src "$w/gen" -name '*.java')
"$BUILD_TOOLS/d8" --release --min-api 26 --lib "$ANDROID_JAR" --output "$w/apk" $(find "$w/java" -name '*.class')
cp "$engine" "$w/apk/lib/$chip/libunmeta.so"
cp "$here/../LICENSE" "$w/apk/LICENSE"; cp ~/.cargo/registry/src/*/unicorn-engine-sys-*/COPYING "$w/apk/LICENSE-GPL2"
(cd "$w/apk" && zip -qr "$w/app.apk" .)
"$BUILD_TOOLS/zipalign" -f -P 16 4 "$w/app.apk" "$w/aligned.apk"
if [ -z "$KEYSTORE" ]; then
    KEYSTORE="${TEST_KEY:-$HOME/.android/debug.keystore}"; KEYSTORE_PASS=android; mkdir -p "$(dirname "$KEYSTORE")"
    [ -f "$KEYSTORE" ] || keytool -genkeypair -keystore "$KEYSTORE" -storepass android -keypass android -alias key -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=unmeta test" 2>/dev/null
fi
export KEYSTORE_PASS
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass env:KEYSTORE_PASS --out "$out" "$w/aligned.apk"
rm -f "$out.idsig"; ls -lh "$out"
