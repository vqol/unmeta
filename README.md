<p align="center"><img src="assets/logo.svg" width="360" alt="unmeta"></p>

# unmeta

encrypted il2cpp metadata in, clean metadata out. no per-game scripts.

most unity games on android/quest encrypt `global-metadata.dat` so Il2CppDumper chokes on it. every tool
wants you to hand-write a decryptor per game. unmeta doesn't crack anything, it just lets the game decrypt
its own metadata in an emulator and copies the result out.

```
cargo build --release          # needs cmake, first build ~1 min
./target/release/unmeta libil2cpp.so global-metadata.dat out.dat [-v]
```

## how

1. **find.rs** ranks funcs that decrypt in a loop (xor or hardware aes), plus whoever calls them
2. **emu.rs** runs them in an arm64 emulator (unicorn) til one asks for a metadata file, hands it the real
   one, and lets the game decrypt it. constructors run first like on a phone. imports are faked, syscalls kill
   the run, so the game never touches your machine
3. **layout.rs** figures out where each section actually sits (the header's offsets are usually faked) and
   writes a clean one
4. every section gets cross-checked against the others. if anything fails, two layouts fit equally
   well, or there are too many to check, it saves nothing instead of handing you a file that looks fine but lies

## tested on

- **kord** (when the bells ring, unity 2022.3 il2cpp v31, xorshift+sbox section encryption) → byte-exact.
  also caught a 653-entry overcount in a hand-written decryptor for the same game
- a **synthetic protection** built to share nothing with kord, across 3 compiler settings → byte-exact

- **19 end to end tests** on made-up loaders → byte-exact. files read with open/read/mmap/stdio/AAsset, packed
  relocs, names hidden by constructors, hardware aes, rc4, decrypting into new buffers, and more

## test it yourself

```
cargo test --release      # needs clang + lld + python3
```

no game files needed, it makes its own clean metadata, hides it a bunch of ways, and wants the exact bytes back.

## doesn't do yet

- **wrapped assets.** some games ship `global-metadata.dat` inside an outer container (e.g. gilla's `GMW1`:
  an encrypted 16-block pack) and unwrap it at runtime before il2cpp sees it. unmeta detects this and tells
  you to grab the runtime-unpacked metadata (frida dump, or the app's data dir) instead of fighting the apk
- metadata versions other than v29/v31 (v29 is in there but untested)
- 32-bit games
- loaders that decrypt on demand, or live in a separate .so
- keys from the device, app signature, or a server

## license

mit
