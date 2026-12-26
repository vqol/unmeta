#!/bin/sh
# makes classes.dex, and hidden.dex out of Hide.java and Uses.java. only needed after changing something in here. needs javac, D8 and ANDROID_JAR (the sdk's build-tools and platforms have those)
set -e
cd "$(dirname "$0")"; w=$(mktemp -d); trap 'rm -rf "$w"' EXIT
javac --release 8 -cp "$ANDROID_JAR" -d "$w" Keys.java Main.java Vault.java Shell.java 2> /dev/null
"$D8" --release --min-api 24 --lib "$ANDROID_JAR" --output "$w" "$w"/com/fake/my_app/*.class
cp "$w/classes.dex" classes.dex
rm -r "$w"/com "$w/classes.dex"
javac --release 8 -cp "$ANDROID_JAR" -d "$w" Hide.java Uses.java 2> /dev/null
"$D8" --release --min-api 24 --lib "$ANDROID_JAR" --output "$w" "$w"/com/fake/my_app/*.class
cp "$w/classes.dex" hidden.dex
