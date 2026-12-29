//! Bounds, generation, null, and sentinel guards for the physics CCD pair-list worker pass
//! (`+0x573_7D0 -> +0x51C_3480 -> +0x2FE_AC0`, retail build `1.0.2.1`).
//!
//! During `phSimulator::Update`, worker tasks walk `g_phLevel`'s active-pair list without
//! holding `g_phLevelLock` or `g_pairMgrLock`. While the workers iterate, concurrent threads
//! can delete physics instances (`instTable[idx].inst = 0`, incrementing `gen`) and unlink
//! pairs (`word [pair + 0] = freeListHead`, possibly `0xFFFF`), causing `SEH 0xC0000005`
//! faults during intense pursuits/collisions (e.g. Act 3 4-star chases).
//!
//! Verifies all 17 exact retail byte anchors before installing 4 near jump stubs with atomic
//! rollback on failure. Enabled by default; set `LARP_CCD_PAIR_GUARD=0` to opt out.

use crate::detour::{self, absolute_jump};

/// Global `phLevelNew*` pointer RVA.
const PH_LEVEL_RVA: usize = 0xABB_F348;

// --- 1. Active-pair list walker (`+0x573_7D0`) -------------------------------------------------

const WALKER_ADVANCE_AT: usize = 0x573_81C;
const WALKER_ADVANCE: [u8; 7] = [0x89, 0xC1, 0x44, 0x29, 0xF1, 0x76, 0x16];

const WALKER_LOOP_AT: usize = 0x573_823;
const WALKER_LOOP: [u8; 22] = [
    0x0F, 0xB7, 0xD5, 0x48, 0x8D, 0x14, 0xD2, 0xC1, 0xE2, 0x04, 0xFF, 0xC9, 0x0F, 0xB7, 0x6C, 0x13,
    0x4E, 0x75, 0xED, 0x41, 0x89, 0xC6,
];

const WALKER_CALL_AT: usize = 0x573_839;
const WALKER_CALL: [u8; 21] = [
    0x0F, 0xB7, 0xC5, 0x48, 0x89, 0xF2, 0x48, 0x8D, 0x0C, 0xC0, 0xC1, 0xE1, 0x04, 0x48, 0x01, 0xD9,
    0xE8, 0x32, 0xFC, 0xC4, 0x04,
];

const WALKER_EPILOGUE_AT: usize = 0x573_86C;
const WALKER_EPILOGUE: [u8; 11] = [
    0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E, 0xC3,
];

// --- 2. CCD test (`+0x2FE_AC0`) ----------------------------------------------------------------

const CCD_HEAD_AT: usize = 0x2FE_B2D;
const CCD_HEAD: [u8; 27] = [
    0x49, 0x89, 0xD2, 0x8B, 0x41, 0x04, 0x48, 0x8B, 0x15, 0x0E, 0x08, 0x8C, 0x0A, 0x4C, 0x89, 0x84,
    0x24, 0xA8, 0x00, 0x00, 0x00, 0x49, 0x89, 0xCE, 0x4C, 0x89, 0xCB,
];

const CCD_LOOKUP_1_AT: usize = 0x2FE_B48;
const CCD_LOOKUP_1: [u8; 6] = [0x0F, 0xB7, 0xC8, 0x41, 0x89, 0xC0];

const CCD_FLAG_TEST_AT: usize = 0x2FE_BA5;
const CCD_FLAG_TEST: [u8; 11] = [
    0x41, 0xF6, 0x46, 0x68, 0x04, 0x0F, 0x84, 0xB7, 0x05, 0x00, 0x00,
];

const CCD_CONT_AT: usize = 0x2FE_BB0;
const CCD_CONT: [u8; 11] = [
    0x41, 0x0F, 0xB7, 0x76, 0x5C, 0x81, 0xFE, 0xFF, 0xFF, 0x00, 0x00,
];

const CCD_EXIT_ZERO_AT: usize = 0x2FF_164;
const CCD_EXIT_ZERO: [u8; 12] = [
    0x45, 0x31, 0xE4, 0xC5, 0xF8, 0x28, 0xB4, 0x24, 0x10, 0x04, 0x00, 0x00,
];

