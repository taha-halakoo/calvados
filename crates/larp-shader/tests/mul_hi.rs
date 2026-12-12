//! The high dword of a 32 × 32-bit product (`s_mul_hi_u32`, `s_mul_hi_i32`,
//! `v_mul_hi_*`). On macOS it is a 64-bit product shifted down, not DXIL's
//! two-output multiply (`binaryWithTwoOuts`, `IMul` 41 and `UMul` 42), which
//! D3DMetal's converter to Metal aborts the process on.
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

/// A compute program storing `mul_hi_u32(s0, s1) + mul_hi_i32(s2, s3)`
/// (four root constants) through a raw buffer view.
fn program() -> Vec<u8> {
    let mut words = vec![s_mov_b32(5, 0x80)];
    words.extend_from_slice(&s_load_dwordx4(8, 4));
    words.push(sop2(S_MUL_HI_U32, 6, 0, 1));
    words.push(sop2(S_MUL_HI_I32, 7, 2, 3));
    words.push(sop2(S_ADD_U32, 6, 6, 7));
    words.push(v_mov(0, 6));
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
