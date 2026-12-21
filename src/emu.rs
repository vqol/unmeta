//! runs one game func with everything around it faked
//! can't touch the real system: we answer imports, syscalls kill the run
use crate::elf::{Elf, IMPORT_BASE, LOAD_BASE};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use unicorn_engine::{Arch, Context, HookType, Mode, Prot, RegisterARM64 as R, Unicorn};

const STACK: u64 = 0x6000_0000_0000;
const STACK_SZ: u64 = 0x40_0000;
const TLS: u64 = 0x6100_0000_0000;
const ARGS: u64 = 0x6200_0000_0000;
const META: u64 = 0x6300_0000_0000;
const HEAP: u64 = 0x6400_0000_0000;
const DONE: u64 = 0x6f00_0000_0000;
const MAX_HEAP: u64 = 512 << 20;

/// blocks a func gets to ask for the file before we move on
const LOADER_BLOCKS: u64 = 200_000;
/// same but shared by all constructors, big games have hundreds
const INIT_BLOCKS: u64 = 20_000_000;

struct State {
    imports: Vec<String>,
    funcs: HashSet<u64>,
    meta_len: u64,
    heap: u64,
    asked: Option<String>,
    copies: Vec<(u64, u64, u64)>, // dst, offset in meta, len
    blocks: u64,
    max_alloc: u64,
    note: String,
    /// running constructors, nobody gets the file yet
    booting: bool,
    /// pages changed since the snapshot
    dirty: HashSet<u64>,
    last_dirty: u64,
}

impl State {
    fn touch(&mut self, at: u64, n: u64) {
        for p in at >> 12..=at.saturating_add(n.max(1) - 1) >> 12 {
            if p != self.last_dirty {
                self.last_dirty = p;
                self.dirty.insert(p);
            }
        }
    }
}

pub struct Run {
    /// file the func asked for
    pub asked: String,
    /// (offset in file, decrypted bytes)
    pub pieces: Vec<(usize, Vec<u8>)>,
    /// whole file after the run, for in-place decryptors
    pub in_place: Vec<u8>,
    pub stopped: String,
    /// biggest malloc it tried. a real loader never asks way more than the file
    pub max_alloc: u64,
}

fn page(n: u64) -> u64 {
    (n + 0xfff) & !0xfff
}

fn looks_like_metadata_name(s: &[u8]) -> bool {
    let s = s.to_ascii_lowercase();
    s.len() >= 5 && s.iter().all(|c| (32..127).contains(c)) && (s.ends_with(b".dat") || s.windows(8).any(|w| w == b"metadata"))
}

fn read_cstr(uc: &Unicorn<State>, a: u64) -> Vec<u8> {
    let mut out = vec![];
    let mut b = [0u8; 1];
    while out.len() < 512 && uc.mem_read(a + out.len() as u64, &mut b).is_ok() && b[0] != 0 {
        out.push(b[0]);
    }
    out
}

/// our own writes don't trigger the write hook, so note them here
fn put(uc: &mut Unicorn<State>, at: u64, b: &[u8]) {
    if !b.is_empty() && uc.mem_write(at, b).is_ok() {
        uc.get_data_mut().touch(at, b.len() as u64);
    }
}

fn ret(uc: &mut Unicorn<State>, v: u64) {
    let lr = uc.reg_read(R::LR).unwrap_or(DONE);
    let _ = uc.reg_write(R::X0, v);
    let _ = uc.reg_write(R::PC, lr);
}

fn alloc(uc: &mut Unicorn<State>, n: u64) -> u64 {
    uc.get_data_mut().max_alloc = uc.get_data().max_alloc.max(n);
    let n = (n.max(1) + 31) & !15;
    let s = uc.get_data_mut();
    if n > MAX_HEAP || s.heap + n > HEAP + MAX_HEAP {
        return 0;
    }
    let p = s.heap;
    s.heap += n;
    p
}

fn copy(uc: &mut Unicorn<State>, dst: u64, src: u64, n: u64) {
    if n == 0 || n > MAX_HEAP {
        return;
    }
    if let Ok(v) = uc.mem_read_as_vec(src, n as usize) {
        put(uc, dst, &v);
        let s = uc.get_data_mut();
        if src >= META && src + n <= META + page(s.meta_len) {
            s.copies.push((dst, src - META, n));
        }
    }
}