// --- 3. CCD pair processor (`+0x51C_3480`) -----------------------------------------------------

const PROCESS_CALL_CCD_AT: usize = 0x51C_34D7;
const PROCESS_CALL_CCD: [u8; 5] = [0xE8, 0xE4, 0xB5, 0x13, 0xFB];

const PROCESS_LOOKUP_AT: usize = 0x51C_34DC;
const PROCESS_LOOKUP: [u8; 6] = [0x8B, 0x56, 0x04, 0x48, 0x89, 0xF1];

const PROCESS_LEVEL_LOAD_AT: usize = 0x51C_34E2;
const PROCESS_LEVEL_LOAD: [u8; 7] = [0x48, 0x8B, 0x35, 0x5F, 0xBE, 0x9F, 0x05];

const PROCESS_FAULT_SITE_AT: usize = 0x51C_350A;
const PROCESS_FAULT_SITE: [u8; 38] = [
    0x44, 0x0F, 0xB7, 0x09, 0x41, 0xC1, 0xE1, 0x04, 0x4A, 0x8B, 0x14, 0x0A, 0x80, 0xBA, 0x56, 0x01,
    0x00, 0x00, 0x03, 0x74, 0x26, 0x41, 0x80, 0xB8, 0x56, 0x01, 0x00, 0x00, 0x03, 0x75, 0x21, 0x48,
    0x8B, 0x52, 0x20, 0x41, 0xB0, 0x01,
];

const PROCESS_CLEAR_CALL_AT: usize = 0x51C_3534;
const PROCESS_CLEAR_CALL: [u8; 17] = [
    0xE8, 0x17, 0x01, 0x00, 0x00, 0x90, 0x48, 0x81, 0xC4, 0xB0, 0x00, 0x00, 0x00, 0x5B, 0x5F, 0x5E,
    0xC3,
];
const PROCESS_EPILOGUE_AT: usize = 0x51C_3539;

const PROCESS_HIT_CONT_AT: usize = 0x51C_3556;
const PROCESS_HIT_CONT: [u8; 13] = [
    0x48, 0x85, 0xD2, 0x41, 0x0F, 0x95, 0xC1, 0x45, 0x20, 0xC8, 0x83, 0xF8, 0x01,
];

// --- 4. Tail instance lookup in `+0x51C_3480` (`+0x51C_3608`) ----------------------------------

const PROCESS_TAIL_IDX_AT: usize = 0x51C_3608;
const PROCESS_TAIL_IDX: [u8; 5] = [0x0F, 0xB7, 0xC1, 0x89, 0xCA];

const PROCESS_TAIL_TABLE_AT: usize = 0x51C_360D;
const PROCESS_TAIL_TABLE: [u8; 15] = [
    0x48, 0x8B, 0x4E, 0x28, 0xC1, 0xEA, 0x10, 0xC1, 0xE0, 0x04, 0x66, 0x39, 0x54, 0x01, 0x08,
];

