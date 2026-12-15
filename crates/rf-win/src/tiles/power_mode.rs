//! Windows' power mode slider (Settings > System > Power > Power mode) through the overlay-scheme calls of powrprof.
//! The functions are not in the `windows` crate, so they are declared here. Zero cost until called.

use windows::core::GUID;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// "Best power efficiency" (battery saver overlay)
    Efficiency,
    /// "Balanced" (no overlay: the all-zero GUID)
    Balanced,
    /// "Best performance"
    Performance,
}

pub const GUID_EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
pub const GUID_BALANCED: GUID = GUID::from_u128(0);
pub const GUID_PERFORMANCE: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);
/// "Better performance" of Windows 10 / early 11: counted as Performance when read.
pub const GUID_BETTER_PERFORMANCE: GUID = GUID::from_u128(0x3af9b8d9_7c97_431d_ad78_34a8bfea439f);

/// The two overlay calls are exported by powrprof.dll but missing from its import library, so they are looked up when used.
fn proc(name: &'static [u8]) -> anyhow::Result<unsafe extern "system" fn() -> isize> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, w};
    let lib = unsafe { LoadLibraryW(w!("powrprof.dll"))? };
    unsafe { GetProcAddress(lib, PCSTR(name.as_ptr())) }.ok_or_else(|| anyhow::anyhow!("powrprof export missing"))
}

pub fn guid_of(mode: Mode) -> GUID {
    match mode {
        Mode::Efficiency => GUID_EFFICIENCY,
        Mode::Balanced => GUID_BALANCED,
        Mode::Performance => GUID_PERFORMANCE,
    }
}

/// The mode a GUID stands for; an unknown overlay (an OEM one) counts as Balanced.
pub fn mode_of(g: &GUID) -> Mode {
    if *g == GUID_EFFICIENCY {
        Mode::Efficiency
    } else if *g == GUID_PERFORMANCE || *g == GUID_BETTER_PERFORMANCE {
        Mode::Performance
    } else {
        Mode::Balanced
    }
}

/// The mode now in effect.
pub fn get() -> anyhow::Result<Mode> {
    let mut g = GUID::zeroed();
    let f = proc(b"PowerGetEffectiveOverlayScheme\0")?;
    let f: unsafe extern "system" fn(*mut GUID) -> u32 = unsafe { std::mem::transmute(f) };
    let r = unsafe { f(&mut g) };
    anyhow::ensure!(r == 0, "PowerGetEffectiveOverlayScheme failed ({r})");
    Ok(mode_of(&g))
}

/// Switches the mode (no administrator rights needed).
pub fn set(mode: Mode) -> anyhow::Result<()> {
    let f = proc(b"PowerSetActiveOverlayScheme\0")?;
    let f: unsafe extern "system" fn(GUID) -> u32 = unsafe { std::mem::transmute(f) };
    let r = unsafe { f(guid_of(mode)) };
    anyhow::ensure!(r == 0, "PowerSetActiveOverlayScheme failed ({r})");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_overlay_guids_have_their_published_text() {
        assert_eq!(format!("{:?}", GUID_EFFICIENCY).to_lowercase(), "961cc777-2547-4f9d-8174-7d86181b8a7a");
        assert_eq!(format!("{:?}", GUID_PERFORMANCE).to_lowercase(), "ded574b5-45a0-4f42-8737-46345c09c238");
        assert_eq!(format!("{:?}", GUID_BETTER_PERFORMANCE).to_lowercase(), "3af9b8d9-7c97-431d-ad78-34a8bfea439f");
        assert_eq!(GUID_BALANCED, GUID::zeroed());
    }

    #[test]
    fn a_mode_survives_the_trip_through_its_guid() {
        for m in [Mode::Efficiency, Mode::Balanced, Mode::Performance] {
            assert_eq!(mode_of(&guid_of(m)), m);
        }
        assert_eq!(mode_of(&GUID_BETTER_PERFORMANCE), Mode::Performance);
        assert_eq!(mode_of(&GUID::from_u128(7)), Mode::Balanced);
    }
}