fn import(uc: &mut Unicorn<State>, addr: u64) {
    let name = uc.get_data().imports.get(((addr - IMPORT_BASE) / 16) as usize).cloned().unwrap_or_default();
    let x = |uc: &Unicorn<State>, r: R| uc.reg_read(r).unwrap_or(0);
    let (a, b, c) = (x(uc, R::X0), x(uc, R::X1), x(uc, R::X2));
    let v = match name.as_str() {
        "malloc" | "_Znwm" | "_Znam" | "valloc" => alloc(uc, a),
        "calloc" => alloc(uc, a.saturating_mul(b)),
        "memalign" | "aligned_alloc" => alloc(uc, b),
        "realloc" => {
            let p = alloc(uc, b);
            if a != 0 && p != 0 {
                let mut v = vec![0; b.min(MAX_HEAP) as usize];
                let _ = uc.mem_read(a, &mut v);
                put(uc, p, &v);
            }
            p
        }
        "memcpy" | "memmove" | "__memcpy_chk" | "__memmove_chk" => {
            copy(uc, a, b, c);
            a
        }
        "memset" | "__memset_chk" => {
            if c <= MAX_HEAP {
                put(uc, a, &vec![b as u8; c as usize]);
            }
            a
        }
        "strlen" | "__strlen_chk" => read_cstr(uc, a).len() as u64,
        "strcmp" | "strncmp" | "memcmp" => {
            let (p, q) = if name == "memcmp" {
                let n = c.min(1 << 20) as usize;
                (uc.mem_read_as_vec(a, n).unwrap_or_default(), uc.mem_read_as_vec(b, n).unwrap_or_default())
            } else {
                let lim = if name == "strncmp" { c.min(512) as usize } else { 512 };
                let (mut p, mut q) = (read_cstr(uc, a), read_cstr(uc, b));
                p.truncate(lim);
                q.truncate(lim);
                (p, q)
            };
            p.cmp(&q) as i64 as u64
        }
        "__stack_chk_fail" | "abort" => {
            uc.get_data_mut().note = format!("game called {name}");
            let _ = uc.emu_stop();
            return;
        }
        _ => 0,
    };
    ret(uc, v);
}

/// one emulator for every guess. setting it up is slow on big games, so it rewinds instead
pub struct Emu<'a> {
    uc: Unicorn<'a, State>,
    e: &'a Elf,
    meta: &'a [u8],
    regs: Context,
    /// pages the constructors changed, on top of image + metadata + zeros
    saved: HashMap<u64, Vec<u8>>,
    heap: u64,
}

fn er(x: unicorn_engine::uc_error) -> String {
    format!("emulator: {x:?}")
}

impl<'a> Emu<'a> {
    pub fn new(e: &'a Elf, meta: &'a [u8]) -> Result<Emu<'a>, String> {
        let st = State {
            imports: e.imports.clone(),
            funcs: e.funcs.iter().map(|f| f.0 + LOAD_BASE).collect(),
            meta_len: meta.len() as u64,
            heap: HEAP,
            asked: None,
            copies: vec![],
            blocks: 0,
            max_alloc: 0,
            note: String::new(),
            booting: true,
            dirty: HashSet::new(),
            last_dirty: 0,
        };
        let mut uc = Unicorn::new_with_data(Arch::ARM64, Mode::LITTLE_ENDIAN, st).map_err(er)?;
        uc.mem_map(LOAD_BASE, e.image.len() as u64, Prot::ALL).map_err(er)?;
        uc.mem_write(LOAD_BASE, &e.image).map_err(er)?;
        let imp = page(e.imports.len() as u64 * 16 + 16);
        for (a, n) in [(STACK, STACK_SZ), (TLS, 0x1000), (ARGS, 0x10000), (META, page(meta.len() as u64) + 0x1000), (HEAP, MAX_HEAP), (IMPORT_BASE, imp), (DONE, 0x1000)] {
            uc.mem_map(a, n, Prot::ALL).map_err(er)?;
        }
        uc.mem_write(META, meta).map_err(er)?;
        let ret_op = 0xd65f_03c0u32.to_le_bytes();
        uc.mem_write(IMPORT_BASE, &ret_op.repeat(imp as usize / 4)).map_err(er)?;
        uc.mem_write(DONE, &ret_op).map_err(er)?;
        hooks(&mut uc)?;

