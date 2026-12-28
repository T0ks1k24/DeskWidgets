//! The bitmap a frame is staged in for `UpdateLayeredWindow`.
use std::ffi::c_void;

use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ,
};

/// A top-down 32 bpp DIB selected into a memory DC: where a frame is staged for UpdateLayeredWindow.
pub(super) struct Dib {
    pub width: u32,
    pub height: u32,
    pub bitmap: HBITMAP,
    pub dc: HDC,
    old: HGDIOBJ,
    pub bits: *mut c_void,
}

impl Dib {
    pub fn new(width: u32, height: u32) -> Result<Dib, String> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32), // negative height = top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap =
                CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| format!("CreateDIBSection({width}x{height}): {e}"))?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let _ = DeleteObject(bitmap.into());
                return Err("CreateCompatibleDC failed".into());
            }
            let old = SelectObject(dc, bitmap.into());
            Ok(Dib {
                width,
                height,
                bitmap,
                dc,
                old,
                bits,
            })
        }
    }

    /// Premultiplied RGBA to the premultiplied BGRA the layered window wants.
    pub fn fill(&self, rgba: &[u8]) {
        let len = (self.width * self.height * 4) as usize;
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u8, len) };
        crate::engine::canvas::rgba_to_bgra(&rgba[..len.min(rgba.len())], dst);
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
