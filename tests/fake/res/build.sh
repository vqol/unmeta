#!/bin/sh
# packs app/ into app.apk with google's own tool. only needed after changing something in app/.
# needs AAPT2 and ANDROID_JAR (the sdk's build-tools and platforms have them). short = what the play store does to it: short paths
# and other ways to store the same table
set -e
cd "$(dirname "$0")"; w=$(mktemp -d); trap 'rm -rf "$w"' EXIT
"$AAPT2" compile --dir app/res -o "$w/res.zip"
"$AAPT2" link -I "$ANDROID_JAR" --manifest app/AndroidManifest.xml -o app.apk "$w/res.zip"
"$AAPT2" optimize --shorten-resource-paths --enable-sparse-encoding --enable-compact-entries -o short.apk app.apk