        uc.reg_write(R::SP, STACK + STACK_SZ - 0x10000).map_err(er)?;
        uc.reg_write(R::TPIDR_EL0, TLS + 0x100).map_err(er)?;
        uc.reg_write(R::CPACR_EL1, 3 << 20).map_err(er)?; // enable neon
        uc.reg_write(R::LR, DONE).map_err(er)?;
        for (i, r) in [R::X0, R::X1, R::X2, R::X3].into_iter().enumerate() {
            uc.reg_write(r, ARGS + 0x1000 * i as u64).map_err(er)?;
        }
        let regs = uc.context_init().map_err(er)?;
        let mut m = Emu { uc, e, meta, regs, saved: HashMap::new(), heap: HEAP };
        m.boot()?;
        Ok(m)
    }

    /// constructors unscramble strings and fill tables the loader needs later. one crashing is fine
    fn boot(&mut self) -> Result<(), String> {
        let t0 = Instant::now();
        for &f in &self.e.init {
            let _ = self.uc.emu_start(f, DONE, 5_000_000, 0);
            self.uc.context_restore(&self.regs).map_err(er)?;
            if self.uc.get_data().blocks > INIT_BLOCKS || t0.elapsed().as_secs() > 20 {
                break;
            }
        }
        let pages: Vec<u64> = self.uc.get_data().dirty.iter().copied().filter(|p| !(STACK..STACK + STACK_SZ).contains(&(p << 12))).collect();
        for p in pages {
            // wild writes to unmapped memory end up in here too, skip those
            if let Ok(b) = self.uc.mem_read_as_vec(p << 12, 4096) {
                self.saved.insert(p, b);
            }
        }
        self.heap = self.uc.get_data().heap;
        self.uc.get_data_mut().booting = false;
        self.rewind()
    }

    fn rewind(&mut self) -> Result<(), String> {
        let dirty = std::mem::take(&mut self.uc.get_data_mut().dirty);
        for p in dirty {
            let at = p << 12;
            let mut b = vec![0u8; 4096];
            if let Some(x) = self.saved.get(&p) {
                b.copy_from_slice(x);
            } else {
                for (base, src) in [(LOAD_BASE, &self.e.image[..]), (META, self.meta)] {
                    if let Some(x) = at.checked_sub(base).and_then(|o| src.get(o as usize..)) {
                        let n = x.len().min(4096);
                        b[..n].copy_from_slice(&x[..n]);
                    }
                }
            }
            let _ = self.uc.mem_write(at, &b); // only fails for unmapped, nothing to undo there
        }
        self.uc.context_restore(&self.regs).map_err(er)?;
        let s = self.uc.get_data_mut();
        s.heap = self.heap;
        s.asked = None;
        s.copies.clear();
        s.blocks = 0;
        s.max_alloc = 0;
        s.note.clear();
        s.last_dirty = 0;
        Ok(())
    }

    pub fn run(&mut self, entry: u64) -> Result<Option<Run>, String> {
        self.rewind()?;
        let uc = &mut self.uc;
        // null deref after the decrypt is fine, rest of il2cpp isn't set up
        let end = uc.emu_start(LOAD_BASE + entry, DONE, 60_000_000, 0);
        let raw_pc = uc.reg_read(R::PC).unwrap_or(0);
        let pc = if raw_pc >= LOAD_BASE && raw_pc < LOAD_BASE + self.e.image.len() as u64 { raw_pc - LOAD_BASE } else { raw_pc };
        let s = uc.get_data();
        let Some(asked) = s.asked.clone() else { return Ok(None) };
        let stopped = match (&end, s.note.is_empty()) {
            (_, false) => format!("{} at {pc:#x}", s.note),
            (Ok(_), _) if pc == DONE => "returned normally".into(),
            (Ok(_), _) => format!("stopped at {pc:#x}"),
            (Err(x), _) => format!("{x:?} at {pc:#x}"),
        };
        let pieces = s.copies.iter().filter_map(|&(d, o, n)| Some((o as usize, uc.mem_read_as_vec(d, n as usize).ok()?))).collect();
        let in_place = uc.mem_read_as_vec(META, self.meta.len()).map_err(er)?;
        let max_alloc = s.max_alloc;
        Ok(Some(Run { asked, pieces, in_place, stopped, max_alloc }))
    }
}

fn hooks(uc: &mut Unicorn<State>) -> Result<(), String> {
    uc.add_block_hook(1, 0, |uc, pc, _| {
        if pc >= IMPORT_BASE {
            return import(uc, pc);
        }
        let s = uc.get_data_mut();
        s.blocks += 1;
        // never asked for the file = not the loader, bail
        if s.asked.is_none() && s.blocks > if s.booting { INIT_BLOCKS } else { LOADER_BLOCKS } {
            let _ = uc.emu_stop();
            return;
        }
        if s.asked.is_none() && !s.booting && s.funcs.contains(&pc) {
            for r in [R::X0, R::X1] {
                let p = uc.reg_read(r).unwrap_or(0);
                let n = read_cstr(uc, p);
                if p > 0x1000 && looks_like_metadata_name(&n) {
                    uc.get_data_mut().asked = Some(String::from_utf8_lossy(&n).into());
                    // some loaders pass the size back through a later arg
                    return ret(uc, META);
                }
            }
        }
    })
    .map_err(er)?;
    uc.add_intr_hook(|uc, n| {
        uc.get_data_mut().note = format!("syscall/exception {n}");
        let _ = uc.emu_stop();
    })
    .map_err(er)?;
    uc.add_mem_hook(HookType::MEM_WRITE, 1, 0, |uc, _, at, n, _| {
        uc.get_data_mut().touch(at, n as u64);
        true
    })
    .map_err(er)?;
    Ok(())
}
