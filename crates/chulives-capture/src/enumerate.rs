//! Native Windows monitor and window enumeration with Per-Monitor DPI v2 awareness
//! and cloaked-window filtering.

use serde::{Deserialize, Serialize};

use crate::CaptureSource;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub hmonitor: isize,
    pub name: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub dpi_x: u32,
    pub dpi_y: u32,
    pub dpi_percent: u32,
    pub is_primary: bool,
}

impl MonitorInfo {
    pub fn to_source(&self) -> CaptureSource {
        CaptureSource::Monitor {
            hmonitor: self.hmonitor,
            name: self.name.clone(),
            width: self.width,
            height: self.height,
            dpi_percent: self.dpi_percent,
            is_primary: self.is_primary,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe_name: String,
    pub exe_path: String,
    pub pid: u32,
    pub width: u32,
    pub height: u32,
    pub is_minimized: bool,
}

impl WindowInfo {
    pub fn to_source(&self) -> CaptureSource {
        CaptureSource::Window {
            hwnd: self.hwnd,
            title: self.title.clone(),
            exe_name: self.exe_name.clone(),
            pid: self.pid,
            width: self.width,
            height: self.height,
            is_minimized: self.is_minimized,
        }
    }
}

/// Enables Per-Monitor DPI Awareness V2 so window/monitor dimensions are always reported
/// in true physical pixels across mixed-DPI multi-monitor setups.
pub fn enable_per_monitor_dpi_awareness() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[cfg(windows)]
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

    unsafe extern "system" fn callback(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<MonitorInfo>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _).as_bool() {
            let r = info.monitorInfo.rcMonitor;
            let width = (r.right - r.left).max(0) as u32;
            let height = (r.bottom - r.top).max(0) as u32;
            let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;

            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            let dpi_percent = ((dpi_x as f32 / 96.0) * 100.0).round() as u32;

            let end = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let raw_name = String::from_utf16_lossy(&info.szDevice[..end]);
            let friendly = raw_name
                .strip_prefix(r"\\.\")
                .unwrap_or(&raw_name)
                .replace("DISPLAY", "Monitor ");

            list.push(MonitorInfo {
                hmonitor: hmon.0 as isize,
                name: friendly,
                left: r.left,
                top: r.top,
                width,
                height,
                dpi_x,
                dpi_y,
                dpi_percent,
                is_primary,
            });
        }
        BOOL(1)
    }

    let mut monitors: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(callback),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }
    monitors.sort_by_key(|m| (!m.is_primary, m.left, m.top));
    monitors
}

#[cfg(not(windows))]
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    Vec::new()
}

#[cfg(windows)]
pub fn enumerate_windows() -> Vec<WindowInfo> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
    };

    struct Context {
        self_pid: u32,
        windows: Vec<WindowInfo>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> BOOL {
        let ctx = &mut *(data.0 as *mut Context);

        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }

        // Skip cloaked UWP/virtual-desktop hidden windows.
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return BOOL(1);
        }

        // Skip floating tool palettes.
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }

        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return BOOL(1);
        }

        let mut title_buf = vec![0u16; (title_len + 1) as usize];
        let written = GetWindowTextW(hwnd, &mut title_buf);
        if written <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buf[..written as usize])
            .trim()
            .to_string();
        if title.is_empty()
            || title == "Program Manager"
            || title == "Windows Input Experience"
            || title == "Microsoft Text Input Application"
        {
            return BOOL(1);
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.self_pid {
            return BOOL(1);
        }

        let is_minimized = IsIconic(hwnd).as_bool();
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect);
        let width = (rect.right - rect.left).max(0) as u32;
        let height = (rect.bottom - rect.top).max(0) as u32;

        if !is_minimized && (width < 32 || height < 32) {
            return BOOL(1);
        }

        let (exe_path, exe_name) = query_process_image(pid);

        ctx.windows.push(WindowInfo {
            hwnd: hwnd.0 as isize,
            title,
            exe_name,
            exe_path,
            pid,
            width,
            height,
            is_minimized,
        });

        BOOL(1)
    }

    unsafe fn query_process_image(pid: u32) -> (String, String) {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (String::new(), format!("pid-{pid}"));
        };
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || size == 0 {
            return (String::new(), format!("pid-{pid}"));
        }
        let path = String::from_utf16_lossy(&buf[..size as usize]);
        let name = std::path::Path::new(&path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("pid-{pid}"));
        (path, name)
    }

    let mut ctx = Context {
        self_pid: std::process::id(),
        windows: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut ctx as *mut Context as isize));
    }
    ctx.windows.sort_by(|a, b| {
        a.is_minimized
            .cmp(&b.is_minimized)
            .then_with(|| a.exe_name.to_lowercase().cmp(&b.exe_name.to_lowercase()))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    ctx.windows
}

#[cfg(not(windows))]
pub fn enumerate_windows() -> Vec<WindowInfo> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_at_least_one_monitor_on_windows() {
        #[cfg(windows)]
        {
            enable_per_monitor_dpi_awareness();
            let monitors = enumerate_monitors();
            assert!(
                !monitors.is_empty(),
                "expected at least one display monitor"
            );
            assert!(monitors[0].width > 0 && monitors[0].height > 0);
        }
    }
}
