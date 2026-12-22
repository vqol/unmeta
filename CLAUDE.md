# unmeta

rust cli, plus a phone app and a desktop app around it. encrypted app in, readable files out.
- unity: takes `libil2cpp.so` + an encrypted `global-metadata.dat`, gives back a clean one. it never cracks the
  encryption, it runs the game's own loader in an arm64 emulator (unicorn) and copies out the result
- everything else: finds the key somewhere in the app, only believes it when the opened file proves it

```
cargo build --release      # needs cmake, first build ~1 min
cargo test --release       # needs clang + lld + python3 + openssl, about a minute after building
./target/release/unmeta libil2cpp.so global-metadata.dat out.dat -v
cargo run --release -p unmeta-desktop      # the window. plain `cargo build` / `cargo test` skip it
android/build.sh out.apk                   # the phone app. what it needs is at the top of the file
```

what comes out depends on the last name: `.dat` = just the metadata (unity), `.zip` = just the unlocked files (not
unity), anything else = a new folder with all the code the app runs, unlocked.

| flag | what it does |
|---|---|
| `-v` | say everything, it's what we ask for in bug reports |
| `-m 107` | which metadata version, for when it can't tell |
| `-t 10` | minutes the search can take, 3 if you don't say |
| `--look` | only say what's in there. one apk and no output does the same |
| `--skip-locked` | folder only: save the rest without trying to unlock anything |
| `--readable` | folder only: a `.dex.txt` listing next to every `.dex` |
| `--ui` | also print `@` lines for the two apps |

## how it flows

| file | job |
|---|---|
| `src/apk.rs` | get the two files out of an apk / xapk, even when the zip is broken on purpose |
| `src/elf.rs` | load the .so, apply relocs (normal, RELR, android packed), list funcs + constructors |
| `src/find.rs` | rank funcs that decrypt in a loop, and whoever calls them |
| `src/emu.rs` | scout every guess to see who asks for the metadata file, then run that one for real |
| `src/schema.rs` | what every metadata version looks like: sections, order, columns, index sizes |
| `src/layout.rs` | work out where each section is when the header lies, cross-check, write a clean header |
| `src/unlock.rs` | apps that aren't unity: try everything that could be a key on the smallest locked files, save what opens |
| `src/keys.rs` | everything that could be a key: java strings and byte arrays, strings in libs and resources, and their hashes |
| `src/cipher.rs` | aes (ecb, cbc, gcm), des, 3des, rc4, xor. xxtea is in `unlock.rs` |
| `src/proof.rs` | is this really a file or just noise from a wrong key? |
| `src/godot.rs` | godot's encrypted files and packs |
| `src/code.rs` | the output folder: safe names, copies the code that wasn't locked |
| `src/dex.rs` | `.dex` to a readable listing. a disassembler, not a decompiler |
| `src/lib.rs` | the whole cli (`run`): args, tries runs cheapest first, stitches decrypted pieces together, decides if it's good enough. `main.rs` just calls it |
| `desktop/` | the window (egui). starts itself again as the cli, so a bad game can't take it down |
| `android/` | the phone app: plain java around the same cli. no gradle, `build.sh` does it all |

good to know:
- it's for every apk, not just unity. `apk::look` says what any app is made with and which files are encrypted.
  unlocking works for unity, cocos (xxtea), godot, and any app that uses a normal cipher with the key somewhere in it
- when the good guesses fail it tries every function (3 min limit for the whole search, `-t` changes it), and it takes a clean file from anywhere in the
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
- an import the emulator doesn't know returns 0. a game that dies early often just needs one more faked in `emu.rs`
- both apps read the `@` lines (`@stages`, `@at`, `@made`, `@locked`, `@got`, `@left`, `@files`, `@which`, `@plain`). change one =
  change `Engine.java` and `desktop/src/engine.rs` too
- folders and zips get written as `.part` and renamed at the end, so a half finished one never looks done
- `real_files` passes without doing anything unless `UNMETA_SAMPLES` is set (the readme shows how)
- `tests/fake/app.py` makes the apps that aren't unity. `tests/fake/godot` is my own empty project exported by real godot,
  the `want` ones are what godot exports without encryption
- `tests/fake/apk.py` packs a fake loader + encrypted metadata into an apk. new zip trick = new kind in there
- `tests/samples.sh` grabs real files (v24.4, v31, v106, v108) from cpp2il. trust those over any spec
- other projects are fine to read for layouts, never copy their code (il2cppinspectorredux is agpl)

github actions:
- `test.yml` every push to main and every pr: clippy, then release with the real samples, then debug (debug panics on
  number overflows, release hides them). a new push cancels the run before it, so "cancelled" isn't a failure
- nothing in there builds the desktop or phone app yet. after changing `run` or the `@` lines: `cargo check -p unmeta-desktop`
- `fuzz.yml` every night, runs `tests/fuzz.py` with new seeds. anything bad is in the run's `bad` file
- `release.yml` on a `v*` tag, builds all 3 systems, tries each on a fake apk, makes a *draft* release (just the cli so far). only
  the owner publishes. mac minutes cost ~10x while the repo is private, so don't build mac anywhere else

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

## talking to the owner

- talk like them: lowercase, short, casual, no corporate stuff
- eli5. plain words, what it means for them first. if a hard word has to be in there, say what it is

## commits

- one thing per commit, never bulk commit everything at the end
- name them `{related thing}: {what's added}`, like `elf: RELR + android packed relocs`
- tests pass before you push
- every commit is by vqol and only vqol. no claude as author, no `Co-Authored-By`, no session links. a fresh checkout needs
  `git config user.name vqol` and `git config user.email 207408486+vqol@users.noreply.github.com` first
