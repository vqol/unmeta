#!/bin/sh
# grabs clean metadata from cpp2il's test builds (empty unity projects). usage: samples.sh outdir
# pinned so a change over there can't break us
set -e
sha=aa09dc95ed7f4857b4e59b25835480bb63081cf6
out=$1; mkdir -p "$out"; tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export GIT_LFS_SKIP_SMUDGE=1
git -C "$tmp" init -q
git -C "$tmp" remote add origin https://github.com/SamboyCoding/Cpp2IL
git -C "$tmp" sparse-checkout set --no-cone '/TestFiles/**/global-metadata.dat'
git -C "$tmp" fetch -q --depth 1 --filter=blob:none origin $sha
git -C "$tmp" checkout -q FETCH_HEAD
for d in "$tmp"/TestFiles/*/; do
  find "$d" -name global-metadata.dat -exec cp {} "$out/$(basename "$d").dat" \;
done
ls -l "$out"
