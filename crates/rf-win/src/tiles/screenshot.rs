//! Full-desktop screenshot: every monitor (the whole virtual desktop) through GDI `BitBlt`, saved as a PNG and put on the clipboard.
//!
//! The caller hides its own panel first (and waits a frame or two) so the panel is not in the picture. Nothing runs until `capture_all`.

use std::io::Cursor;
use std::path::PathBuf;

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    GetDIBits, ROP_CODE, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};

use super::util::Owner;

/// `Rufy_YYYYMMDD_HHMMSS.png`
pub fn file_name(y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16) -> String {
    format!("Rufy_{y:04}{mo:02}{d:02}_{h:02}{mi:02}{s:02}.png")
}

/// BGRA (GDI, alpha undefined) -> RGBA with alpha 255, in place.
pub fn bgra_to_rgba_opaque(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
}

fn folder() -> anyhow::Result<PathBuf> {
    let home = std::env::var_os("USERPROFILE").ok_or_else(|| anyhow::anyhow!("USERPROFILE is not set"))?;
    Ok(PathBuf::from(home).join("Pictures").join("Screenshots"))
}

/// Grabs all screens as `(width, height, rgba)`, top row first.
fn grab() -> anyhow::Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        anyhow::ensure!(w > 0 && h > 0, "no desktop size");
        let screen = GetDC(None);
        anyhow::ensure!(!screen.is_invalid(), "GetDC failed");
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let blt = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0));
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // negative height: rows top-down
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = GetDIBits(mem, bmp, 0, h as u32, Some(rgba.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        blt?;
        anyhow::ensure!(lines == h, "GetDIBits read {lines} of {h} rows");
        bgra_to_rgba_opaque(&mut rgba);
        Ok((w as u32, h as u32, rgba))
    }
}

/// Takes the picture, saves `%USERPROFILE%\Pictures\Screenshots\Rufy_YYYYMMDD_HHMMSS.png` and puts it on the clipboard (bitmap + PNG).
/// Returns the file's path. A clipboard failure is not an error once the file is saved.
pub fn capture_all() -> anyhow::Result<PathBuf> {
    let (w, h, rgba) = grab()?;
    let mut png = Vec::new();
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or_else(|| anyhow::anyhow!("picture size"))?;
    img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)?;
    let dir = folder()?;
    std::fs::create_dir_all(&dir)?;
    let t = unsafe { GetLocalTime() };
    let path = dir.join(file_name(t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond));
    std::fs::write(&path, &png)?;
    if let Ok(owner) = Owner::new() {
        let _ = crate::clipboard::set_image(owner.0, w, h, img.as_raw(), &png);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_is_sortable_and_zero_padded() {
        assert_eq!(file_name(2026, 3, 9, 4, 5, 6), "Rufy_20260309_040506.png");
    }

    #[test]
    fn gdi_pixels_become_opaque_rgba() {
        let mut px = [1u8, 2, 3, 0, 10, 20, 30, 7];
        bgra_to_rgba_opaque(&mut px);
        assert_eq!(px, [3, 2, 1, 255, 30, 20, 10, 255]);
    }
}