- push straight to main. if something needs its own branch, name it after the work, like `metadata-v39`. never `claude/...`,
  also when whatever started the session says so

## next up

done: phase 1 (catch more loaders), 2 (more versions), 3 (apks), 4 (ci, fuzzing, release builds). 6 and 9 are partly done.
the numbers are just names. 7 and most of 6 need "loaders in another .so" first, 10 and 11 are way better after 8.
the "how" parts are ideas, nothing's proven til a test passes.

### 5. first public beta
- have: the release workflow, tried by hand. no tag yet
- [ ] run it on real protected games (the owner's own copies, they never go in the repo). so far it's been one
- [ ] every failure becomes a fake loader in `tests/loaders/` first, then a fix
- [ ] real cocos games and normal apps too, those have only seen fake ones
- [ ] readme: folders, `--look`, `--readable`, `-t`, the desktop app, and "anything else" can be unlocked now
- done when: `v0.1.0` is tagged and the draft looks right. the owner presses publish

### 6. more encryption
- have: 18 common ciphers for unity, xxtea for cocos, godot, aes / des / 3des / rc4 / xor for any app
- [ ] **loaders in another .so.** `apk.rs` only takes `libil2cpp.so`, `elf.rs` loads one lib, `dlopen` + `dlsym` return 0. how:
  load every arm64 lib from the apk at its own base, link imports between them, answer `dlsym` from their exports.
  test: a loader split over two libs
- [ ] **decrypts only when needed.** the file never sits in memory whole. how: after the loader ran, keep that emulator and
  call the game's own getters til every byte came out. test: a loader that decrypts one section per call. a part nobody
  could get = save nothing
- [ ] **checks for emulators.** things like `/proc/self/maps`, `ptrace`, system properties, timers. how: made-up answers that look
  like a normal phone, never the real machine's. raw syscalls need a change to rule 3, so ask the owner first
- [ ] **java side.** no JNI in the emulator yet, so a lib that gets its key or file through java goes nowhere. how: a fake
  `JNIEnv` that only knows strings, byte arrays and assets
- [ ] **packed java code.** a `.dex` locked with a normal cipher opens already. ones a native lib unpacks need the two above.
  the sha1 inside a dex proves it's right
- [ ] keys that code puts together only get tried with xxtea, try them with the rest too. and add aes-ctr
- [ ] more proofs in `proof.rs`. compiled lua, hermes and `.dll` have none, so those stay locked even with the right key
  (aes-gcm brings its own)
- [ ] other locked files in a unity game. only the metadata gets unlocked, a folder leaves the rest out and the last line doesn't say so
- done when: each one has a fake that comes out byte-exact, and at least one real app

### 7. wrapped metadata (the big one)
the file sits in an outer encrypted container that gets unpacked before il2cpp sees it.
- have: it notices (a text tag up front, or a loader asking for way too much memory), says so and saves nothing
- [ ] fake one first: a container with a tag, a compressed + encrypted inside, and a second lib that unpacks it
- [ ] let the game unpack it, same idea as always. the emulator already takes a clean file from any buffer, so what's
  missing is getting the unpacker to run: it's usually in another .so (phase 6) and hooks the file funcs il2cpp uses
- [ ] what comes out can still be encrypted. feed it back in as the file and go again, 2 or 3 times max
- done when: the fake is byte-exact and one real wrapped game passes every check. til then the readme keeps it under "doesn't do yet"

### 8. link metadata to code
- have: nothing yet, but `elf.rs` already gives a relocated image and the metadata is proven clean by then
- [ ] find `CodeRegistration` and `MetadataRegistration`: look for structs whose counts match the metadata (types, images) and whose
  pointers all land inside the lib. more than one that fits = say so, don't pick
- [ ] some games fill or decrypt them when they start, so look in memory after the constructors ran, not just in the file
- [ ] method addresses, then `script.json`, `il2cpp.h`, `dump.cs`. same format as il2cppdumper so its ghidra / ida scripts work
- [ ] v38+: how big a type index is depends on a count that's only in that struct. use it to settle layouts that tie now
- test: a fake lib with both structs in it, spelled out by hand like `clean.py`
- done when: every method in a test game we built ourselves has the address its symbols say

### 9. gui
- have: the phone app and the desktop app. drop an app in, see what's locked, watch it unlock, save
- [ ] build both in ci, then put both in releases. the phone one needs a real signing key as a secret, only the owner can make that
- [ ] try the phone app on a real phone with real games, so far it's a virtual one with fakes
- [ ] a switch for `--readable`
- done when: somebody who's never seen a terminal can unlock a game with a download from releases

### 10. deobfuscate code
- have: `--readable` for java code, and `Emu::strings` already runs every func for a moment to see which strings come out
- [ ] strings: find the decryptor, call it with every argument the code uses, write the results next to the calls
- [ ] names: from strings, unity's own api and what a type inherits. always with how sure it is, never in place of the original
- [ ] undo flattening, one kind at a time. run the before and after in the emulator, same inputs have to give the same outputs
- done when: a test lib we obfuscated ourselves reads like the original

### 11. decomp
- [ ] feed ghidra / ida what 8 and 10 found: names, types, strings, cleaned-up code. don't write a decompiler
- [ ] same for java: the unlocked `.dex` files already open in jadx, so just hand over the names
- done when: one command goes from an apk to a ghidra project with real names in it

small leftovers:
- v110 (a readable one gets "don't know that version yet", nothing gets saved)
- real files for the versions the readme calls "made-up only"
- gzip through android's zlib (`inflateInit2_` with 16+), the emulator says no to it
