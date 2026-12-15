//! Screen rotation: `ChangeDisplaySettingsExW` with the display's orientation set and its width and height swapped.
//! Zero cost until called. Rotating changes the desktop layout, so the interface should expect its panels to be moved.

use windows::Win32::Graphics::Gdi::{
    CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODE_DISPLAY_ORIENTATION, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_DISPLAYORIENTATION, DM_PELSHEIGHT,
    DM_PELSWIDTH, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplaySettingsW,
};
use windows::core::PCWSTR;

use crate::wide::{from_wide, wide};

const ATTACHED_TO_DESKTOP: u32 = 0x1;
const PRIMARY_DEVICE: u32 = 0x4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInfo {
    /// Position in `list_displays()` (what the other functions take).
    pub index: usize,
    /// `\\.\DISPLAY1`
    pub device_name: String,
    pub primary: bool,
    pub width: u32,
    pub height: u32,
    /// 0, 90, 180 or 270 degrees (clockwise).
    pub rotation: u16,
}

/// The degrees for a `DMDO_*` value.
pub fn degrees_of(orientation: u32) -> u16 {
    (orientation % 4) as u16 * 90
}

/// The `DMDO_*` value for degrees; `None` unless 0, 90, 180 or 270.
pub fn orientation_of(deg: u16) -> Option<u32> {
    matches!(deg, 0 | 90 | 180 | 270).then_some(u32::from(deg / 90))
}

/// The next rotation of a clockwise cycle 0, 90, 180, 270, 0.
pub fn next_degrees(deg: u16) -> u16 {
    (deg + 90) % 360
}

/// The width and height after going from one rotation to another: swapped when one is portrait and the other landscape.
pub fn size_after(from_deg: u16, to_deg: u16, w: u32, h: u32) -> (u32, u32) {
    if (from_deg / 90) % 2 != (to_deg / 90) % 2 { (h, w) } else { (w, h) }
}

fn current_mode(name: &[u16]) -> Option<DEVMODEW> {
    let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe { EnumDisplaySettingsW(PCWSTR(name.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool().then_some(dm)
}

fn rotation_of(dm: &DEVMODEW) -> u16 {
    degrees_of(unsafe { dm.Anonymous1.Anonymous2.dmDisplayOrientation.0 })
}

/// The screens that are part of the desktop.
pub fn list_displays() -> Vec<DisplayInfo> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut dd = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut dd, 0) }.as_bool() {
            break;
        }
        if dd.StateFlags.0 & ATTACHED_TO_DESKTOP == 0 {
            continue;
        }
        let name = from_wide(&dd.DeviceName);
        let Some(dm) = current_mode(&wide(&name)) else { continue };
        out.push(DisplayInfo {
            index: out.len(),
            device_name: name,
            primary: dd.StateFlags.0 & PRIMARY_DEVICE != 0,
            width: dm.dmPelsWidth,
            height: dm.dmPelsHeight,
            rotation: rotation_of(&dm),
        });
    }
    out
}

/// Rotates one screen (index of `list_displays()`) to 0, 90, 180 or 270 degrees.
pub fn rotate_display(monitor_index: usize, deg: u16) -> anyhow::Result<()> {
    let orientation = orientation_of(deg).ok_or_else(|| anyhow::anyhow!("rotation must be 0, 90, 180 or 270"))?;
    let all = list_displays();
    let info = all.get(monitor_index).ok_or_else(|| anyhow::anyhow!("no screen {monitor_index}"))?;
    if info.rotation == deg {
        return Ok(());
    }
    let name = wide(&info.device_name);
    let mut dm = current_mode(&name).ok_or_else(|| anyhow::anyhow!("cannot read the screen's mode"))?;
    let (w, h) = size_after(info.rotation, deg, dm.dmPelsWidth, dm.dmPelsHeight);
    dm.dmPelsWidth = w;
    dm.dmPelsHeight = h;
    dm.Anonymous1.Anonymous2.dmDisplayOrientation = DEVMODE_DISPLAY_ORIENTATION(orientation);
    dm.dmFields |= DM_DISPLAYORIENTATION | DM_PELSWIDTH | DM_PELSHEIGHT;
    let r = unsafe { ChangeDisplaySettingsExW(PCWSTR(name.as_ptr()), Some(&dm), None, CDS_UPDATEREGISTRY, None) };
    anyhow::ensure!(r == DISP_CHANGE_SUCCESSFUL, "ChangeDisplaySettingsExW failed ({})", r.0);
    Ok(())
}

/// Turns one screen to its next rotation (+90 degrees clockwise) and returns the new degrees.
pub fn cycle(monitor_index: usize) -> anyhow::Result<u16> {
    let all = list_displays();
    let info = all.get(monitor_index).ok_or_else(|| anyhow::anyhow!("no screen {monitor_index}"))?;
    let next = next_degrees(info.rotation);
    rotate_display(monitor_index, next)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degrees_and_orientations_map_both_ways() {
        for d in [0u16, 90, 180, 270] {
            assert_eq!(degrees_of(orientation_of(d).unwrap()), d);
        }
        assert_eq!(orientation_of(45), None);
        assert_eq!(orientation_of(360), None);
    }

    #[test]
    fn the_cycle_goes_round_in_four_steps() {
        let mut d = 0;
        let seen: Vec<u16> = (0..4).map(|_| { d = next_degrees(d); d }).collect();
        assert_eq!(seen, vec![90, 180, 270, 0]);
    }

    #[test]
    fn width_and_height_swap_only_when_the_orientation_class_changes() {
        assert_eq!(size_after(0, 90, 1920, 1080), (1080, 1920));
        assert_eq!(size_after(90, 180, 1080, 1920), (1920, 1080));
        assert_eq!(size_after(0, 180, 1920, 1080), (1920, 1080));
        assert_eq!(size_after(90, 270, 1080, 1920), (1080, 1920));
    }
}
