//! Instrument code compiled to native code (with Cranelift), so that it runs at the machine's
//! speed. The interpreter (`vm::run`) stays the reference: what is compiled here must sound the
//! same, to the bit. So arithmetic, comparisons and jumps are native instructions (IEEE, as Rust's
//! own, no fused operations), and everything else (the math functions, noise, delays, filters,
//! envelopes, sounds, `fft`, arrays) calls the very functions the interpreter calls.
//!
//! A register the code reads or writes is a variable of the compiled function: loaded when it
//! starts, stored when it ends. A constant is a constant. An array (any register a `Load`,
//! `Store`, `Fill` or `Fft` may touch) stays in memory and is read and written there.
//!
//! Without the `native` feature, nothing is compiled and every program is interpreted.

use std::sync::Arc;

use super::compile::Program;
use super::vm::{Ctx, Sound};

/// A program's two parts, compiled.
pub struct Native {
    #[cfg(feature = "native")]
    imp: imp::Compiled,
}

impl std::fmt::Debug for Native {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(compiled to native code)")
    }
}

impl PartialEq for Native {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

/// The program compiled, or nothing (no `native` feature, or Cranelift could not compile it: then
/// it is interpreted).
pub fn compile(prog: &Program) -> Option<Arc<Native>> {
    #[cfg(feature = "native")]
    {
        imp::compile(prog).ok().map(|imp| Arc::new(Native { imp }))
    }
    #[cfg(not(feature = "native"))]
    {
        let _ = prog;
        None
    }
}

impl Native {
    /// Runs the program's `init` (when `init`) or its code, as `vm::run` would.
    pub fn run(&self, init: bool, ctx: &mut Ctx, sounds: &[Sound], rate: f64) {
        #[cfg(feature = "native")]
        self.imp.run(init, ctx, sounds, rate);
        #[cfg(not(feature = "native"))]
        let _ = (init, ctx, sounds, rate);
    }
}

#[cfg(feature = "native")]
mod imp {
    use std::collections::{BTreeSet, HashMap, HashSet};

    use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
    use cranelift_codegen::ir::{types, AbiParam, Block, FuncRef, InstBuilder, MemFlagsData, Type, Value};
    use cranelift_codegen::settings::{self, Configurable};
    use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
    use cranelift_jit::{JITBuilder, JITModule};
    use cranelift_module::{default_libcall_names, FuncId, Linkage, Module};

    use crate::lang::compile::{bin, f1, f2, f3, slot, Channel, FilterMode, Instr, NoteWhat, Obj, Program, F1, F2, F3};
    use crate::lang::parser::BinOp;
    use crate::lang::vm::{self, Ctx, Sound, MOST_LOOP_PASSES};

    type Code = unsafe extern "C" fn(*mut f64, *mut Ctx, *const Sound, f64) -> u32;

    /// The status a compiled run ends with.
    const DONE: i64 = 0;
    const ENDED: i64 = 1;
    const RUNAWAY: i64 = 2;

    pub struct Compiled {
        module: Option<JITModule>,
        init: Code,
        code: Code,
    }

    // (the code is in memory that is never changed once it is finished; running it from any
    // thread is as safe as running a function)
    unsafe impl Send for Compiled {}
    unsafe impl Sync for Compiled {}

    impl Drop for Compiled {
        fn drop(&mut self) {
            if let Some(m) = self.module.take() {
                // Safety: the functions are not called again: whoever held them dropped this.
                unsafe { m.free_memory() };
            }
        }
    }

    impl Compiled {
        pub fn run(&self, init: bool, ctx: &mut Ctx, sounds: &[Sound], rate: f64) {
            let f = if init { self.init } else { self.code };
            let ctx_ptr: *mut Ctx = ctx;
            // Safety: the code reads and writes the registers it was compiled for (all inside
            // `regs`, sized by the program), and the helpers touch the context's other parts.
            let status = unsafe {
                let regs = (*ctx_ptr).regs.as_mut_ptr();
                f(regs, ctx_ptr, sounds.as_ptr(), rate)
            };
            match status as i64 {
                ENDED => ctx.ended = true,
                RUNAWAY => ctx.runaway = true,
                _ => {}
            }
        }
    }

