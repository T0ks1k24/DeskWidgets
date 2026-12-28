//! The monitors with their work areas (the taskbar left out) and DPI.
use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetDC, GetDeviceCaps, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, HDC, HMONITOR, LOGPIXELSX, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use crate::core::monitors::{ordered, Monitor};

const PRIMARY_FLAG: u32 = 1; // MONITORINFOF_PRIMARY

/// A monitor's own current DPI (it follows a change in Settings), the system value as the fallback.
fn dpi(monitor: HMONITOR) -> u32 {
    unsafe {
        let (mut dx, mut dy) = (0u32, 0u32);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            return dx;
        }
        let dc = GetDC(None);
        if dc.is_invalid() {
            return 96;
        }
        let value = GetDeviceCaps(Some(dc), LOGPIXELSX);
        ReleaseDC(None, dc);
        if value > 0 {
            value as u32
        } else {
            96
        }
    }
}

fn scale(monitor: HMONITOR) -> f64 {
    (f64::from(dpi(monitor)) / 96.0).clamp(1.0, 3.0)
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    let list = &mut *(list.0 as *mut Vec<HMONITOR>);
    list.push(monitor);
    true.into()
}

/// Every monitor, the primary one first; never empty.
pub(super) fn connected() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    let mut found = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut handles as *mut _ as isize));
        for handle in handles {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(handle, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
                continue;
            }
            let work = info.monitorInfo.rcWork;
            let end = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..end]);
            found.push(Monitor {
                id: if name.is_empty() { format!("monitor{}", found.len() + 1) } else { name },
                x: work.left,
                y: work.top,
                width: work.right - work.left,
                height: work.bottom - work.top,
                primary: info.monitorInfo.dwFlags & PRIMARY_FLAG != 0,
                scale: scale(handle),
            });
        }
        if found.is_empty() {
            let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            found.push(Monitor {
                id: "screen".into(),
                x: 0,
                y: 0,
                width: GetSystemMetrics(SM_CXSCREEN),
                height: GetSystemMetrics(SM_CYSCREEN),
                primary: true,
                scale: scale(primary),
            });
        }
    }
    ordered(found)
}
