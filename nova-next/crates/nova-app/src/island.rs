// The island window: 640x320 DIP at island size 100% (scaled by the zoom, see Window::set_zoom),
// transparent, topmost, no taskbar button, never activated by a
// click (Electron: frame:false, transparent, alwaysOnTop 'screen-saver', skipTaskbar, focusable:false).
// Click-through by default, like setIgnoreMouseEvents(true) at start (nova.js).
use std::cell::Cell;

use windows::{
    core::w,
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
};

use crate::{core::{WIN_H, WIN_W}, screen};

pub const CLASS: windows::core::PCWSTR = w!("NovaIsland");

/// Creates the (hidden) window; `wndproc` handles its messages.
pub fn create(wndproc: WNDPROC) -> windows::core::Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let cls = WNDCLASSW { lpfnWndProc: wndproc, hInstance: HINSTANCE(inst.0), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&cls);
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            CLASS,
            w!("Astro Island"),
            WS_POPUP,
            0,
            0,
            WIN_W as i32,
            WIN_H as i32,
            None,
            None,
            Some(HINSTANCE(inst.0)),
            None,
        )
    }
}

/// The window as nova.js sees it: a position in DIPs, and a size of 640x320 DIP times the
/// island zoom (Settings › Island › Size). The page is zoomed by the same factor
/// (Page::set_zoom), so its CSS viewport is 640x320 at every size and the island inside it
/// scales in proportion: at 75% the window is 480x240 DIP (the open island 548x232 CSS px
/// shows as 411x174), at 100% 640x320 (548x232), at 200% 1280x640 (1096x464).
pub struct Window {
    pub hwnd: HWND,
    pos: Cell<(f64, f64)>,
    zoom: Cell<f64>,
}

impl Window {
    pub fn new(hwnd: HWND) -> Window {
        Window { hwnd, pos: Cell::new((f64::NAN, f64::NAN)), zoom: Cell::new(1.0) }
    }

    pub fn pos(&self) -> (f64, f64) {
        self.pos.get()
    }

    /// The window's size in DIPs at the current zoom.
    pub fn size(&self) -> (f64, f64) {
        (WIN_W * self.zoom.get(), WIN_H * self.zoom.get())
    }

    /// A new island size: the next set_pos resizes the window even if it stays where it is
    /// (the cached position is forgotten, as at startup).
    pub fn set_zoom(&self, z: f64) {
        if self.zoom.replace(z) != z {
            self.pos.set((f64::NAN, f64::NAN));
        }
    }

    /// Moves the window (DIPs); its pixel size follows the scale of the display it lands on.
    pub fn set_pos(&self, x: f64, y: f64) {
        if self.pos.get() == (x, y) {
            return;
        }
        self.pos.set((x, y));
        let (win_w, win_h) = self.size();
        let d = screen::nearest(x + win_w / 2.0, y + win_h / 2.0);
        let (px, py) = d.to_phys(x, y);
        let (w, h) = ((win_w * d.scale).round() as i32, (win_h * d.scale).round() as i32);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), px, py, w, h, SWP_NOACTIVATE);
        }
    }

    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    pub fn show_inactive(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Called every system tick (~500 ms): when another app comes to the front, the island goes
    /// back on top, and every ~5 s regardless - a window can cover the island without a
    /// foreground change (it raises itself, a browser restores over it), and the island stayed
    /// buried until a restart. Our own windows (menus, Settings, the mini player) are left alone.
    pub fn keep_on_top(&self) {
        thread_local!(static LAST: Cell<isize> = const { Cell::new(0) });
        thread_local!(static TICKS: Cell<u32> = const { Cell::new(0) });
        unsafe {
            let fg = GetForegroundWindow();
            let changed = LAST.with(|l| l.replace(fg.0 as isize)) != fg.0 as isize;
            let periodic = TICKS.with(|t| { let n = t.get() + 1; t.set(n % 10); n % 10 == 0 });
            if (!changed && !periodic) || !self.visible() {
                return;
            }
            let (mut ours, mut theirs) = (0u32, 0u32);
            GetWindowThreadProcessId(self.hwnd, Some(&mut ours));
            GetWindowThreadProcessId(fg, Some(&mut theirs));
            if ours == theirs {
                return;
            }
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn ex_style(&self, add: WINDOW_EX_STYLE, remove: WINDOW_EX_STYLE) {
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            let next = (ex | add.0) & !remove.0;
            if next != ex {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next as isize);
            }
        }
    }

    /// setIgnoreMouseEvents: clicks fall through to the window below.
    /// WS_EX_LAYERED is only the click-through switch here, toggled with WS_EX_TRANSPARENT:
    /// no SetLayeredWindowAttributes/UpdateLayeredWindow is ever called, so the pill's
    /// per-pixel alpha is the WebView2 composition over WS_EX_NOREDIRECTIONBITMAP, and the
    /// style comes off again while the island is active. That is also why there is no DWM
    /// acrylic / system backdrop for the Liquid Glass themes: both frost the whole 640x320
    /// window rectangle (1280x640 at 200% zoom), not the pill inside it, and page opacity
    /// (the ghost dim over a browser's tabs, the thin line) cannot dim them - a frosted slab
    /// would sit over the tabs. The shaped blur is the captured backdrop instead (glass.rs).
    pub fn set_ignore_mouse(&self, on: bool) {
        if on {
            self.ex_style(WS_EX_TRANSPARENT | WS_EX_LAYERED, WINDOW_EX_STYLE(0));
        } else {
            self.ex_style(WINDOW_EX_STYLE(0), WS_EX_TRANSPARENT | WS_EX_LAYERED);
        }
    }

    /// setFocusable
    pub fn set_focusable(&self, on: bool) {
        if on {
            self.ex_style(WINDOW_EX_STYLE(0), WS_EX_NOACTIVATE);
        } else {
            self.ex_style(WS_EX_NOACTIVATE, WINDOW_EX_STYLE(0));
        }
    }

    pub fn focus(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }
}
