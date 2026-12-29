//! The title's graphics settings the layer offers the player (the
//! settings file and the menu over the game, `larp_hle::settings`):
//! where each lies in the title's settings block, its type, the values
//! offered, and when a change reaches the picture.
//!
//! The block (0x6F8 bytes) is the one `frame_settings_mgr_apply` takes
//! and makes current: a profile part at +0x10 and the system part at
//! +0x450, whose graphics part is at +0x460, its advanced graphics part
//! at +0x4E0 and its video part at +0x628. Offsets here are of the
//! block, as read in the title's code.

/// The size of a settings block.
pub const BLOCK_SIZE: usize = 0x6F8;

/// How a field is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One byte, 0 or 1.
    Bool,
    U32,
    I32,
    F32,
}

/// What an option sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A field of the title's settings block, at this offset.
    Field { at: usize, kind: Kind },
    /// The render size while an upscaler of ours answers the title's, as
    /// a part of the output size (`apps/larp` `fsr_render_size`).
    UpscalerScale,
    /// The driver's low latency mode (`larp_gpu::reflex`): 0 off, 1 on,
    /// 2 on with boost.
    Reflex,
    /// AMD Anti-Lag 2 (`larp_gpu::antilag`): 0 off, 1 on.
    AntiLag,
    /// Native experimental Frame Warp & Async Reprojection (`larp_gpu::framewarp`):
    /// 0 off (default), 1 auto (NVIDIA Reflex 2 / Native), 2 nvidia, 3 native, 4 async.
    FrameWarp,
    /// What answers the title's upscaler (`larp_gpu::dlss`): 0 the
    /// title's own, 1 DLSS, 2 FSR.
    Upscaler,
    /// The upscaled picture's sharpening (`larp_gpu::sharpen`): 0 off
    /// to 1.
    Sharpening,
    /// Which sharpening filter runs on DLSS output (`larp_gpu::sharpen`):
    /// 0 AMD RCAS (default), 1 AMD CAS.
    Sharpener,
    /// DLSS Ray Reconstruction: 0 off, 1 on.
    RayReconstruction,
    /// The pictures frame generation makes to each of the title's frames
    /// (`larp_gpu::dlssfg`): 0 none, 1 to 3.
    FrameGeneration,
    /// What generates them (`larp_gpu::dlssfg`): 1 DLSS, 2 FSR.
    FrameGenerator,
    /// The levels below the title's choice every streamed texture is asked
    /// for (`larp_gpu::cardmem` `ask_texture_drop`): 0 to 2.
    TextureDetail,
    /// The title's first-person camera: 0 off, 1 on.
    FirstPerson,
    /// One of the title's screen effects ([`ScreenEffect`]): 0 left out, 1 kept (the
    /// title's own look).
    ScreenEffect(ScreenEffect),
    /// A size, two u32 fields of the title's settings block: the width at
    /// `width_at`, the height at `height_at`. Its choices' values are
    /// [`size`]'s.
    OutputSize { width_at: usize, height_at: usize },
    /// How the presentation window is shown (`larp_gpu::ask_display_mode`):
    /// 0 windowed, 1 borderless fullscreen (default; Alt+Enter toggles).
    DisplayMode,
    /// HDR10 output (`larp_gpu::hdr::ask_hdr`): 0 off (SDR), 1 on (HDR10).
    Hdr,
    /// Composite draw distance scale (`lod_scale`, `grass_lod`, and inverse
    /// `small_cull_threshold` for `< 100%`) applied dynamically to un-overridden fields.
    DrawScale,
    /// Live ambient & scenario pedestrian crowd density multiplier (`larp_hle::population`).
    CrowdDensity,
    /// Live road & parked vehicle traffic density multiplier (`larp_hle::population`).
    TrafficDensity,
    /// Live adaptive blocking-flip frame pacer (`larp_gpu::frame::set_frame_pacing`).
    FramePacing,
}

impl Target {
    /// The text of what the layer does with one of its own options left
    /// at default; `None` for a field of the title's, whose default is the
    /// title's value.
    pub const fn layer_default(self) -> Option<&'static str> {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => None,
            Target::Upscaler => Some("DLSS where the card has it, else FSR"),
            Target::UpscalerScale => Some("performance"),
            Target::Sharpening => Some("0.1"),
            Target::RayReconstruction => Some("off"),
            Target::Sharpener => Some("rcas"),
            Target::Reflex => Some("on"),
            Target::AntiLag => Some("on"),
            Target::FramePacing => Some("on"),
            Target::FrameWarp => Some("off"),
            Target::FrameGeneration => Some("off"),
            Target::FrameGenerator => Some("DLSS where the card has it, else FSR"),
            Target::TextureDetail => Some("full"),
            Target::FirstPerson => Some("off"),
            Target::ScreenEffect(_) => Some("on"),
            Target::DisplayMode => Some("borderless"),
            Target::Hdr => Some("off"),
            Target::DrawScale | Target::CrowdDensity | Target::TrafficDensity => Some("100%"),
        }
    }

    /// Whether it sets fields of the title's settings block (else it is one
    /// of the layer's own options).
    pub const fn in_block(self) -> bool {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } | Target::DrawScale => true,
            Target::UpscalerScale
            | Target::Reflex
            | Target::AntiLag
            | Target::FramePacing
            | Target::FrameWarp
            | Target::Upscaler
            | Target::Sharpening
            | Target::Sharpener
            | Target::RayReconstruction
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::FirstPerson
            | Target::ScreenEffect(_)
            | Target::DisplayMode
            | Target::Hdr
            | Target::CrowdDensity
            | Target::TrafficDensity => false,
        }
    }
}

/// One of the title's screen effects the layer can leave out ([`Target::ScreenEffect`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenEffect {
    /// Depth of field: the circle of confusion made 0 (`larp_gpu::shader_cache`).
    DepthOfField,
    /// The vignette of the final composite (`larp_gpu::shader_cache`).
    Vignette,
    /// The darker vignette when aiming or moving fast (`apps/larp` `hooks::aim_vignette`).
    AimVignette,
    /// The screen gradient behind the dark screen edges, in the composite and the
    /// local-exposure grid (`larp_gpu::shader_cache`).
    DarkEdges,
    /// Heat-haze shimmer distortion in `PS_EarlyComposite_HeatHaze_*` and
    /// `CS_*ApplyDiffusionInScattering_HeatHaze` (`larp_gpu::shader_cache`).
    HeatHaze,
}

/// A size as one number, a [`Choice`]'s value for [`Target::OutputSize`]:
/// width x 65536 + height. Both sides are below 65536, so the number is
/// below 2^32 and an f64 holds it exactly; [`size_of`] gives the two back.
pub const fn size(width: u32, height: u32) -> f64 {
    (width as u64 * 65536 + height as u64) as f64
}

/// The width and the height of a number made by [`size`].
pub fn size_of(v: f64) -> (u32, u32) {
    let n = v as u64;
    ((n >> 16) as u32, (n & 0xFFFF) as u32)
}

/// The output sizes in the title's own fixed mode list (all 16:9). Any
/// other size of the Resolution option needs `larp-ultrawide`'s
/// any-resolution patches to be shown at that size.
pub const TITLE_SIZES: [(u32, u32); 5] = [
    (3840, 2160),
    (2560, 1440),
    (1920, 1080),
    (1664, 936),
    (1280, 720),
];

/// Whether the title lists `(width, height)` itself ([`TITLE_SIZES`]).
pub fn title_lists(width: u32, height: u32) -> bool {
    TITLE_SIZES.contains(&(width, height))
}

/// The largest the title's UI plane (its second set of back buffers) gets
/// for a `width` x `height` output, for the back-buffer budget: 3840x2160
/// for the sizes it lists; for any other, the size `larp-ultrawide` lays
/// the UI out at (4K proportions: at least 3840x2160 both ways, so
/// 3840x2400 at 16:10), which on Series S its patches size the plane's
/// target to. (`uiResolution` itself stays 3840x2160: `larp_hle`
/// `ui_layout`.)
pub fn ui_plane(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 || title_lists(width, height) {
        return (3840, 2160);
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let k = (2160.0 / h)
        .max(3840.0 / w)
        .max(1.0)
        .min(16384.0 / w.max(h));
    if (k - 1.0).abs() <= 1e-3 {
        return (width, height);
    }
    ((w * k).round() as u32, (h * k).round() as u32)
}

/// The size a `LARP_RESOLUTION`-style text names, if it is one of the
/// Resolution option's choices (case ignored, e.g. `2560x1600`).
pub fn output_choice(text: &str) -> Option<(u32, u32)> {
    let def = SETTINGS
        .iter()
        .find(|s| matches!(s.target, Target::OutputSize { .. }))?;
    def.choices
        .iter()
        .find(|c| c.text.eq_ignore_ascii_case(text.trim()))
        .map(|c| size_of(c.value))
}

/// When a changed value reaches the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// While it runs: the title does not list the field among those
    /// whose change needs a restart (`frame_settings_needs_restart_cmp`),
    /// and the change goes the way the title's own changes go (its
    /// settings manager's set, then its commit at the manager's update).
    Now,
    /// While it runs, by the title's frame reset: the title lists the
    /// field among those whose change it keeps apart
    /// (`frame_settings_needs_restart_cmp`). Its settings manager's set
    /// puts such a change into its restart-pending block and asks for a
    /// frame reset; at the next frame boundary the render thread commits
    /// the block, gives the alias pool back, runs the 48 callbacks that
    /// make the targets, pools and passes again from the current
    /// settings, and builds the pool anew (the frame reset).
    /// The change goes to the same set as one that takes
    /// effect at once.
    Reset,
    /// At the next start, for the reason given: the field's only reader
    /// runs once. An option declared so is given at the launch alone
    /// ([`Setting::at_launch`]).
    Start(&'static str),
}

impl When {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::Reset => "reset",
            Self::Start(_) => "start",
        }
    }
}

