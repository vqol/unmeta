// runs inside ghidra. reads what unmeta knows about the game (feed.txt), tells ghidra, and writes down every method it can turn into c.
// everything has a number for a name in here (m_12, f_3, T_4), unmeta puts the real ones back after
import ghidra.app.decompiler.*;
import ghidra.app.cmd.disassemble.DisassembleCommand;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.*;
import ghidra.program.model.data.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.pcode.Varnode;
import ghidra.program.model.symbol.SourceType;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;

public class unmeta_ghidra extends GhidraScript {
    static final CategoryPath HOME = new CategoryPath("/unmeta");
    final Map<String, Structure> made = new HashMap<>();
    DataTypeManager types;

    Structure struct(String name, int size) {
        return made.computeIfAbsent(name, n -> (Structure) types.addDataType(new StructureDataType(HOME, n, Math.max(size, 1), types), DataTypeConflictHandler.REPLACE_HANDLER));
    }

    DataType pointer(DataType to) { return new PointerDataType(to, 8, types); }

    void put(Structure s, int at, DataType t, String name) {
        // a broken game could say anything
        if (at < 0 || at + (long) t.getLength() > s.getLength()) return;
        // two fields can share a spot in c#. the first one gets it
        for (DataTypeComponent c : s.getDefinedComponents()) if (c.getOffset() < at + t.getLength() && at < c.getOffset() + c.getLength()) return;
        s.replaceAtOffset(at, t, t.getLength(), name, null);
    }

    void head(Structure s) {
        put(s, 0, pointer(VoidDataType.dataType), "klass");
        put(s, 8, pointer(VoidDataType.dataType), "monitor");
    }

    /** null = nobody knows how big it is */
    DataType type(String t) {
        char c = t.charAt(0);
        String rest = t.substring(1);
        switch (c) {
            case 'v': return VoidDataType.dataType;
            case 'b': return BooleanDataType.dataType;
            case 'h': return UnsignedShortDataType.dataType;
            case '1': return SignedByteDataType.dataType;
            case '2': return ByteDataType.dataType;
            case '3': return ShortDataType.dataType;
            case '4': return UnsignedShortDataType.dataType;
            case '5': return IntegerDataType.dataType;
            case '6': return UnsignedIntegerDataType.dataType;
            case '7': return LongLongDataType.dataType;
            case '8': return UnsignedLongLongDataType.dataType;
            case 'f': return FloatDataType.dataType;
            case 'd': return DoubleDataType.dataType;
            case 'o': return pointer(VoidDataType.dataType);
            case 'c': case 'z': return made.containsKey("T_" + rest) ? pointer(made.get("T_" + rest)) : pointer(VoidDataType.dataType);
            // List<int>
            case 'g': return made.containsKey("G_" + rest) ? pointer(made.get("G_" + rest)) : pointer(VoidDataType.dataType);
            case 's': return made.get("T_" + rest);
            case 'p': {
                DataType of = type(rest);
                return pointer(of == null ? VoidDataType.dataType : of);
            }
            case 't':
                if (!made.containsKey("STR")) {
                    Structure s = struct("STR", 0x18);
                    head(s);
                    put(s, 0x10, IntegerDataType.dataType, "Length");
                    put(s, 0x14, new ArrayDataType(UnsignedShortDataType.dataType, 2, 2), "chars");
                }
                return pointer(made.get("STR"));
            case 'a': {
                DataType of = type(rest);
                if (of == null || of.getLength() < 1 || of.getLength() > 4096) return pointer(VoidDataType.dataType);
                String name = "A_" + rest;
                if (!made.containsKey(name)) {
                    Structure s = struct(name, 0x20 + of.getLength() * 65535);
                    head(s);
                    put(s, 0x10, pointer(VoidDataType.dataType), "bounds");
                    put(s, 0x18, IntegerDataType.dataType, "Length");
                    put(s, 0x20, new ArrayDataType(of, 65535, of.getLength()), "items");
                }
                return pointer(made.get(name));
            }
            default: return null;
        }
    }

    interface Line { void read(String[] l) throws Exception; }

