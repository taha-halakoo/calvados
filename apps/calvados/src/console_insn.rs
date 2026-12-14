//! Instructions of the console's processor (Zen 2) that Rosetta does not have, done here,
//! as larp's `console_insn` does on PCs without them: `clwb`, `clzero`, `monitorx`,
//! `mwaitx`, `rdpru`, `rdpid`, and SSE4a's `extrq`/`insertq`.
//!
//! Under Rosetta 2, mutating executable code pages at runtime while multiple threads run
//! triggers `TranslationCacheJit.cpp:197 handle_jit_breakpoint`. Therefore [`prepatch`]
//! statically rewrites all 12-byte `clzero` loops and known `clwb` sites *before* title
//! entry (and [`crate::patch::seal`] restores `PROT_READ | PROT_EXEC`), while any
//! remaining runtime `SIGILL` in [`emulate`] is handled purely on the thread's saved
//! register state without modifying live code pages.

use std::sync::Mutex;

type Thread = libc::__darwin_x86_thread_state64;
type Float = libc::__darwin_x86_float_state64;

/// Pre-patches all exact 12-byte `CLZERO` loops, `CLWB`/`CLFLUSHOPT`, `MONITORX`, and
/// `MWAITX` instructions in the title's executable sections *before* any title code runs so
/// Rosetta 2 never encounters runtime self-modifying code.
pub fn prepatch(exe: &crate::modules::Module) {
    const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
    let mut clzero_patched = 0usize;
    let mut clwb_patched = 0usize;
    let mut wait_patched = 0usize;

    for s in &exe.m.info.sections {
        if s.characteristics & SCN_MEM_EXECUTE == 0 {
            continue;
        }
        let sec_start = exe.m.at(s.rva);
        let sec_len = (s.virtual_size as usize).min(exe.m.size.saturating_sub(s.rva as usize));
        if sec_len < 3 {
            continue;
        }
        // SAFETY: mapped executable section of `exe`, single-threaded before title entry.
        let bytes = unsafe { std::slice::from_raw_parts(sec_start as *const u8, sec_len) };

        let mut i = 0usize;
        while i < sec_len {
            // 1. Exact 12-byte CLZERO loop:
            //    clzero (0F 01 FC); add rax, 0x40 (48 83 C0 40); cmp rax, rN (48/4C 39 /r); jb -12 (72 F4)
            if i + 12 <= sec_len
                && bytes[i] == 0x0f
                && bytes[i + 1] == 0x01
                && bytes[i + 2] == 0xfc
                && bytes[i + 3..i + 7] == [0x48, 0x83, 0xc0, 0x40]
                && bytes[i + 7] & 0xfb == 0x48
                && bytes[i + 8] == 0x39
                && bytes[i + 9] >> 6 == 3
                && bytes[i + 9] & 7 == 0
                && bytes[i + 10] == 0x72
                && bytes[i + 11] as i8 == -12
            {
                let limit = bytes[i + 9] >> 3 & 7 | (bytes[i + 7] & 4) << 1;
                if limit != 0 {
                    let rip = sec_start + i;
                    if let Ok(stub) = clzero_stub(rip, [bytes[i + 7], bytes[i + 8], bytes[i + 9]], limit) {
                        let rel = (stub as i64 - (rip as i64 + 5)) as i32;
                        let mut call = [0x90u8; 12];
                        call[0] = 0xe8;
                        call[1..5].copy_from_slice(&rel.to_le_bytes());
                        // SAFETY: mapped `.text` before any title thread runs.
                        unsafe { crate::patch::write_pre_entry(rip, &call) };
                        clzero_patched += 1;
                        i += 12;
                        continue;
                    }
                }
            }

            // 2. MONITORX (0F 01 FA) -> 3-byte NOP; MWAITX (0F 01 FB) -> PAUSE + NOP.
            if i + 3 <= sec_len && bytes[i] == 0x0f && bytes[i + 1] == 0x01 {
                if bytes[i + 2] == 0xfa {
                    // SAFETY: mapped `.text` before entry.
                    unsafe { crate::patch::write_pre_entry(sec_start + i, &[0x0f, 0x1f, 0x00]) };
                    wait_patched += 1;
                    i += 3;
                    continue;
                }
                if bytes[i + 2] == 0xfb {
                    // SAFETY: mapped `.text` before entry.
                    unsafe { crate::patch::write_pre_entry(sec_start + i, &[0xf3, 0x90, 0x90]) };
                    wait_patched += 1;
                    i += 3;
                    continue;
                }
            }

            // 3. CLWB (`66 [REX] 0F AE /6`) and CLFLUSHOPT (`66 [REX] 0F AE /7`) with memory operand.
            if bytes[i] == 0x66 && i + 4 <= sec_len {
                let mut probe = [0u8; 16];
                let avail = (sec_len - i).min(16);
                probe[..avail].copy_from_slice(&bytes[i..i + avail]);
                if let Some(len) = writeback_len(&probe)
                    && len <= avail
                {
                    let nops = vec![0x90u8; len];
                    // SAFETY: verified CLWB/CLFLUSHOPT instruction in `.text` before entry.
                    unsafe { crate::patch::write_pre_entry(sec_start + i, &nops) };
                    clwb_patched += 1;
                    i += len;
                    continue;
                }
            }

            i += 1;
        }
    }

    if clzero_patched > 0 || clwb_patched > 0 || wait_patched > 0 {
        eprintln!(
            "calvados: console_insn: pre-patched {clzero_patched} CLZERO loop(s), {clwb_patched} CLWB/CLFLUSHOPT, {wait_patched} MONITORX/MWAITX before entry"
        );
    }
}