/// The page of the menu and the section of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Fields whose effect was read in the title's code, and the layer's
    /// own option.
    Picture,
    /// Fields the title reads whose effect on this host is not known.
    Untested,
}

/// One value offered: its text in the file and the menu, and the number
/// stored (as the field's kind; for one of the layer's own options, as its
/// [`Target`] says).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    pub text: &'static str,
    pub value: f64,
}

/// One option: of the file and the menu, or given at the launch alone
/// ([`Setting::at_launch`]).
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// The file's key (ours, not the title's); the option's name in the log.
    pub key: &'static str,
    pub page: Page,
    pub label: &'static str,
    /// What it does, in one line.
    pub about: &'static str,
    pub target: Target,
    pub choices: &'static [Choice],
    pub when: When,
    /// An environment variable that sets the same thing and wins over
    /// the file.
    pub env: Option<&'static str>,
}

/// Qualitative resource cost tier for a graphics setting, shared as a
/// compile-time single source of truth between the runtime F10 menu and
/// Biza's Launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImpactLevel {
    None,
    Low,
    Medium,
    High,
    VeryHigh,
}

impl ImpactLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::VeryHigh => "very_high",
        }
    }

    /// Compact ASCII tag for the fixed-width F10 overlay.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::None => "-",
            Self::Low => "L",
            Self::Medium => "M",
            Self::High => "H",
            Self::VeryHigh => "VH",
        }
    }
}

/// Validated per-subsystem cost estimate (`CPU`, `GPU`, `VRAM`, `RAM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Impact {
    pub cpu: ImpactLevel,
    pub gpu: ImpactLevel,
    pub vram: ImpactLevel,
    pub ram: ImpactLevel,
}

impl Impact {
    pub const fn new(
        cpu: ImpactLevel,
        gpu: ImpactLevel,
        vram: ImpactLevel,
        ram: ImpactLevel,
    ) -> Self {
        Self { cpu, gpu, vram, ram }
    }
}

/// Canonical graphics quality preset tiers. None of these presets touch
/// output resolution, upscaler mode, frame generation, or frame-rate cap so
/// visual/FPS scaling stays honest and strictly monotonic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetId {
    Low,
    Medium,
    High,
    Ultra,
}

impl PresetId {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Ultra => "Ultra",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Low => "Maximum native FPS (+25-45% vs High): aggressively cuts shadows, GI, reflections, SSRO (1), volumetrics, water, grass (0.25), draw scale (60%) and crowds.",
            Self::Medium => "Balanced 8 GB VRAM sweet-spot: full near-block detail (100% draw, crisp wires & rain) with trimmed far LOD/grass (0.5) and medium RT/volumetrics.",
            Self::High => "High PC fidelity (10-12 GB VRAM): high shadows, GI, reflections, SSRO (4), water and full 100% world detail (RT local shadows safely capped at medium).",
            Self::Ultra => "Maximum safe fidelity (16+ GB VRAM): 125% draw/crowds and ultra lighting/water/reflections (keeps known crash/bleed fields safely capped).",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "low" | "baixo" => Some(Self::Low),
            "medium" | "med" | "medio" | "médio" => Some(Self::Medium),
            "high" | "alto" => Some(Self::High),
            "ultra" | "max" => Some(Self::Ultra),
            _ => None,
        }
    }

    pub const fn entries(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Low => PRESET_LOW,
            Self::Medium => PRESET_MEDIUM,
            Self::High => PRESET_HIGH,
            Self::Ultra => PRESET_ULTRA,
        }
    }
}

/// Keys managed by every canonical quality preset (`Low`/`Medium`/`High`/`Ultra`).
/// Resetting a preset to `default` restores all of these keys to `default`
/// without altering resolution, upscaler, frame generation, or controls.
pub const PRESET_LOW: &[(&str, &str)] = &[
    // CPU + Draw / Asymmetric LOD / Population levers
    ("draw_scale", "60%"),
    ("lod_scale", "0.5"),
    ("grass_lod", "0.25"),
    ("small_cull_threshold", "1"),
    ("crowd_density", "40%"),
    ("traffic_density", "50%"),
    ("bvh_quality", "low"),
    ("tree_quality", "low"),
    ("tree_tessellation_enabled", "off"),
    ("imposter_quality", "low"),
    ("tex_lod_scale_slod2", "4"),
    ("tex_lod_scale_slod3", "8"),
    ("tex_lod_scale_slod4", "16"),
    ("vehicle_hd_count", "0"),
    ("vehicle_lod_bias", "-0.5"),
    ("hair_quality", "low"),
    ("hair_simulation_quality", "low"),
    ("hair_gpu_memory_budget", "low"),
    ("max_tex_upgrades_per_frame", "5"),
    // Shadows & Ray Tracing
    ("directional_shadow_quality", "low"),
    ("local_shadow_quality", "low"),
    ("shadow_soft_shadows", "low"),
    ("shadow_grass_shadows", "low"),
    ("shadow_alpha_shadow_quality", "low"),
    ("shadow_alpha_tinted_shadows", "off"),
    ("shadow_long_shadows", "off"),
    ("shadow_particle_shadows", "off"),
    ("directional_screen_space_shadow_quality", "0"),
    ("world_height_shadow_quality", "0"),
    ("rt_directional_shadows", "low"),
    ("rt_local_shadows", "low"),
    ("rt_lod_light_shadows", "off"),
    ("rt_dynamic_shadows", "off"),
    // Lighting, GI & Reflections
    ("global_illumination_quality", "low"),
    ("lighting_quality", "low"),
    ("reflection_quality", "low"),
    ("mirror_quality", "low"),
    ("ssro_sample_count", "1"),
    ("subsurface_scatter_quality", "low"),
    ("alpha_transmission", "low"),
    // Volumetrics & Water
    ("volumetrics_quality", "low"),
    ("volumetrics_lighting_quality", "low"),
    ("volumetrics_raymarch_resolution_unclamped", "off"),
    ("water_quality", "low"),
    ("water_lighting_quality", "low"),
    ("water_reflection_res_x", "256"),
    ("water_reflection_res_y", "128"),
    ("water_reflection_ssr", "off"),
    ("water_simulation_quality", "low"),
    ("water_surface_wave_sim_quality", "low"),
    ("water_tessellation_quality", "low"),
    // Geometry, Materials & Effects
    ("particle_quality", "low"),
    ("particle_lighting_quality", "low"),
    ("decal_quality", "low"),
    ("pom_quality", "low"),
    ("tessellation", "low"),
    ("deepsurface_quality", "low"),
    ("fur_display_quality", "low"),
    ("timecycle_quality", "low"),
    ("lens_flares_screen_res_div_exponent", "3"),
];

pub const PRESET_MEDIUM: &[(&str, &str)] = &[
    // Asymmetric "Whole Block + Sharp Horizon" profile: full near-block detail
    // (100% draw, zero small-object culling so wires & rain stay intact) while
    // trimming far SLOD2-4, grass distance (0.5) and distant RT shadow lights.
    ("draw_scale", "100%"),
    ("lod_scale", "1"),
    ("grass_lod", "0.5"),
    ("small_cull_threshold", "0.5"),
    ("crowd_density", "75%"),
    ("traffic_density", "85%"),
    ("bvh_quality", "low"),
    ("tree_quality", "low"),
    ("tree_tessellation_enabled", "off"),
    ("imposter_quality", "low"),
    ("tex_lod_scale_slod2", "8"),
    ("tex_lod_scale_slod3", "16"),
    ("tex_lod_scale_slod4", "32"),
    ("vehicle_hd_count", "0"),
    ("vehicle_lod_bias", "0"),
    ("hair_quality", "high"),
    ("hair_simulation_quality", "low"),
    ("hair_gpu_memory_budget", "low"),
    ("max_tex_upgrades_per_frame", "5"),
    ("directional_shadow_quality", "medium"),
    ("local_shadow_quality", "low"),
    ("shadow_soft_shadows", "medium"),
    ("shadow_grass_shadows", "low"),
    ("shadow_alpha_shadow_quality", "high"),
    ("shadow_alpha_tinted_shadows", "off"),
    ("shadow_long_shadows", "off"),
    ("shadow_particle_shadows", "off"),
    ("directional_screen_space_shadow_quality", "1"),
    ("world_height_shadow_quality", "0"),
    ("rt_directional_shadows", "low"),
    ("rt_local_shadows", "low"),
    ("rt_lod_light_shadows", "off"),
    ("rt_dynamic_shadows", "on"),
    ("global_illumination_quality", "medium"),
    ("lighting_quality", "medium"),
    ("reflection_quality", "low"),
    ("mirror_quality", "low"),
    ("ssro_sample_count", "4"),
    ("subsurface_scatter_quality", "medium"),
    ("alpha_transmission", "high"),
    ("volumetrics_quality", "medium"),
    ("volumetrics_lighting_quality", "low"),
    ("volumetrics_raymarch_resolution_unclamped", "off"),
    ("water_quality", "medium"),
    ("water_lighting_quality", "medium"),
    ("water_reflection_res_x", "512"),
    ("water_reflection_res_y", "512"),
    ("water_reflection_ssr", "on"),
    ("water_simulation_quality", "low"),
    ("water_surface_wave_sim_quality", "medium"),
    ("water_tessellation_quality", "low"),
    ("particle_quality", "medium"),
    ("particle_lighting_quality", "low"),
    ("decal_quality", "low"),
    ("pom_quality", "medium"),
    ("tessellation", "low"),
    ("deepsurface_quality", "medium"),
    ("fur_display_quality", "low"),
    ("timecycle_quality", "medium"),
    ("lens_flares_screen_res_div_exponent", "2"),
];