    /** every line that starts with one of those. a line ghidra doesn't like only costs that line, not the whole game */
    void each(List<String[]> feed, String kinds, Line to) {
        for (String[] l : feed) {
            if (!kinds.contains(l[0])) continue;
            try {
                to.read(l);
            } catch (Exception e) {
                if (odd++ < 5) println("@odd " + String.join(" ", l) + ": " + e);
            }
        }
    }

    int odd;

    /** x, y and z come back in three registers, ghidra looks for them somewhere else. it can't say "these three" to whoever calls that,
     * so they get one big thing with room in between. the method itself needs the three, or it fills that room with junk */
    void floats(Function f, String kind) throws Exception {
        Structure s = made.get("T_" + kind);
        DataTypeComponent[] all = s == null ? new DataTypeComponent[0] : s.getDefinedComponents();
        if (all.length < 2 || all.length > 4) return;
        int size = all[0].getLength();
        for (DataTypeComponent c : all) if (!(c.getDataType() instanceof AbstractFloatDataType) || c.getLength() != size) return;
        if (s.getLength() != size * all.length) return;
        Address first = currentProgram.getRegister("q0").getAddress();
        int step = (int) currentProgram.getRegister("q1").getAddress().subtract(first);
        int whole = step * (all.length - 1) + size;
        Structure r = struct("R_" + kind, whole);
        Varnode[] parts = new Varnode[all.length];
        for (int i = 0; i < all.length; i++) {
            put(r, step * i, all[i].getDataType(), all[i].getFieldName());
            // the last one goes first
            parts[all.length - 1 - i] = new Varnode(first.add((long) step * i), size);
        }
        Back callers = new Back(r, new VariableStorage(currentProgram, first, whole)), own = new Back(s, new VariableStorage(currentProgram, parts));
        f.setCustomVariableStorage(true);
        callers.of(f);
        gives.put(f, new Back[]{callers, own});
    }

    final Map<Function, Back[]> gives = new HashMap<>();

    static class Back {
        final DataType what;
        final VariableStorage where;

        Back(DataType what, VariableStorage where) {
            this.what = what;
            this.where = where;
        }

        void of(Function f) throws Exception { f.setReturn(what, where, SourceType.USER_DEFINED); }
    }

    boolean ours(Function f) {
        String n = f.getName();
        return n.startsWith("m_") || n.startsWith("same_") || n.startsWith("generic_") || n.startsWith("maker_");
    }

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        List<String[]> feed = new ArrayList<>();
        for (String l : Files.readAllLines(Paths.get(args[0]), StandardCharsets.UTF_8)) feed.add(l.split("\t"));
        long stop = System.nanoTime() + Long.parseLong(args[2]) * 1000000000L;
        types = currentProgram.getDataTypeManager();
        Address base = currentProgram.getImageBase();
        FunctionManager funcs = currentProgram.getFunctionManager();

