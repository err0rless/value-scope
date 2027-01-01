//! What eframe does not do for a window on Windows.

use std::sync::Once;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MB_ICONERROR, MessageBoxW,
    SM_CXICON, SM_CXSMICON, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SendMessageW, SystemParametersInfoW, WM_SETICON,
};
use windows::core::{BOOL, HSTRING, PCWSTR};

use crate::theme;

/// The title bar goes on where the page begins (Windows 11), with letters that can be read on it.
pub fn dress(window: &impl HasWindowHandle) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let window = HWND(handle.hwnd.get() as _);
    let [r, g, b, _] = theme::canvas_top().to_array();
    let is_dark = theme::night() > 0.5;
    set_attribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, is_dark.into());
    set_attribute(
        window,
        DWMWA_CAPTION_COLOR,
        u32::from_le_bytes([r, g, b, 0]),
    );
    static ICONS: Once = Once::new();
    ICONS.call_once(|| set_icons(window));
}

/// The icon of the program file in the sizes of this screen. eframe would scale a single one.
fn set_icons(window: HWND) {
    /// The number of the group of icons, which the build script adds.
    const LOGO: PCWSTR = PCWSTR(std::ptr::without_provenance(1));
    for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        // SAFETY: the window is open, and the icon is never destroyed, as the window uses it
        // until the end.
        unsafe {
            let size = GetSystemMetricsForDpi(metric, GetDpiForWindow(window));
            let module = GetModuleHandleW(None).unwrap_or_default();
            let module = Some(module.into());
            if let Ok(icon) = LoadImageW(module, LOGO, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) {
                let (kind, icon) = (WPARAM(kind as usize), LPARAM(icon.0 as isize));
                SendMessageW(window, WM_SETICON, Some(kind), Some(icon));
            }
        }
    }
}

fn set_attribute(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
    // SAFETY: the attributes used here are 32 bits, and the value lives during the call.
    // Older versions of Windows reject some, which is fine.
    unsafe {
        let _ = DwmSetWindowAttribute(
            window,
            attribute,
            (&raw const value).cast(),
            size_of::<u32>() as u32,
        );
    }
}

/// Whether the user wants to see animations, as set in Windows.
pub fn has_animations() -> bool {
    let mut on = BOOL(1);
    // SAFETY: the pointer is valid for the duration of the call.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_err() || on.as_bool()
}

/// There is no console and maybe no window that could tell it.
pub fn show_error(title: &str, text: &str) {
    // SAFETY: plain call with valid strings.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_ICONERROR,
        );
    }
}
