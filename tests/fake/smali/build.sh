#!/bin/sh
# makes app.dex out of All.java with google's own d8. only needed after changing All.java, then look at what changed in want/.
# needs java, D8 and ANDROID_JAR (the sdk's build-tools and platforms have them)
set -e
cd "$(dirname "$0")"; w=$(mktemp -d); trap 'rm -rf "$w"' EXIT
javac -g -parameters -d "$w" All.java
# keeps lambdas and + the way java made them, those are the rare parts
"$D8" --min-api 26 --no-desugaring --lib "$ANDROID_JAR" --output "$w" "$w"/a/b/*.class
mv "$w/classes.dex" app.dex