const ANCHORS: [(usize, &[u8]); 17] = [
    (WALKER_ADVANCE_AT, &WALKER_ADVANCE),
    (WALKER_LOOP_AT, &WALKER_LOOP),
    (WALKER_CALL_AT, &WALKER_CALL),
    (WALKER_EPILOGUE_AT, &WALKER_EPILOGUE),
    (CCD_HEAD_AT, &CCD_HEAD),
    (CCD_LOOKUP_1_AT, &CCD_LOOKUP_1),
    (CCD_FLAG_TEST_AT, &CCD_FLAG_TEST),
    (CCD_CONT_AT, &CCD_CONT),
    (CCD_EXIT_ZERO_AT, &CCD_EXIT_ZERO),
    (PROCESS_CALL_CCD_AT, &PROCESS_CALL_CCD),
    (PROCESS_LOOKUP_AT, &PROCESS_LOOKUP),
    (PROCESS_LEVEL_LOAD_AT, &PROCESS_LEVEL_LOAD),
    (PROCESS_FAULT_SITE_AT, &PROCESS_FAULT_SITE),
    (PROCESS_CLEAR_CALL_AT, &PROCESS_CLEAR_CALL),
    (PROCESS_HIT_CONT_AT, &PROCESS_HIT_CONT),
    (PROCESS_TAIL_IDX_AT, &PROCESS_TAIL_IDX),
    (PROCESS_TAIL_TABLE_AT, &PROCESS_TAIL_TABLE),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Placed,
    Disabled,
    Differs,
    Failed(&'static str),
}

fn enabled_value(v: Option<&str>) -> bool {
    !matches!(v.map(str::trim), Some("0" | "off" | "false" | "no" | "OFF" | "FALSE" | "NO"))
}

fn enabled() -> bool {
    enabled_value(std::env::var("LARP_CCD_PAIR_GUARD").ok().as_deref())
}

fn patch_rel8(code: &mut [u8], pos: usize, target: usize) {
    let rel = isize::try_from(target)
        .expect("target fits isize")
        .checked_sub(isize::try_from(pos + 1).expect("pos fits isize"))
        .expect("rel8 diff fits isize");
    code[pos] = i8::try_from(rel).expect("rel8 in range") as u8;
}

fn patch_rel32(code: &mut [u8], pos: usize, target: usize) {
    let rel = isize::try_from(target)
        .expect("target fits isize")
        .checked_sub(isize::try_from(pos + 4).expect("pos fits isize"))
        .expect("rel32 diff fits isize");
    let bytes = i32::try_from(rel).expect("rel32 in range").to_le_bytes();
    code[pos..pos + 4].copy_from_slice(&bytes);
}

fn walker_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(80);
    // test bp, bp; je epilogue
    code.extend_from_slice(&[0x66, 0x85, 0xED, 0x74, 0x00]);
    let je_ep1 = code.len() - 1;
    // mov ecx, eax; sub ecx, r14d; jbe done
    code.extend_from_slice(&[0x89, 0xC1, 0x44, 0x29, 0xF1, 0x76, 0x00]);
    let jbe_done = code.len() - 1;
    let loop_top = code.len();
    // movzx edx, bp; lea rdx, [rdx + rdx*8]; shl edx, 4; movzx ebp, word ptr [rbx + rdx + 0x4E]
    code.extend_from_slice(&[
        0x0F, 0xB7, 0xD5, 0x48, 0x8D, 0x14, 0xD2, 0xC1, 0xE2, 0x04, 0x0F, 0xB7, 0x6C, 0x13, 0x4E,
    ]);
    // test bp, bp; je epilogue
    code.extend_from_slice(&[0x66, 0x85, 0xED, 0x74, 0x00]);
    let je_ep2 = code.len() - 1;
    // dec ecx; jne loop_top; mov r14d, eax
    code.extend_from_slice(&[0xFF, 0xC9, 0x75, 0x00]);
    let jne_loop = code.len() - 1;
    code.extend_from_slice(&[0x41, 0x89, 0xC6]);
    let done = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(WALKER_CALL_AT)));
    let epilogue = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(WALKER_EPILOGUE_AT)));
    patch_rel8(&mut code, je_ep1, epilogue);
    patch_rel8(&mut code, jbe_done, done);
    patch_rel8(&mut code, je_ep2, epilogue);
    patch_rel8(&mut code, jne_loop, loop_top);
    code
}

