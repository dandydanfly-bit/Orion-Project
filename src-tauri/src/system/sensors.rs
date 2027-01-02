//! Native Zero-Subprocess Hardware Sensors for Windows (`nvml.dll` + `pdh.dll`).
//! - Dynamically binds NVIDIA `nvml.dll` when present for exact GPU utilization (%),
//!   silicon core temperature (°C), and VRAM used/total (GB) in ~0.05 ms.
//! - Dynamically binds Windows `pdh.dll` for universal 3D GPU engine utilization (%)
//!   (Intel/AMD/NVIDIA) and ACPI Thermal Zone temperature (°C) without admin privileges.

#[derive(Debug, Clone, Default)]
pub struct HardwareSensorReading {
    pub gpu_pct: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub sys_temp_c: Option<f32>,
    pub vram_used_gb: Option<f64>,
    pub vram_total_gb: Option<f64>,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::HardwareSensorReading;
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    #[repr(C)]
    struct NvmlUtilization {
        gpu: u32,
        memory: u32,
    }

    #[repr(C)]
    struct NvmlMemory {
        total: u64,
        free: u64,
        used: u64,
    }

    type NvmlInitV2 = unsafe extern "C" fn() -> i32;
    type NvmlDeviceGetHandleByIndexV2 = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
    type NvmlDeviceGetUtilizationRates =
        unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
    type NvmlDeviceGetTemperature = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
    type NvmlDeviceGetMemoryInfo = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32;

    struct NvmlHandle {
        device: *mut c_void,
        get_util: NvmlDeviceGetUtilizationRates,
        get_temp: NvmlDeviceGetTemperature,
        get_mem: NvmlDeviceGetMemoryInfo,
    }

    unsafe impl Send for NvmlHandle {}

    impl NvmlHandle {
        fn try_init() -> Option<Self> {
            unsafe {
                let lib_name: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
                let hmod = LoadLibraryW(lib_name.as_ptr());
                if hmod.is_null() {
                    return None;
                }
                let init_fn: NvmlInitV2 = std::mem::transmute(GetProcAddress(
                    hmod,
                    c"nvmlInit_v2".as_ptr() as *const u8,
                )?);
                if init_fn() != 0 {
                    return None;
                }
                let get_handle: NvmlDeviceGetHandleByIndexV2 = std::mem::transmute(
                    GetProcAddress(hmod, c"nvmlDeviceGetHandleByIndex_v2".as_ptr() as *const u8)?,
                );
                let mut device: *mut c_void = std::ptr::null_mut();
                if get_handle(0, &mut device) != 0 || device.is_null() {
                    return None;
                }
                let get_util: NvmlDeviceGetUtilizationRates = std::mem::transmute(
                    GetProcAddress(hmod, c"nvmlDeviceGetUtilizationRates".as_ptr() as *const u8)?,
                );
                let get_temp: NvmlDeviceGetTemperature = std::mem::transmute(GetProcAddress(
                    hmod,
                    c"nvmlDeviceGetTemperature".as_ptr() as *const u8,
                )?);
                let get_mem: NvmlDeviceGetMemoryInfo = std::mem::transmute(GetProcAddress(
                    hmod,
                    c"nvmlDeviceGetMemoryInfo".as_ptr() as *const u8,
                )?);
                Some(Self {
                    device,
                    get_util,
                    get_temp,
                    get_mem,
                })
            }
        }

        fn read(&self) -> (Option<f32>, Option<f32>, Option<f64>, Option<f64>) {
            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            let gpu_pct = unsafe {
                if (self.get_util)(self.device, &mut util) == 0 {
                    Some((util.gpu as f32).clamp(0.0, 100.0))
                } else {
                    None
                }
            };
            let mut temp: u32 = 0;
            let gpu_temp = unsafe {
                if (self.get_temp)(self.device, 0, &mut temp) == 0 && temp > 0 && temp < 130 {
                    Some(temp as f32)
                } else {
                    None
                }
            };
            let mut mem = NvmlMemory {
                total: 0,
                free: 0,
                used: 0,
            };
            let (vram_used, vram_total) = unsafe {
                if (self.get_mem)(self.device, &mut mem) == 0 && mem.total > 0 {
                    let u = ((mem.used as f64 / 1_073_741_824.0) * 10.0).round() / 10.0;
                    let t = ((mem.total as f64 / 1_073_741_824.0) * 10.0).round() / 10.0;
                    (Some(u), Some(t))
                } else {
                    (None, None)
                }
            };
            (gpu_pct, gpu_temp, vram_used, vram_total)
        }
    }

