<p align="center"><img src="assets/logo.svg" width="360" alt="unmeta"></p>

# unmeta

encrypted app in, readable files out. no per-game scripts.

| made with | what it unlocks |
|---|---|
| **unity** (il2cpp) | `global-metadata.dat`, whatever the encryption |
| **cocos** | encrypted scripts and assets (`.jsc`, `.luac`, ...) |
| **godot** 3 and 4 | encrypted scripts, `.pck` files, and phone builds with scrambled file names |
| anything else | files locked with a normal cipher (aes, des, 3des, rc4, xor) when the key is somewhere in the app |

most unity games on android/quest encrypt `global-metadata.dat` so Il2CppDumper chokes on it. every tool
wants you to hand-write a decryptor per game. unmeta doesn't crack anything, it just lets the game decrypt
its own metadata in an emulator and copies the result out.

grab a build for linux, windows or mac (apple silicon) from [releases](https://github.com/vqol/unmeta/releases), or
build it yourself. macs block apps that aren't signed, so there run `xattr -d com.apple.quarantine unmeta` once.

```
cargo build --release          # needs cmake, first build ~1 min
./target/release/unmeta game.apk out.dat [-v] [-m version]

# not unity? you get a zip with every file it could unlock
./target/release/unmeta game.apk out.zip

# a folder with all the code the app runs, unlocked. add --readable to also get it as text
./target/release/unmeta game.apk folder

# just look: what it's made with, and which files in it are encrypted
./target/release/unmeta any.apk

# a split game, any order
./target/release/unmeta base.apk split_config.arm64_v8a.apk out.dat

# or if you already have the two files
./target/release/unmeta libil2cpp.so global-metadata.dat out.dat
```

`-v` shows what it's doing. `-t 10` lets it search for 10 minutes, it's 3 if you don't say. `-m` is only for when it asks: v106 and v107 are the same besides the number, so if the
header doesn't say which, you have to.

## how it does unity

1. **find.rs** ranks funcs that decrypt in a loop (xor or hardware aes), plus whoever calls them
2. **emu.rs** runs them in an arm64 emulator (unicorn) til one asks for a metadata file, hands it the real
   one, and lets the game decrypt it. constructors run first like on a phone. imports are faked, syscalls kill
   the run, so the game never touches your machine
3. **layout.rs** figures out where each section actually sits (the header's offsets are usually faked) and
   writes a clean one
4. every section gets cross-checked against the others. if anything fails, two layouts fit equally
   well, or there are too many to check, it saves nothing instead of handing you a file that looks fine but lies

## how it does the rest

an app that can read its own files has the key in it somewhere. so unmeta tries every string in there, every string its
code puts together (in the same emulator), then every run of bytes that could be one. a file only counts when its
checksum fits or all of it reads right, everything else stays locked and it tells you how many.

## tested on

- **one real protected game** (unity 2022.3, metadata v31) → byte-exact
- a **made-up protection** built to share nothing with that game, across 3 compiler settings → byte-exact
- **16 more made-up loaders** → byte-exact. files read with open/read/mmap/stdio/AAsset, packed
  relocs, names hidden by constructors, hardware aes, rc4, decrypting into new buffers, and more
- **18 common ciphers** → byte-exact. aes, zlib + xor, on another thread, add/sub, bit flips, lookup tables, xtea, xxtea, chacha20, chained bytes, reversed,
  shuffled pages, packed + xor, two on top of each other. when the smart guesses fail it tries every function

- **real godot exports** (3.6, 4.4, 4.8, desktop packs and android apks of an empty project) → byte-exact
- **made-up normal apps**, 5 ciphers and a bunch of places to hide the key → byte-exact. no real one yet
- **`--readable` on unity** (`script.json`, `dump.cs`) → every address right, on a made-up game. no real one yet
- **made-up cocos apps**, js and lua, 7 ways to hide the key → byte-exact. not tried on a real one yet

## apks

normal apks, split ones (`.xapk`, `.apks`), and apks with zip headers broken on purpose so tools can't open them, like
saying every file has a password. all tested with fake apks that `cargo test` builds, not store ones yet.

## on your computer

```
curl -fsSL https://raw.githubusercontent.com/vqol/unmeta/main/install.sh | bash
```

mac and linux. it downloads the code to `~/.unmeta`, gets what's missing (asks first), builds it and installs it. you get an app with a window (drop an app in, unlock it, look through the files, save the folder) and an `unmeta` command for
the terminal. same command again to update. only tried on linux so far.

already have the code? `./install.sh` does the same with that. just want to try the window? `cargo run --release -p unmeta-desktop`

## on your phone

`android/build.sh` makes an app that lists what you've got installed. tap one, it unlocks it right there and you can look through the files. no root, no
internet permission. tried on a virtual phone with fake games so far.

## versions

| metadata | unity | normal header | shuffled header |
|---|---|---|---|
| v24.4, v31, v106, v108 | 2019.4, 2022.3, 6000.5, 6000.6 | ✅ real files | ✅ real files |
| v24.0, v24.1, v24.2, v27, v29, v35, v38, v39, v104, v105, v107 | | made-up files only | made-up files only |

real files = clean metadata from [cpp2il](https://github.com/SamboyCoding/Cpp2IL)'s empty unity projects, hidden by our
own loaders. "made-up only" should work, but nobody's tried it on a real one yet.

## test it yourself

```
cargo test --release      # needs clang + lld + python3

# same but with real unity files too
tests/samples.sh samples
UNMETA_SAMPLES=$PWD/samples cargo test --release
```

no game files needed, it makes its own clean metadata, hides it a bunch of ways, and wants the exact bytes back.

## doesn't do yet

- **wrapped assets.** some games ship `global-metadata.dat` inside an outer container and unwrap it at runtime before il2cpp sees it. unmeta can get through made-up ones, no real one yet. when it can't it tells
  you to grab the runtime-unpacked metadata (frida dump, or the app's data dir) instead of fighting the apk
- v23 and older, v110 and newer
- 32-bit games
- loaders that decrypt on demand. ones in a separate .so work on made-up games, no real one yet
- keys from the device, app signature, or a server

## what it's for

modding, research and security work on games you're allowed to look at. what's ok depends on where you live and the
game's terms, that part's on you. please don't put game files in issues, the `-v` log is enough.

## license

the code in this repo is mit. the emulator it's built on ([unicorn](https://github.com/unicorn-engine/unicorn)) is
gpl-2, so the downloads as a whole are gpl-2. every release comes with the full source of everything in it.
