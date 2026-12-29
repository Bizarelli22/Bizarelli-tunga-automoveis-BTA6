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

    // Compound-effect & particle stack rules (Wave 23.3): prevent negative VRAM/GPU
    // multipliers while preserving near-block rain, wires, and visual fidelity.
    if console == "series-s"
        && matches!(
            vals.get("particle_lighting_quality").map(String::as_str),
            Some("high" | "ultra")
        )
    {
        risky_issues.push(
            "particle_lighting_quality em high/ultra multiplica custo de luz dinâmica em chuva/fumaça/faíscas sem melhorar a nitidez da chuva — reduza para low."
                .to_owned(),
        );
        recommended_fixes.insert("particle_lighting_quality".into(), "low".into());
    }
    if console == "series-s"
        && vals.get("shadow_particle_shadows").map(String::as_str) == Some("on")
    {
        risky_issues.push(
            "shadow_particle_shadows = on empilha passe extra de sombra sobre partículas (chuva/fumaça) com alto custo de GPU — mantenha off."
                .to_owned(),
        );
        recommended_fixes.insert("shadow_particle_shadows".into(), "off".into());
    }
    if console == "series-s"
        && vals.get("reflection_quality").map(String::as_str) == Some("low")
        && (vals
            .get("water_reflection_res_x")
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|w| w >= 1024)
            || vals
                .get("ssro_sample_count")
                .and_then(|v| v.parse::<u32>().ok())
                .is_some_and(|s| s >= 8)
            || matches!(
                vals.get("mirror_quality").map(String::as_str),
                Some("high" | "ultra")
            ))
    {
        risky_issues.push(
            "Stack de reflexos desalinhado: reflection_quality=low com água >=1024, SSRO=8 ou mirror high/ultra desperdiça VRAM/GPU em alvos separados — alinhe para 512/4/low (SSRO 4 mantém contato limpo em pés/carros sem VRAM extra)."
                .to_owned(),
        );
        recommended_fixes.insert("water_reflection_res_x".into(), "512".into());
        recommended_fixes.insert("water_reflection_res_y".into(), "512".into());
        recommended_fixes.insert("ssro_sample_count".into(), "4".into());
        recommended_fixes.insert("mirror_quality".into(), "low".into());
    }
    if console == "series-s"
        && matches!(
            vals.get("hair_gpu_memory_budget").map(String::as_str),
            Some("high" | "ultra")
        )
    {
        risky_issues.push(
            "hair_gpu_memory_budget em high/ultra no Series S (<=8 GB) reserva pool fixo excessivo de VRAM para cabelo mesmo com hair_quality baixo — use low."
                .to_owned(),
        );
        recommended_fixes.insert("hair_gpu_memory_budget".into(), "low".into());
    }
    if console == "series-s"
        && vals
            .get("max_tex_upgrades_per_frame")
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|n| n >= 20)
    {
        risky_issues.push(
            "max_tex_upgrades_per_frame >= 20 em GPU <=8 GB gera thrashing de streaming (sobe mip e o pager derruba no frame seguinte) — limite em 10."
                .to_owned(),
        );
        recommended_fixes.insert("max_tex_upgrades_per_frame".into(), "10".into());
    }
    if vals.get("reflex").map(String::as_str) == Some("on")
        && vals.get("anti_lag").map(String::as_str) == Some("on")
    {
        risky_issues.push(
            "Conflito de pacing: reflex = on e anti_lag = on simultâneos competem pelo controle de fila de quadros — ative apenas o da sua GPU."
                .to_owned(),
        );
    }
    if console == "series-s"
        && vals
            .get("volumetrics_raymarch_resolution_unclamped")
            .map(String::as_str)
            == Some("on")
    {
        risky_issues.push(
            "volumetrics_raymarch_resolution_unclamped = on em GPU <=8 GB multiplica custo de neblina/chuva volumétrica sem ganho perceptível — mantenha off."
                .to_owned(),
        );
        recommended_fixes.insert(
            "volumetrics_raymarch_resolution_unclamped".into(),
            "off".into(),
        );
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

    #[test]
    fn detects_compound_particle_reflection_hair_streaming_and_pacing_traps() {
        let vals = BTreeMap::from([
            ("particle_quality".into(), "medium".into()),
            ("particle_lighting_quality".into(), "high".into()),
            ("shadow_particle_shadows".into(), "on".into()),
            ("reflection_quality".into(), "low".into()),
            ("water_reflection_res_x".into(), "1024".into()),
            ("ssro_sample_count".into(), "8".into()),
            ("hair_gpu_memory_budget".into(), "high".into()),
            ("max_tex_upgrades_per_frame".into(), "20".into()),
            ("reflex".into(), "on".into()),
            ("anti_lag".into(), "on".into()),
            ("volumetrics_raymarch_resolution_unclamped".into(), "on".into()),
        ]);
        let out = evaluate_settings(&vals, "series-s", "1920x1080");
        assert_eq!(out.risky_issues.len(), 7);
        assert_eq!(out.recommended_fixes.get("particle_lighting_quality").map(String::as_str), Some("low"));
        assert_eq!(out.recommended_fixes.get("shadow_particle_shadows").map(String::as_str), Some("off"));
        assert_eq!(out.recommended_fixes.get("water_reflection_res_x").map(String::as_str), Some("512"));
        assert_eq!(out.recommended_fixes.get("ssro_sample_count").map(String::as_str), Some("4"));
        assert_eq!(out.recommended_fixes.get("hair_gpu_memory_budget").map(String::as_str), Some("low"));
        // Preserves faithful rain and clean contact occlusion (SSRO=4 with reflection=low is allowed!).
        let ssro4_ok = evaluate_settings(
            &BTreeMap::from([
                ("reflection_quality".into(), "low".into()),
                ("ssro_sample_count".into(), "4".into()),
            ]),
            "series-s",
            "1920x1080",
        );
        assert!(ssro4_ok.risky_issues.is_empty());
        assert_eq!(out.recommended_fixes.get("max_tex_upgrades_per_frame").map(String::as_str), Some("10"));
        assert_eq!(out.recommended_fixes.get("volumetrics_raymarch_resolution_unclamped").map(String::as_str), Some("off"));
        // Preserves faithful rain (particle_quality=medium is NOT downgraded!).
        assert!(!out.recommended_fixes.contains_key("particle_quality"));
    }
}
