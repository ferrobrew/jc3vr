//! The game window's Win32 geometry and title.
//!
//! The HWND is reached through the graphics params rather than being cached, because the engine owns
//! the window and the mod has no creation hook to latch onto. Every read goes to `GetClientRect`, so
//! a WM-driven resize is picked up on the next frame without any notification plumbing.

use std::fmt;

use jc3gi::graphics_engine::graphics_engine::get_graphics_params;
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::{
        GetClientRect, GetForegroundWindow, InternalGetWindowText, IsIconic, IsWindowVisible,
    },
};

/// The game window's client size (`width`, `height`) in pixels, or `None` if it cannot be read or is
/// degenerate.
pub fn client_size() -> Option<(u32, u32)> {
    let (left, top, right, bottom) = rect()?;
    let (w, h) = (right - left, bottom - top);
    (w > 0 && h > 0).then_some((w as u32, h as u32))
}

/// The game window's state as the window system reports it, for the log line about a slow mirror
/// present: whether the desktop can be showing the window at all.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct WindowState {
    /// Whether the window has the visible style (`IsWindowVisible`).
    pub visible: bool,
    /// Whether the window is minimized.
    pub minimized: bool,
    /// Whether the window is the foreground window.
    pub foreground: bool,
    /// The client size, when it can be read.
    pub client: Option<(u32, u32)>,
}

impl fmt::Display for WindowState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = |on: bool, yes: &'static str, no: &'static str| if on { yes } else { no };
        write!(
            f,
            "{}, {}, {}, ",
            word(self.visible, "visible", "hidden"),
            word(self.minimized, "minimized", "not minimized"),
            word(
                self.foreground,
                "in the foreground",
                "not in the foreground"
            ),
        )?;
        match self.client {
            Some((width, height)) => write!(f, "{width}x{height} client"),
            None => write!(f, "no client size"),
        }
    }
}

/// The game window's state now.
pub fn state() -> WindowState {
    let hwnd: HWND = unsafe { get_graphics_params() }.m_Hwnd;
    // SAFETY: queries of the live game window's handle; none of them sends the window a message.
    unsafe {
        WindowState {
            visible: IsWindowVisible(hwnd).as_bool(),
            minimized: IsIconic(hwnd).as_bool(),
            foreground: GetForegroundWindow() == hwnd,
            client: client_size(),
        }
    }
}

/// The game window's title, or `None` if it cannot be read or is empty. Read with
/// `InternalGetWindowText`, which copies the stored text without sending the window a message, so
/// it cannot wait on the window's thread whatever thread calls it.
pub fn title() -> Option<String> {
    let hwnd: HWND = unsafe { get_graphics_params() }.m_Hwnd;
    let mut buffer = [0u16; 256];
    // SAFETY: `hwnd` is the live game window handle; the call writes at most `buffer.len()` units.
    let len = unsafe { InternalGetWindowText(hwnd, &mut buffer) };
    let len = usize::try_from(len).ok().filter(|&len| len > 0)?;
    Some(String::from_utf16_lossy(&buffer[..len]))
}

/// The game window's client rect (`left, top, right, bottom`), or `None` if it cannot be read.
pub(super) fn rect() -> Option<(i32, i32, i32, i32)> {
    let hwnd: HWND = unsafe { get_graphics_params() }.m_Hwnd;
    let mut rect = RECT::default();
    // SAFETY: `hwnd` is the live game window handle; `GetClientRect` errors on a bad handle.
    unsafe { GetClientRect(hwnd, &mut rect) }.ok()?;
    Some((rect.left, rect.top, rect.right, rect.bottom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_reads_as_a_clause_of_the_log() {
        let state = WindowState {
            visible: true,
            minimized: false,
            foreground: false,
            client: Some((1920, 1080)),
        };
        assert_eq!(
            state.to_string(),
            "visible, not minimized, not in the foreground, 1920x1080 client"
        );
        let hidden = WindowState {
            visible: false,
            minimized: true,
            foreground: true,
            client: None,
        };
        assert_eq!(
            hidden.to_string(),
            "hidden, minimized, in the foreground, no client size"
        );
    }
}
