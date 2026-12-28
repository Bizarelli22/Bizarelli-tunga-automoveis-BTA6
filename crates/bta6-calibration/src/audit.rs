//! Zero-Placebo & Anti-Inversion `settings.ini` audit and sanitization rules.

use std::collections::BTreeMap;

/// Sentinel matching `settings.ini` removal / revert-to-default.
pub const DEFAULT_VALUE: &str = "default";

/// Returns `true` when `resolution` (e.g. `"3840x2160"`) is 4K UHD or wider.
#[inline]
pub fn is_4k_resolution(resolution: &str) -> bool {
    resolution
        .split_once(['x', 'X'])
        .and_then(|(w, h)| Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?)))
        .is_some_and(|(w, h)| w >= 3840 || h >= 2160)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditOutcome {
    pub risky_issues: Vec<String>,
    pub recommended_fixes: BTreeMap<String, String>,
}

/// Evaluates parsed `settings.ini` values against verified crash traps,
/// visual-quality inversions, and 8 GB Series S VRAM hazards, returning both
/// human-readable findings and exact atomic fix replacements.
pub fn evaluate_settings(
    vals: &BTreeMap<String, String>,
    console: &str,
    resolution: &str,
) -> AuditOutcome {
    let mut risky_issues = Vec::new();
    let mut recommended_fixes = BTreeMap::new();
    let is_4k = is_4k_resolution(resolution);

    if is_4k && console == "series-s" {
        risky_issues.push(
            "4K com perfil Series S pode crashar nativamente — troque o Console para Series X (12+ GB VRAM)."
                .to_owned(),
        );
    }
    if matches!(
        vals.get("rt_local_shadows").map(String::as_str),
        Some("high" | "ultra")
    ) {
        risky_issues.push(
            "rt_local_shadows = high/ultra causa crash nativo conhecido — reduza para medium ou low."
                .to_owned(),
        );
        recommended_fixes.insert("rt_local_shadows".into(), "medium".into());
    }
    if is_4k && vals.get("local_shadow_quality").map(String::as_str) == Some("ultra") {
        risky_issues.push(
            "local_shadow_quality = ultra em 4K causa crash nativo — reduza para high.".to_owned(),
        );
        recommended_fixes.insert("local_shadow_quality".into(), "high".into());
    }
    if console == "series-s"
        && vals.get("global_illumination_quality").map(String::as_str) == Some("ultra")
    {
        risky_issues.push(
            "global_illumination_quality = ultra no Series S causa vazamento de luz azul — reduza para high."
                .to_owned(),
        );
        recommended_fixes.insert("global_illumination_quality".into(), "high".into());
    }
    if vals
        .get("manual_mip_bias")
        .and_then(|v| v.parse::<f32>().ok())
        .is_some_and(|v| v < 0.0)
    {
        risky_issues.push(
            "manual_mip_bias negativo gera double-bias com FSR/XeSS/DLSS (fios desfiando/cintilação) — deixe em Auto."
                .to_owned(),
        );
        recommended_fixes.insert("manual_mip_bias".into(), DEFAULT_VALUE.into());
    }
    if vals.get("shadow_alpha_shadow_quality").map(String::as_str) == Some("ultra") {
        risky_issues.push(
            "shadow_alpha_shadow_quality = ultra reduz a resolução igual a medium no motor (High é o mais nítido) — troque para high."
                .to_owned(),
        );
        recommended_fixes.insert("shadow_alpha_shadow_quality".into(), "high".into());
    }
    if console == "series-s"
        && matches!(
            vals.get("bvh_quality").map(String::as_str),
            Some("medium" | "high" | "ultra")
        )
    {
        risky_issues.push(
            "bvh_quality acima de low no Series S (<=8 GB VRAM) adiciona +430 a +940 MB em Downtown (quedas de FPS por paging) — reduza para low."
                .to_owned(),
        );
        recommended_fixes.insert("bvh_quality".into(), "low".into());
    }

    AuditOutcome {
        risky_issues,
        recommended_fixes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_and_plans_all_anti_inversion_and_crash_traps() {
        let vals = BTreeMap::from([
            ("rt_local_shadows".into(), "ultra".into()),
            ("local_shadow_quality".into(), "ultra".into()),
            ("global_illumination_quality".into(), "ultra".into()),
            ("manual_mip_bias".into(), "-0.5".into()),
            ("shadow_alpha_shadow_quality".into(), "ultra".into()),
            ("bvh_quality".into(), "medium".into()),
        ]);
        let out = evaluate_settings(&vals, "series-s", "3840x2160");
        assert_eq!(out.risky_issues.len(), 7);
        assert_eq!(out.recommended_fixes.get("rt_local_shadows").map(String::as_str), Some("medium"));
        assert_eq!(out.recommended_fixes.get("local_shadow_quality").map(String::as_str), Some("high"));
        assert_eq!(out.recommended_fixes.get("global_illumination_quality").map(String::as_str), Some("high"));
        assert_eq!(out.recommended_fixes.get("manual_mip_bias").map(String::as_str), Some("default"));
        assert_eq!(out.recommended_fixes.get("shadow_alpha_shadow_quality").map(String::as_str), Some("high"));
        assert_eq!(out.recommended_fixes.get("bvh_quality").map(String::as_str), Some("low"));
    }
}
