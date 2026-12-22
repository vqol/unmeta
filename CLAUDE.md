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
./install.sh                               # builds + installs the window and the command, mac and linux
android/build.sh out.apk                   # the phone app. what it needs is at the top of the file
```

what comes out depends on the last name: `.dat` = just the metadata (unity), `.zip` = just the unlocked files (not
unity), anything else = a new folder with all the code the app runs, unlocked.

already have the two files and the loader needs another lib? add those `.so` files after the metadata.

| flag | what it does |
|---|---|
| `-v` | say everything, it's what we ask for in bug reports |
| `-m 107` | which metadata version, for when it can't tell |
| `-t 10` | minutes the search can take, 3 if you don't say |
| `--look` | only say what's in there. one apk and no output does the same |
| `--skip-locked` | folder only: save the rest without trying to unlock anything |
| `--readable` | folder only: a `.dex.txt` listing next to every `.dex`. unity also gets `script.json` + `dump.cs`, which code is whose |
| `--ui` | also print `@` lines for the two apps |

## how it flows

| file | job |
|---|---|
| `src/apk.rs` | get the two files out of an apk / xapk, even when the zip is broken on purpose |
| `src/elf.rs` | load the .so, apply relocs (normal, RELR, android packed), list funcs + constructors |
| `src/find.rs` | rank funcs that decrypt in a loop, and whoever calls them |
| `src/emu.rs` | scout every guess to see who asks for the metadata file, then run that one for real |
| `src/phone.rs` | the made-up phone: answers for what a loader asks android and libc (properties, clocks, printf..) |
| `src/schema.rs` | what every metadata version looks like: sections, order, columns, index sizes |
| `src/layout.rs` | work out where each section is when the header lies, cross-check, write a clean header |
| `src/link.rs` | which name belongs to which code: finds il2cpp's own tables in the lib, writes `script.json` and `dump.cs` |
| `src/unlock.rs` | apps that aren't unity: try everything that could be a key on the smallest locked files, save what opens |
| `src/keys.rs` | everything that could be a key: java strings and byte arrays, strings in libs and resources, and their hashes |
| `src/cipher.rs` | aes (ecb, cbc, ctr, gcm), des, 3des, rc4, xor. xxtea is in `unlock.rs` |
| `src/proof.rs` | is this really a file or just noise from a wrong key? |
| `src/godot.rs` | godot's encrypted files and packs |
| `src/code.rs` | the output folder: safe names, copies the code that wasn't locked |
| `src/dex.rs` | `.dex` to a readable listing. a disassembler, not a decompiler |
| `src/lib.rs` | the whole cli (`run`): args, tries runs cheapest first, stitches decrypted pieces together, decides if it's good enough. `main.rs` just calls it |
| `assets/tiles.py` | draws the moving tiles at the top of the readme |
| `desktop/` | the window (egui). starts itself again as the cli, so a bad game can't take it down. `viewer.rs` is the file viewer |
| `install.sh` | the installer. has to run on bash 3.2, macs still come with that. the logo in it is `assets/logo.svg` as characters |
| `android/` | the phone app: plain java around the same cli. no gradle, `build.sh` does it all. `Viewer.java` is the file viewer |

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
- an import the emulator doesn't know returns 0. a game that dies early often just needs one more faked in `emu.rs`, or in `phone.rs` when it's asking about the phone
- the game's lib runs alone first. only when that fails do its other libs get loaded next to it, `Elf::link` puts them all in one image
- wrapped metadata: if a buffer the game made isn't the file but came out of it, the next run treats that as the file (`Emu::run`'s `inner`)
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
- `test.yml` also has an `apps` job: the desktop app's tests, and the phone app still builds. nobody opens either one in there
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
- every message ends with the phases: how many are done, and how far the one being worked on is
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

done: phase 1 (catch more loaders), 2 (more versions), 3 (apks), 4 (ci, fuzzing, release builds). 6 to 9 are partly done.
the numbers are just names. 10 and 11 are way better after 8.
the "how" parts are ideas, nothing's proven til a test passes.

### 5. first public beta
- have: the release workflow, tried by hand. no tag yet
- [ ] run it on real protected games (the owner's own copies, they never go in the repo). so far it's been one
- [ ] every failure becomes a fake loader in `tests/loaders/` first, then a fix
- [ ] real cocos games and normal apps too, those have only seen fake ones
- done when: `v0.1.0` is tagged and the draft looks right. the owner presses publish

### 6. more encryption
- have: 18 common ciphers for unity, xxtea for cocos, godot, aes / des / 3des / rc4 / xor for any app. loaders split over several libs,
  other locked files in a unity game, proofs for `.dll`, compiled lua and hermes. all on fakes
- [ ] **decrypts only when needed.** the file never sits in memory whole. how: after the loader ran, keep that emulator and
  call the game's own getters til every byte came out. test: a loader that decrypts one section per call. a part nobody
  could get = save nothing
- [ ] **checks for emulators.** things like `/proc/self/maps` and `ptrace`. how: made-up answers that look
  like a normal phone, never the real machine's. properties and clocks are done. raw syscalls need a change to rule 3, so ask the owner first
- [ ] **java side.** no JNI in the emulator yet, so a lib that gets its key or file through java goes nowhere. how: a fake
  `JNIEnv` that only knows strings, byte arrays and assets
- [ ] **packed java code.** a `.dex` locked with a normal cipher opens already. ones a native lib unpacks need the two above.
  the sha1 inside a dex proves it's right
- done when: each one has a fake that comes out byte-exact, and at least one real app

### 7. wrapped metadata (the big one)
the file sits in an outer encrypted container that gets unpacked before il2cpp sees it.
- have: works on fakes. the game or a second lib that hooks its file funcs unpacks it, and what comes out can have its own encryption
- [x] a container in a container, up to 4 deep. one run leaves all of the layers in memory, so it's only about trying the right buffer
- [ ] one real wrapped game
- done when: that one passes every check. til then the readme keeps it under "doesn't do yet"

### 8. link metadata to code
- have: every method's address, in `script.json` (same format as il2cppdumper) and `dump.cs`. a table only counts when the dll's name, the
  count and every pointer fit. also looks after the constructors ran, for games that fill them in late. all on a fake lib
- [ ] one real game, or one we built ourselves with symbols to compare to. **nothing real has been through this yet**
- [ ] `il2cpp.h`, and signatures + strings in `script.json`. those are empty now
- [ ] v38+: how big a type index is depends on a count that's only in that struct. use it to settle layouts that tie now
- done when: every method in a test game we built ourselves has the address its symbols say

### 9. gui
- have: the phone app and the desktop app. drop an app in, see what's locked, watch it unlock, look through the files, save. ci builds both
- [ ] put both in releases. the phone one needs a real signing key as a secret, only the owner can make that
- [ ] try the phone app on a real phone with real games, so far it's a virtual one with fakes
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