/// Does the instruction at the thread's `rip` in the title's code, if it is one of the
/// console's; true when the thread may go on.
pub fn emulate(ss: &mut Thread, fs: &mut Float) -> bool {
    let rip = ss.__rip as usize;
    if crate::modules::module_at(rip).is_none() {
        return false;
    }
    // 16 bytes, but none past the instruction's page unless the next is the title's too.
    let room = if crate::modules::module_at((rip & !0xfff) + 0x1000).is_some() { 16 } else { (0x1000 - (rip & 0xfff)).min(16) };
    let mut code = [0u8; 16];
    // SAFETY: `room` bytes of the title's mapped code at the faulting instruction.
    unsafe { std::ptr::copy_nonoverlapping(rip as *const u8, code.as_mut_ptr(), room) };
    if let Some(len) = writeback_len(&code) {
        return once(rip, len, &[], "CLWB/CLFLUSHOPT", "a no-op (memory is coherent on the Mac)", ss);
    }
    match code[..3] {
        [0x0f, 0x01, 0xfc] => return clzero(rip, &code, ss),
        [0x0f, 0x01, 0xfa] => return once(rip, 3, &[0x0f, 0x1f, 0x00], "MONITORX", "a no-op (a wait hint)", ss),
        [0x0f, 0x01, 0xfb] => return once(rip, 3, &[0xf3, 0x90, 0x90], "MWAITX", "a PAUSE (a wait hint)", ss),
        [0x0f, 0x01, 0xfd] => {
            // rdpru: ecx 0 the MPERF count, 1 APERF: a count of the clock either way.
            // SAFETY: a plain clock read.
            let t = unsafe { libc::mach_absolute_time() };
            ss.__rax = t & 0xffff_ffff;
            ss.__rdx = t >> 32;
            ss.__rip += 3;
            return true;
        }
        _ => {}
    }
    // rdpid r64: F3 [REX] 0F C7 /7 (register form): the processor's number, 0.
    let at = usize::from(code[1] & 0xf0 == 0x40);
    if code[0] == 0xf3 && code[1 + at] == 0x0f && code[2 + at] == 0xc7 && code[3 + at] >> 6 == 3 && code[3 + at] >> 3 & 7 == 7 {
        let reg = code[3 + at] & 7 | if at == 1 { (code[1] & 1) << 3 } else { 0 };
        *gpr(ss, reg) = 0;
        ss.__rip += 4 + at as u64;
        return true;
    }
    if let Some(len) = sse4a(&code, fs) {
        ss.__rip += len as u64;
        return true;
    }
    false
}

/// Length of CLWB (`66 [REX] 0F AE /6`) or CLFLUSHOPT (`/7`) with a memory operand.
fn writeback_len(code: &[u8; 16]) -> Option<usize> {
    let mut i = 0;
    if code[i] != 0x66 {
        return None;
    }
    i += 1;
    if (0x40..=0x4f).contains(&code[i]) {
        i += 1;
    }
    if code[i] != 0x0f || code[i + 1] != 0xae {
        return None;
    }
    i += 2;
    let modrm = code[i];
    let (md, reg, rm) = (modrm >> 6, modrm >> 3 & 7, modrm & 7);
    if md == 3 || !(reg == 6 || reg == 7) {
        return None;
    }
    i += 1;
    let mut disp = match md {
        1 => 1,
        2 => 4,
        _ => 0,
    };
    if rm == 4 {
        let sib = code[i];
        i += 1;
        if md == 0 && sib & 7 == 5 {
            disp = 4;
        }
    } else if md == 0 && rm == 5 {
        disp = 4;
    }
    Some(i + disp)
}

