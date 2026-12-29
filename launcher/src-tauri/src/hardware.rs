use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpu: Option<String>,
    pub vendor_id: u32,
    /// Canonical GPU vendor slug: `"amd"`, `"nvidia"`, `"intel"`, or `"other"`.
    pub vendor: String,
    pub vram_bytes: Option<usize>,
    pub ram_bytes: Option<u64>,
    pub logical_cores: usize,
    pub os: String,
    /// Hardware-tailored recommendations (informational — never forced).
    pub recommended_console: String,
    pub recommended_upscaler: String,
    pub recommended_stream_mb: u64,
}

/// Real-time DXGI local VRAM pre-flight snapshot (read before launching `bta6.exe`).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VramPreflight {
    pub dedicated_mb: u64,
    pub budget_mb: u64,
    pub current_usage_mb: u64,
    pub external_used_mb: u64,
    pub headroom_mb: u64,
    /// `"ok"`, `"tight"`, or `"critical"`.
    pub status: String,
}

pub fn classify_vram_preflight(dedicated_mb: u64, budget_mb: u64, current_usage_mb: u64) -> VramPreflight {
    let external_used_mb = dedicated_mb.saturating_sub(budget_mb);
    let headroom_mb = budget_mb.saturating_sub(current_usage_mb);
    let status = if dedicated_mb == 0 {
        "ok"
    } else if headroom_mb >= 6_200 || headroom_mb * 100 >= dedicated_mb * 75 {
        "ok"
    } else if headroom_mb >= 5_400 || headroom_mb * 100 >= dedicated_mb * 65 {
        "tight"
    } else {
        "critical"
    };
    VramPreflight {
        dedicated_mb,
        budget_mb,
        current_usage_mb,
        external_used_mb,
        headroom_mb,
        status: status.to_owned(),
    }
}

#[cfg(windows)]
pub fn query_vram_preflight() -> Option<VramPreflight> {
    use windows::{
        Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter1,
            IDXGIAdapter3, IDXGIFactory1, IDXGIFactory6,
        },
        core::Interface,
    };
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let preferred = factory.cast::<IDXGIFactory6>().ok();
        let adapter = (0..)
            .map_while(|index| {
                preferred
                    .as_ref()
                    .map_or_else(
                        || factory.EnumAdapters1(index),
                        |f| {
                            f.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                                index,
                                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                            )
                        },
                    )
                    .ok()
            })
            .find(|a| {
                a.GetDesc1().ok().is_some_and(|desc| {
                    desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0
                        && (desc.DedicatedVideoMemory > 0
                            || matches!(desc.VendorId, 0x10de | 0x1002 | 0x8086))
                })
            })?;
        let desc = adapter.GetDesc1().ok()?;
        let adapter3 = adapter.cast::<IDXGIAdapter3>().ok()?;
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        adapter3
            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
            .ok()?;
        Some(classify_vram_preflight(
            (desc.DedicatedVideoMemory as u64) >> 20,
            info.Budget >> 20,
            info.CurrentUsage >> 20,
        ))
    }
}

#[cfg(not(windows))]
pub fn query_vram_preflight() -> Option<VramPreflight> {
    None
}

pub fn vendor_slug(vendor_id: u32, gpu_name: Option<&str>) -> &'static str {
    match vendor_id {
        0x1002 => "amd",
        0x10de => "nvidia",
        0x8086 => "intel",
        _ => {
            if let Some(name) = gpu_name {
                let low = name.to_ascii_lowercase();
                if low.contains("nvidia") || low.contains("geforce") || low.contains("rtx") || low.contains("gtx") {
                    return "nvidia";
                }
                if low.contains("radeon") || low.contains("amd") {
                    return "amd";
                }
                if low.contains("intel") || low.contains("arc") {
                    return "intel";
                }
            }
            "other"
        }
    }
}