fn ccd_lookup_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(200);
    let mut to_zero = Vec::new();
    let emit_jcc_zero = |code: &mut Vec<u8>, to_zero: &mut Vec<usize>, op: [u8; 2]| {
        code.extend_from_slice(&op);
        to_zero.push(code.len());
        code.extend_from_slice(&[0; 4]);
    };

    // test byte ptr [r14 + 0x68], 4; je exit_zero
    code.extend_from_slice(&[0x41, 0xF6, 0x46, 0x68, 0x04]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]);
    // test rdx, rdx; je exit_zero
    code.extend_from_slice(&[0x48, 0x85, 0xD2]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]);
    // mov r9d, [rdx + 0x24]; mov r11, [rdx + 0x28]; test r11, r11; je exit_zero
    code.extend_from_slice(&[
        0x44, 0x8B, 0x4A, 0x24, 0x4C, 0x8B, 0x5A, 0x28, 0x4D, 0x85, 0xDB,
    ]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]);

    // handle1 (eax) -> r15
    code.extend_from_slice(&[0x0F, 0xB7, 0xC8, 0x44, 0x39, 0xC9]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x83]);
    code.extend_from_slice(&[
        0x41, 0x89, 0xC0,
        0x41, 0xC1, 0xE8, 0x10,
        0xC1, 0xE1, 0x04,
        0x66, 0x45, 0x39, 0x44, 0x0B, 0x08,
    ]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x85]);
    code.extend_from_slice(&[0x4D, 0x8B, 0x3C, 0x0B, 0x4D, 0x85, 0xFF]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]);

    // handle0 ([r14]) -> r13
    code.extend_from_slice(&[
        0x41, 0x8B, 0x16,
        0x0F, 0xB7, 0xCA,
        0x44, 0x39, 0xC9,
    ]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x83]);
    code.extend_from_slice(&[
        0xC1, 0xEA, 0x10,
        0xC1, 0xE1, 0x04,
        0x66, 0x41, 0x39, 0x54, 0x0B, 0x08,
    ]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x85]);
    code.extend_from_slice(&[0x4D, 0x8B, 0x2C, 0x0B, 0x4D, 0x85, 0xED]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]);

    // Complete register and stack state expected at CCD_CONT_AT.
    code.extend_from_slice(&[
        0x45, 0x31, 0xE4,
        0x4C, 0x89, 0x94, 0x24, 0xF0, 0x00, 0x00, 0x00,
        0x4C, 0x89, 0xAC, 0x24, 0x88, 0x00, 0x00, 0x00,
        0x4C, 0x89, 0xBC, 0x24, 0x90, 0x00, 0x00, 0x00,
    ]);
    code.extend_from_slice(&absolute_jump(base.wrapping_add(CCD_CONT_AT)));
    let exit_zero = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(CCD_EXIT_ZERO_AT)));
    for pos in to_zero {
        patch_rel32(&mut code, pos, exit_zero);
    }
    code
}