    // PDH C ABI definitions (pdh.dll)
    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
    const PDH_MORE_DATA: u32 = 0x8000_07D2;

    #[repr(C)]
    struct PdhFmtCounterValueDouble {
        c_status: u32,
        _pad: u32,
        double_value: f64,
    }

    #[repr(C)]
    struct PdhFmtCounterValueItemW {
        sz_name: *mut u16,
        fmt_value: PdhFmtCounterValueDouble,
    }

    type PdhOpenQueryW = unsafe extern "system" fn(*const u16, usize, *mut *mut c_void) -> u32;
    type PdhAddEnglishCounterW =
        unsafe extern "system" fn(*mut c_void, *const u16, usize, *mut *mut c_void) -> u32;
    type PdhCollectQueryData = unsafe extern "system" fn(*mut c_void) -> u32;
    type PdhGetFormattedCounterArrayW =
        unsafe extern "system" fn(*mut c_void, u32, *mut u32, *mut u32, *mut c_void) -> u32;

    struct PdhHandle {
        query: *mut c_void,
        gpu_counter: *mut c_void,
        temp_counter: *mut c_void,
        collect: PdhCollectQueryData,
        get_array: PdhGetFormattedCounterArrayW,
    }

    unsafe impl Send for PdhHandle {}

    impl PdhHandle {
        fn try_init() -> Option<Self> {
            unsafe {
                let lib_name: Vec<u16> = "pdh.dll\0".encode_utf16().collect();
                let hmod = LoadLibraryW(lib_name.as_ptr());
                if hmod.is_null() {
                    return None;
                }
                let open_q: PdhOpenQueryW = std::mem::transmute(GetProcAddress(
                    hmod,
                    c"PdhOpenQueryW".as_ptr() as *const u8,
                )?);
                let add_c: PdhAddEnglishCounterW = std::mem::transmute(GetProcAddress(
                    hmod,
                    c"PdhAddEnglishCounterW".as_ptr() as *const u8,
                )?);
                let collect: PdhCollectQueryData = std::mem::transmute(GetProcAddress(
                    hmod,
                    c"PdhCollectQueryData".as_ptr() as *const u8,
                )?);
                let get_array: PdhGetFormattedCounterArrayW = std::mem::transmute(GetProcAddress(
                    hmod,
                    c"PdhGetFormattedCounterArrayW".as_ptr() as *const u8,
                )?);

                let mut query: *mut c_void = std::ptr::null_mut();
                if open_q(std::ptr::null(), 0, &mut query) != 0 || query.is_null() {
                    return None;
                }

                let gpu_path: Vec<u16> = "\\GPU Engine(*engtype_3D)\\Utilization Percentage\0"
                    .encode_utf16()
                    .collect();
                let mut gpu_counter: *mut c_void = std::ptr::null_mut();
                let _ = add_c(query, gpu_path.as_ptr(), 0, &mut gpu_counter);

                let temp_path: Vec<u16> = "\\Thermal Zone Information(*)\\Temperature\0"
                    .encode_utf16()
                    .collect();
                let mut temp_counter: *mut c_void = std::ptr::null_mut();
                let _ = add_c(query, temp_path.as_ptr(), 0, &mut temp_counter);

                if gpu_counter.is_null() && temp_counter.is_null() {
                    return None;
                }
                // Prime baseline sample for rate counters.
                let _ = collect(query);
                Some(Self {
                    query,
                    gpu_counter,
                    temp_counter,
                    collect,
                    get_array,
                })
            }
        }