pub fn recommend_profile(vendor: &str, vram_bytes: Option<usize>) -> (&'static str, &'static str, u64) {
    let vram_gb = vram_bytes.map_or(0.0, |b| b as f64 / (1u64 << 30) as f64);
    let console = if vram_gb >= 11.0 { "series-x" } else { "series-s" };
    let upscaler = match vendor {
        "nvidia" => "dlss",
        "intel" => "xess",
        _ => "fsr",
    };
    let stream_mb = if vram_gb >= 15.0 {
        3600
    } else if vram_gb >= 10.5 {
        2600
    } else {
        1800
    };
    (console, upscaler, stream_mb)
}

pub fn primary_vendor() -> &'static str {
    static VENDOR: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    *VENDOR.get_or_init(|| {
        let hw = detect();
        match hw.vendor.as_str() {
            "amd" => "amd",
            "nvidia" => "nvidia",
            "intel" => "intel",
            _ => "other",
        }
    })
}

#[cfg(windows)]
pub fn detect() -> Hardware {
    use windows::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::{
            Graphics::Dxgi::{
                CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIFactory1, IDXGIFactory6,
            },
            System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX, OSVERSIONINFOW},
        },
        core::Interface,
    };

    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    let adapter = unsafe {
        CreateDXGIFactory1::<IDXGIFactory1>()
            .ok()
            .and_then(|factory| {
                let preferred = factory.cast::<IDXGIFactory6>().ok();
                (0..)
                    .map_while(|index| {
                        preferred
                            .as_ref()
                            .map_or_else(
                                || factory.EnumAdapters1(index),
                                |factory| {
                                    factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                                        index,
                                        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                                    )
                                },
                            )
                            .ok()
                    })
                    .filter_map(|adapter| adapter.GetDesc1().ok())
                    .find(|desc| {
                        desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0
                            && (desc.DedicatedVideoMemory > 0
                                || matches!(desc.VendorId, 0x10de | 0x1002 | 0x8086))
                    })
            })
    };
    let os = if unsafe { RtlGetVersion(&mut version) }.is_ok() {
        let name = if version.dwBuildNumber >= 22000 {
            "Windows 11"
        } else {
            "Windows"
        };
        format!(
            "{name} · {}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        )
    } else {
        "Windows".into()
    };
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let ram_bytes = unsafe { GlobalMemoryStatusEx(&mut mem) }
        .ok()
        .map(|_| mem.ullTotalPhys);

    let gpu = adapter.as_ref().map(|desc| {
        String::from_utf16_lossy(&desc.Description)
            .trim_end_matches('\0')
            .to_owned()
    });
    let vendor_id = adapter.as_ref().map_or(0, |desc| desc.VendorId);
    let vendor = vendor_slug(vendor_id, gpu.as_deref());
    let vram_bytes = adapter.map(|desc| desc.DedicatedVideoMemory);
    let (rec_console, rec_upscaler, rec_stream_mb) = recommend_profile(vendor, vram_bytes);

    Hardware {
        gpu,
        vendor_id,
        vendor: vendor.to_owned(),
        vram_bytes,
        ram_bytes,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os,
        recommended_console: rec_console.to_owned(),
        recommended_upscaler: rec_upscaler.to_owned(),
        recommended_stream_mb: rec_stream_mb,
    }
}

#[cfg(not(windows))]
pub fn detect() -> Hardware {
    Hardware {
        gpu: None,
        vendor_id: 0,
        vendor: "other".into(),
        vram_bytes: None,
        ram_bytes: None,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os: std::env::consts::OS.to_owned(),
        recommended_console: "series-s".into(),
        recommended_upscaler: "fsr".into(),
        recommended_stream_mb: 1800,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vram_preflight_classifies_clean_vs_contended_8gb_desktop() {
        let clean = classify_vram_preflight(8_146, 7_027, 0);
        assert_eq!(clean.status, "ok");
        assert_eq!(clean.external_used_mb, 1_119);
        assert_eq!(clean.headroom_mb, 7_027);

        let tight = classify_vram_preflight(8_146, 5_900, 0);
        assert_eq!(tight.status, "tight");
        assert_eq!(tight.external_used_mb, 2_246);

        let crit = classify_vram_preflight(8_146, 5_100, 0);
        assert_eq!(crit.status, "critical");
    }
}
