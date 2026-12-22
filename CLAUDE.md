# unmeta

rust cli. takes `libil2cpp.so` + an encrypted `global-metadata.dat`, gives back a clean one. it never cracks the
encryption, it runs the game's own loader in an arm64 emulator (unicorn) and copies out the result.

```
cargo build --release      # needs cmake, first build ~1 min
cargo test --release       # needs clang + lld + python3, a few seconds
./target/release/unmeta libil2cpp.so global-metadata.dat out.dat -v
```

## how it flows

| file | job |
|---|---|
| `src/apk.rs` | get the two files out of an apk / xapk, even when the zip is broken on purpose |
| `src/elf.rs` | load the .so, apply relocs (normal, RELR, android packed), list funcs + constructors |
| `src/find.rs` | rank funcs that decrypt in a loop, and whoever calls them |
| `src/emu.rs` | scout every guess to see who asks for the metadata file, then run that one for real |
| `src/schema.rs` | what every metadata version looks like: sections, order, columns, index sizes |
| `src/layout.rs` | work out where each section is when the header lies, cross-check, write a clean header |
| `android/` | the phone app: two java files around the same cli. no gradle, `build.sh` does it all |
| `src/unlock.rs` | apps that aren't unity: try everything that could be a key on the smallest locked files, zip up what opens |
| `src/godot.rs` | godot's encrypted files and packs |
| `src/lib.rs` | glue: tries runs cheapest first, stitches decrypted pieces together, decides if it's good enough |

good to know:
- it's for every apk, not just unity. `apk::look` says what any app is made with and which files are encrypted.
  unlocking works for unity, cocos (xxtea) and godot so far, other kinds get added one at a time
- when the good guesses fail it tries every function (3 min limit for the whole search), and it takes a clean file from anywhere in the
  game's memory. so the cipher doesn't matter, as long as the game decrypts the whole file at once
- `tests/loaders/ciphers.c` has one of each common cipher. new cipher = new `#elif` in there
- `emu.rs` tries 4 runs per loader: file handed over early or through the fake file api, each without and then
  with memory watching. watching is ~4x slower so it goes last
- a `Piece` is decrypted bytes + where they go in the file. `soft` = its edges mean nothing. `guess` = matched by
  watching memory, never let it overwrite something more certain
- to add a version: add it to `KNOWN` + `build` in `schema.rs`, and to `tests/fake/clean.py`. the two spell the rows
  out separately on purpose, so a typo in one gets caught. don't generate one from the other
- 24.x are different layouts that all say 24 in the file, we try each one
- v38+ headers have row counts, and index sizes depend on them. with a shuffled header the search works those out as it
  goes (`Sizes`, `decided_by`). v106 and v107 are the same layout, only the header or `-m` can tell them apart. v104-107 field defaults can end with a marker row
- keys come out of the app: its strings, strings its code makes (`Emu::strings`), then raw bytes. a file only counts as
  unlocked when a checksum fits or the whole thing reads right
- `tests/fake/app.py` makes the apps that aren't unity. `tests/fake/godot` is my own empty project exported by real godot,
  the `want` ones are what godot exports without encryption
- `tests/fake/apk.py` packs a fake loader + encrypted metadata into an apk. new zip trick = new kind in there
- `tests/samples.sh` grabs real files (v24.4, v31, v106, v108) from cpp2il. trust those over any spec
- other projects are fine to read for layouts, never copy their code (il2cppinspectorredux is agpl)

github actions:
- `test.yml` every push, release + debug (debug panics on number overflows, release hides them)
- `fuzz.yml` every night, runs `tests/fuzz.py` with new seeds. anything bad is in the run's `bad` file
- `release.yml` on a `v*` tag, builds all 3 systems, tries each on a fake apk, makes a *draft* release. only the owner
  publishes. mac minutes cost ~10x while the repo is private, so don't build mac anywhere else

## rules

1. **never write a file that might be wrong.** failed check, tie, or search cut short = save nothing and say why.
   this matters more than supporting another game
2. **no per-game code.** no game names, keys or offsets in `src/`. fix the general case
3. **the game never touches the real machine.** imports get faked, syscalls stop the run, the metadata is the only
   file that exists in there. never pass anything through to the real os
4. **input is hostile.** bounds-check everything from the .so and the .dat. a broken file gives an error, not a
   panic, a hang or a huge alloc
5. **every new trick gets a test first.** add a tiny loader in `tests/loaders/`, watch it fail, then fix it.
   compare exact bytes, "found something" isn't a pass
6. **no real game files in the repo**, not even small ones. `tests/fake/clean.py` makes a fake clean file
7. don't loosen a check in `layout.rs` to make a file pass. find out why it fails first
8. don't claim support for something in the readme til it's been run on it

## style

- short code, few deps, no abstractions for later
- comments say why, in plain lowercase. same for errors and the readme

## commits

- one thing per commit, never bulk commit everything at the end
- name them `{related thing}: {what's added}`, like `elf: RELR + android packed relocs`
- tests pass before you push
- push straight to main. if something needs its own branch, name it after the work, like `metadata-v39`. never `claude/...`

## next up

done: phase 1 (catch more loaders), 2 (more versions), 3 (apks), 4 (ci, fuzzing, release builds).

5. **first public beta.** test real protected games, turn each failure into a fake loader, then tag it
6. **more encryption.** common ciphers are done. next: loaders that decrypt only when needed, loaders in another .so,
   checks for emulators, then apps that aren't unity (encrypted scripts first, packed java code after)
7. **wrapped metadata (the big one).** the file sits in an outer encrypted container that gets unpacked before il2cpp
   sees it. let the game unpack it, same idea as always
8. **link metadata to code.** find the registration structs, export script.json / il2cpp.h / dump.cs
9. **gui.** drop an apk in, watch it unlock, save
10. **deobfuscate code.** run the game's string decryptors, recover names (with a confidence), undo flattening
11. **decomp.** feed ghidra/ida the cleaned-up output. don't write a decompiler

small leftovers: v110, and real files for the versions the readme calls "made-up only"