fn process_lookup_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(256);
    let mut to_epilogue = Vec::new();
    let emit_jcc_ep = |code: &mut Vec<u8>, to_epilogue: &mut Vec<usize>, op: [u8; 2]| {
        code.extend_from_slice(&op);
        to_epilogue.push(code.len());
        code.extend_from_slice(&[0; 4]);
    };

    // mov rcx, rsi; test eax, eax; je call_clear
    code.extend_from_slice(&[0x48, 0x89, 0xF1, 0x85, 0xC0, 0x0F, 0x84, 0, 0, 0, 0]);
    let je_clear = code.len() - 4;

    // movabs rsi, base + PH_LEVEL_RVA; mov rsi, [rsi]; test rsi, rsi; je epilogue
    code.extend_from_slice(&[0x48, 0xBE]);
    code.extend_from_slice(&(base.wrapping_add(PH_LEVEL_RVA) as u64).to_le_bytes());
    code.extend_from_slice(&[0x48, 0x8B, 0x36, 0x48, 0x85, 0xF6]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x84]);
    // mov r10d, [rsi + 0x24]; mov r11, [rsi + 0x28]; test r11, r11; je epilogue
    code.extend_from_slice(&[
        0x44, 0x8B, 0x56, 0x24, 0x4C, 0x8B, 0x5E, 0x28, 0x4D, 0x85, 0xDB,
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x84]);

    // handle1 ([rcx + 4]) -> r8
    code.extend_from_slice(&[
        0x8B, 0x51, 0x04,
        0x44, 0x0F, 0xB7, 0xC2,
        0x45, 0x39, 0xD0,
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x83]);
    code.extend_from_slice(&[
        0x41, 0x89, 0xD1,
        0x41, 0xC1, 0xE9, 0x10,
        0x41, 0xC1, 0xE0, 0x04,
        0x66, 0x47, 0x39, 0x4C, 0x03, 0x08,
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x85]);
    code.extend_from_slice(&[0x4F, 0x8B, 0x04, 0x03, 0x4D, 0x85, 0xC0]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x84]);

    // handle0 ([rcx]) -> rdx
    code.extend_from_slice(&[
        0x44, 0x8B, 0x09,
        0x41, 0x0F, 0xB7, 0xD1,
        0x44, 0x39, 0xD2,
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x83]);
    code.extend_from_slice(&[
        0x41, 0xC1, 0xE9, 0x10,
        0xC1, 0xE2, 0x04,
        0x66, 0x45, 0x39, 0x4C, 0x13, 0x08,
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x85]);
    code.extend_from_slice(&[0x49, 0x8B, 0x14, 0x13, 0x48, 0x85, 0xD2]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x84]);

    // Fixed-vs-dynamic collider selection (identical to retail +0x51C_3516..+0x51C_3550).
    code.extend_from_slice(&[0x80, 0xBA, 0x56, 0x01, 0x00, 0x00, 0x03, 0x74, 0x00]);
    let je_inst0 = code.len() - 1;
    code.extend_from_slice(&[0x41, 0x80, 0xB8, 0x56, 0x01, 0x00, 0x00, 0x03, 0x75, 0x00]);
    let jne_none = code.len() - 1;
    code.extend_from_slice(&[0x48, 0x8B, 0x52, 0x20, 0x41, 0xB0, 0x01, 0xEB, 0x00]);
    let jmp_hit1 = code.len() - 1;

    let inst0_fixed = code.len();
    code.extend_from_slice(&[0x49, 0x8B, 0x50, 0x20, 0x41, 0xB0, 0x01, 0xEB, 0x00]);
    let jmp_hit2 = code.len() - 1;

    let no_fixed = code.len();
    code.extend_from_slice(&[0x45, 0x31, 0xC0, 0x31, 0xD2]);

    let hit_cont = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_HIT_CONT_AT)));
    let call_clear = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_CLEAR_CALL_AT)));
    let epilogue = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_EPILOGUE_AT)));

    patch_rel32(&mut code, je_clear, call_clear);
    for pos in to_epilogue {
        patch_rel32(&mut code, pos, epilogue);
    }
    patch_rel8(&mut code, je_inst0, inst0_fixed);
    patch_rel8(&mut code, jne_none, no_fixed);
    patch_rel8(&mut code, jmp_hit1, hit_cont);
    patch_rel8(&mut code, jmp_hit2, hit_cont);
    code
}

fn process_tail_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(48);
    // movzx eax, cx; mov edx, ecx; cmp eax, dword ptr [rsi + 0x24]; jae epilogue
    code.extend_from_slice(&[0x0F, 0xB7, 0xC1, 0x89, 0xCA, 0x3B, 0x46, 0x24, 0x73, 0x00]);
    let jae_ep = code.len() - 1;
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_TAIL_TABLE_AT)));
    let epilogue = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_EPILOGUE_AT)));
    patch_rel8(&mut code, jae_ep, epilogue);
    code
}

