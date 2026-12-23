#!/bin/bash
# tries the parts of the phone app that don't need a phone. only needs java 17+
set -e
cd "$(dirname "$0")"
w=$(mktemp -d); trap 'rm -rf "$w"' EXIT
s=src/io/github/vqol/unmeta
javac -nowarn --release 17 -d "$w" $s/Model.java $s/Glb.java $s/Draw.java $(find test -name '*.java')
# as much memory as a small phone gives an app
java -Xmx256m -Djava.awt.headless=true -cp "$w" io.github.vqol.unmeta.ModelTest "$@"
