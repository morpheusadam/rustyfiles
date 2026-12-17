//! Soft drop shadow under the top bar (`0 10px 30px rgba(0,0,0,.35)` in the mockup).
//!
//! The bar window is cut with `SetWindowRgn`, which also clips a normal window shadow, so the shadow is its own
//! click-through layered window placed just below the bar. It starts at the bar's bottom edge (the part behind the bar
//! is never drawn), follows the bar's show/hide and reserves no work area.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Once;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, HWND_TOPMOST, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

/// Shadow strength, offset and blur of the mockup.
const ALPHA: f32 = 0.35;
const OFFSET_Y: f32 = 10.0;
const SIGMA: f32 = 15.0;
/// How far the shadow reaches past the bar's sides and below it.
const SIDE: i32 = 30;
const DROP: i32 = 45;

struct Shadow {
    hwnd: isize,
    rect: (i32, i32, i32, i32),
    shown: bool,
}

thread_local! {
    static SHADOWS: RefCell<HashMap<isize, Shadow>> = RefCell::new(HashMap::new());
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

fn register() -> Option<windows::Win32::Foundation::HMODULE> {
    static ONCE: Once = Once::new();
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        ONCE.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: hinst.into(),
                lpszClassName: w!("RufyTopbarShadow"),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });
        Some(hinst)
    }
}

/// Standard normal CDF.
fn phi(x: f32) -> f32 {
    // Abramowitz-Stegun 7.1.26 erf approximation.
    let z = x / std::f32::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z.abs());
    let poly = t * (0.254_829_6 + t * (-0.284_496_74 + t * (1.421_413_8 + t * (-1.453_152_1 + t * 1.061_405_4))));
    let erf = 1.0 - poly * (-z * z).exp();
    0.5 * (1.0 + if z >= 0.0 { erf } else { -erf })
}

/// BGRA premultiplied pixels, black with a blurred-box alpha.
fn render(w: usize, h: usize, bar_w: i32, bar_h: i32) -> Vec<u32> {
    let fx: Vec<f32> = (0..w)
        .map(|x| {
            let x = x as f32 + 0.5;
            phi((x - SIDE as f32) / SIGMA) - phi((x - (SIDE + bar_w) as f32) / SIGMA)
        })
        .collect();
    let gy: Vec<f32> = (0..h)
        .map(|y| {
            let y = y as f32 + 0.5;
            // the box spans -bar_h+OFFSET .. OFFSET relative to the window's top edge (= the bar's bottom edge)
            phi((y - (OFFSET_Y - bar_h as f32)) / SIGMA) - phi((y - OFFSET_Y) / SIGMA)
        })
        .collect();
    let mut out = Vec::with_capacity(w * h);
    for g in &gy {
        for f in &fx {
            let a = (ALPHA * f * g * 255.0).round().clamp(0.0, 255.0) as u32;
            out.push(a << 24);
        }
    }
    out
}

fn paint(h: HWND, x: i32, y: i32, w: i32, ht: i32, bar_w: i32, bar_h: i32) {
    let pixels = render(w as usize, ht as usize, bar_w, bar_h);
    unsafe {
        let mem_dc = CreateCompatibleDC(None);
        if mem_dc.is_invalid() {
            return;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -ht,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        if let Ok(hbmp) = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !bits.is_null() {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
                let old = SelectObject(mem_dc, HGDIOBJ(hbmp.0));
                let dst = POINT { x, y };
                let size = SIZE { cx: w, cy: ht };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let _ = UpdateLayeredWindow(h, None, Some(&dst), Some(&size), Some(mem_dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                let _ = SelectObject(mem_dc, old);
            }
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
        }
        let _ = DeleteDC(mem_dc);
    }
}

fn create() -> Option<isize> {
    let hinst = register()?;
    unsafe {
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let h = CreateWindowExW(ex, w!("RufyTopbarShadow"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None).ok()?;
        Some(h.0 as isize)
    }
}

/// Keeps the shadow under `bar` in step: created on first use, repainted when the bar moved or resized, hidden when `show` is false.
pub fn sync(bar: isize, show: bool) {
    SHADOWS.with(|map| {
        let mut map = map.borrow_mut();
        if !show {
            if let Some(s) = map.get_mut(&bar) {
                if s.shown {
                    unsafe {
                        let _ = ShowWindow(HWND(s.hwnd as *mut _), SW_HIDE);
                    }
                    s.shown = false;
                }
            }
            return;
        }
        let mut r = RECT::default();
        if unsafe { GetWindowRect(HWND(bar as *mut _), &mut r) }.is_err() {
            return;
        }
        let rect = (r.left, r.top, r.right, r.bottom);
        if !map.contains_key(&bar) {
            let Some(hwnd) = create() else { return };
            map.insert(bar, Shadow { hwnd, rect: (0, 0, 0, 0), shown: false });
        }
        let Some(s) = map.get_mut(&bar) else { return };
        let h = HWND(s.hwnd as *mut _);
        let (bw, bh) = (rect.2 - rect.0, rect.3 - rect.1);
        if bw <= 0 || bh <= 0 {
            return;
        }
        if s.rect != rect {
            paint(h, rect.0 - SIDE, rect.3, bw + 2 * SIDE, DROP, bw, bh);
            s.rect = rect;
        }
        unsafe {
            if !s.shown {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                s.shown = true;
            }
            // just under the bar in the z-order
            let _ = SetWindowPos(h, Some(HWND(bar as *mut _)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            let _ = HWND_TOPMOST;
        }
    });
}

/// Destroys the shadow of `bar`.
pub fn release(bar: isize) {
    SHADOWS.with(|map| {
        if let Some(s) = map.borrow_mut().remove(&bar) {
            unsafe {
                let _ = DestroyWindow(HWND(s.hwnd as *mut _));
            }
        }
    });
}