        fn read_counter_values(&self, counter: *mut c_void) -> Vec<f64> {
            if counter.is_null() {
                return Vec::new();
            }
            unsafe {
                let mut buf_size: u32 = 0;
                let mut item_count: u32 = 0;
                let status = (self.get_array)(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    std::ptr::null_mut(),
                );
                if status != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
                    return Vec::new();
                }
                let mut buf = vec![0u8; buf_size as usize];
                let status2 = (self.get_array)(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    buf.as_mut_ptr() as *mut c_void,
                );
                if status2 != 0 {
                    return Vec::new();
                }
                let items = std::slice::from_raw_parts(
                    buf.as_ptr() as *const PdhFmtCounterValueItemW,
                    item_count as usize,
                );
                items
                    .iter()
                    .filter(|it| it.fmt_value.c_status == 0 && it.fmt_value.double_value.is_finite())
                    .map(|it| it.fmt_value.double_value)
                    .collect()
            }
        }

        fn read(&self) -> (Option<f32>, Option<f32>) {
            unsafe {
                if (self.collect)(self.query) != 0 {
                    return (None, None);
                }
            }
            let gpu_vals = self.read_counter_values(self.gpu_counter);
            let gpu_pct = if gpu_vals.is_empty() {
                None
            } else {
                let sum: f64 = gpu_vals.iter().sum();
                Some(((sum.clamp(0.0, 100.0) * 10.0).round() / 10.0) as f32)
            };

            let temp_vals = self.read_counter_values(self.temp_counter);
            let sys_temp = temp_vals
                .into_iter()
                .map(|k| k - 273.15)
                .filter(|c| *c > 5.0 && *c < 120.0)
                .fold(None::<f64>, |acc, c| Some(acc.map_or(c, |m| m.max(c))))
                .map(|c| ((c * 10.0).round() / 10.0) as f32);

            (gpu_pct, sys_temp)
        }
    }

    pub struct NativeSensorMonitor {
        nvml: Option<NvmlHandle>,
        pdh: Option<PdhHandle>,
    }

    impl NativeSensorMonitor {
        pub fn new() -> Self {
            Self {
                nvml: NvmlHandle::try_init(),
                pdh: PdhHandle::try_init(),
            }
        }

        pub fn sample(&mut self) -> HardwareSensorReading {
            let (nv_gpu, nv_temp, vram_used_gb, vram_total_gb) = self
                .nvml
                .as_ref()
                .map(|n| n.read())
                .unwrap_or((None, None, None, None));
            let (pdh_gpu, pdh_temp) = self
                .pdh
                .as_ref()
                .map(|p| p.read())
                .unwrap_or((None, None));

            // Combine NVML dGPU utilization and Windows 3D PDH utilization cleanly so both
            // integrated display work and discrete GPU workloads reflect accurately.
            let gpu_pct = match (nv_gpu, pdh_gpu) {
                (Some(a), Some(b)) => Some(((a.max(b) * 10.0).round()) / 10.0),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };

            HardwareSensorReading {
                gpu_pct,
                gpu_temp_c: nv_temp,
                sys_temp_c: pdh_temp,
                vram_used_gb,
                vram_total_gb,
            }
        }
    }

    impl Default for NativeSensorMonitor {
        fn default() -> Self {
            Self::new()
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::HardwareSensorReading;

    pub struct NativeSensorMonitor;

    impl NativeSensorMonitor {
        pub fn new() -> Self {
            Self
        }

        pub fn sample(&mut self) -> HardwareSensorReading {
            HardwareSensorReading::default()
        }
    }
}

pub use imp::NativeSensorMonitor;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_native_hardware_sensors_without_crash() {
        let mut mon = NativeSensorMonitor::new();
        std::thread::sleep(std::time::Duration::from_millis(80));
        let r = mon.sample();
        if let Some(g) = r.gpu_pct {
            assert!((0.0..=100.0).contains(&g));
        }
        if let Some(t) = r.gpu_temp_c {
            assert!(t > 0.0 && t < 130.0);
        }
    }
}