    // The helpers: what is not plain arithmetic, by the interpreter's own functions.
    extern "C" fn h_bin(op: u32, x: f64, y: f64) -> f64 {
        bin(BinOp::ALL[op as usize], x, y)
    }
    extern "C" fn h_f1(f: u32, x: f64) -> f64 {
        f1(F1::ALL[f as usize], x)
    }
    extern "C" fn h_f2(f: u32, x: f64, y: f64) -> f64 {
        f2(F2::ALL[f as usize], x, y)
    }
    extern "C" fn h_f3(f: u32, x: f64, y: f64, z: f64) -> f64 {
        f3(F3::ALL[f as usize], x, y, z)
    }
    extern "C" fn h_noise(ctx: *mut Ctx) -> f64 {
        unsafe { (*ctx).noise() }
    }
    extern "C" fn h_note(ctx: *mut Ctx, what: u32, k: f64, i: f64) -> f64 {
        unsafe { vm::op_note(&*ctx, NoteWhat::ALL[what as usize], k, i) }
    }
    extern "C" fn h_load(regs: *mut f64, base: u32, len: u32, i: f64) -> f64 {
        unsafe { *regs.add(base as usize + vm::place(i, len)) }
    }
    extern "C" fn h_store(regs: *mut f64, base: u32, len: u32, i: f64, v: f64) {
        unsafe { *regs.add(base as usize + vm::place(i, len)) = v }
    }
    extern "C" fn h_fill(regs: *mut f64, base: u32, len: u32, v: f64) {
        unsafe { std::slice::from_raw_parts_mut(regs.add(base as usize), len as usize).fill(v) }
    }
    extern "C" fn h_fft(ctx: *mut Ctx, re: u32, im: u32, len: u32, inverse: u32) {
        unsafe { vm::op_fft(&mut *ctx, re, im, len, inverse != 0) }
    }
    extern "C" fn h_delay_read(ctx: *mut Ctx, o: u32, t: f64, rate: f64) -> f64 {
        unsafe { vm::op_delay_read(&mut *ctx, o as u16, t, rate) }
    }
    extern "C" fn h_delay_write(ctx: *mut Ctx, o: u32, x: f64) {
        unsafe { vm::op_delay_write(&mut *ctx, o as u16, x) }
    }
    #[allow(clippy::too_many_arguments)]
    extern "C" fn h_filter(ctx: *mut Ctx, mode: u32, o: u32, x: f64, f: f64, q: f64, g: f64, rate: f64) -> f64 {
        unsafe { vm::op_filter(&mut *ctx, FilterMode::ALL[mode as usize], o as u16, x, f, q, g, rate) }
    }
    #[allow(clippy::too_many_arguments)]
    extern "C" fn h_adsr(ctx: *mut Ctx, o: u32, gate: f64, a: f64, d: f64, s: f64, r: f64, rate: f64) -> f64 {
        unsafe { vm::op_adsr(&mut *ctx, o as u16, gate, a, d, s, r, rate) }
    }
    extern "C" fn h_env_done(ctx: *mut Ctx, o: u32) -> f64 {
        unsafe { vm::op_env_done(&*ctx, o as u16) }
    }
    extern "C" fn h_sound(sounds: *const Sound, t: u32, ch: u32, at: f64) -> f64 {
        unsafe { (*sounds.add(t as usize)).read(Channel::ALL[ch as usize], at) }
    }
    extern "C" fn h_sound_len(sounds: *const Sound, t: u32) -> f64 {
        unsafe { (*sounds.add(t as usize)).seconds() }
    }
    extern "C" fn h_sound_at(sounds: *const Sound, t: u32, ch: u32, i: f64) -> f64 {
        unsafe { (*sounds.add(t as usize)).at(Channel::ALL[ch as usize], i) }
    }
    extern "C" fn h_sound_frames(sounds: *const Sound, t: u32) -> f64 {
        unsafe { (*sounds.add(t as usize)).left.len() as f64 }
    }
    extern "C" fn h_sound_rate(sounds: *const Sound, t: u32) -> f64 {
        unsafe { (*sounds.add(t as usize)).rate }
    }
    // (what Cranelift calls for rounding where the processor has no instruction for it: Rust's own)
    extern "C" fn c_floor(x: f64) -> f64 {
        x.floor()
    }
    extern "C" fn c_ceil(x: f64) -> f64 {
        x.ceil()
    }
    extern "C" fn c_trunc(x: f64) -> f64 {
        x.trunc()
    }

