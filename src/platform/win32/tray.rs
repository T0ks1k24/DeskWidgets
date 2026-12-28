//! The notification-area icon and its menu.
use std::ffi::c_void;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, LoadIconW, LoadImageW, PostMessageW,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, IDI_APPLICATION, IMAGE_ICON, LR_LOADFROMFILE, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
};

use super::dib::Dib;
use super::{copy_wide, push, wide, TOKEN_TRAY_MENU, TRAY, TRAY_CLICK, WM_TRAY};
use crate::core::util::log;
use crate::platform::Event;

/// A notification-area icon with a popup menu.
///
/// A left click opens the menu only after the double-click time has passed: a double click runs the
/// first item instead, and the menu's own modal loop would swallow its second click.
pub(super) struct Tray {
    pub icon: HICON,
    pub owns_icon: bool,
    pub tip: String,
    pub items: Vec<Option<String>>,
    pub skip_release: bool,
    pub menu_open: bool,
}

impl Tray {
    fn data(&self, hwnd: HWND, flags: windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: flags,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        copy_wide(&mut data.szTip, &self.tip);
        data
    }

    pub fn add(&self, hwnd: HWND) {
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &self.data(hwnd, NIF_MESSAGE | NIF_ICON | NIF_TIP)) };
        if !ok.as_bool() {
            log("the tray icon was not added");
        }
    }

    pub fn notify(&self, hwnd: HWND, title: &str, body: &str) {
        let mut data = self.data(hwnd, NIF_INFO);
        copy_wide(&mut data.szInfoTitle, title);
        copy_wide(&mut data.szInfo, body);
        data.dwInfoFlags = NIIF_INFO;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub fn remove(&self, hwnd: HWND) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data(hwnd, windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(0)));
            if self.owns_icon && !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

pub(super) fn tray_event(hwnd: HWND, code: u32) {
    match code {
        WM_RBUTTONUP => {
            TRAY_CLICK.with(|c| c.set(false));
            show_menu(hwnd);
        }
        WM_LBUTTONUP => {
            let skip = TRAY.with(|t| {
                t.borrow_mut()
                    .as_mut()
                    .map(|tray| std::mem::replace(&mut tray.skip_release, false))
                    .unwrap_or(false)
            });
            if !skip {
                // the loop opens the menu once the double-click time has passed without a second click
                TRAY_CLICK.with(|c| c.set(true));
                push(Event::Timer(TOKEN_TRAY_MENU));
            }
        }
        WM_LBUTTONDBLCLK => {
            TRAY_CLICK.with(|c| c.set(false));
            TRAY.with(|t| {
                if let Some(tray) = t.borrow_mut().as_mut() {
                    tray.skip_release = true; // the button-up that ends the double click is not a new click
                }
            });
            if TRAY.with(|t| t.borrow().as_ref().map(|tray| tray.items.iter().any(Option::is_some)).unwrap_or(false)) {
                push(Event::TrayItem(0));
            }
        }
        _ => {}
    }
}

pub(super) fn show_menu(hwnd: HWND) {
    let items = TRAY.with(|t| {
        let mut t = t.borrow_mut();
        let tray = t.as_mut()?;
        if tray.menu_open || tray.items.is_empty() {
            return None;
        }
        tray.menu_open = true;
        Some(tray.items.clone())
    });
    let Some(items) = items else { return };
    let mut chosen = 0usize;
    unsafe {
        if let Ok(menu) = CreatePopupMenu() {
            for (index, item) in items.iter().enumerate() {
                match item {
                    None => {
                        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                    }
                    Some(label) => {
                        let text = wide(&label.replace('&', "&&"));
                        let _ = AppendMenuW(menu, MF_STRING, index + 1, PCWSTR(text.as_ptr()));
                    }
                }
            }
            let mut point = POINT::default();
            let _ = GetCursorPos(&mut point);
            // without this the menu does not close when the user clicks elsewhere; the WM_NULL afterwards
            // lets the owner's thread leave the menu state
            let _ = SetForegroundWindow(hwnd);
            let command = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                Some(0),
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            chosen = command.0 as usize;
        }
    }
    TRAY.with(|t| {
        if let Some(tray) = t.borrow_mut().as_mut() {
            tray.menu_open = false;
        }
    });
    if chosen > 0 && chosen <= items.len() && items[chosen - 1].is_some() {
        push(Event::TrayItem(chosen - 1));
    }
}

/// An HICON from a PNG, or the stock application icon. Scaled to fit `size` x `size`.
pub(super) fn load_icon(path: &Path, size: u32) -> (HICON, bool) {
    if let Ok(img) = image::open(path) {
        let rgba = img.resize(size, size, image::imageops::FilterType::Lanczos3).to_rgba8();
        let (w, h) = rgba.dimensions();
        if let Ok(dib) = Dib::new(w, h) {
            // an icon's colour bitmap keeps its alpha channel: straight BGRA
            let dst = unsafe { std::slice::from_raw_parts_mut(dib.bits as *mut u8, (w * h * 4) as usize) };
            for (s, d) in rgba.as_raw().chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
            }
            unsafe {
                // an all-zero 1 bpp mask: the alpha of the colour bitmap decides what is visible
                let zeros = vec![0u8; (w.div_ceil(16) * 2 * h) as usize];
                let mask = CreateBitmap(w as i32, h as i32, 1, 1, Some(zeros.as_ptr() as *const c_void));
                let info = ICONINFO {
                    fIcon: true.into(),
                    xHotspot: 0,
                    yHotspot: 0,
                    hbmMask: mask,
                    hbmColor: dib.bitmap,
                };
                let icon = CreateIconIndirect(&info);
                let _ = DeleteObject(mask.into());
                if let Ok(icon) = icon {
                    return (icon, true);
                }
            }
        }
    }
    unsafe {
        if let Ok(icon) = LoadImageW(
            None,
            PCWSTR(wide(&path.to_string_lossy()).as_ptr()),
            IMAGE_ICON,
            size as i32,
            size as i32,
            LR_LOADFROMFILE,
        ) {
            if !icon.is_invalid() {
                return (HICON(icon.0), true);
            }
        }
        (LoadIconW(None, IDI_APPLICATION).unwrap_or_default(), false)
    }
}
