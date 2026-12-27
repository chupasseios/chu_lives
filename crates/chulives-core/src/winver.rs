//! Accurate Windows OS version detection via `RtlGetVersion` and feature gating.

use serde::{Deserialize, Serialize};

/// Minimum Windows build numbers per native capability.
pub const BUILD_WGC_BASE: u32 = 17134; // Windows 10 1803
pub const BUILD_WGC_CURSOR_TOGGLE: u32 = 19041; // Windows 10 2004
pub const BUILD_PROCESS_LOOPBACK: u32 = 20348; // Windows 10 20348 / Windows 11 21H2 (22000+)
pub const BUILD_WGC_BORDERLESS: u32 = 22000; // Windows 11 21H2

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

impl WindowsVersion {
    pub fn is_windows_11(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= 22000)
    }

    pub fn supports_wgc(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= BUILD_WGC_BASE)
    }

    pub fn supports_cursor_toggle(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= BUILD_WGC_CURSOR_TOGGLE)
    }

    pub fn supports_process_loopback(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= BUILD_PROCESS_LOOPBACK)
    }

    pub fn supports_borderless_capture(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= BUILD_WGC_BORDERLESS)
    }

    pub fn display_name(&self) -> String {
        let os = if self.is_windows_11() {
            "Windows 11"
        } else {
            "Windows 10"
        };
        format!("{os} (Build {})", self.build)
    }
}

#[cfg(windows)]
pub fn detect_windows_version() -> WindowsVersion {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

    type RtlGetVersionFn = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;

    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };

    // SAFETY: `RtlGetVersion` is a documented ntdll export taking a sized OSVERSIONINFOW struct.
    unsafe {
        if let Ok(module) = GetModuleHandleW(w!("ntdll.dll")) {
            if let Some(proc) = GetProcAddress(module, s!("RtlGetVersion")) {
                let func: RtlGetVersionFn = std::mem::transmute(proc);
                if func(&mut info) == 0 {
                    return WindowsVersion {
                        major: info.dwMajorVersion,
                        minor: info.dwMinorVersion,
                        build: info.dwBuildNumber,
                    };
                }
            }
        }
    }

    WindowsVersion {
        major: 10,
        minor: 0,
        build: BUILD_WGC_BASE,
    }
}

#[cfg(not(windows))]
pub fn detect_windows_version() -> WindowsVersion {
    WindowsVersion {
        major: 0,
        minor: 0,
        build: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_real_windows_build_on_windows() {
        let v = detect_windows_version();
        #[cfg(windows)]
        {
            assert!(v.major >= 10);
            assert!(v.build >= BUILD_WGC_BASE);
        }
    }
}