    #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    enum H {
        Bin,
        F1,
        F2,
        F3,
        Noise,
        Note,
        Load,
        Store,
        Fill,
        Fft,
        DelayRead,
        DelayWrite,
        Filter,
        Adsr,
        EnvDone,
        Sound,
        SoundLen,
        SoundAt,
        SoundFrames,
        SoundRate,
    }

    /// Each helper: its name, its address, its parameters (`P` a pointer, `I` an integer, `F` a
    /// number), and whether it gives a number back.
    fn helpers() -> Vec<(H, &'static str, *const u8, &'static str, bool)> {
        vec![
            (H::Bin, "h_bin", h_bin as *const u8, "IFF", true),
            (H::F1, "h_f1", h_f1 as *const u8, "IF", true),
            (H::F2, "h_f2", h_f2 as *const u8, "IFF", true),
            (H::F3, "h_f3", h_f3 as *const u8, "IFFF", true),
            (H::Noise, "h_noise", h_noise as *const u8, "P", true),
            (H::Note, "h_note", h_note as *const u8, "PIFF", true),
            (H::Load, "h_load", h_load as *const u8, "PIIF", true),
            (H::Store, "h_store", h_store as *const u8, "PIIFF", false),
            (H::Fill, "h_fill", h_fill as *const u8, "PIIF", false),
            (H::Fft, "h_fft", h_fft as *const u8, "PIIII", false),
            (H::DelayRead, "h_delay_read", h_delay_read as *const u8, "PIFF", true),
            (H::DelayWrite, "h_delay_write", h_delay_write as *const u8, "PIF", false),
            (H::Filter, "h_filter", h_filter as *const u8, "PIIFFFFF", true),
            (H::Adsr, "h_adsr", h_adsr as *const u8, "PIFFFFFF", true),
            (H::EnvDone, "h_env_done", h_env_done as *const u8, "PI", true),
            (H::Sound, "h_sound", h_sound as *const u8, "PIIF", true),
            (H::SoundLen, "h_sound_len", h_sound_len as *const u8, "PI", true),
            (H::SoundAt, "h_sound_at", h_sound_at as *const u8, "PIIF", true),
            (H::SoundFrames, "h_sound_frames", h_sound_frames as *const u8, "PI", true),
            (H::SoundRate, "h_sound_rate", h_sound_rate as *const u8, "PI", true),
        ]
    }

    /// The registers an instruction reads and writes (an array's places not among them: they are
    /// in memory), and the arrays it may touch.
    fn uses(i: &Instr) -> (Vec<u32>, Vec<u32>, Vec<(u32, u32)>) {
        match *i {
            Instr::Copy { d, s } => (vec![s], vec![d], vec![]),
            Instr::Neg { d, a } | Instr::Not { d, a } | Instr::F1 { d, a, .. } => (vec![a], vec![d], vec![]),
            Instr::Bin { d, a, b, .. } | Instr::F2 { d, a, b, .. } => (vec![a, b], vec![d], vec![]),
            Instr::F3 { d, a, b, c, .. } => (vec![a, b, c], vec![d], vec![]),
            Instr::Noise { d } => (vec![], vec![d], vec![]),
            Instr::Note { d, k, i, .. } => (vec![k, i], vec![d], vec![]),
            Instr::Load { d, base, len, i } => (vec![i], vec![d], vec![(base, len)]),
            Instr::Store { base, len, i, s } => (vec![i, s], vec![], vec![(base, len)]),
            Instr::Fill { base, len, s } => (vec![s], vec![], vec![(base, len)]),
            Instr::Fft { re, im, len, .. } => (vec![], vec![], vec![(re, len), (im, len)]),
            Instr::Back { .. } | Instr::Jmp { .. } | Instr::End => (vec![], vec![], vec![]),
            Instr::Jz { c, .. } => (vec![c], vec![], vec![]),
            Instr::DelayRead { d, t, o } => (picked(o, vec![t]), vec![d], vec![]),
            Instr::DelayWrite { x, o } => (picked(o, vec![x]), vec![], vec![]),
            Instr::Filter { d, x, f, q, g, o, .. } => (picked(o, vec![x, f, q, g]), vec![d], vec![]),
            Instr::Adsr { d, a, dc, s, r, o } => (picked(o, vec![slot::GATE, a, dc, s, r]), vec![d], vec![]),
            Instr::EnvDone { d, o } => (picked(o, vec![]), vec![d], vec![]),
            Instr::SoundLen { d, t } | Instr::SoundFrames { d, t } | Instr::SoundRate { d, t } => (picked(t, vec![]), vec![d], vec![]),
            Instr::Sound { d, at, t, .. } => (picked(t, vec![at]), vec![d], vec![]),
            Instr::SoundAt { d, i, t, .. } => (picked(t, vec![i]), vec![d], vec![]),
        }
    }