pub const PRESET_HIGH: &[(&str, &str)] = &[
    ("draw_scale", "100%"),
    ("lod_scale", "1"),
    ("grass_lod", "1"),
    ("small_cull_threshold", "0"),
    ("crowd_density", "100%"),
    ("traffic_density", "100%"),
    ("bvh_quality", "high"),
    ("tree_quality", "high"),
    ("tree_tessellation_enabled", "on"),
    ("imposter_quality", "high"),
    ("tex_lod_scale_slod2", "12"),
    ("tex_lod_scale_slod3", "24"),
    ("tex_lod_scale_slod4", "48"),
    ("vehicle_hd_count", "4"),
    ("vehicle_lod_bias", "0"),
    ("hair_quality", "high"),
    ("hair_simulation_quality", "high"),
    ("hair_gpu_memory_budget", "high"),
    ("max_tex_upgrades_per_frame", "20"),
    ("directional_shadow_quality", "high"),
    ("local_shadow_quality", "high"),
    ("shadow_soft_shadows", "high"),
    ("shadow_grass_shadows", "high"),
    ("shadow_alpha_shadow_quality", "high"),
    ("shadow_alpha_tinted_shadows", "on"),
    ("shadow_long_shadows", "on"),
    ("shadow_particle_shadows", "on"),
    ("directional_screen_space_shadow_quality", "2"),
    ("world_height_shadow_quality", "2"),
    ("rt_directional_shadows", "high"),
    // Safely capped at `medium`: `high`/`ultra` causes known title crashes.
    ("rt_local_shadows", "medium"),
    ("rt_lod_light_shadows", "on"),
    ("rt_dynamic_shadows", "on"),
    ("global_illumination_quality", "high"),
    ("lighting_quality", "high"),
    ("reflection_quality", "high"),
    ("mirror_quality", "high"),
    ("ssro_sample_count", "4"),
    ("subsurface_scatter_quality", "high"),
    ("alpha_transmission", "high"),
    ("volumetrics_quality", "high"),
    ("volumetrics_lighting_quality", "high"),
    ("volumetrics_raymarch_resolution_unclamped", "off"),
    ("water_quality", "high"),
    ("water_lighting_quality", "high"),
    ("water_reflection_res_x", "1024"),
    ("water_reflection_res_y", "512"),
    ("water_reflection_ssr", "on"),
    ("water_simulation_quality", "high"),
    ("water_surface_wave_sim_quality", "high"),
    ("water_tessellation_quality", "high"),
    ("particle_quality", "high"),
    ("particle_lighting_quality", "high"),
    ("decal_quality", "high"),
    ("pom_quality", "high"),
    ("tessellation", "high"),
    ("deepsurface_quality", "high"),
    ("fur_display_quality", "high"),
    ("timecycle_quality", "high"),
    ("lens_flares_screen_res_div_exponent", "1"),
];

pub const PRESET_ULTRA: &[(&str, &str)] = &[
    ("draw_scale", "125%"),
    ("lod_scale", "1.5"),
    ("grass_lod", "1.5"),
    ("small_cull_threshold", "0"),
    ("crowd_density", "125%"),
    ("traffic_density", "125%"),
    ("bvh_quality", "ultra"),
    ("tree_quality", "ultra"),
    ("tree_tessellation_enabled", "on"),
    ("imposter_quality", "ultra"),
    ("tex_lod_scale_slod2", "16"),
    ("tex_lod_scale_slod3", "32"),
    ("tex_lod_scale_slod4", "64"),
    ("vehicle_hd_count", "6"),
    ("vehicle_lod_bias", "0.5"),
    ("hair_quality", "ultra"),
    ("hair_simulation_quality", "ultra"),
    ("hair_gpu_memory_budget", "ultra"),
    ("max_tex_upgrades_per_frame", "40"),
    ("directional_shadow_quality", "ultra"),
    // Safely capped at `high`: `ultra` crashes at 4K output.
    ("local_shadow_quality", "high"),
    ("shadow_soft_shadows", "ultra"),
    ("shadow_grass_shadows", "ultra"),
    // See-through shadows (foliage/hair/wires) are empirically sharpest at `high`, not `ultra`.
    ("shadow_alpha_shadow_quality", "high"),
    ("shadow_alpha_tinted_shadows", "on"),
    ("shadow_long_shadows", "on"),
    ("shadow_particle_shadows", "on"),
    ("directional_screen_space_shadow_quality", "3"),
    ("world_height_shadow_quality", "3"),
    ("rt_directional_shadows", "ultra"),
    // Safely capped at `medium`: `high`/`ultra` causes known title crashes.
    ("rt_local_shadows", "medium"),
    ("rt_lod_light_shadows", "on"),
    ("rt_dynamic_shadows", "on"),
    // Kept at `high` even in Ultra to prevent the known Series S blue light-bleed artifact;
    // users on Series X / 16+ GB can still override `global_illumination_quality = ultra` manually.
    ("global_illumination_quality", "high"),
    ("lighting_quality", "ultra"),
    ("reflection_quality", "ultra"),
    ("mirror_quality", "ultra"),
    ("ssro_sample_count", "8"),
    ("subsurface_scatter_quality", "ultra"),
    ("alpha_transmission", "ultra"),
    ("volumetrics_quality", "ultra"),
    ("volumetrics_lighting_quality", "ultra"),
    ("volumetrics_raymarch_resolution_unclamped", "on"),
    ("water_quality", "ultra"),
    ("water_lighting_quality", "ultra"),
    ("water_reflection_res_x", "2048"),
    ("water_reflection_res_y", "1024"),
    ("water_reflection_ssr", "on"),
    ("water_simulation_quality", "ultra"),
    ("water_surface_wave_sim_quality", "ultra"),
    ("water_tessellation_quality", "ultra"),
    ("particle_quality", "ultra"),
    ("particle_lighting_quality", "ultra"),
    ("decal_quality", "ultra"),
    ("pom_quality", "ultra"),
    ("tessellation", "ultra"),
    ("deepsurface_quality", "ultra"),
    ("fur_display_quality", "ultra"),
    ("timecycle_quality", "ultra"),
    ("lens_flares_screen_res_div_exponent", "0"),
];

impl Setting {
    /// Verified title settings block fields with no reader in retail 1.0.2.1.
    /// Hidden from all UI menus and never written into the live block, while
    /// legacy `settings.ini` entries remain tolerated without errors.
    pub const fn is_noop(&self) -> bool {
        matches!(
            self.key.as_bytes(),
            b"desired_fps"
                | b"graphics_quality_preset"
                | b"texture_quality"
                | b"sharpen_intensity"
        )
    }

    /// Parsed and preserved in settings.ini, never listed by either settings UI.
    pub const fn ini_only(&self) -> bool {
        matches!(self.target, Target::FrameWarp) || self.is_noop()
    }

