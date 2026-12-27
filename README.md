<div align="center">

<img src="assets/tiles.svg" width="100%" alt="unmeta">

</div>

**unmeta opens android apps. any of them, not just games.** give it an apk and you get a folder with what's inside: the code, the manifest,
layouts, texts and styles as normal xml, and the files the app keeps encrypted, unlocked. it finds the key by itself.

| your app is | what you get |
|---|---|
| a normal app (java or kotlin) | its code as `.java`, all of its xml readable again, and its encrypted files when the key is somewhere in the app |
| react native, flutter, .net, anything with scripts in it | the same, plus its scripts, bundles and libraries |
| made with unity | the encrypted metadata, every class and method with where its code is, and `.cs` files |
| made with cocos or godot | its encrypted scripts and packs |

unity gets the most words further down because it's the weird one. everything else goes the short way.

## get it

mac and linux, in a terminal:

```
curl -fsSL https://raw.githubusercontent.com/vqol/unmeta/main/install.sh | bash
```

windows, in powershell:

```
irm https://raw.githubusercontent.com/vqol/unmeta/main/install.ps1 | iex
```

<p align="center"><img src="assets/install.gif" width="820" alt="the installer running in a terminal"></p>

<p align="center"><sub>a real install, sped up. yes, you can poke the logo while you wait.</sub></p>

it gets everything it needs by itself and uses what you already have, then you have the app and an `unmeta` command. that's a few GB, most of it java, jadx and
ghidra for `--source`. don't want those? put `-s -- --small` behind `bash`. your system asks for your password or a yes when a compiler
is missing, nothing else needs that. run the same line again to update, the app tells you when there's something new.

<details>
<summary><b>other ways to get it</b></summary>
<br>