    /// The registers read, with the one that picks the object when it is picked as the sound plays.
    fn picked(o: Obj, mut reads: Vec<u32>) -> Vec<u32> {
        reads.extend(o.i);
        reads
    }

    fn index_of<T: PartialEq>(all: &[T], x: &T) -> Result<i64, String> {
        all.iter().position(|y| y == x).map(|p| p as i64).ok_or_else(|| "a kind of instruction not compiled".to_string())
    }

    pub fn compile(prog: &Program) -> Result<Compiled, String> {
        let mut flags = settings::builder();
        flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
        flags.set("is_pic", "false").map_err(|e| e.to_string())?;
        flags.set("use_colocated_libcalls", "false").map_err(|e| e.to_string())?;
        let isa = cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
        let mut jb = JITBuilder::with_isa(isa, default_libcall_names());
        for (_, name, ptr, _, _) in helpers() {
            jb.symbol(name, ptr);
        }
        jb.symbol("floor", c_floor as *const u8);
        jb.symbol("ceil", c_ceil as *const u8);
        jb.symbol("trunc", c_trunc as *const u8);
        let mut module = JITModule::new(jb);
        // Arrays (in memory) and constants (presets nothing writes), across both parts.
        let mut memory: HashSet<u32> = HashSet::new();
        let mut written: HashSet<u32> = HashSet::new();
        for i in prog.init.iter().chain(&prog.code) {
            let (_, w, arrays) = uses(i);
            written.extend(w);
            for (base, len) in arrays {
                memory.extend(base..base + len);
            }
        }
        let consts: HashMap<u32, f64> =
            prog.presets.iter().filter(|(r, _)| !written.contains(r) && !memory.contains(r)).map(|&(r, v)| (r, v)).collect();
        let mut declared = HashMap::new();
        let init = build(&mut module, &mut declared, &prog.init, &consts, &memory, "init")?;
        let code = build(&mut module, &mut declared, &prog.code, &consts, &memory, "code")?;
        module.finalize_definitions().map_err(|e| e.to_string())?;
        // Safety: both were compiled with the signature `Code` gives.
        let (init, code) = unsafe {
            (
                std::mem::transmute::<*const u8, Code>(module.get_finalized_function(init)),
                std::mem::transmute::<*const u8, Code>(module.get_finalized_function(code)),
            )
        };
        Ok(Compiled { module: Some(module), init, code })
    }