    /// Validated per-subsystem cost estimate (`CPU`, `GPU`, `VRAM`, `RAM`).
    pub const fn impact(&self) -> Impact {
        use ImpactLevel::*;
        match self.key.as_bytes() {
            // Output / Upscaling / Presentation
            b"resolution" => Impact::new(Low, VeryHigh, VeryHigh, Low),
            b"upscaler" => Impact::new(Low, VeryHigh, Medium, Low),
            b"upscaler_mode" | b"scaling_mode" => Impact::new(Low, VeryHigh, High, Low),
            b"frame_generation" => Impact::new(Medium, Medium, High, Low),
            b"frame_generator" => Impact::new(Low, Low, Medium, Low),
            b"ray_reconstruction" => Impact::new(Low, High, High, Low),
            b"hdr" => Impact::new(None, Low, Low, None),
            b"display_mode" | b"frame_rate" | b"sync_interval" => Impact::new(Low, None, None, None),
            b"upscaler_sharpening" | b"upscaler_sharpener" | b"gamma" => Impact::new(None, Low, None, None),
            b"reflex" | b"anti_lag" | b"frame_pacing" | b"frame_warp" => Impact::new(Low, None, None, None),
            b"taa" | b"vrs_enabled" => Impact::new(None, Medium, Low, None),
            // Textures & Streaming (VRAM / RAM heavy)
            b"texture_detail" => Impact::new(Low, Low, VeryHigh, Medium),
            b"ped_max_texture_quality"
            | b"ped_prop_max_texture_quality"
            | b"vehicle_max_texture_quality"
            | b"weapon_max_texture_quality"
            | b"decoration_resolution_shift" => Impact::new(Low, Low, High, Medium),
            b"texture_streaming_quality" => Impact::new(Medium, Low, High, High),
            b"max_tex_upgrades_per_frame" => Impact::new(Medium, Low, Low, Low),
            b"manual_mip_bias" => Impact::new(None, Low, Medium, None),
            b"tex_lod_scale_global"
            | b"tex_lod_scale_mat_high"
            | b"tex_lod_scale_mat_med"
            | b"tex_lod_scale_mat_low"
            | b"tex_lod_scale_buildings"
            | b"tex_lod_scale_objects"
            | b"tex_lod_scale_hd"
            | b"tex_lod_scale_orphan_hd"
            | b"tex_lod_scale_lod"
            | b"tex_lod_scale_slod1"
            | b"tex_lod_scale_slod2"
            | b"tex_lod_scale_slod3"
            | b"tex_lod_scale_slod4" => Impact::new(Low, Low, Medium, Medium),
            // CPU-heavy world, geometry & population levers
            b"draw_scale" | b"lod_scale" => Impact::new(VeryHigh, High, Medium, Medium),
            b"crowd_density" | b"traffic_density" => Impact::new(VeryHigh, Medium, Medium, High),
            b"grass_lod" | b"small_cull_threshold" => Impact::new(High, High, Low, Low),
            b"bvh_quality" => Impact::new(High, VeryHigh, VeryHigh, Medium),
            b"tree_quality" => Impact::new(High, High, Medium, Low),
            b"imposter_quality" => Impact::new(High, High, High, Low),
            b"tree_tessellation_enabled" | b"tessellation" => Impact::new(Low, High, Low, None),
            b"vehicle_hd_count" | b"vehicle_lod_bias" => Impact::new(High, Medium, High, Medium),
            b"hair_simulation_quality" => Impact::new(Medium, High, Low, Low),
            b"hair_quality" => Impact::new(Low, Medium, Low, None),
            b"hair_gpu_memory_budget" => Impact::new(Low, Medium, High, Low),
            // Ray Tracing, GI, Shadows & Reflections (GPU + VRAM heavy)
            b"global_illumination_quality" => Impact::new(Low, VeryHigh, High, Low),
            b"reflection_quality" | b"ssro_sample_count" => Impact::new(Low, VeryHigh, High, Low),
            b"mirror_quality" => Impact::new(Medium, High, Medium, Low),
            b"directional_shadow_quality" | b"local_shadow_quality" => Impact::new(Medium, VeryHigh, High, Low),
            b"rt_directional_shadows" | b"rt_local_shadows" => Impact::new(Medium, VeryHigh, Medium, Low),
            b"rt_lod_light_shadows" | b"rt_dynamic_shadows" => Impact::new(Medium, High, Low, Low),
            b"shadow_soft_shadows"
            | b"shadow_grass_shadows"
            | b"shadow_alpha_shadow_quality"
            | b"shadow_long_shadows"
            | b"directional_screen_space_shadow_quality"
            | b"world_height_shadow_quality" => Impact::new(Low, High, Medium, None),
            b"shadow_alpha_tinted_shadows" | b"shadow_particle_shadows" => Impact::new(Low, Medium, Low, None),
            // Volumetrics & Water
            b"volumetrics_quality"
            | b"volumetrics_lighting_quality"
            | b"volumetrics_raymarch_resolution_unclamped" => Impact::new(Low, VeryHigh, Medium, None),
            b"water_quality"
            | b"water_lighting_quality"
            | b"water_reflection_ssr"
            | b"water_tessellation_quality" => Impact::new(Low, High, Medium, None),
            b"water_reflection_res_x" | b"water_reflection_res_y" => Impact::new(Low, High, High, None),
            b"water_simulation_quality" | b"water_surface_wave_sim_quality" => Impact::new(Medium, Medium, Low, Low),
            // Lighting, Shaders, Particles & PostFX
            b"lighting_quality" | b"subsurface_scatter_quality" | b"pom_quality" => {
                Impact::new(Low, High, Low, None)
            }
            b"alpha_transmission"
            | b"deepsurface_quality"
            | b"fur_display_quality"
            | b"particle_quality"
            | b"particle_lighting_quality"
            | b"decal_quality"
            | b"timecycle_quality" => Impact::new(Low, Medium, Low, Low),
            b"motion_blur"
            | b"motion_blur_limit"
            | b"motion_blur_scale"
            | b"depth_of_field"
            | b"vignette"
            | b"aim_vignette"
            | b"dark_edges"
            | b"heat_haze"
            | b"lens_flares_screen_res_div_exponent"
            | b"map_msaa" => Impact::new(None, Low, Low, None),
            b"damage_models_enabled" => Impact::new(Low, Low, Low, Low),
            b"async_compute_enabled" | b"transfer_queues_enabled" => Impact::new(Low, Medium, None, None),
            b"first_person" => Impact::new(None, None, None, None),
            _ => Impact::new(None, None, None, None),
        }
    }

    /// Whether the option is given at the launch alone, by its environment
    /// variable: the output size, which the launcher passes through
    /// `LARP_RESOLUTION` instead of writing into `settings.ini`.
    pub const fn at_launch(&self) -> bool {
        matches!(self.target, Target::OutputSize { .. })
    }
}

/// An option given at the launch alone has a variable to be given by.
const _: () = {
    let mut i = 0;
    while i < SETTINGS.len() {
        assert!(!SETTINGS[i].at_launch() || SETTINGS[i].env.is_some());
        i += 1;
    }
};

const fn c(text: &'static str, value: f64) -> Choice {
    Choice { text, value }
}

const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];
/// The title's quality levels (its enum table 0x146D70D18 also has
/// Custom 4 and Special 5, which are not offered).
const QUALITY: &[Choice] = &[c("low", 0.0), c("medium", 1.0), c("high", 2.0), c("ultra", 3.0)];
const DRAW_SCALE: &[Choice] = &[
    c("20%", 0.20),
    c("30%", 0.30),
    c("40%", 0.40),
    c("50%", 0.50),
    c("60%", 0.60),
    c("70%", 0.70),
    c("80%", 0.80),
    c("90%", 0.90),
    c("100%", 1.0),
    c("125%", 1.25),
    c("150%", 1.50),
];
const DENSITY_SCALE: &[Choice] = &[
    c("0%", 0.0),
    c("10%", 0.10),
    c("25%", 0.25),
    c("40%", 0.40),
    c("50%", 0.50),
    c("65%", 0.65),
    c("75%", 0.75),
    c("85%", 0.85),
    c("100%", 1.0),
    c("125%", 1.25),
    c("150%", 1.50),
];

const fn field(at: usize, kind: Kind) -> Target {
    Target::Field { at, kind }
}

const fn untested(
    key: &'static str,
    label: &'static str,
    about: &'static str,
    at: usize,
    kind: Kind,
    choices: &'static [Choice],
    when: When,
) -> Setting {
    Setting { key, page: Page::Untested, label, about, target: field(at, kind), choices, when, env: None }
}

