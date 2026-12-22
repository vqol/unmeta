#!/bin/bash
# did the installer really get everything? the installed unmeta has to make source code with the java, jadx and ghidra from it
# usage: installed.sh folder     with game.so, game.dat (tests/fake/game.py) and app.apk in it. install.yml does this
set -e
cd "$1"
me="$HOME/.local/bin/unmeta"; [ -n "$LOCALAPPDATA" ] && me="$(cygpath "$LOCALAPPDATA")/unmeta/bin/unmeta.exe"
# only what the installer got. JAVA_HOME can still be there, ours goes first
unset JADX GHIDRA_INSTALL_DIR
out=$(mktemp -d)
"$me" app.apk "$out/app" --source -v
cat "$out/app/source/java/a/Hello.java"
grep -q 'return "hello " + ' "$out/app/source/java/a/Hello.java"
"$me" game.so game.dat "$out/game" --source -v
cat "$out/game/source/csharp/Assembly-CSharp/Fake/Space/Enemy.cs"
grep -q 'owner.TakeDamage(' "$out/game/source/csharp/Assembly-CSharp/Fake/Space/Enemy.cs"