    fn build(
        module: &mut JITModule,
        declared: &mut HashMap<H, FuncId>,
        code: &[Instr],
        consts: &HashMap<u32, f64>,
        memory: &HashSet<u32>,
        name: &str,
    ) -> Result<FuncId, String> {
        let ptr = module.target_config().pointer_type();
        let ty = |c: char| -> Type {
            match c {
                'P' => ptr,
                'I' => types::I32,
                _ => types::F64,
            }
        };
        let config = module.target_config();
        let mut ctx = module.make_context();
        for t in [ptr, ptr, ptr] {
            ctx.func.signature.params.push(AbiParam::new(t));
        }
        ctx.func.signature.params.push(AbiParam::new(types::F64));
        ctx.func.signature.returns.push(AbiParam::new(types::I32));
        let id = module.declare_function(name, Linkage::Local, &ctx.func.signature).map_err(|e| e.to_string())?;
        // The helpers it calls, declared once in the module.
        let mut refs: HashMap<H, FuncRef> = HashMap::new();
        for (h, hname, _, params, gives) in helpers() {
            let fid = match declared.get(&h) {
                Some(f) => *f,
                None => {
                    let mut sig = module.make_signature();
                    sig.params.extend(params.chars().map(|c| AbiParam::new(ty(c))));
                    if gives {
                        sig.returns.push(AbiParam::new(types::F64));
                    }
                    let f = module.declare_function(hname, Linkage::Import, &sig).map_err(|e| e.to_string())?;
                    declared.insert(h, f);
                    f
                }
            };
            refs.insert(h, module.declare_func_in_func(fid, &mut ctx.func));
        }
        // Where blocks start: the first instruction, every jump's target, and after every jump.
        let n = code.len();
        let mut leaders: BTreeSet<usize> = BTreeSet::from([0]);
        for (pc, i) in code.iter().enumerate() {
            match *i {
                Instr::Jz { to, .. } | Instr::Jmp { to } | Instr::Back { to } => {
                    leaders.insert(to as usize);
                    leaders.insert(pc + 1);
                }
                Instr::End => {
                    leaders.insert(pc + 1);
                }
                _ => {}
            }
        }
        // The registers it uses: variables, unless in memory or constant.
        let mut regs: BTreeSet<u32> = BTreeSet::new();
        let mut writes: BTreeSet<u32> = BTreeSet::new();
        for i in code {
            let (r, w, _) = uses(i);
            regs.extend(r.iter().chain(&w).filter(|x| !memory.contains(x) && !consts.contains_key(x)));
            writes.extend(w.into_iter().filter(|x| !memory.contains(x)));
        }
        let mut fctx = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let p = b.block_params(entry).to_vec();
        let (regs_ptr, ctx_ptr, sounds_ptr, rate) = (p[0], p[1], p[2], p[3]);
        let flags = MemFlagsData::trusted();
        let mut vars: HashMap<u32, Variable> = HashMap::new();
        for &r in &regs {
            let v = b.declare_var(types::F64);
            let x = b.ins().load(types::F64, flags, regs_ptr, (r as i64 * 8) as i32);
            b.def_var(v, x);
            vars.insert(r, v);
        }
        let status = b.declare_var(types::I32);
        let zero32 = b.ins().iconst(types::I32, DONE);
        b.def_var(status, zero32);
        let passes = b.declare_var(types::I64);
        let zero64 = b.ins().iconst(types::I64, 0);
        b.def_var(passes, zero64);
        let blocks: HashMap<usize, Block> = leaders.iter().filter(|&&pc| pc <= n).map(|&pc| (pc, b.create_block())).collect();
        let exit = b.create_block();
        let runaway = b.create_block();
        let target = |pc: usize| blocks[&pc];
        b.ins().jump(target(0), &[]);
        let read = |b: &mut FunctionBuilder, r: u32| -> Value {
            if let Some(v) = consts.get(&r) {
                b.ins().f64const(*v)
            } else if memory.contains(&r) {
                b.ins().load(types::F64, flags, regs_ptr, (r as i64 * 8) as i32)
            } else {
                b.use_var(vars[&r])
            }
        };
        let write = |b: &mut FunctionBuilder, r: u32, v: Value| {
            if memory.contains(&r) {
                b.ins().store(flags, v, regs_ptr, (r as i64 * 8) as i32);
            } else {
                b.def_var(vars[&r], v);
            }
        };
        let call = |b: &mut FunctionBuilder, h: H, args: &[Value]| -> Option<Value> {
            let c = b.ins().call(refs[&h], args);
            b.inst_results(c).first().copied()
        };
        let int = |b: &mut FunctionBuilder, x: i64| b.ins().iconst(types::I32, x);
        // The address of place `i` of the array at `base`, `len` long, as `vm::place` finds it: the
        // whole number below `i`, round past the end; the first place when `i` is not a number.
        let index = |b: &mut FunctionBuilder, len: u32, i: Value| -> Value {
            let a = b.ins().fabs(i);
            let inf = b.ins().f64const(f64::INFINITY);
            let finite = b.ins().fcmp(FloatCC::LessThan, a, inf);
            let fl = b.ins().floor(i);
            let n = b.ins().fcvt_to_sint_sat(types::I64, fl);
            let r = b.ins().srem_imm_s(n, len as i64);
            let neg = b.ins().icmp_imm_s(IntCC::SignedLessThan, r, 0);
            let up = b.ins().iadd_imm_s(r, len as i64);
            let r = b.ins().select(neg, up, r);
            let zero = b.ins().iconst(types::I64, 0);
            b.ins().select(finite, r, zero)
        };
        let place = |b: &mut FunctionBuilder, base: u32, len: u32, i: Value| -> Value {
            let k = index(b, len, i);
            let k = b.ins().iadd_imm_s(k, base as i64);
            let off = b.ins().imul_imm_s(k, 8);
            let off = if ptr == types::I64 { off } else { b.ins().ireduce(ptr, off) };
            b.ins().iadd(regs_ptr, off)
        };
        // Which state object: a number, or picked as the sound plays (as `vm::which` does).
        let object = |b: &mut FunctionBuilder, o: Obj| -> Value {
            match o.i {
                None => b.ins().iconst(types::I32, o.first as i64),
                Some(r) => {
                    let iv = read(b, r);
                    let k = index(b, o.count as u32, iv);
                    let k = b.ins().iadd_imm_s(k, o.first as i64);
                    b.ins().ireduce(types::I32, k)
                }
            }
        };
        let truth = |b: &mut FunctionBuilder, c: Value| {
            let (one, zero) = (b.ins().f64const(1.0), b.ins().f64const(0.0));
            b.ins().select(c, one, zero)
        };
        let mut open = false;
        for (pc, i) in code.iter().enumerate() {
            if let Some(&blk) = blocks.get(&pc) {
                if open {
                    b.ins().jump(blk, &[]);
                }
                b.switch_to_block(blk);
                open = true;
            }
            match *i {
                Instr::Copy { d, s } => {
                    let v = read(&mut b, s);
                    write(&mut b, d, v);
                }
                Instr::Neg { d, a } => {
                    let x = read(&mut b, a);
                    let v = b.ins().fneg(x);
                    write(&mut b, d, v);
                }
                Instr::Not { d, a } => {
                    let x = read(&mut b, a);
                    let z = b.ins().f64const(0.0);
                    let c = b.ins().fcmp(FloatCC::Equal, x, z);
                    let v = truth(&mut b, c);
                    write(&mut b, d, v);
                }
                Instr::Bin { op, d, a, b: rb } => {
                    let (x, y) = (read(&mut b, a), read(&mut b, rb));
                    let cmp = |cc| Some(cc);
                    let cc = match op {
                        BinOp::Lt => cmp(FloatCC::LessThan),
                        BinOp::Le => cmp(FloatCC::LessThanOrEqual),
                        BinOp::Gt => cmp(FloatCC::GreaterThan),
                        BinOp::Ge => cmp(FloatCC::GreaterThanOrEqual),
                        BinOp::Eq => cmp(FloatCC::Equal),
                        BinOp::Ne => cmp(FloatCC::NotEqual),
                        _ => None,
                    };
                    let v = match (op, cc) {
                        (_, Some(cc)) => {
                            let c = b.ins().fcmp(cc, x, y);
                            truth(&mut b, c)
                        }
                        (BinOp::Add, _) => b.ins().fadd(x, y),
                        (BinOp::Sub, _) => b.ins().fsub(x, y),
                        (BinOp::Mul, _) => b.ins().fmul(x, y),
                        (BinOp::Div, _) => b.ins().fdiv(x, y),
                        (BinOp::Mod, _) => {
                            // y == 0 ? 0 : x - y * floor(x / y)
                            let q = b.ins().fdiv(x, y);
                            let fl = b.ins().floor(q);
                            let t = b.ins().fmul(y, fl);
                            let r = b.ins().fsub(x, t);
                            let z = b.ins().f64const(0.0);
                            let by_zero = b.ins().fcmp(FloatCC::Equal, y, z);
                            b.ins().select(by_zero, z, r)
                        }
                        (BinOp::And | BinOp::Or, _) => {
                            let z = b.ins().f64const(0.0);
                            let (xa, ya) = (b.ins().fcmp(FloatCC::NotEqual, x, z), b.ins().fcmp(FloatCC::NotEqual, y, z));
                            let c = if op == BinOp::And { b.ins().band(xa, ya) } else { b.ins().bor(xa, ya) };
                            truth(&mut b, c)
                        }
                        _ => {
                            let o = int(&mut b, index_of(&BinOp::ALL, &op)?);
                            call(&mut b, H::Bin, &[o, x, y]).unwrap()
                        }
                    };
                    write(&mut b, d, v);
                }
                Instr::F1 { f, d, a } => {
                    let x = read(&mut b, a);
                    // The exact ones in native instructions, in the order Rust works them out;
                    // the rest by Rust itself.
                    let c = |b: &mut FunctionBuilder, v: f64| b.ins().f64const(v);
                    let wrap = |b: &mut FunctionBuilder, x: Value| {
                        let fl = b.ins().floor(x);
                        b.ins().fsub(x, fl)
                    };
                    let v = match f {
                        F1::Abs => b.ins().fabs(x),
                        F1::Floor => b.ins().floor(x),
                        F1::Ceil => b.ins().ceil(x),
                        F1::Trunc => b.ins().trunc(x),
                        F1::Sqrt => b.ins().sqrt(x),
                        F1::Wrap => wrap(&mut b, x),
                        F1::Saw => {
                            let w = wrap(&mut b, x);
                            let two = c(&mut b, 2.0);
                            let one = c(&mut b, 1.0);
                            let t = b.ins().fmul(two, w);
                            b.ins().fsub(t, one)
                        }
                        F1::Square => {
                            let w = wrap(&mut b, x);
                            let half = c(&mut b, 0.5);
                            let low = b.ins().fcmp(FloatCC::LessThan, w, half);
                            let (one, minus) = (c(&mut b, 1.0), c(&mut b, -1.0));
                            b.ins().select(low, one, minus)
                        }
                        F1::Tri => {
                            let w = wrap(&mut b, x);
                            let half = c(&mut b, 0.5);
                            let d0 = b.ins().fsub(w, half);
                            let ab = b.ins().fabs(d0);
                            let four = c(&mut b, 4.0);
                            let t = b.ins().fmul(four, ab);
                            let one = c(&mut b, 1.0);
                            b.ins().fsub(one, t)
                        }
                        F1::Fold => {
                            // 1 - |4 * wrap((x + 1) / 4) - 2|
                            let one = c(&mut b, 1.0);
                            let four = c(&mut b, 4.0);
                            let two = c(&mut b, 2.0);
                            let s1 = b.ins().fadd(x, one);
                            let q = b.ins().fdiv(s1, four);
                            let w = wrap(&mut b, q);
                            let t = b.ins().fmul(four, w);
                            let t = b.ins().fsub(t, two);
                            let ab = b.ins().fabs(t);
                            b.ins().fsub(one, ab)
                        }
                        _ => {
                            let fi = int(&mut b, index_of(&F1::ALL, &f)?);
                            call(&mut b, H::F1, &[fi, x]).unwrap()
                        }
                    };
                    write(&mut b, d, v);
                }
                Instr::F2 { f, d, a, b: rb } => {
                    let fi = int(&mut b, index_of(&F2::ALL, &f)?);
                    let (x, y) = (read(&mut b, a), read(&mut b, rb));
                    let v = call(&mut b, H::F2, &[fi, x, y]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::F3 { f, d, a, b: rb, c } => {
                    let (x, y, z) = (read(&mut b, a), read(&mut b, rb), read(&mut b, c));
                    let v = if f == F3::Mix {
                        // x + (y - x) * z
                        let dyx = b.ins().fsub(y, x);
                        let t = b.ins().fmul(dyx, z);
                        b.ins().fadd(x, t)
                    } else {
                        let fi = int(&mut b, index_of(&F3::ALL, &f)?);
                        call(&mut b, H::F3, &[fi, x, y, z]).unwrap()
                    };
                    write(&mut b, d, v);
                }
                Instr::Noise { d } => {
                    let v = call(&mut b, H::Noise, &[ctx_ptr]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::Note { what, d, k, i } => {
                    let w = int(&mut b, index_of(&NoteWhat::ALL, &what)?);
                    let (kv, iv) = (read(&mut b, k), read(&mut b, i));
                    let v = call(&mut b, H::Note, &[ctx_ptr, w, kv, iv]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::Load { d, base, len, i } => {
                    let iv = read(&mut b, i);
                    let at = place(&mut b, base, len, iv);
                    let v = b.ins().load(types::F64, flags, at, 0);
                    write(&mut b, d, v);
                }
                Instr::Store { base, len, i, s } => {
                    let (iv, sv) = (read(&mut b, i), read(&mut b, s));
                    let at = place(&mut b, base, len, iv);
                    b.ins().store(flags, sv, at, 0);
                }
                Instr::Fill { base, len, s } => {
                    let (bs, ln) = (int(&mut b, base as i64), int(&mut b, len as i64));
                    let sv = read(&mut b, s);
                    call(&mut b, H::Fill, &[regs_ptr, bs, ln, sv]);
                }
                Instr::Fft { re, im, len, inverse } => {
                    let args = [re as i64, im as i64, len as i64, inverse as i64].map(|x| int(&mut b, x));
                    call(&mut b, H::Fft, &[ctx_ptr, args[0], args[1], args[2], args[3]]);
                }
                Instr::Back { to } => {
                    let c = b.use_var(passes);
                    let c = b.ins().iadd_imm_s(c, 1);
                    b.def_var(passes, c);
                    let over = b.ins().icmp_imm_s(IntCC::SignedGreaterThan, c, MOST_LOOP_PASSES as i64);
                    b.ins().brif(over, runaway, &[], target(to as usize), &[]);
                    open = false;
                }
                Instr::Jz { c, to } => {
                    let x = read(&mut b, c);
                    let z = b.ins().f64const(0.0);
                    let is_zero = b.ins().fcmp(FloatCC::Equal, x, z);
                    b.ins().brif(is_zero, target(to as usize), &[], target(pc + 1), &[]);
                    open = false;
                }
                Instr::Jmp { to } => {
                    b.ins().jump(target(to as usize), &[]);
                    open = false;
                }
                Instr::DelayRead { d, o, t } => {
                    let ov = object(&mut b, o);
                    let tv = read(&mut b, t);
                    let v = call(&mut b, H::DelayRead, &[ctx_ptr, ov, tv, rate]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::DelayWrite { o, x } => {
                    let ov = object(&mut b, o);
                    let xv = read(&mut b, x);
                    call(&mut b, H::DelayWrite, &[ctx_ptr, ov, xv]);
                }
                Instr::Filter { mode, d, o, x, f, q, g } => {
                    let m = int(&mut b, index_of(&FilterMode::ALL, &mode)?);
                    let ov = object(&mut b, o);
                    let (xv, fv, qv, gv) = (read(&mut b, x), read(&mut b, f), read(&mut b, q), read(&mut b, g));
                    let v = call(&mut b, H::Filter, &[ctx_ptr, m, ov, xv, fv, qv, gv, rate]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::Adsr { d, o, a, dc, s, r } => {
                    let ov = object(&mut b, o);
                    let gate = read(&mut b, slot::GATE);
                    let (av, dv, sv, rv) = (read(&mut b, a), read(&mut b, dc), read(&mut b, s), read(&mut b, r));
                    let v = call(&mut b, H::Adsr, &[ctx_ptr, ov, gate, av, dv, sv, rv, rate]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::EnvDone { d, o } => {
                    let ov = object(&mut b, o);
                    let v = call(&mut b, H::EnvDone, &[ctx_ptr, ov]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::Sound { ch, d, t, at } => {
                    let (tv, cv) = (object(&mut b, t), int(&mut b, index_of(&Channel::ALL, &ch)?));
                    let av = read(&mut b, at);
                    let v = call(&mut b, H::Sound, &[sounds_ptr, tv, cv, av]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::SoundAt { ch, d, t, i } => {
                    let (tv, cv) = (object(&mut b, t), int(&mut b, index_of(&Channel::ALL, &ch)?));
                    let iv = read(&mut b, i);
                    let v = call(&mut b, H::SoundAt, &[sounds_ptr, tv, cv, iv]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::SoundLen { d, t } | Instr::SoundFrames { d, t } | Instr::SoundRate { d, t } => {
                    let h = match i {
                        Instr::SoundLen { .. } => H::SoundLen,
                        Instr::SoundFrames { .. } => H::SoundFrames,
                        _ => H::SoundRate,
                    };
                    let tv = object(&mut b, t);
                    let v = call(&mut b, h, &[sounds_ptr, tv]).unwrap();
                    write(&mut b, d, v);
                }
                Instr::End => {
                    let e = int(&mut b, ENDED);
                    b.def_var(status, e);
                    b.ins().jump(exit, &[]);
                    open = false;
                }
            }
        }
        // Past the last instruction (or a jump there): done.
        if let Some(&blk) = blocks.get(&n) {
            if open {
                b.ins().jump(blk, &[]);
            }
            b.switch_to_block(blk);
            open = true;
        }
        if open {
            b.ins().jump(exit, &[]);
        }
        b.switch_to_block(runaway);
        let r = int(&mut b, RUNAWAY);
        b.def_var(status, r);
        b.ins().jump(exit, &[]);
        // The way out: what was written back into the registers.
        b.switch_to_block(exit);
        for &r in &writes {
            let v = b.use_var(vars[&r]);
            b.ins().store(flags, v, regs_ptr, (r as i64 * 8) as i32);
        }
        let s = b.use_var(status);
        b.ins().return_(&[s]);
        b.seal_all_blocks();
        b.finalize(config);
        module.define_function(id, &mut ctx).map_err(|e| format!("{e:?}"))?;
        module.clear_context(&mut ctx);
        Ok(id)
    }
}
