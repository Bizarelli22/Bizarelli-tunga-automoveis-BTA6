//! Surgical console-ISA fix for the RT local shadow denoiser's missing `1/9`
//! (`CS_DenoiseShadowMaskPoissonDisc` & `Packed`, clean-room port of the
//! mathematical finding in PengVIn `rt_shadow_denoise.rs` / Hufflez).
//!
//! After the Poisson disc pass, tiles passing the flat-lit gate sum a stride-2
//! 3x3 neighbourhood (9 samples) of linear shadow via 8 `v_add_f32` ops and
//! store `(penumbra << 6) | round(sqrt(v) * 63)` into an 8-bit atlas without
//! dividing `v` by 9 (`sqrt(9) * 63 = 189` overflows the 6 shadow bits into the
//! 2 penumbra bits, causing banded/blocky local RT shadows).
//!
//! We patch only the exact two verified compute programs (checked by exact code
//! length and all 5 matched 32-bit ISA words) before translation by branching
//! the final `v_add_f32` into `s_code_end` padding, multiplying by `1/9`, and
//! branching back. Any mismatch leaves the program untouched.
//! Opt-out via `LARP_RT_SHADOW_DIV9=0` (default ON).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::native::{HwStage, NativeProgram};

/// `1.0f32 / 9.0f32` in IEEE-754 bits.
const NINTH: u32 = 0x3DE3_8E39;
/// `s_code_end` padding word behind `s_endpgm`.
const CODE_END: u32 = 0xBF9F_0000;

/// Encodes an RDNA2 `s_branch` from byte offset `at` to `to`.
const fn branch(at: usize, to: usize) -> u32 {
    0xBF82_0000 | (((to as i32 - (at as i32 + 4)) / 4) as u16 as u32)
}

type Words = [(usize, u32, u32); 5];

const fn words(at: usize, add: u32, tail: usize, mul: u32) -> Words {
    [
        (at, add, branch(at, tail)),
        (tail, CODE_END, add),
        (tail + 4, CODE_END, mul),
        (tail + 8, CODE_END, NINTH),
        (tail + 12, CODE_END, branch(tail + 12, at + 4)),
    ]
}

struct Fix {
    len: usize,
    words: Words,
}

const FIXES: &[Fix] = &[
    // CS_DenoiseShadowMaskPoissonDisc_e4fc30f2_Wrapped: v_add_f32 v12, v22, v21 -> * 1/9
    Fix {
        len: 10496,
        words: words(0x27a0, 0x0618_2B16, 0x2808, 0x1018_18FF),
    },
    // CS_DenoiseShadowMaskPoissonDiscPacked_e4fc30f2_Wrapped: v_add_f32 v6, v24, v22 -> * 1/9
    Fix {
        len: 10624,
        words: words(0x2820, 0x060C_2D18, 0x2888, 0x100C_0CFF),
    },
];

static PATCHED_COUNT: AtomicU64 = AtomicU64::new(0);

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_RT_SHADOW_DIV9").ok().is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
        })
    })
}

fn read_u32(code: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(code[at..at + 4].try_into().expect("four bytes"))
}

fn try_patch_bytes(code: &mut [u8]) -> bool {
    for f in FIXES {
        if code.len() != f.len {
            continue;
        }
        if f.words.iter().all(|&(at, old, _)| at + 4 <= code.len() && read_u32(code, at) == old) {
            for &(at, _, new) in &f.words {
                code[at..at + 4].copy_from_slice(&new.to_le_bytes());
            }
            return true;
        }
    }
    false
}

/// Applies the exact `* 1/9` ISA patch in place before decoding when enabled
/// and `native` matches one of the two verified RT local shadow denoiser programs.
pub(super) fn apply(native: &mut NativeProgram) {
    if !enabled() || native.stage != HwStage::Cs {
        return;
    }
    if try_patch_bytes(&mut native.code) {
        PATCHED_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}

#[allow(dead_code)]
pub fn patched_count() -> u64 {
    PATCHED_COUNT.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_program(fix: &Fix) -> Vec<u8> {
        let mut code = vec![0u8; fix.len];
        for &(at, old, _) in &fix.words {
            code[at..at + 4].copy_from_slice(&old.to_le_bytes());
        }
        code
    }

    #[test]
    fn patches_both_verified_denoiser_programs_and_rejects_mismatches() {
        for fix in FIXES {
            let mut buf = synthetic_program(fix);
            assert!(try_patch_bytes(&mut buf));
            for &(at, _, new) in &fix.words {
                assert_eq!(read_u32(&buf, at), new);
            }
            // Applying twice must refuse because the original words are already patched.
            assert!(!try_patch_bytes(&mut buf));

            // Wrong length is refused untouched.
            let mut short = synthetic_program(fix);
            short.truncate(fix.len - 4);
            assert!(!try_patch_bytes(&mut short));

            // Single differing word is refused untouched.
            let mut mutated = synthetic_program(fix);
            let (at, _, _) = fix.words[0];
            mutated[at] ^= 1;
            let before = mutated.clone();
            assert!(!try_patch_bytes(&mut mutated));
            assert_eq!(mutated, before);
        }
    }
}