/// # Safety
/// Every anchor in `ANCHORS` lies inside mapped, idle code at `base.wrapping_add(rva)`.
unsafe fn verify_and_patch(base: usize) -> Outcome {
    for &(rva, expected) in &ANCHORS {
        // SAFETY: caller verified bounds into the mapped image.
        let found = unsafe {
            std::slice::from_raw_parts(base.wrapping_add(rva) as *const u8, expected.len())
        };
        if found != expected {
            return Outcome::Differs;
        }
    }
    let sites: [(usize, &[u8], Vec<u8>, &'static str); 4] = [
        (
            WALKER_ADVANCE_AT,
            &WALKER_ADVANCE,
            walker_guard_stub(base),
            "the pair-list sentinel stub could not be placed",
        ),
        (
            CCD_LOOKUP_1_AT,
            &CCD_LOOKUP_1,
            ccd_lookup_guard_stub(base),
            "the CCD handle lookup stub could not be placed",
        ),
        (
            PROCESS_LOOKUP_AT,
            &PROCESS_LOOKUP,
            process_lookup_guard_stub(base),
            "the CCD pair processor stub could not be placed",
        ),
        (
            PROCESS_TAIL_IDX_AT,
            &PROCESS_TAIL_IDX,
            process_tail_guard_stub(base),
            "the CCD tail bounds stub could not be placed",
        ),
    ];
    let mut placed = 0usize;
    for &(rva, displaced, ref stub, reason) in &sites {
        // SAFETY: exact retail sequences verified above; idle code before any title thread starts.
        if let Err(error) = unsafe { detour::jump_stub(base.wrapping_add(rva), displaced, stub) } {
            tracing::warn!(%error, rva = format_args!("{rva:#x}"), "ccd pair lookup: could not place stub, rolling back");
            for &(prev_rva, prev_bytes, _, _) in sites[..placed].iter().rev() {
                // SAFETY: reverting idle sites placed earlier in this call.
                let _ = unsafe { detour::restore_bytes(base.wrapping_add(prev_rva), prev_bytes) };
            }
            return Outcome::Failed(reason);
        }
        placed += 1;
    }
    Outcome::Placed
}

/// Guards the physics CCD pair-list walk and instance lookups against concurrent pair unlinking
/// and instance deletion (Wave 9A; opt-out via `LARP_CCD_PAIR_GUARD=0`).
///
/// # Safety
/// `base..base + size` must be the mapped title image, stay mapped for the rest of the process,
/// and no title thread may be executing yet.
pub unsafe fn install(base: usize, size: usize) -> Outcome {
    if !enabled() {
        tracing::info!("ccd pair lookup: guards disabled by LARP_CCD_PAIR_GUARD=0");
        return Outcome::Disabled;
    }
    let fits = ANCHORS
        .iter()
        .all(|&(rva, bytes)| rva.checked_add(bytes.len()).is_some_and(|end| end <= size));
    if !fits {
        tracing::warn!(
            image_size = format_args!("{size:#x}"),
            "ccd pair lookup: guards not placed, RVA outside image"
        );
        return Outcome::Differs;
    }
    // SAFETY: all anchor RVAs verified within `0..size` above.
    let outcome = unsafe { verify_and_patch(base) };
    match outcome {
        Outcome::Placed => {
            tracing::info!("ccd pair lookup: pair-list and handle lookup guards placed (LARP_CCD_PAIR_GUARD)")
        }
        other => tracing::warn!(?other, "ccd pair lookup: guards left unplaced"),
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_four_stubs_assemble_within_page_bounds() {
        let base = 0x1_4000_0000usize;
        let w = walker_guard_stub(base);
        let c = ccd_lookup_guard_stub(base);
        let p = process_lookup_guard_stub(base);
        let t = process_tail_guard_stub(base);
        assert!((40..=128).contains(&w.len()), "walker len={}", w.len());
        assert!((120..=256).contains(&c.len()), "ccd len={}", c.len());
        assert!((160..=320).contains(&p.len()), "process len={}", p.len());
        assert!((32..=64).contains(&t.len()), "tail len={}", t.len());
    }

    #[test]
    fn opt_out_defaults_on_and_honors_zero() {
        assert!(enabled_value(None));
        assert!(enabled_value(Some("1")));
        assert!(!enabled_value(Some("0")));
        assert!(!enabled_value(Some("off")));
        assert!(!enabled_value(Some("false")));
    }

    #[test]
    fn absolute_jump_encodes_ff25_rip_zero_and_le_target() {
        let j = absolute_jump(0x1122_3344_5566_7788);
        assert_eq!(&j[..6], &[0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(u64::from_le_bytes(j[6..14].try_into().unwrap()), 0x1122_3344_5566_7788);
    }
}