/// Instructions emulated at runtime (their addresses), logged once for the first few.
static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Emulates a no-op / hint console instruction purely on `ss` without modifying live code
/// pages (avoiding Rosetta 2 `TranslationCacheJit.cpp:197 handle_jit_breakpoint` crashes).
fn once(rip: usize, len: usize, _with: &[u8], name: &str, now: &str, ss: &mut Thread) -> bool {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.contains(&rip) {
        seen.push(rip);
        if seen.len() <= 12 {
            eprintln!("calvados: {name} at {} emulated as {now} (no live code write)", crate::modules::describe(rip));
        }
    }
    ss.__rip += len as u64;
    true
}

/// `clzero`: any loop not caught by [`prepatch`] is emulated across the full range on `ss`
/// without modifying live `.text` pages; a standalone `clzero` zeroes its 64-byte line.
fn clzero(rip: usize, code: &[u8; 16], ss: &mut Thread) -> bool {
    // clzero; add rax, 0x40 (48 83 C0 40); cmp rax, rN (REX.W[+R] 39 /r, rm rax); jb top.
    let looped = code[3..7] == [0x48, 0x83, 0xc0, 0x40]
        && code[7] & 0xfb == 0x48
        && code[8] == 0x39
        && code[9] >> 6 == 3
        && code[9] & 7 == 0
        && code[10] == 0x72
        && code[11] as i8 == -12;
    if looped {
        let limit = code[9] >> 3 & 7 | (code[7] & 4) << 1;
        if limit != 0 {
            let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
            if !seen.contains(&rip) {
                seen.push(rip);
                if seen.len() <= 12 {
                    eprintln!(
                        "calvados: CLZERO loop at {} emulated in-place (no live code write)",
                        crate::modules::describe(rip)
                    );
                }
            }
            drop(seen);
            let (start, end) = (ss.__rax, *gpr(ss, limit));
            let lines = if start < end { (end - start).div_ceil(64) } else { 1 };
            // SAFETY: the lines the title's loop zeroes, its own memory.
            unsafe { std::ptr::write_bytes((start & !63) as *mut u8, 0, (lines * 64) as usize) };
            ss.__rax = start + lines * 64;
            set_cmp_flags(ss, ss.__rax, end);
            ss.__rip += 12;
            return true;
        }
    }
    // SAFETY: the line at rax the title zeroes, its own memory.
    unsafe { std::ptr::write_bytes((ss.__rax & !63) as *mut u8, 0, 64) };
    ss.__rip += 3;
    true
}

/// A stub near the title doing `do { clzero [rax]; rax += 64 } while (rax < limit)`:
/// `cmp` is the loop's own (`cmp rax, limit`), for the flags it leaves.
fn clzero_stub(near: usize, cmp: [u8; 3], limit: u8) -> Result<usize, crate::patch::Refused> {
    static STUBS: Mutex<Vec<(u8, usize)>> = Mutex::new(Vec::new());
    let mut stubs = STUBS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(_, s)) = stubs.iter().find(|s| s.0 == limit) {
        return Ok(s);
    }
    // mov rcx, limit: REX.W[+R] 89 /r (reg limit, rm rcx).
    let mov_rcx = [0x48 | (limit >> 3) << 2, 0x89, 0xc1 | (limit & 7) << 3];
    let mut code = Vec::new();
    code.extend_from_slice(&[0x51, 0x57, 0x52]); // push rcx; push rdi; push rdx
    code.extend_from_slice(&mov_rcx); // mov rcx, limit
    code.extend_from_slice(&[0x48, 0x29, 0xc1]); // sub rcx, rax
    code.extend_from_slice(&[0x76, 0x0a]); // jbe one (rax >= limit: one line)
    code.extend_from_slice(&[0x48, 0x83, 0xc1, 0x3f]); // add rcx, 63
    code.extend_from_slice(&[0x48, 0xc1, 0xe9, 0x06]); // shr rcx, 6
    code.extend_from_slice(&[0xeb, 0x05]); // jmp go
    code.extend_from_slice(&[0xb9, 0x01, 0x00, 0x00, 0x00]); // one: mov ecx, 1
    code.extend_from_slice(&[0x48, 0x89, 0xca]); // go: mov rdx, rcx
    code.extend_from_slice(&[0x48, 0xc1, 0xe2, 0x06]); // shl rdx, 6
    code.extend_from_slice(&[0x48, 0x89, 0xc7]); // mov rdi, rax
    code.extend_from_slice(&[0x48, 0x83, 0xe7, 0xc0]); // and rdi, -64
    code.extend_from_slice(&[0x48, 0xc1, 0xe1, 0x03]); // shl rcx, 3 (qwords)
    code.extend_from_slice(&[0x50, 0x31, 0xc0]); // push rax; xor eax, eax
    code.extend_from_slice(&[0xfc, 0xf3, 0x48, 0xab]); // cld; rep stosq
    code.extend_from_slice(&[0x58]); // pop rax
    code.extend_from_slice(&[0x48, 0x01, 0xd0]); // add rax, rdx
    code.extend_from_slice(&cmp); // cmp rax, limit (the loop's own)
    code.extend_from_slice(&[0x5a, 0x5f, 0x59, 0xc3]); // pop rdx; pop rdi; pop rcx; ret
    let s = crate::patch::near(near, code.len())?;
    // SAFETY: our own executable memory, just taken, of the code's length.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), s as *mut u8, code.len()) };
    stubs.push((limit, s));
    Ok(s)
}

