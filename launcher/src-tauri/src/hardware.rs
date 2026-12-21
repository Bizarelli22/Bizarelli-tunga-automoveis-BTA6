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