/// Every option: those of the file and the menu in their order there, and
/// the one given at the launch alone. Left out of the
/// title's graphics, advanced graphics and video parts: what the layer's
/// presentation decides on this host (adapter and output, the other
/// resolutions, refresh rate, the window, triple buffering) and the HDR
/// fields (the layer's swap chain is not an HDR one).
pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "resolution",
        page: Page::Picture,
        label: "Resolution",
        about: "Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).",
        // video.resolutionFullscreen: frame_settings_fill_device_cfg copies
        // it into the device config and takes the mode of that size from
        // the title's own fixed list ([`TITLE_SIZES`]; one not in it
        // becomes a listed one there, while the frame resets take the
        // setting as it is). rdev_init makes the window and the back
        // buffers at the config's size, once; nothing makes the back
        // buffers again for a changed size. The 16:10 sizes are not in
        // that list: `apps/larp` starts `larp-ultrawide`'s any-resolution
        // patches for them, which put the size in the list and give the
        // camera, the UI and the render pools its aspect.
        target: Target::OutputSize { width_at: 0x654, height_at: 0x658 },
        choices: &[
            // Ultrawide (21:9, 32:9): not in the title's list, so the any-resolution patches go on, as for 16:10.
            c("5120x1440", size(5120, 1440)),
            c("3840x1600", size(3840, 1600)),
            c("3440x1440", size(3440, 1440)),
            c("2560x1080", size(2560, 1080)),
            c("3840x2400", size(3840, 2400)),
            c("3840x2160", size(3840, 2160)),
            c("2560x1600", size(2560, 1600)),
            c("2560x1440", size(2560, 1440)),
            c("1920x1200", size(1920, 1200)),
            c("1920x1080", size(1920, 1080)),
            c("1680x1050", size(1680, 1050)),
            c("1664x936", size(1664, 936)),
            c("1280x800", size(1280, 800)),
            c("1280x720", size(1280, 720)),
        ],
        when: When::Start("the title makes its window and back buffers at this size once, at start"),
        env: Some("LARP_RESOLUTION"),
    },
    Setting {
        key: "display_mode",
        page: Page::Picture,
        label: "Window mode",
        about: "Borderless: fills the whole monitor with Direct Flip and instant Alt+Tab (default). Windowed: standard movable window with a frame. Alt+Enter toggles while playing.",
        target: Target::DisplayMode,
        choices: &[c("borderless", 1.0), c("windowed", 0.0)],
        when: When::Now,
        env: Some("LARP_DISPLAY_MODE"),
    },
    Setting {
        key: "hdr",
        page: Page::Picture,
        label: "HDR10",
        about: "HDR10 output (BT.2020 PQ). Requires Windows HDR turned on for your display; falls back cleanly to SDR otherwise.",
        target: Target::Hdr,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Start("the title queries HDR capability once at startup"),
        env: Some("LARP_HDR"),
    },
    Setting {
        key: "frame_rate",
        page: Page::Picture,
        label: "FPS cap",
        about: "Frame-rate cap for native frames (60/90/120/144) or 'unlimited' to unlock both native and Frame Generation limiters completely (with VSync off).",
        // video.frameRateLimit: frame_settings_apply_display_q makes the
        // target interval and the game timer's least step from it at
        // every apply (`unlimited` = 0.0 maps to a safe 240 Hz title field
        // while bypassing the layer's frame wait and XeLL cap).
        target: field(0x660, Kind::U32),
        choices: &[
            c("20", 20.0),
            c("30", 30.0),
            c("40", 40.0),
            c("60", 60.0),
            c("90", 90.0),
            c("120", 120.0),
            c("144", 144.0),
            c("unlimited", 0.0),
        ],
        when: When::Now,
        env: Some("LARP_FRAME_RATE"),
    },
    Setting {
        key: "upscaler",
        page: Page::Picture,
        label: "Upscaler",
        about: "What upscales the picture: NVIDIA DLSS, or AMD FSR (FSR 4 on the AMD cards that have it, else FSR 3.1), in place of the title's own, which renders at two thirds of the output size (off).",
        target: Target::Upscaler,
        choices: &[c("off", 0.0), c("dlss", 1.0), c("fsr", 2.0), c("xess", 3.0)],
        when: When::Reset,
        env: Some("LARP_UPSCALER"),
    },
    Setting {
        key: "upscaler_mode",
        page: Page::Picture,
        label: "Upscaler mode",
        about: "Render size while DLSS or FSR upscales, each side as a part of the output's: native 1.0 (DLAA under DLSS, Native AA under FSR; Series X only, clamps to ultra quality 0.77 on Series S), ultra quality 0.77, quality 0.667, balanced 0.58, performance 0.5, ultra performance 0.333, to the nearest multiple of 16 pixels.",
        target: Target::UpscalerScale,
        choices: &[
            c("native", 1.0),
            c("ultra quality", 0.77),
            c("quality", 2.0 / 3.0),
            c("balanced", 0.58),
            c("performance", 0.5),
            c("ultra performance", 1.0 / 3.0),
        ],
        when: When::Reset,
        env: Some("LARP_UPSCALER_SCALE"),
    },
    Setting {
        key: "upscaler_sharpening",
        page: Page::Picture,
        label: "Upscaler sharpening",
        about: "Sharpening strength for the upscaled picture (off to 1.0): runs HDR-safe AMD RCAS or CAS on DLSS and XeSS, FSR's own RCAS on FSR.",
        target: Target::Sharpening,
        choices: &[
            c("off", 0.0),
            c("0.1", 0.1),
            c("0.2", 0.2),
            c("0.3", 0.3),
            c("0.4", 0.4),
            c("0.5", 0.5),
            c("0.6", 0.6),
            c("0.7", 0.7),
            c("0.8", 0.8),
            c("0.9", 0.9),
            c("1", 1.0),
        ],
        when: When::Now,
        env: Some("LARP_SHARPENING"),
    },
    Setting {
        key: "upscaler_sharpener",
        page: Page::Picture,
        label: "RCAS / CAS filter",
        about: "Post-upscale sharpening filter used with DLSS and XeSS: AMD RCAS (anti-ringing + denoise, default) or AMD CAS (micro-contrast). Switches live.",
        target: Target::Sharpener,
        choices: &[c("rcas", 0.0), c("cas", 1.0)],
        when: When::Now,
        env: Some("LARP_SHARPENER"),
    },
    Setting {
        key: "ray_reconstruction",
        page: Page::Picture,
        label: "Ray Reconstruction",
        about: "Use DLSS to denoise ray-traced reflections and shadows. Requires nvngx_dlssd.dll. The title's spatial filters are configured at startup.",
        target: Target::RayReconstruction,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_RR"),
    },
    Setting {
        key: "frame_generation",
        page: Page::Picture,
        label: "Frame generation",
        about: "Pictures generated between the title's frames: one, two or three to each (2x to 4x; FSR is 2x; XeSS is 2x on NVIDIA/AMD and up to 4x on Intel Arc). Needs DLSS, FSR or XeSS upscaling.",
        target: Target::FrameGeneration,
        choices: &[c("off", 0.0), c("2x", 1.0), c("3x", 2.0), c("4x", 3.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATION"),
    },
    Setting {
        key: "frame_generator",
        page: Page::Picture,
        label: "Frame generator",
        about: "What generates the pictures between the title's frames: NVIDIA DLSS frame generation (Streamline; RTX 40/50 or MFG-Unlocker), AMD FSR (2x on any card), or Intel XeSS (2x on NVIDIA/AMD, 2x-4x on Intel Arc; libxess_fg.dll + libxell.dll in xess\\ beside vodka.exe; takes effect on restart).",
        target: Target::FrameGenerator,
        choices: &[c("dlss", 1.0), c("fsr", 2.0), c("xess", 3.0)],
        when: When::Start("the frame-generation swapchain proxy is chosen at startup"),
        env: Some("LARP_FRAME_GENERATOR"),
    },
    Setting {
        key: "reflex",
        page: Page::Picture,
        label: "NVIDIA Reflex",
        about: "The driver starts each frame's game tick as late as the card can take the frame, so what the pad does shows sooner. Boost also holds the card at its highest clock. NVIDIA cards.",
        target: Target::Reflex,
        choices: &[c("off", 0.0), c("on", 1.0), c("boost", 2.0)],
        when: When::Now,
        env: Some("LARP_REFLEX"),
    },
    Setting {
        key: "anti_lag",
        page: Page::Picture,
        label: "AMD Anti-Lag 2",
        about: "The Radeon driver starts each game tick as late as the card can take its frame, so input shows sooner. Radeon, Adrenalin 24 or newer.",
        target: Target::AntiLag,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_ANTI_LAG"),
    },
    Setting {
        key: "frame_pacing",
        page: Page::Picture,
        label: "Smooth frame pacing",
        about: "Adaptive blocking-flip controller that smooths frametime transitions and prevents abrupt drops without lowering the peak FPS cap.",
        target: Target::FramePacing,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_FRAME_PACING"),
    },
    Setting {
        key: "frame_warp",
        page: Page::Untested,
        label: "Reflex 2 Frame Warp (Experimental)",
        about: "Experimental NVIDIA Reflex 2 Frame Warp (requires nvngx_latewarp.dll in dlss/ or streamline/). Warps each HUDless 3D frame to your latest camera aim right before display while keeping the HUD unwarped. Best in 1st-person at high FPS without Frame Gen. Off by default.",
        target: Target::FrameWarp,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "texture_detail",
        page: Page::Picture,
        label: "Texture detail",
        about: "Streamed textures one or two levels coarser than the title asks for, at every distance: each level down takes about three quarters off the nearest textures' memory on the card. For a card whose memory fills (the VRAM row of the panel, F9).",
        target: Target::TextureDetail,
        choices: &[c("full", 0.0), c("1 level down", 1.0), c("2 levels down", 2.0)],
        when: When::Now,
        env: Some("LARP_TEXTURE_DETAIL"),
    },
    Setting {
        key: "depth_of_field",
        page: Page::Picture,
        label: "Depth of field",
        about: "Experimental. Off: no depth-of-field blur, everything stays in focus.",
        target: Target::ScreenEffect(ScreenEffect::DepthOfField),
        choices: SWITCH,
        when: When::Start("the title's shaders are translated with it once, at start"),
        env: Some("LARP_DEPTH_OF_FIELD"),
    },
    Setting {
        key: "first_person",
        page: Page::Picture,
        label: "First-person view",
        about: "Switches to the character's view on foot and while driving. F7 also toggles it. Game build 1.0.2.1 only.",
        target: Target::FirstPerson,
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_FIRST_PERSON"),
    },
    Setting {
        key: "vignette",
        page: Page::Picture,
        label: "Vignette",
        about: "Experimental. Off: the corners of the picture are not darkened (the final pass runs a little slower).",
        target: Target::ScreenEffect(ScreenEffect::Vignette),
        choices: SWITCH,
        when: When::Start("the title's shaders are translated with it once, at start"),
        env: Some("LARP_VIGNETTE"),
    },
    Setting {
        key: "aim_vignette",
        page: Page::Picture,
        label: "Aim and speed vignette",
        about: "Experimental, game build 1.0.2.1 only. Off: no dark vignette when aiming or moving fast; the exposure then stays as it is too.",
        target: Target::ScreenEffect(ScreenEffect::AimVignette),
        choices: SWITCH,
        when: When::Start("the title's code is patched for it once, before it runs"),
        env: Some("LARP_AIM_VIGNETTE"),
    },
    Setting {
        key: "dark_edges",
        page: Page::Picture,
        label: "Dark screen edges",
        about: "Experimental, partial: if square blocks show, turn it back on. Off: the top, bottom and sides are not darkened.",
        target: Target::ScreenEffect(ScreenEffect::DarkEdges),
        choices: SWITCH,
        when: When::Start("the title's shaders are translated with it once, at start"),
        env: Some("LARP_DARK_EDGES"),
    },
    Setting {
        key: "heat_haze",
        page: Page::Picture,
        label: "Heat haze",
        about: "Experimental. Off: skips heat shimmer distortion while keeping sky and atmosphere intact.",
        target: Target::ScreenEffect(ScreenEffect::HeatHaze),
        choices: SWITCH,
        when: When::Start("the title's shaders are translated with it once, at start"),
        env: Some("LARP_HEAT_HAZE"),
    },
    Setting {
        key: "draw_scale",
        page: Page::Picture,
        label: "Draw distance scale",
        about: "Scales object and grass detail distances live. Small-object culling only activates below 70% so nearby wires and rain stay intact.",
        target: Target::DrawScale,
        choices: DRAW_SCALE,
        when: When::Now,
        env: Some("LARP_DRAW_SCALE"),
    },
    Setting {
        key: "crowd_density",
        page: Page::Picture,
        label: "Crowd density",
        about: "Scales ambient pedestrian and scenario spawn density live (0% to 150%) to cut CPU AI and draw load (1.0.2.1).",
        target: Target::CrowdDensity,
        choices: DENSITY_SCALE,
        when: When::Now,
        env: Some("LARP_CROWD_DENSITY"),
    },
    Setting {
        key: "traffic_density",
        page: Page::Picture,
        label: "Traffic density",
        about: "Scales road and parked vehicle spawn density live (0% to 150%) to cut CPU simulation and draw load (1.0.2.1).",
        target: Target::TrafficDensity,
        choices: DENSITY_SCALE,
        when: When::Now,
        env: Some("LARP_TRAFFIC_DENSITY"),
    },
    Setting {
        key: "scaling_mode",
        page: Page::Picture,
        label: "Render scale (title's)",
        about: "The title's own render size as a part of the output size; while DLSS or FSR upscales its size is used instead.",
        // advancedGraphics.scalingMode: frame_render_ratio_by_mode_q.
        target: field(0x594, Kind::I32),
        choices: &[
            c("1/1", 0.0),
            c("1/2", 1.0),
            c("2/3", 2.0),
            c("3/4", 3.0),
            c("4/5", 4.0),
            c("5/6", 5.0),
            c("7/8", 6.0),
            c("9/10", 7.0),
            c("11/12", 8.0),
            c("14/15", 9.0),
            c("29/30", 10.0),
        ],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "taa",
        page: Page::Picture,
        label: "Temporal anti-aliasing",
        about: "The title's temporal anti-aliasing: 0 turns it off, above 0 on (1 is the title's default).",
        // graphics.taa: frame_settings_apply_sharpen_taa_fsr (> 0, == 1).
        target: field(0x4CC, Kind::I32),
        choices: &[c("0", 0.0), c("1", 1.0), c("2", 2.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur",
        page: Page::Picture,
        label: "Motion blur",
        about: "The title's motion blur.",
        // advancedGraphics.motionBlur: frame_settings_apply_motion_blur.
        target: field(0x56C, Kind::Bool),
        choices: SWITCH,
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur_limit",
        page: Page::Picture,
        label: "Motion blur limit",
        about: "Longest blur, the limit of the motion blur's length (the title's default is 16).",
        // advancedGraphics.motionBlurLimit: read every frame by
        // frame_settings_apply_motion_blur.
        target: field(0x570, Kind::F32),
        choices: &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "motion_blur_scale",
        page: Page::Picture,
        label: "Motion blur scale",
        about: "Strength of the motion blur, a factor on its length (the title's default is 1).",
        target: field(0x574, Kind::F32),
        choices: &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "gamma",
        page: Page::Picture,
        label: "Gamma",
        about: "The picture's gamma, 2.4 at the title's default of 15 (gamma x 0.0533 + 1.6).",
        // graphics.gamma: frame_render_settings_init_q at the renderer's
        // start, and frame_settings_listener_gamma_q, a listener of the
        // settings manager's, at every apply that changes it.
        target: field(0x490, Kind::U32),
        choices: &[
            c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("5", 5.0), c("6", 6.0), c("7", 7.0),
            c("8", 8.0), c("9", 9.0), c("10", 10.0), c("11", 11.0), c("12", 12.0), c("13", 13.0), c("14", 14.0),
            c("15", 15.0), c("16", 16.0), c("17", 17.0), c("18", 18.0), c("19", 19.0), c("20", 20.0), c("21", 21.0),
            c("22", 22.0), c("23", 23.0), c("24", 24.0), c("25", 25.0), c("26", 26.0), c("27", 27.0), c("28", 28.0),
            c("29", 29.0), c("30", 30.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "sync_interval",
        page: Page::Picture,
        label: "Sync interval",
        about: "Display refreshes a frame; it sets the frame rate only while the frame-rate cap is 0.",
        // video.vSync: frame_settings_target_fps.
        target: field(0x664, Kind::U32),
        choices: &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)],
        when: When::Reset,
        env: None,
    },
    untested("desired_fps", "Desired frame rate", "A frame rate the title keeps beside the cap; no reader of it was found.", 0x49c, Kind::U32, &[c("30", 30.0), c("40", 40.0), c("60", 60.0)], When::Now),
    untested("directional_shadow_quality", "Sun shadow quality", "Quality of the sun's shadows.", 0x4a0, Kind::I32, QUALITY, When::Reset),
    untested("global_illumination_quality", "Global illumination quality", "Quality of the global illumination (high recommended on Series S; ultra can cause blue light-bleed).", 0x4a8, Kind::I32, QUALITY, When::Reset),
    untested("graphics_quality_preset", "Graphics quality preset", "The title's graphics preset number; no reader of it was found.", 0x4ac, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("hair_quality", "Hair quality", "Quality of character hair rendering.", 0x4b0, Kind::I32, QUALITY, When::Reset),
    untested("lighting_quality", "Lighting quality", "Quality of the lighting.", 0x4b4, Kind::I32, QUALITY, When::Now),
    untested("local_shadow_quality", "Local shadow quality", "Quality of the shadows of local lights (avoid ultra at 4K — known title crash).", 0x4b8, Kind::I32, QUALITY, When::Reset),
    untested("mirror_quality", "Mirror quality", "Quality of mirror reflections.", 0x4bc, Kind::I32, QUALITY, When::Reset),
    untested("particle_quality", "Particle quality", "Quality of particles.", 0x4c0, Kind::I32, QUALITY, When::Now),
    untested("reflection_quality", "Reflection quality", "Quality of reflections.", 0x4c4, Kind::I32, QUALITY, When::Reset),
    untested("subsurface_scatter_quality", "Subsurface scattering", "Quality of subsurface scattering (skin and the like).", 0x4c8, Kind::I32, QUALITY, When::Reset),
    untested("tessellation", "Tessellation", "Tessellation level.", 0x4d0, Kind::I32, QUALITY, When::Now),
    untested("texture_quality", "Texture quality", "Texture quality; no reader of it was found.", 0x4d4, Kind::I32, QUALITY, When::Now),
    untested("volumetrics_quality", "Volumetrics quality", "Quality of volumetric effects (fog, light shafts).", 0x4d8, Kind::I32, QUALITY, When::Now),
    untested("water_quality", "Water quality", "Quality of water.", 0x4dc, Kind::I32, QUALITY, When::Now),
    untested("async_compute_enabled", "Asynchronous compute", "Lets the title run work on its asynchronous compute queue.", 0x4f0, Kind::Bool, SWITCH, When::Now),
    untested("alpha_transmission", "Light through thin surfaces", "Quality of light through thin surfaces (leaves, cloth).", 0x4f4, Kind::I32, QUALITY, When::Now),
    untested("bvh_quality", "Ray-tracing structure quality", "Quality of the ray-tracing structures.", 0x4f8, Kind::I32, QUALITY, When::Now),
    untested("damage_models_enabled", "Damage models", "Damage models of vehicles and objects.", 0x4fc, Kind::Bool, SWITCH, When::Now),
    untested("decal_quality", "Decal quality", "Quality of decals.", 0x500, Kind::I32, QUALITY, When::Now),
    untested("decoration_resolution_shift", "Decoration texture shift", "Resolution of decoration textures, as a power-of-two shift down.", 0x504, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Reset),
    untested("deepsurface_quality", "Deep surface quality", "Quality of deep surfaces (snow, mud, sand that deforms).", 0x508, Kind::I32, QUALITY, When::Reset),
    untested("directional_screen_space_shadow_quality", "Sun screen-space shadows", "Quality of the sun's screen-space shadows.", 0x50c, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("fur_display_quality", "Fur display quality", "Quality of fur.", 0x514, Kind::I32, QUALITY, When::Now),
    untested("grass_lod", "Grass detail distance", "Distance scale of grass detail.", 0x518, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("hair_gpu_memory_budget", "Hair memory budget", "Memory budget of hair on the card.", 0x51c, Kind::I32, QUALITY, When::Now),
    untested("hair_simulation_quality", "Hair simulation quality", "Quality of the hair simulation.", 0x520, Kind::I32, QUALITY, When::Now),
    untested("lod_scale", "Object detail distance", "Distance scale of object detail.", 0x524, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_global", "Texture distance, all", "Texture detail distance scale, all textures.", 0x528, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_mat_high", "Texture distance, high mat.", "Texture detail distance scale, high-detail materials.", 0x52c, Kind::F32, &[c("0.0625", 0.0625), c("0.125", 0.125), c("0.1875", 0.1875), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested("tex_lod_scale_mat_med", "Texture distance, medium mat.", "Texture detail distance scale, medium-detail materials.", 0x530, Kind::F32, &[c("0.125", 0.125), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("2", 2.0)], When::Now),
    untested("tex_lod_scale_mat_low", "Texture distance, low mat.", "Texture detail distance scale, low-detail materials.", 0x534, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_buildings", "Texture distance, buildings", "Texture detail distance scale, buildings.", 0x538, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_objects", "Texture distance, objects", "Texture detail distance scale, objects.", 0x53c, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_hd", "Texture distance, HD models", "Texture detail distance scale, high-detail models.", 0x540, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_orphan_hd", "Texture distance, lone HD", "Texture detail distance scale, high-detail models without a parent.", 0x544, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_lod", "Texture distance, distant", "Texture detail distance scale, distant models.", 0x548, Kind::F32, &[c("0.5", 0.5), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested("tex_lod_scale_slod1", "Texture distance, far 1", "Texture detail distance scale, far models, level 1.", 0x54c, Kind::F32, &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("16", 16.0)], When::Now),
    untested("tex_lod_scale_slod2", "Texture distance, far 2", "Texture detail distance scale, far models, level 2.", 0x550, Kind::F32, &[c("2", 2.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("32", 32.0)], When::Now),
    untested("tex_lod_scale_slod3", "Texture distance, far 3", "Texture detail distance scale, far models, level 3.", 0x554, Kind::F32, &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("64", 64.0)], When::Now),
    untested("tex_lod_scale_slod4", "Texture distance, far 4", "Texture detail distance scale, far models, level 4.", 0x558, Kind::F32, &[c("8", 8.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("48", 48.0), c("64", 64.0), c("128", 128.0)], When::Now),
    untested("small_cull_threshold", "Small object cull size", "Size under which small objects are not drawn.", 0x55c, Kind::F32, &[c("0", 0.0), c("0.5", 0.5), c("1", 1.0), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("max_tex_upgrades_per_frame", "Texture upgrades a frame", "Texture detail upgrades the streamer makes a frame at most.", 0x560, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("5", 5.0), c("10", 10.0), c("20", 20.0), c("40", 40.0)], When::Now),
    untested("texture_streaming_quality", "Texture streaming quality", "Quality of texture streaming.", 0x564, Kind::I32, QUALITY, When::Now),
    untested("lens_flares_screen_res_div_exponent", "Lens flare resolution shift", "Resolution of lens flares, as a power-of-two division of the screen.", 0x568, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)], When::Now),
    untested("particle_lighting_quality", "Particle lighting quality", "Quality of dynamic lighting on rain, smoke, spray and sparks.", 0x578, Kind::I32, QUALITY, When::Now),
    untested("ped_max_texture_quality", "People texture limit", "Highest texture quality of people.", 0x57c, Kind::I32, QUALITY, When::Now),
    untested("ped_prop_max_texture_quality", "People props texture limit", "Highest texture quality of people's props.", 0x580, Kind::I32, QUALITY, When::Now),
    untested("pom_quality", "Parallax occlusion quality", "Quality of parallax occlusion mapping.", 0x584, Kind::I32, QUALITY, When::Now),
    untested("rt_directional_shadows", "Ray-traced sun shadows", "Ray-traced shadows of the sun.", 0x588, Kind::I32, QUALITY, When::Now),
    untested("rt_local_shadows", "Ray-traced local shadows", "Ray-traced shadows of local lights (keep at low or medium; high/ultra crashes the title).", 0x58c, Kind::I32, QUALITY, When::Now),
    untested("rt_lod_light_shadows", "Ray-traced distant lights", "Ray-traced shadows of distant lights.", 0x590, Kind::Bool, SWITCH, When::Now),
    untested("rt_dynamic_shadows", "Ray-traced moving shadows", "Ray-traced shadows of moving objects.", 0x591, Kind::Bool, SWITCH, When::Now),
    // The title's own table halves resolution 2, 1, 0 and 1 times from low to ultra: high is sharpest.
    untested("shadow_alpha_shadow_quality", "See-through shadow quality", "Quality of shadows of see-through surfaces (High has the highest resolution; Ultra drops back to Medium).", 0x59c, Kind::I32, QUALITY, When::Now),
    untested("shadow_alpha_tinted_shadows", "Tinted see-through shadows", "Tinted shadows of see-through surfaces.", 0x5a0, Kind::Bool, SWITCH, When::Now),
    untested("shadow_grass_shadows", "Grass shadows", "Quality of grass shadows.", 0x5a4, Kind::I32, QUALITY, When::Now),
    untested("shadow_long_shadows", "Long shadows", "Long shadows.", 0x5a8, Kind::Bool, SWITCH, When::Now),
    untested("shadow_particle_shadows", "Particle shadows", "Shadows of particles.", 0x5a9, Kind::Bool, SWITCH, When::Now),
    untested("shadow_soft_shadows", "Soft shadows", "Soft shadows.", 0x5ac, Kind::I32, QUALITY, When::Reset),
    untested("sharpen_intensity", "Sharpening strength (adv.)", "A second sharpening strength, of the advanced part; no reader of it was found.", 0x5b4, Kind::F32, &[c("0", 0.0), c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.25", 1.25), c("1.5", 1.5), c("2", 2.0)], When::Now),
    untested("ssro_sample_count", "Screen-space samples", "Samples of the screen-space reflection and occlusion.", 0x5b8, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested("transfer_queues_enabled", "Transfer queues", "Lets the title use its transfer queues.", 0x5c4, Kind::Bool, SWITCH, When::Now),
    untested("tree_quality", "Tree quality", "Quality of trees.", 0x5c8, Kind::I32, QUALITY, When::Now),
    untested("tree_tessellation_enabled", "Tree tessellation", "Tessellation of trees.", 0x5cc, Kind::Bool, SWITCH, When::Now),
    untested("imposter_quality", "Imposter quality", "Quality of imposters (flat stand-ins for distant objects).", 0x5d0, Kind::I32, QUALITY, When::Now),
    untested("vehicle_lod_bias", "Vehicle detail bias", "Detail bias of vehicles.", 0x5d4, Kind::F32, &[c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested("vehicle_max_texture_quality", "Vehicle texture limit", "Highest texture quality of vehicles.", 0x5d8, Kind::I32, QUALITY, When::Now),
    untested("vehicle_hd_count", "High-detail vehicles", "Vehicles in high detail at once.", 0x5dc, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0)], When::Now),
    untested("volumetrics_lighting_quality", "Volumetric lighting quality", "Quality of the lighting of volumetric effects.", 0x5e0, Kind::I32, QUALITY, When::Reset),
    untested("volumetrics_raymarch_resolution_unclamped", "Volumetric full resolution", "Ray marching of volumetric effects at an unclamped resolution.", 0x5e8, Kind::Bool, SWITCH, When::Reset),
    untested("water_lighting_quality", "Water lighting quality", "Quality of the lighting of water.", 0x5ec, Kind::I32, QUALITY, When::Reset),
    untested("water_reflection_res_x", "Water reflection width", "Width of the water reflection.", 0x5f0, Kind::I32, &[c("256", 256.0), c("512", 512.0), c("1024", 1024.0), c("2048", 2048.0)], When::Now),
    untested("water_reflection_res_y", "Water reflection height", "Height of the water reflection.", 0x5f4, Kind::I32, &[c("128", 128.0), c("256", 256.0), c("512", 512.0), c("1024", 1024.0)], When::Now),
    untested("water_reflection_ssr", "Water screen-space reflection", "Screen-space reflections on water.", 0x5f8, Kind::Bool, SWITCH, When::Now),
    untested("water_simulation_quality", "Water simulation quality", "Quality of the water simulation.", 0x604, Kind::I32, QUALITY, When::Reset),
    untested("water_surface_wave_sim_quality", "Water wave simulation", "Quality of the water surface wave simulation.", 0x608, Kind::I32, QUALITY, When::Now),
    untested("water_tessellation_quality", "Water tessellation", "Tessellation of water.", 0x60c, Kind::I32, QUALITY, When::Now),
    untested("weapon_max_texture_quality", "Weapon texture limit", "Highest texture quality of weapons.", 0x610, Kind::I32, QUALITY, When::Now),
    untested("world_height_shadow_quality", "Height-map shadow quality", "Quality of the world height-map shadows.", 0x614, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("map_msaa", "Map multisampling", "Multisampling of the map.", 0x618, Kind::Bool, SWITCH, When::Now),
    untested("vrs_enabled", "Variable-rate shading", "Variable-rate shading.", 0x619, Kind::Bool, SWITCH, When::Now),
    untested("timecycle_quality", "Time-of-day quality", "Quality of the time-of-day effects.", 0x61c, Kind::I32, QUALITY, When::Now),
    untested("manual_mip_bias", "Texture level bias", "Texture level bias added by hand (below 0 sharper, above 0 blurrier).", 0x620, Kind::F32, &[c("-2", -2.0), c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, width: usize) -> usize {
        let mut lines = 1;
        let mut col = 0;
        for word in text.split_whitespace() {
            let w = word.chars().count();
            if col > 0 && col + 1 + w <= width {
                col += 1 + w;
            } else {
                if col > 0 {
                    lines += 1;
                }
                col = w;
            }
        }
        lines
    }

    #[test]
    fn resolution_offers_the_titles_sizes_and_16_10_ones() {
        let def = SETTINGS.iter().find(|s| s.key == "resolution").unwrap();
        let sizes: Vec<(u32, u32)> = def.choices.iter().map(|c| size_of(c.value)).collect();
        for (w, h) in TITLE_SIZES {
            assert!(sizes.contains(&(w, h)), "{w}x{h}");
            assert!(title_lists(w, h));
        }
        for c in def.choices {
            let (w, h) = size_of(c.value);
            assert_eq!(c.text, format!("{w}x{h}"));
            assert_eq!(output_choice(&c.text.to_uppercase()), Some((w, h)));
            // Every size the title does not list is 16:10 or ultrawide
            // (wider than 16:9), inside larp-ultrawide's range (640-7680 x 360-4320).
            if !title_lists(w, h) {
                assert!(w * 10 == h * 16 || w * 9 > h * 16, "{w}x{h}");
                assert!((640..=7680).contains(&w) && (360..=4320).contains(&h));
            }
        }
        assert_eq!(ui_plane(2560, 1600), (3840, 2400));
        assert_eq!(ui_plane(1920, 1200), (3840, 2400));
        assert_eq!(ui_plane(3840, 2400), (3840, 2400));
        assert_eq!(ui_plane(1920, 1080), (3840, 2160));
        assert_eq!(output_choice(" 2560x1600 "), Some((2560, 1600)));
        assert!(!title_lists(2560, 1600));
        assert_eq!(output_choice("3440x1440"), Some((3440, 1440)));
        assert!(!title_lists(3440, 1440));
        assert_eq!(ui_plane(3440, 1440), (5160, 2160));
        assert_eq!(output_choice("3440x1441"), None);
    }

    #[test]
    fn every_key_is_in_the_table_once() {
        for (n, s) in SETTINGS.iter().enumerate() {
            assert!(SETTINGS[n + 1..].iter().all(|o| o.key != s.key), "{}", s.key);
            if let Some(env) = s.env {
                assert!(SETTINGS[n + 1..].iter().all(|o| o.env != Some(env)), "{env}");
            }
        }
    }

    #[test]
    fn noops_are_hidden_from_ui_and_never_in_presets() {
        let noops = [
            "desired_fps",
            "graphics_quality_preset",
            "texture_quality",
            "sharpen_intensity",
        ];
        for key in noops {
            let s = SETTINGS.iter().find(|s| s.key == key).expect(key);
            assert!(s.is_noop(), "{key} must be marked noop");
            assert!(s.ini_only(), "{key} must be ini_only");
        }
        let non_noop_count = SETTINGS.iter().filter(|s| !s.is_noop()).count();
        assert_eq!(non_noop_count + noops.len(), SETTINGS.len());
    }

    #[test]
    fn canonical_presets_are_valid_consistent_and_monotonic() {
        let forbidden = [
            "resolution",
            "upscaler",
            "upscaler_mode",
            "frame_generation",
            "frame_generator",
            "frame_rate",
            "display_mode",
            "hdr",
            "taa",
            "texture_detail",
        ];
        let base_keys: Vec<&str> = PRESET_LOW.iter().map(|(k, _)| *k).collect();
        assert!(base_keys.len() >= 40, "expected rich real preset levers");

        for preset in PresetId::ALL {
            let entries = preset.entries();
            let keys: Vec<&str> = entries.iter().map(|(k, _)| *k).collect();
            assert_eq!(
                keys, base_keys,
                "preset {:?} must cover identical key set so switching leaves zero stale overrides",
                preset
            );
            for &(key, val) in entries {
                assert!(
                    !forbidden.contains(&key),
                    "preset {:?} must not tamper with {key}",
                    preset
                );
                let def = SETTINGS
                    .iter()
                    .find(|s| s.key == key)
                    .unwrap_or_else(|| panic!("preset {:?} references unknown key {key}", preset));
                assert!(!def.is_noop(), "preset {:?} references noop {key}", preset);
                assert!(!def.ini_only(), "preset {:?} references ini_only {key}", preset);
                assert!(!def.at_launch(), "preset {:?} references launch-only {key}", preset);
                assert!(
                    def.choices.iter().any(|c| c.text == val),
                    "preset {:?} has invalid value `{val}` for {key}",
                    preset
                );
            }
        }

        // Verify strict quality monotonicity across Low <= Medium <= High <= Ultra.
        // (`lens_flares_screen_res_div_exponent` and `small_cull_threshold` are inverse:
        // lower value = higher resolution / keeps smaller nearby objects like wires and rain.)
        for i in 0..base_keys.len() {
            let key = base_keys[i];
            let def = SETTINGS.iter().find(|s| s.key == key).unwrap();
            let vals: Vec<f64> = PresetId::ALL
                .iter()
                .map(|p| {
                    let txt = p.entries()[i].1;
                    def.choices.iter().find(|c| c.text == txt).unwrap().value
                })
                .collect();
            if matches!(key, "lens_flares_screen_res_div_exponent" | "small_cull_threshold") {
                assert!(
                    vals.windows(2).all(|w| w[0] >= w[1]),
                    "{key} must decrease from Low to Ultra: {vals:?}"
                );
            } else {
                assert!(
                    vals.windows(2).all(|w| w[0] <= w[1]),
                    "{key} must be monotonically non-decreasing from Low to Ultra: {vals:?}"
                );
            }
        }
        // Crash-risk safety guards: no canonical preset may ship known title crash values.
        for preset in PresetId::ALL {
            for &(key, val) in preset.entries() {
                if key == "rt_local_shadows" {
                    assert!(
                        matches!(val, "low" | "medium"),
                        "preset {:?} must cap rt_local_shadows at medium (got {val})",
                        preset
                    );
                }
                if key == "local_shadow_quality" {
                    assert_ne!(
                        val, "ultra",
                        "preset {:?} must not set local_shadow_quality = ultra (4K crash)",
                        preset
                    );
                }
            }
        }
        assert_eq!(PresetId::parse("low"), Some(PresetId::Low));
        assert_eq!(PresetId::parse("ULTRA"), Some(PresetId::Ultra));
        assert_eq!(PresetId::parse("unknown"), None);
    }

    #[test]
    fn every_ui_setting_has_defined_impact() {
        for s in SETTINGS.iter().filter(|s| !s.ini_only()) {
            let imp = s.impact();
            if s.key != "first_person" {
                assert!(
                    imp.cpu != ImpactLevel::None
                        || imp.gpu != ImpactLevel::None
                        || imp.vram != ImpactLevel::None
                        || imp.ram != ImpactLevel::None,
                    "UI setting {} is missing Impact classification",
                    s.key
                );
            }
        }
    }

    #[test]
    fn the_screen_effects_keep_the_titles_look_unless_asked() {
        let keys = ["depth_of_field", "vignette", "aim_vignette", "dark_edges", "heat_haze"];
        for key in keys {
            let s = SETTINGS.iter().find(|s| s.key == key).expect(key);
            assert!(matches!(s.target, Target::ScreenEffect(_)), "{key}");
            assert_eq!(s.page, Page::Picture, "{key}");
            assert_eq!(s.choices, SWITCH, "{key}");
            assert_eq!(s.target.layer_default(), Some("on"), "{key}");
            assert!(!s.target.in_block(), "{key}");
            assert!(!s.at_launch(), "{key}");
            assert!(matches!(s.when, When::Start(_)), "{key}");
            assert_eq!(s.env, Some(format!("LARP_{}", key.to_ascii_uppercase()).as_str()), "{key}");
            assert!(s.about.starts_with("Experimental"), "{key}");
            assert!(lines(s.about, 74) <= 2, "{key}: {}", s.about);
        }
    }
}