/// The general register numbered `n` as instructions encode it.
fn gpr(ss: &mut Thread, n: u8) -> &mut u64 {
    match n & 15 {
        0 => &mut ss.__rax,
        1 => &mut ss.__rcx,
        2 => &mut ss.__rdx,
        3 => &mut ss.__rbx,
        4 => &mut ss.__rsp,
        5 => &mut ss.__rbp,
        6 => &mut ss.__rsi,
        7 => &mut ss.__rdi,
        8 => &mut ss.__r8,
        9 => &mut ss.__r9,
        10 => &mut ss.__r10,
        11 => &mut ss.__r11,
        12 => &mut ss.__r12,
        13 => &mut ss.__r13,
        14 => &mut ss.__r14,
        _ => &mut ss.__r15,
    }
}

/// The flags `cmp a, b` leaves (CF, PF, AF, ZF, SF, OF).
fn set_cmp_flags(ss: &mut Thread, a: u64, b: u64) {
    let r = a.wrapping_sub(b);
    let flags = u64::from(a < b)
        | u64::from((r as u8).count_ones() % 2 == 0) << 2
        | ((a ^ b ^ r) >> 4 & 1) << 4
        | u64::from(r == 0) << 6
        | (r >> 63) << 7
        | (((a ^ b) & (a ^ r)) >> 63) << 11;
    ss.__rflags = ss.__rflags & !0x8d5 | flags;
}

/// The 16 bytes of XMM register `n` in the saved float state (FXSAVE layout from +8:
/// XMM0 at +168).
fn xmm(fs: &mut Float, n: usize) -> &mut [u64; 2] {
    // SAFETY: XMM0-15 lie at +168 + 16 n in the float state, 16-byte rows.
    unsafe { &mut *((fs as *mut Float as *mut u8).add(168 + 16 * n) as *mut [u64; 2]) }
}

/// SSE4a's `extrq`/`insertq` (register forms) on the saved XMM registers; their length.
fn sse4a(code: &[u8; 16], fs: &mut Float) -> Option<usize> {
    let prefix = code[0];
    let (rex, at) = if code[1] & 0xf0 == 0x40 { (code[1], 2) } else { (0, 1) };
    if !matches!(prefix, 0x66 | 0xf2) || code[at] != 0x0f || !matches!(code[at + 1], 0x78 | 0x79) {
        return None;
    }
    let modrm = code[at + 2];
    if modrm >> 6 != 3 {
        return None;
    }
    let dst = usize::from(modrm >> 3 & 7 | (rex & 4) << 1);
    let src = usize::from(modrm & 7 | (rex & 1) << 3);
    let immediate = code[at + 1] == 0x78;
    let (fields, len) = if immediate {
        ((code[at + 3], code[at + 4]), at + 5)
    } else {
        // extrq reads its fields from src's low half, insertq from its high.
        let f = if prefix == 0x66 { xmm(fs, src)[0] } else { xmm(fs, src)[1] };
        ((f as u8, (f >> 8) as u8), at + 3)
    };
    let (n, at_bit) = (u32::from(fields.0 & 63), u32::from(fields.1 & 63));
    let bits = if n == 0 { 64 } else { n };
    let mask = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
    if prefix == 0x66 {
        if immediate && modrm >> 3 & 7 != 0 {
            return None;
        }
        let target = if immediate { src } else { dst };
        let r = xmm(fs, target);
        r[0] = (r[0] >> at_bit) & mask;
    } else {
        let value = (xmm(fs, src)[0] & mask) << at_bit;
        let r = xmm(fs, dst);
        r[0] = r[0] & !(mask << at_bit) | value;
    }
    Some(len)
}
