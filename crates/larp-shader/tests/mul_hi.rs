//! The high dword of a 32 × 32-bit product (`s_mul_hi_u32`, `s_mul_hi_i32`,
//! `v_mul_hi_*`) and the 64-bit multiply-add (`v_mad_u64_u32`). On macOS they are made
//! from 32-bit operations only: D3DMetal's converter to Metal aborts the process on DXIL's
//! two-output multiply (`binaryWithTwoOuts`, `IMul` 41 and `UMul` 42), and D3DMetal lowers
//! a 64-bit multiply into one. [`model`] checks the arithmetic of the instructions made.
//!
//! DXIL keeps function names bit-packed, so this test cannot see which
//! multiply was emitted; the converter can. `LARP_MUL_HI_DXIL` names a file for
//! the container, and `scripts/calvados-tests.sh` converts it with
//! `apps/calvados/spikes/metal_ir_convert.c` and the D3DMetal Calvados loads.

use larp_shader::dxbc::Container;
use larp_shader::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};
use larp_shader::{emit, io, ir, resource, structure};

// On macOS the validator's loader (`LoadLibraryW`, `GetProcAddress`) is Calvados's
// (`apps/calvados/src/gpu/platform.rs`); this test binary finds no validator.
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "win64" fn LoadLibraryW(_name: *const u16) -> usize {
    0
}

#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "win64" fn GetProcAddress(_module: usize, _name: *const u8) -> usize {
    0
}

const S_ENDPGM: u32 = 0xBF81_0000;
const S_MUL_HI_U32: u32 = 0x35;
const S_MUL_HI_I32: u32 = 0x36;
const S_ADD_U32: u32 = 0x00;

fn sop2(opcode: u32, dst: u32, src0: u32, src1: u32) -> u32 {
    0x8000_0000 | opcode << 23 | dst << 16 | src1 << 8 | src0
}

fn s_mov_b32(sdst: u32, src0: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | 0x03 << 8 | src0
}

fn s_load_dwordx4(dst: u32, base: u32) -> [u32; 2] {
    [0x3D << 26 | 0x02 << 18 | dst << 6 | (base >> 1), 125 << 25]
}

fn v_mov(dst: u32, src: u32) -> u32 {
    0x7E00_0200 | dst << 17 | src
}

/// `v_mad_u64_u32 v[vdst:vdst+1], s[sdst], src0, src1, src2[64]` (VOP3B).
fn v_mad_u64_u32(vdst: u32, sdst: u32, src0: u32, src1: u32, src2: u32) -> [u32; 2] {
    [0x35 << 26 | 0x176 << 16 | sdst << 8 | vdst, src0 | src1 << 9 | src2 << 18]
}

/// A compute program storing the low word of `s0 * s1 + (mul_hi_u32(s0, s1) +
/// mul_hi_i32(s2, s3), mul_hi_i32(s2, s3))` (four root constants: `v_mad_u64_u32` with the
/// high words as its 64-bit addend) through a raw buffer view.
fn program() -> Vec<u8> {
    let mut words = vec![s_mov_b32(5, 0x80)];
    words.extend_from_slice(&s_load_dwordx4(8, 4));
    words.push(sop2(S_MUL_HI_U32, 6, 0, 1));
    words.push(sop2(S_MUL_HI_I32, 7, 2, 3));
    words.push(sop2(S_ADD_U32, 6, 6, 7));
    words.push(v_mov(1, 0));
    // vcc_lo (106) takes the carry out.
    words.extend(v_mad_u64_u32(0, 106, 257, 1, 6));
    // buffer_store_dword v0, off, s[8:11], 0
    words.extend([0x38 << 26 | 0x1C << 18, 0x80 << 24 | (8 >> 2) << 16]);
    words.push(S_ENDPGM);
    let native = NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 4,
        layout: vec![
            RootParam { root: RootType::Constants, table_offset_dwords: 0, sgprs: 4, base_register: 0, user_data: 0, slot: 0 },
            RootParam { root: RootType::Table, table_offset_dwords: 0, sgprs: 1, base_register: 0, user_data: 4, slot: 1 },
        ],
        used: vec![UsedResource {
            kind: ResourceType::Uav,
            root: RootType::Table,
            table_offset_dwords: 0,
            lower_bound: 0,
            stride: 0,
            dwords: 4,
            user_data: 4,
            slot: 1,
        }],
        io: StageIo::Cs(ComputeIo { rsrc2: 5 << 1, threads: [1, 1, 1] }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    };
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let io = io::raise(&p, &native).expect("io::raise");
    let c = Container { digest: [0; 16], version: (0, 0), size: 0, parts: Vec::new(), raw: &[] };
    emit::emit(&c, &native, &p, &st, &io, &res).expect("emit").dxil
}

