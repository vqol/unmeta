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
| `src/elf.rs` | load the .so, apply relocs (normal, RELR, android packed), list funcs + constructors |
| `src/find.rs` | rank funcs that decrypt in a loop, and whoever calls them |
| `src/emu.rs` | scout every guess to see who asks for the metadata file, then run that one for real |
| `src/layout.rs` | work out where each section is when the header lies, cross-check, write a clean header |
| `src/main.rs` | glue: tries runs cheapest first, stitches decrypted pieces together, decides if it's good enough |

good to know:
- `emu.rs` tries 4 runs per loader: file handed over early or through the fake file api, each without and then
  with memory watching. watching is ~4x slower so it goes last
- a `Piece` is decrypted bytes + where they go in the file. `soft` = its edges mean nothing. `guess` = matched by
  watching memory, never let it overwrite something more certain
- `layout.rs` only knows v29 (never tested on a real file) and v31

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

phase 1 (catch more loaders) is done. then:
2. more metadata versions: one table per version. v29, v24-27, v35/38/39, v104+. 38/39 have index sizes that vary,
   get real sample files before trusting any writeup
3. link metadata to code: find the registration structs, export script.json / il2cpp.h / dump.cs
4. deobfuscate code: run the game's string decryptors, recover names (with a confidence), undo flattening
5. decomp: feed ghidra/ida the cleaned-up output. don't write a decompiler
