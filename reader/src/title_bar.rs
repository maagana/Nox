// Windows draws its own title bar, so its buttons look and work like everywhere else.
// Nox only gives it the color of the page and takes the icon and the name off it.
// Coloring needs Windows 11. Windows 10 keeps its ordinary dark or light bar.

use std::ffi::c_void;
use std::mem::size_of;

use windows_sys::Win32::UI::Controls::{
    SetWindowThemeAttribute, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWCAPTION, WTNCA_NODRAWICON,
    WTNCA_NOSYSMENU,
};
use winit::platform::windows::{BackdropType, Color, WindowExtWindows};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::Theme;

/// The buttons are light on a dark bar and dark on a light one.
pub fn shade(theme: Theme) -> winit::window::Theme {
    match theme {
        Theme::Dark => winit::window::Theme::Dark,
        Theme::Light => winit::window::Theme::Light,
    }
}

pub fn paint(window: &Window, theme: Theme) {
    let [_, r, g, b] = theme.paper().to_be_bytes();
    window.set_theme(Some(shade(theme)));
    // At 100% scale Windows leaves a gray line and a gap above a colored bar. With a
    // backdrop it does not, and the bar and the page cover the backdrop itself.
    window.set_system_backdrop(BackdropType::MainWindow);
    window.set_title_background_color(Some(Color::from_rgb(r, g, b)));
}

/// The window keeps its name for the taskbar and Alt+Tab. Only the bar goes without.
pub fn clear(window: &Window) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    // Without NOSYSMENU, a double click where the icon was would close the window.
    let hidden = WTNCA_NODRAWCAPTION | WTNCA_NODRAWICON | WTNCA_NOSYSMENU;
    let options = WTA_OPTIONS {
        dwFlags: hidden,
        dwMask: hidden,
    };
    // SAFETY: the window is alive while it is borrowed, and the size is that of `options`.
    // Should this fail, the icon and the name simply stay.
    unsafe {
        SetWindowThemeAttribute(
            handle.hwnd.get() as *mut c_void,
            WTA_NONCLIENT,
            (&raw const options).cast(),
            size_of::<WTA_OPTIONS>() as u32,
        );
    }
}
