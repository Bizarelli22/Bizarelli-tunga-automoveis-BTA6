//! Deterministic 4x3x2 hardware auto-calibration matrix
//! (`VRAM tier x CPU threads x System RAM`).

/// Official valid enum steps for `max_tex_upgrades_per_frame` in `larp-game`.
pub const VALID_MAX_TEX_UPGRADES: &[u32] = &[1, 2, 5, 10, 20, 40];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VramTier {
    /// `<= 6 GiB` VRAM (entry DX12 GPUs)
    Compact6,
    /// `7..=8 GiB` VRAM (e.g. RX 6600 / RTX 3060 Ti / RTX 4060)
    Mainstream8,
    /// `10..=12 GiB` VRAM (e.g. RX 6700 XT / RTX 4070)
    Enthusiast12,
    /// `>= 16 GiB` VRAM (e.g. RX 7900 / RX 9070 / RTX 4080 / 5090)
    Flagship16Plus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuTier {
    /// `<= 8` logical threads (4c/8t or 6c/6t)
    Threads8OrLess,
    /// `9..=12` logical threads (6c/12t)
    Threads12,
    /// `>= 16` logical threads (8c/16t+)
    Threads16Plus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RamTier {
    /// `<= 16 GiB` system RAM
    Compact16,
    /// `> 16 GiB` system RAM (24–32+ GiB)
    Spacious32Plus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardwareRecommendation {
    pub console_profile: &'static str,
    pub quality_preset: &'static str,
    pub stream_budget_mb: Option<u32>,
    pub kept_mips_mb: u32,
    pub subrender_workers: u32,
    pub max_tex_upgrades_per_frame: u32,
    pub frame_pacing_off_guard: bool,
    pub cpu_density_guard: bool,
}

#[inline]
pub const fn classify_vram(vram_mb: u64) -> VramTier {
    if vram_mb <= 6_656 {
        VramTier::Compact6
    } else if vram_mb <= 9_216 {
        VramTier::Mainstream8
    } else if vram_mb <= 13_312 {
        VramTier::Enthusiast12
    } else {
        VramTier::Flagship16Plus
    }
}

#[inline]
pub const fn classify_cpu(logical_threads: u32) -> CpuTier {
    if logical_threads <= 8 {
        CpuTier::Threads8OrLess
    } else if logical_threads <= 12 {
        CpuTier::Threads12
    } else {
        CpuTier::Threads16Plus
    }
}

#[inline]
pub const fn classify_ram(ram_mb: u64) -> RamTier {
    if ram_mb <= 18_432 {
        RamTier::Compact16
    } else {
        RamTier::Spacious32Plus
    }
}

/// Maps `(vram_mb, logical_threads, ram_mb)` onto a verified, zero-warning
/// BTA6 baseline profile.
#[inline]
pub const fn recommend_profile(
    vram_mb: u64,
    logical_threads: u32,
    ram_mb: u64,
) -> HardwareRecommendation {
    let vram = classify_vram(vram_mb);
    let cpu = classify_cpu(logical_threads);
    let ram = classify_ram(ram_mb);

    let (console_profile, quality_preset, stream_budget_mb, base_kept_mips) = match vram {
        VramTier::Compact6 => ("series-s", "low", Some(1000), 32),
        VramTier::Mainstream8 => ("series-s", "medium", Some(1350), 64),
        VramTier::Enthusiast12 => ("series-x", "high", Some(2400), 384),
        VramTier::Flagship16Plus => ("series-x", "ultra", None, 1024),
    };

    let kept_mips_mb = match (vram, ram) {
        (VramTier::Flagship16Plus, RamTier::Compact16) => 512,
        (VramTier::Enthusiast12, RamTier::Compact16) => 256,
        _ => base_kept_mips,
    };

    let (subrender_workers, max_tex_upgrades_per_frame, frame_pacing_off_guard, cpu_density_guard) =
        match cpu {
            CpuTier::Threads8OrLess => (4, 2, true, true),
            CpuTier::Threads12 => (6, 5, true, false),
            CpuTier::Threads16Plus => (8, 10, false, false),
        };

    HardwareRecommendation {
        console_profile,
        quality_preset,
        stream_budget_mb,
        kept_mips_mb,
        subrender_workers,
        max_tex_upgrades_per_frame,
        frame_pacing_off_guard,
        cpu_density_guard,
    }
}

/// Validates that `step` is an official `larp-game` `max_tex_upgrades_per_frame`
/// enum value (`1, 2, 5, 10, 20, 40`).
#[inline]
pub fn is_valid_tex_upgrades_step(step: u32) -> bool {
    VALID_MAX_TEX_UPGRADES.contains(&step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_matrix_cell_emits_valid_tex_upgrade_step() {
        for vram in [6_144, 8_192, 12_288, 16_384] {
            for threads in [6, 8, 12, 16] {
                for ram in [16_384, 32_768] {
                    let rec = recommend_profile(vram, threads, ram);
                    assert!(
                        is_valid_tex_upgrades_step(rec.max_tex_upgrades_per_frame),
                        "invalid step {} for ({vram}, {threads}, {ram})",
                        rec.max_tex_upgrades_per_frame
                    );
                }
            }
        }
    }

    #[test]
    fn rx6600_5700x_32gb_matches_verified_downtown_safe_profile() {
        let rec = recommend_profile(8_192, 16, 32_768);
        assert_eq!(rec.console_profile, "series-s");
        assert_eq!(rec.quality_preset, "medium");
        assert_eq!(rec.stream_budget_mb, Some(1350));
        assert_eq!(rec.kept_mips_mb, 64);
        assert_eq!(rec.subrender_workers, 8);
        assert_eq!(rec.max_tex_upgrades_per_frame, 10);
        assert!(!rec.cpu_density_guard);
    }
}