#[test]
fn mul_hi_translates_for_the_host() {
    let dxil = program();
    if let Some(path) = std::env::var_os("LARP_MUL_HI_DXIL") {
        std::fs::write(path, &dxil).expect("write the container");
    }
    if let Ok(mut v) = emit::validator::Validator::load(emit::validator::Validator::default_path().as_deref()) {
        let mut copy = dxil.clone();
        v.validate(&mut copy).unwrap_or_else(|e| panic!("DXIL validation failed: {e}"));
    }
}

/// The arithmetic of the instructions `emit` makes on macOS, step for step in 32-bit
/// words, against 64-bit arithmetic.
mod model {
    fn mul_hi_parts(a: u32, b: u32) -> u32 {
        let (a0, a1, b0, b1) = (a & 0xffff, a >> 16, b & 0xffff, b >> 16);
        let (p00, p01, p10, p11) =
            (a0.wrapping_mul(b0), a0.wrapping_mul(b1), a1.wrapping_mul(b0), a1.wrapping_mul(b1));
        let mid = (p00 >> 16).wrapping_add(p01 & 0xffff).wrapping_add(p10 & 0xffff);
        p11.wrapping_add(p01 >> 16).wrapping_add(p10 >> 16).wrapping_add(mid >> 16)
    }

    fn mul_hi_signed(a: u32, b: u32) -> u32 {
        let high = mul_hi_parts(a, b);
        let less_b = if (a as i32) < 0 { b } else { 0 };
        let less_a = if (b as i32) < 0 { a } else { 0 };
        high.wrapping_sub(less_b).wrapping_sub(less_a)
    }

    /// `v_mad_u64_u32`: the result's words and the carry out.
    fn mad(a: u32, b: u32, x: u64) -> (u32, u32, bool) {
        let (x_lo, x_hi) = (x as u32, (x >> 32) as u32);
        let lo = a.wrapping_mul(b).wrapping_add(x_lo);
        let low_carry = u32::from(lo < a.wrapping_mul(b));
        let hi = mul_hi_parts(a, b).wrapping_add(x_hi).wrapping_add(low_carry);
        let carry = hi < x_hi || (hi == x_hi && lo < x_lo);
        (lo, hi, carry)
    }

    fn values() -> Vec<u32> {
        let mut v = vec![0, 1, 2, 3, 0xffff, 0x1_0000, 0x1_0001, 0x7fff_ffff, 0x8000_0000, 0x8000_0001, 0xffff_fffe, 0xffff_ffff];
        let mut x = 0x9e37_79b9_u32;
        for _ in 0..500 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            v.push(x);
        }
        v
    }

    #[test]
    fn mul_hi_matches_64_bit_products() {
        for &a in &values() {
            for &b in &values() {
                assert_eq!(mul_hi_parts(a, b), ((u64::from(a) * u64::from(b)) >> 32) as u32, "u {a:#x} {b:#x}");
                let s = ((i64::from(a as i32) * i64::from(b as i32)) >> 32) as u32;
                assert_eq!(mul_hi_signed(a, b), s, "i {a:#x} {b:#x}");
            }
        }
    }

    #[test]
    fn mad_matches_64_bit_sums() {
        let vs = values();
        for &a in vs.iter().step_by(7) {
            for &b in vs.iter().step_by(5) {
                for &xl in vs.iter().step_by(11) {
                    for xh in [0u32, 1, 0x7fff_ffff, 0xffff_fffe, 0xffff_ffff] {
                        let x = u64::from(xh) << 32 | u64::from(xl);
                        let (r, over) = (u64::from(a) * u64::from(b)).overflowing_add(x);
                        assert_eq!(mad(a, b, x), (r as u32, (r >> 32) as u32, over), "{a:#x} {b:#x} {x:#x}");
                    }
                }
            }
        }
    }
}