        each(feed, "T", l -> struct("T_" + l[1], Integer.parseInt(l[2])));
        // I = a List<int> and so on, E = what's in one
        each(feed, "I", l -> head(struct("G_" + l[1], Integer.parseInt(l[2]))));
        each(feed, "H", l -> head(made.get("T_" + l[1])));
        // F class where type name, G = the same for static ones
        Map<String, Integer> statics = new HashMap<>();
        each(feed, "G", l -> {
            DataType t = type(l[3]);
            if (t != null) statics.merge(l[1], Integer.parseInt(l[2]) + t.getLength(), Math::max);
        });
        each(feed, "E", l -> {
            DataType t = type(l[3]);
            if (t != null && made.containsKey("G_" + l[1])) put(made.get("G_" + l[1]), Integer.parseInt(l[2]), t, "f_" + l[4]);
        });
        each(feed, "FG", l -> {
            DataType t = type(l[3]);
            Structure s = l[0].equals("F") ? made.get("T_" + l[1]) : t == null ? null : struct("S_" + l[1], statics.get(l[1]));
            if (t != null && s != null) put(s, Integer.parseInt(l[2]), t, "f_" + l[4]);
        });
        // K where in a class it says where its statics are, and if it's set up
        int[] k0 = {0xb8, 0xe0};
        each(feed, "K", l -> {
            k0[0] = Integer.parseInt(l[1]);
            k0[1] = Integer.parseInt(l[2]);
        });
        int where = k0[0], started = k0[1];
        each(feed, "L", l -> {
            Address at = base.add(Long.parseLong(l[1]));
            DataType t = pointer(VoidDataType.dataType);
            if (l[2].startsWith("str_")) t = type("t");
            // arr_a5 = the class of int[]. nobody looks inside of that one
            else if (l[2].startsWith("cls_")) {
                // il2cpp's own thing about a class: where its statics are, and if it's set up
                String of = l[2].substring(4);
                Structure k = struct("K_" + of, 0x140);
                if (made.containsKey("S_" + of)) put(k, where, pointer(made.get("S_" + of)), "statics");
                put(k, started, IntegerDataType.dataType, "started");
                if (started == 0xe0) put(k, 0xe4, IntegerDataType.dataType, "started2");
                t = pointer(k);
            }
            // List<int> and so on
            else if (l[2].startsWith("typ_")) {
                Structure k = struct("K_any", 0x140);
                put(k, where, pointer(VoidDataType.dataType), "statics");
                put(k, started, IntegerDataType.dataType, "started");
                if (started == 0xe0) put(k, 0xe4, IntegerDataType.dataType, "started2");
                t = pointer(k);
            }
            // hnd_5 and fld_5 say what they are
            else if (l.length > 3 && type(l[3]) != null) t = type(l[3]);
            clearListing(at, at.add(7));
            createData(at, t);
            createLabel(at, l[2], true, SourceType.USER_DEFINED);
        });
        // M where name wanted this back (type name)...  a ? for back = don't know what it takes
        // wanted: 2 = first, 1 = after those
        List<Function> want = new ArrayList<>(), after = new ArrayList<>();
        each(feed, "M", l -> {
            Address at = base.add(Long.parseLong(l[1]));
            Function f = funcs.getFunctionAt(at);
            if (f == null) {
                Function in = funcs.getFunctionContaining(at);
                if (in != null) in.setBody(new AddressSet(in.getEntryPoint(), in.getEntryPoint()));
                f = funcs.createFunction(l[2], at, new AddressSet(at, at), SourceType.USER_DEFINED);
            } else {
                f.setName(l[2], SourceType.USER_DEFINED);
            }
            if (l[3].equals("2")) want.add(f);
            if (l[3].equals("1")) after.add(f);
            if (l[4].equals("?")) return;
            DataType back = type(l[4]);
            List<Variable> takes = new ArrayList<>();
            for (int i = 5; i + 1 < l.length && back != null; i += 2) {
                DataType t = type(l[i]);
                if (t == null) back = null;
                else takes.add(new ParameterImpl(l[i + 1], t, currentProgram));
            }
            if (back != null) f.updateFunction(null, new ReturnParameterImpl(back, currentProgram), takes, Function.FunctionUpdateType.DYNAMIC_STORAGE_FORMAL_PARAMS, true, SourceType.USER_DEFINED);
            if (back != null && l[4].charAt(0) == 's') floats(f, l[4].substring(1));
        });

        // W = one of il2cpp's own, and what it's for. ghidra can't see what they take by itself
        each(feed, "W", l -> {
            Address at = base.add(Long.parseLong(l[1]));
            Function f = funcs.getFunctionAt(at);
            if (f == null && funcs.getFunctionContaining(at) == null) f = funcs.createFunction(l[2] + "_" + l[1], at, new AddressSet(at, at), SourceType.USER_DEFINED);
            if (f == null || ours(f)) return;
            DataType any = pointer(VoidDataType.dataType);
            List<Variable> takes = new ArrayList<>();
            takes.add(new ParameterImpl("a", any, currentProgram));
            if (Arrays.asList("barrier", "is", "swap", "box").contains(l[2])) takes.add(new ParameterImpl("b", any, currentProgram));
            if (l[2].equals("swap")) takes.add(new ParameterImpl("c", any, currentProgram));
            f.setName(l[2] + "_" + l[1], SourceType.USER_DEFINED);
            f.updateFunction(null, new ReturnParameterImpl(Arrays.asList("ready", "make", "is", "swap", "box", "open").contains(l[2]) ? any : VoidDataType.dataType, currentProgram), takes, Function.FunctionUpdateType.DYNAMIC_STORAGE_FORMAL_PARAMS, true, SourceType.USER_DEFINED);
        });
        // N = never comes back
        each(feed, "N", l -> {
            Address at = base.add(Long.parseLong(l[1]));
            Function f = funcs.getFunctionAt(at);
            // it says which one it is when that's clear
            String name = "stop_" + (l.length > 2 ? l[2] + "_" : "") + l[1];
            if (f == null && funcs.getFunctionContaining(at) == null) f = funcs.createFunction(name, at, new AddressSet(at, at), SourceType.USER_DEFINED);
            if (f == null) return;
            f.setNoReturn(true);
            if (ours(f)) return;
            f.setName(name, SourceType.USER_DEFINED);
            if (l.length > 2) f.updateFunction(null, new ReturnParameterImpl(VoidDataType.dataType, currentProgram), new ArrayList<Parameter>(), Function.FunctionUpdateType.DYNAMIC_STORAGE_FORMAL_PARAMS, true, SourceType.USER_DEFINED);
        });