- grab a build from [releases](https://github.com/vqol/unmeta/releases), for linux, windows, mac (apple silicon) or android. macs block apps apple doesn't know, so there run `xattr -dr com.apple.quarantine` and the folder's name once
- already have the code? `./install.sh` does the same with that. on windows: `powershell -ExecutionPolicy Bypass -File install.ps1`, with `-Small` to skip the big ones
- only the command: `cargo build --release`, needs cmake and pkg-config. it ends up in `target/release/unmeta`
- only the window: `cargo run --release -p unmeta-desktop`
- the code lives in `~/.unmeta` when you use the one line above, and what it got for itself in `~/.unmeta-tools`. on windows it's all in `%LOCALAPPDATA%\unmeta`

</details>

## what it looks like

<div align="center">

<img src="assets/app.png" width="880" alt="the desktop app, showing the source code of an app">

<sub>a made-up app. everything with a blue dot was encrypted a second ago.</sub>

</div>

| 🔍 look | 🔓 unlock | 📂 read |
|---|---|---|
| says what an app is made with and which files are locked | finds the way in by itself, and checks every file before it says it's done | folders, tabs, search, code colors, raw bytes, pictures, 3d models you can turn and sounds you can play. change a file right in there or in your own code editor. save it all when you're happy |

there's a **phone app** too. `android/build.sh` makes an app that lists what you've got installed. tap one, it unlocks it right there and you can look through the files. no root. so far it's been tried on a virtual phone, with fake apps and one real one.

> [!NOTE]
> **the phone app is limited.** it unlocks and shows files, but phones are slower, so stubborn apps can run out of time there. real source code (`--source`) is only in the desktop one. pictures, models and sounds are off til you turn them on in settings. big or tricky app? use the desktop one.

## one promise

> [!IMPORTANT]
> it never hands you a file that might be wrong. if a check fails, two answers fit equally well, or it ran out of time, that file
> doesn't get saved and it tells you why.

## in the terminal

```
# nothing behind it: a screen to pick an app, watch it unlock and look through the files
unmeta

# just look: what it's made with, and which files in it are encrypted
unmeta app.apk

# a folder with all the code the app runs, unlocked. add --readable to also get it as text
unmeta app.apk folder

# same, plus code you can really read: .java files, and .cs for unity
unmeta app.apk folder --source

# same, plus its pictures, 3d models, sounds and texts. the ones in every game (unity's buttons and logos, light maps) stay out
unmeta app.apk folder --assets

# everything in it as text you can change: code as smali, layouts, texts, the manifest. then back to an app, signed with your own key
unmeta app.apk folder --smali
unmeta build folder new.apk

# only the files it unlocked, in a zip
unmeta app.apk out.zip

# an app that comes in pieces, any order
unmeta base.apk split_config.arm64_v8a.apk folder

# straight off your phone: list what's on it, then open one
unmeta adb apps
unmeta adb com.some.app folder

# unity: just the metadata
unmeta game.apk out.dat

# unity, and you already have the two files
unmeta libil2cpp.so global-metadata.dat out.dat
```

`unmeta adb` gets apps from an android phone over a cable (turn on usb debugging) or wifi: `unmeta adb pair <address> <code>` the first
time, the phone shows both under wireless debugging. it's "From a phone" in the app. it only looks at what's installed and copies the
apks, nothing on the phone changes. needs google's adb, the installer gets it. tried with a pretend phone so far, not a real one.

`unmeta --update` says if there's a newer one. unlocking never goes online, and the apps only ask github for the newest version
number when they open (you can turn that off in settings).

`--source` uses two other programs, [jadx](https://github.com/skylot/jadx) for java and [ghidra](https://ghidra-sre.org) for unity's c#.
the installer gets both. got your own? put `jadx` in PATH and set `GHIDRA_INSTALL_DIR` to ghidra's folder. it turns
`*(int *)(param_1 + 0x10)` into `health`, drops the checks unity added, and puts the real class, method and field names in. comments and
variable names aren't in an app anymore, nobody can get those back. a method with bits of machine code left in it says so on top.

`-v` shows what it's doing. `-t 10` lets it search for 10 minutes, it's 3 if you don't say. `-m` is only for when it asks: v106 and v107 are the same besides the number, so if the
header doesn't say which, you have to.

normal apks, split ones (`.xapk`, `.apks`), and apks with zip headers broken on purpose so tools can't open them, like
saying every file has a password. all tested with fake apks that `cargo test` builds, not store ones yet.

## how it works

```mermaid
flowchart LR
    A[your apk] --> U[unpack the code, manifest,<br>layouts, texts and styles]
    U --> B{{anything still locked?}}
    B -->|no| F
    B -->|yes, unity| C[run the game's own unlock code<br>in a fake phone]
    B -->|yes, anything else| D[try everything in the app<br>that could be a key]
    C --> E{{does every<br>check fit?}}
    D --> E
    E -->|yes| F[normal files]
    E -->|no| G[that one isn't saved,<br>and it says why]
```

**unpacking comes first, for every app.** android squashes the manifest, every layout and all texts, colors and styles into its own binary formats.
unmeta turns those back into the xml people wrote, with the real names, also in apps where the store gave every file a two letter one. the
emulator is only for what's still locked after that. if it can't do it, you still get everything else.

**why unity is different:** most unity games on android and quest encrypt `global-metadata.dat`, so Il2CppDumper chokes on it, and every other tool wants a
hand-written decryptor per game. for those unmeta doesn't crack anything, it lets the game decrypt its own file and copies the result.

<details>
<summary><b>only for unity, step by step</b></summary>
<br>

1. **find.rs** ranks funcs that decrypt in a loop (xor or hardware aes), plus whoever calls them
2. **emu.rs** runs them in an arm64 emulator (unicorn) til one asks for a metadata file, hands it the real
   one, and lets the game decrypt it. constructors run first like on a phone. imports are faked, syscalls kill
   the run, so the game never touches your machine
3. **layout.rs** figures out where each section actually sits (the header's offsets are usually faked) and
   writes a clean one
4. every section gets cross-checked against the others. if anything fails, two layouts fit equally
   well, or there are too many to check, it saves nothing instead of handing you a file that looks fine but lies

</details>

<details>
<summary><b>everything else</b></summary>
<br>

an app that can read its own files has the key in it somewhere. so unmeta first lets the app's
own libs open it (in the same emulator as above), then runs the
bits of its java code that make keys, then it tries every string in there, every string its libraries put together (in the
same emulator), then every run of bytes that could be one. a file only counts when its
checksum fits or all of it reads right, everything else stays locked and it tells you how many.

</details>

## does it really work?

<details>
<summary><b>what it was tested on</b></summary>
<br>

- **unpacking**, on 8 real apps (f-droid, newpipe, antennapod, aegis, aurora store, breezy weather, fossify gallery, kde connect) → unpacked, packed
  again with google's own tool, and both have the same 540,000 lines of names and values in them. about 40 xml files of each compared too, also the same
- **one real protected game** (unity 2022.3, metadata v31) → byte-exact
- a **made-up protection** built to share nothing with that game, across 3 compiler settings → byte-exact
- **16 more made-up loaders** → byte-exact. files read with open/read/mmap/stdio/AAsset, packed
  relocs, names hidden by constructors, hardware aes, rc4, decrypting into new buffers, and more
- **a made-up app whose lib needs java**, 6 ways → byte-exact. java opens the file, java calls the loader, java hands over the key or gets asked for it. the
  key can be a text, a field, or get mixed together by the app's own java code first. no real one yet
- **made-up loaders that look around first** (is somebody debugging this, is this a real phone, where in memory am i) → byte-exact. they see a boring made-up phone
- **18 common ciphers** → byte-exact. aes, zlib + xor, on another thread, add/sub, bit flips, lookup tables, xtea, xxtea, chacha20, chained bytes, reversed,
  shuffled pages, packed + xor, two on top of each other. when the smart guesses fail it tries every function

- **real godot exports** (3.6, 4.4, 4.8, desktop packs and android apks of an empty project) → byte-exact
- **made-up normal apps**, 5 ciphers and a bunch of places to hide the key → byte-exact. also when the key only exists after the app's own java
  code made it, and that one's found in seconds after hiding it in f-droid and antennapod too. no real one yet
- **made-up shell apps**, where the real java code is hidden in a file and only a lib knows how to unpack it → byte-exact, 4 ways. also with f-droid's
  own code (8.7 MB) hidden like that. it lets the lib do it in the emulator, then checks the hash every `.dex` has inside. no real one yet
- **texts the java code only makes when it runs** (comes with `--readable`: scrambled ones too, they're next to the call after `# =`) → five open source
  apps that scramble theirs, with paranoid, lsparanoid and stringfog: 36,000 texts, 97% of those calls and up. four of them got compared to their own
  source: 74 to 96% of the different texts are in there word for word, what we saw of the rest is what the kotlin compiler adds. a call that can get two
  different texts, or a text a phone could say differently, gets nothing. 40 small made-up apps check that
- **`--readable` on unity** (`script.json`, `dump.cs`) → every address right, on a made-up game. no real one yet
- **`il2cpp.h`** (comes with `--readable`: what every class looks like inside, so ghidra can show `player->health` instead of a number) → every field where
  the made-up game's own c has it, 6 versions. the ones from two real games go through ghidra and clang, nobody compared those to a running game
- **`--source`** → java: a real app of ours, through jadx. c#: a made-up game where we know what the code was, 7 of its 8 methods come back as clean c#
  that does the same, the 8th says it's not done. loops, `new`, properties and constructors come back too, and from lists `Add`, `Clear` and `Count`. metadata
  v24 to v108, besides v106: that one gets less. two real games went through too: 80% and 77% of their methods are all c#, the rest says what's
  missing. every clean one the test could run, before and after with the same numbers, did the same
- **`--smali` and back** → 17 `.dex` files of 9 real open source apps. google's `dexdump` says the code is the same before and after
- **`unmeta build`** → the same 9 apps: with nothing changed every file goes back byte for byte. with a text, a color, a style, a layout, a picture, the
  manifest and some code changed or added, google's `aapt2`, `apksigner` and `zipalign` find exactly those changes and nothing wrong. it's signed with
  a key that's only on your computer, so it can't update the app you have, and apps that check who signed them may not start. apps that come in
  pieces don't work. five apps get changed, installed and started on a virtual phone: the new text is on the screen and the new code runs. a sixth one
  started, saw that somebody else signed it, and only showed a warning
- **`--assets` on unity** (2017.1 to 6000.7) → pictures, models, sounds and texts out of made-up files come out exact. two real games went through too: all of their 298
  sounds play from start to end, nobody compared the pictures and models. pictures
  come out as png, models as obj without bones but with
  their pictures and colors when the game says clearly which ones (`.mtl`), sounds as `.ogg` or `.wav`. unity
  can pack sounds in more ways than that, a kind we don't know stays a `.fsb` ([vgmstream](https://github.com/vgmstream/vgmstream) plays those). "crunched" pictures
  and squeezed models don't work yet, it says how many it had to leave out
- **made-up cocos apps**, js and lua, 7 ways to hide the key → byte-exact. not tried on a real one yet

</details>

<details>
<summary><b>unity versions</b></summary>
<br>

| metadata | unity | normal header | shuffled header |
|---|---|---|---|
| v24.4, v31, v106, v108 | 2019.4, 2022.3, 6000.5, 6000.6 | ✅ real files | ✅ real files |
| v24.0, v24.1, v24.2, v27, v29, v35, v38, v39, v104, v105, v107 | | made-up files only | made-up files only |

real files = clean metadata from [cpp2il](https://github.com/SamboyCoding/Cpp2IL)'s empty unity projects, hidden by our
own loaders. "made-up only" should work, but nobody's tried it on a real one yet.

</details>

<details>
<summary><b>test it yourself</b></summary>
<br>

```
cargo test --release      # needs clang + lld + python3

# same but with real unity files too
tests/samples.sh samples
UNMETA_SAMPLES=$PWD/samples cargo test --release
```

no game files needed, it makes its own clean metadata, hides it a bunch of ways, and wants the exact bytes back.

</details>

## doesn't do yet

- **wrapped assets.** some games ship `global-metadata.dat` inside an outer container and unwrap it at runtime before il2cpp sees it. unmeta can get through made-up ones, no real one yet. when it can't it tells
  you to grab the runtime-unpacked metadata (frida dump, or the app's data dir) instead of fighting the apk
- v23 and older, v110 and newer
- 32-bit games
- some games that only decrypt a bit at a time, when something asks for it. unmeta calls the game's own funcs til it has all of it. works on made-up games, no real one yet. same for loaders in a separate .so
- keys from the device, app signature, or a server

## what it's for

modding, research and security work on apps you're allowed to look at. what's ok depends on where you live and the
app's terms, that part's on you. please don't put app files in issues, the `-v` log is enough.

## license

the code in this repo is mit. the emulator it's built on ([unicorn](https://github.com/unicorn-engine/unicorn)) is
gpl-2, so the downloads as a whole are gpl-2. every release comes with the full source of everything in it.

## thanks

the unpacking part is there because of [apktool](https://github.com/iBotPeaches/Apktool). the idea is theirs, the code in here is our own.