        // J = only jumps to that one, so it can have its name and everything
        each(feed, "J", l -> {
            Address at = base.add(Long.parseLong(l[1]));
            Function to = funcs.getFunctionAt(base.add(Long.parseLong(l[2]))), f = funcs.getFunctionAt(at);
            if (to == null || to.isThunk() || to == f) return;
            // no name of its own = it's called what the other one is called
            if (f != null) f.setName(null, SourceType.DEFAULT);
            else f = funcs.createFunction(null, at, new AddressSet(at, at), SourceType.DEFAULT);
            if (f != null) f.setThunkedFunction(to);
        });

        // B = this jump is a call and a return
        each(feed, "B", l -> {
            Address at = base.add(Long.parseLong(l[1]));
            new DisassembleCommand(at, new AddressSet(at, at.add(3)), false).applyTo(currentProgram, monitor);
            Instruction i = getInstructionAt(at);
            if (i != null) i.setFlowOverride(FlowOverride.CALL_RETURN);
        });

        int n = Math.max(1, Math.min(Runtime.getRuntime().availableProcessors(), 16));
        AtomicInteger done = new AtomicInteger();
        int whole = want.size() + after.size();
        ExecutorService all = Executors.newFixedThreadPool(n);
        try (Writer out = Files.newBufferedWriter(Paths.get(args[1]), StandardCharsets.UTF_8)) {
            for (List<Function> some : Arrays.asList(want, after)) for (boolean own : new boolean[]{false, true}) {
                List<Function> list = new ArrayList<>();
                for (Function f : some) if (gives.containsKey(f) == own) list.add(f);
                AtomicInteger next = new AtomicInteger();
                List<Future<?>> jobs = new ArrayList<>();
                // the ones that need their own way of giving back would confuse whoever calls them, so nothing else runs next to those
                for (int k = 0; k < (own ? 1 : n); k++) jobs.add(all.submit(() -> {
                    DecompInterface d = new DecompInterface();
                    DecompileOptions o = new DecompileOptions();
                    o.setMaxWidth(1000);
                    d.setOptions(o);
                    d.toggleSyntaxTree(false);
                    try {
                        if (!d.openProgram(currentProgram)) throw new IOException(d.getLastMessage());
                        for (int i; (i = next.getAndIncrement()) < list.size() && System.nanoTime() < stop;) {
                            Function f = list.get(i);
                            String c = null;
                            try {
                                if (own) {
                                    gives.get(f)[1].of(f);
                                    d.flushCache();
                                }
                                DecompileResults r = d.decompileFunction(f, 20, monitor);
                                if (r.decompileCompleted() && r.getDecompiledFunction() != null) c = r.getDecompiledFunction().getC();
                            } catch (Exception e) {
                                // this one stays out and gets counted, the others still come
                            }
                            // when this goes wrong everything behind it would be too
                            if (own) gives.get(f)[0].of(f);
                            if (c != null) synchronized (out) { out.write("\u0001" + f.getName() + "\n" + c); }
                            int now = done.incrementAndGet();
                            if (now % 10 == 0) synchronized (System.out) { System.out.println("@ghidra " + now + " " + whole); }
                        }
                    } finally {
                        d.dispose();
                    }
                    return null;
                }));
                for (Future<?> j : jobs) j.get();
            }
            // only a whole run ends with this
            out.write("\u0001end " + done.get() + " " + whole + "\n");
        } finally {
            all.shutdownNow();
        }
    }
}
