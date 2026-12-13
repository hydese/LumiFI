//! The few things gpui 0.2 does not do for a borderless mini player: keeping it above other
//! windows, and dragging it by its background. Each is one system call;
//! this is the only module allowed to use `unsafe`.
#![allow(unsafe_code)]
// The objc 0.2 macros test a `feature` cfg that this crate does not declare.
#![allow(unexpected_cfgs)]

use gpui::{App, Window};

#[cfg(target_os = "macos")]
#[path = "platform_mac.rs"]
mod mac;

#[cfg(target_os = "macos")]
use mac::{NSPoint, NSRect};

/// Acts on the window once gpui is done with what it is doing (see `platform_mac`).
#[cfg(target_os = "macos")]
fn later(window: &Window, cx: &App, act: impl FnOnce(&mac::Held) + 'static) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    // SAFETY: this window's live NSWindow.
    let held = unsafe { mac::Held::new(ns_window) };
    cx.spawn(async move |_| act(&held)).detach();
}

/// A window was just opened: on the Mac its scale is read again once it is on its screen.
pub fn opened(window: &Window, cx: &App) {
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        // SAFETY: this window's live NSWindow.
        let held = unsafe { mac::Held::new(ns_window) };
        cx.spawn(async move |cx| {
            for wait in [0, 100, 600] {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(wait))
                    .await;
                held.read_scale();
            }
        })
        .detach();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, cx);
}

/// The colour and look of the title bar macOS slides in at full screen. `dark` is `None` when
/// LumiFi follows the system.
pub fn dress_title_bar(window: &Window, colour: gpui::Rgba, dark: Option<bool>, cx: &App) {
    #[cfg(target_os = "macos")]
    later(window, cx, move |w| {
        w.dress((colour.r, colour.g, colour.b), dark)
    });
    #[cfg(not(target_os = "macos"))]
    let _ = (window, colour, dark, cx);
}

/// The queue attached to the strip goes `gap` under it (or above). False where windows aren't
/// attached and LumiFi moves one after the other itself.
pub fn place_attached(
    window: &Window,
    height: gpui::Pixels,
    gap: gpui::Pixels,
    above: bool,
    cx: &App,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        let (height, gap) = (f64::from(f32::from(height)), f64::from(f32::from(gap)));
        later(window, cx, move |w| w.place_by_parent(height, gap, above));
        true
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, height, gap, above, cx);
        false
    }
}

/// Before an attached window closes.
pub fn detach(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        // SAFETY: this window's live NSWindow.
        unsafe { mac::detach(ns_window) }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// A console program started by LumiFi opens no black window.
pub fn without_console(command: &mut std::process::Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = command;
}

/// The program ends when LumiFi does, however LumiFi ends (Windows only).
pub fn end_with_us(child: &std::process::Child) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        // One job for all of them, never closed: Windows closes it when LumiFi is gone.
        static JOB: std::sync::LazyLock<usize> = std::sync::LazyLock::new(|| {
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: a new unnamed job, set up from a correctly sized struct.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                job as usize
            }
        });
        // SAFETY: both handles are live; a job that could not be made is refused harmlessly.
        unsafe {
            AssignProcessToJobObject(*JOB as _, child.as_raw_handle() as _);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = child;
}

/// Keeps the window above all others, or puts it back among them.
#[cfg(target_os = "windows")]
pub fn keep_on_top(window: &Window, on_top: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    if let RawWindowHandle::Win32(win) = handle.as_raw() {
        let hwnd = win.hwnd.get() as windows_sys::Win32::Foundation::HWND;
        let after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // SAFETY: `hwnd` is this window's live handle, owned by gpui for the window's lifetime.
        unsafe {
            SetWindowPos(
                hwnd,
                after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(target_os = "macos")]
pub fn keep_on_top(window: &Window, on_top: bool) {
    // NSFloatingWindowLevel and NSNormalWindowLevel.
    const FLOATING: isize = 3;
    const NORMAL: isize = 0;
    if let Some(ns_window) = ns_window(window) {
        // SAFETY: this window's live NSWindow.
        unsafe { mac::set_level(ns_window, if on_top { FLOATING } else { NORMAL }) }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn keep_on_top(_window: &Window, _on_top: bool) {}

/// Starts moving the window with the mouse button that is down right now.
pub fn start_drag(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(ns_window) = ns_window(window) {
        // SAFETY: this window's live NSWindow.
        unsafe { mac::drag(ns_window) }
    }
    // Windows: hand the mouse to the system's own "move window" loop. The message is posted,
    // not sent, so the loop starts after gpui has finished handling this click.
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SC_MOVE, WM_SYSCOMMAND};
        /// SC_MOVE combined with HTCAPTION: move with the mouse, as if dragging the title bar.
        const DRAG_MOVE: usize = SC_MOVE as usize | 0x0002;
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        if let RawWindowHandle::Win32(win) = handle.as_raw() {
            let hwnd = win.hwnd.get() as windows_sys::Win32::Foundation::HWND;
            // SAFETY: `hwnd` is this window's live handle; both calls only queue work for it.
            unsafe {
                ReleaseCapture();
                PostMessageW(hwnd, WM_SYSCOMMAND, DRAG_MOVE, 0);
            }
        }
    }
    // Wayland and X11 ask the compositor.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    window.start_window_move();
}

/// Takes a window out of the maximized state, if it is in it (the mini player must never be).
pub fn unmaximize(window: &mut Window) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsZoomed, SW_RESTORE, ShowWindowAsync};
        if let Some(hwnd) = hwnd(window) {
            // SAFETY: `hwnd` is this window's live handle.
            unsafe {
                if IsZoomed(hwnd) != 0 {
                    ShowWindowAsync(hwnd, SW_RESTORE);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    if window.is_maximized() {
        window.zoom_window();
    }
}

/// Brings the window forward, out of the taskbar or the Dock if it was minimized: LumiFi was
/// opened again while running.
pub fn bring_forward(window: &mut Window) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
        };
        if let Some(hwnd) = hwnd(window) {
            // SAFETY: `hwnd` is this window's live handle. The copy that was just opened allowed
            // this process to take the foreground before it ended.
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindowAsync(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
        }
    }
    window.activate_window();
}

/// The copy being opened while another runs lets that one come to the front (Windows only
/// gives the foreground to the program the user just started, or to whom it allows).
pub fn allow_others_forward() {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        // SAFETY: a plain call with no pointers.
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
        }
    }
}

/// Maximizes the window, or restores it if it already is (the title bar's middle button and
/// double-click).
pub fn toggle_maximize(window: &mut Window) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsZoomed, SW_MAXIMIZE, SW_RESTORE, ShowWindowAsync,
        };
        if let Some(hwnd) = hwnd(window) {
            // Asynchronous, as gpui does it: a synchronous ShowWindow resizes the window in the
            // middle of gpui handling the click, and gpui then misses the new size (the page
            // stayed small in a corner of the maximized window).
            // SAFETY: `hwnd` is this window's live handle.
            unsafe {
                let command = if IsZoomed(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                };
                ShowWindowAsync(hwnd, command);
            }
        }
    }
    #[cfg(target_os = "macos")]
    window.titlebar_double_click();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    window.zoom_window();
}

#[cfg(target_os = "windows")]
pub(crate) fn hwnd(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win) => Some(win.hwnd.get() as windows_sys::Win32::Foundation::HWND),
        _ => None,
    }
}

/// The part of the window's screen not covered by the taskbar, menu bar or Dock, in the same
/// coordinates gpui uses for windows. `None` where the system cannot tell.
#[cfg(target_os = "windows")]
pub fn work_area(window: &Window) -> Option<gpui::Bounds<gpui::Pixels>> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    let hwnd = hwnd(window)?;
    let scale = window.scale_factor();
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain queries about this window's monitor into a correctly sized struct.
    let ok = unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info)
    };
    if ok == 0 {
        return None;
    }
    let r = info.rcWork;
    Some(gpui::Bounds::new(
        gpui::point(
            gpui::px(r.left as f32 / scale),
            gpui::px(r.top as f32 / scale),
        ),
        gpui::size(
            gpui::px((r.right - r.left) as f32 / scale),
            gpui::px((r.bottom - r.top) as f32 / scale),
        ),
    ))
}

#[cfg(target_os = "macos")]
pub fn work_area(window: &Window) -> Option<gpui::Bounds<gpui::Pixels>> {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    let ns_window = ns_window(window)?;
    // SAFETY: messages to this live window's screen and to the screen list; NSRect is returned
    // by value.
    let (visible, primary_frame) = unsafe {
        let screen: *mut Object = msg_send![ns_window, screen];
        if screen.is_null() {
            return None;
        }
        let visible: NSRect = msg_send![screen, visibleFrame];
        let screens: *mut Object = msg_send![class!(NSScreen), screens];
        let primary: *mut Object = msg_send![screens, objectAtIndex: 0usize];
        let primary_frame: NSRect = msg_send![primary, frame];
        (visible, primary_frame)
    };
    // Cocoa counts from the bottom of the main screen; gpui from its top.
    let top = primary_frame.h - (visible.y + visible.h);
    Some(gpui::Bounds::new(
        gpui::point(gpui::px(visible.x as f32), gpui::px(top as f32)),
        gpui::size(gpui::px(visible.w as f32), gpui::px(visible.h as f32)),
    ))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn work_area(_window: &Window) -> Option<gpui::Bounds<gpui::Pixels>> {
    None
}

/// The window's outer and visible rectangles in screen pixels. On Windows they differ: a
/// normal window keeps invisible borders for resizing, so lining up two windows by what
/// gpui reports leaves them a few pixels apart.
#[cfg(target_os = "windows")]
fn rects(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> Option<(
    windows_sys::Win32::Foundation::RECT,
    windows_sys::Win32::Foundation::RECT,
)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut outer = RECT::default();
    let mut visible = RECT::default();
    // SAFETY: queries about a live window into correctly sized structs.
    unsafe {
        if GetWindowRect(hwnd, &mut outer) == 0 {
            return None;
        }
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut visible as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        ) != 0
        {
            visible = outer;
        }
    }
    Some((outer, visible))
}

/// What the user sees of the window, in gpui screen coordinates (no invisible borders).
#[cfg(target_os = "windows")]
pub fn frame(window: &Window) -> gpui::Bounds<gpui::Pixels> {
    let scale = window.scale_factor();
    match hwnd(window).and_then(rects) {
        Some((_, v)) => gpui::Bounds::new(
            gpui::point(
                gpui::px(v.left as f32 / scale),
                gpui::px(v.top as f32 / scale),
            ),
            gpui::size(
                gpui::px((v.right - v.left) as f32 / scale),
                gpui::px((v.bottom - v.top) as f32 / scale),
            ),
        ),
        None => window.bounds(),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn frame(window: &Window) -> gpui::Bounds<gpui::Pixels> {
    window.bounds()
}

/// No frame at all from the system: on Windows 10 a transparent window still gets a thin
/// rectangular border and shadow around it, which shows around the strip's pill.
#[cfg(target_os = "windows")]
pub fn no_system_frame(window: &Window) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DwmSetWindowAttribute,
    };
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    let policy = DWMNCRP_DISABLED;
    // SAFETY: sets one attribute of this live window from a correctly sized value.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY as u32,
            (&policy as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

#[cfg(target_os = "macos")]
pub fn no_system_frame(window: &Window) {
    if let Some(ns_window) = ns_window(window) {
        // SAFETY: this window's live NSWindow.
        unsafe { mac::no_shadow(ns_window) }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn no_system_frame(_window: &Window) {}

/// The window's system handle as a number, to make it the owner of another window.
#[cfg(target_os = "windows")]
pub fn raw_handle(window: &Window) -> Option<isize> {
    hwnd(window).map(|h| h as isize)
}

#[cfg(target_os = "macos")]
pub fn raw_handle(window: &Window) -> Option<isize> {
    ns_window(window).map(|w| w as isize)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn raw_handle(_window: &Window) -> Option<isize> {
    None
}

/// Makes `window` owned by the window `owner` (from [`raw_handle`]): Windows then keeps the two
/// together in front of or behind other windows, as one, and the owned one always above. The Mac
/// also moves them together.
#[cfg(target_os = "windows")]
pub fn set_owner(window: &Window, owner: isize, _cx: &App) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GWLP_HWNDPARENT, SetWindowLongPtrW};
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    // SAFETY: both are live top-level windows of this process; GWLP_HWNDPARENT on a top-level
    // window sets its owner.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner);
    }
}

#[cfg(target_os = "macos")]
pub fn set_owner(window: &Window, owner: isize, cx: &App) {
    // SAFETY: `owner` comes from `raw_handle` of a window open right now.
    let owner = unsafe { mac::Held::new(owner as *mut objc::runtime::Object) };
    later(window, cx, move |w| w.attach_to(&owner));
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn set_owner(_window: &Window, _owner: isize, _cx: &App) {}

/// Whether the mouse pointer is over what the user sees of the window. On Windows gpui does
/// not always hear the mouse leave a small borderless window, so the mini player asks.
/// `None` where the system cannot tell.
#[cfg(target_os = "windows")]
pub fn cursor_inside(window: &Window) -> Option<bool> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let (_, visible) = hwnd(window).and_then(rects)?;
    let mut at = POINT::default();
    // SAFETY: writes the pointer's screen position into a correctly sized struct.
    if unsafe { GetCursorPos(&mut at) } == 0 {
        return None;
    }
    Some(
        at.x >= visible.left
            && at.x < visible.right
            && at.y >= visible.top
            && at.y < visible.bottom,
    )
}

#[cfg(not(target_os = "windows"))]
pub fn cursor_inside(_window: &Window) -> Option<bool> {
    None
}

/// Makes what the user sees of the window exactly `frame` (position and size). On Windows the
/// outer rectangle is set from the window's own measured invisible borders, so two windows
/// line up to the pixel whatever borders each has.
#[cfg(target_os = "windows")]
pub fn set_frame(window: &mut Window, frame: gpui::Bounds<gpui::Pixels>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    };
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    let Some((outer, visible)) = rects(hwnd) else {
        return;
    };
    let scale = window.scale_factor();
    let px = |v: gpui::Pixels| (f32::from(v) * scale).round() as i32;
    // Invisible border on each side.
    let (left, top) = (visible.left - outer.left, visible.top - outer.top);
    let (right, bottom) = (outer.right - visible.right, outer.bottom - visible.bottom);
    let x = px(frame.origin.x) - left;
    let y = px(frame.origin.y) - top;
    let w = px(frame.size.width) + left + right;
    let h = px(frame.size.height) + top + bottom;
    // SAFETY: `hwnd` is this window's live handle.
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_frame(window: &mut Window, frame: gpui::Bounds<gpui::Pixels>) {
    if window.bounds().size != frame.size {
        window.resize(frame.size);
    }
    move_to(window, frame.origin);
}

/// Moves the window so its top-left corner is at `origin` (gpui screen coordinates).
#[cfg(target_os = "windows")]
pub fn move_to(window: &Window, origin: gpui::Point<gpui::Pixels>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    let scale = window.scale_factor();
    let x = (f32::from(origin.x) * scale).round() as i32;
    let y = (f32::from(origin.y) * scale).round() as i32;
    // SAFETY: `hwnd` is this window's live handle.
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
}

#[cfg(target_os = "macos")]
pub fn move_to(window: &Window, origin: gpui::Point<gpui::Pixels>) {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    // SAFETY: messages to this live window and to the screen list.
    unsafe {
        let screens: *mut Object = msg_send![class!(NSScreen), screens];
        let primary: *mut Object = msg_send![screens, objectAtIndex: 0usize];
        let primary_frame: NSRect = msg_send![primary, frame];
        let point = NSPoint {
            x: f64::from(f32::from(origin.x)),
            y: primary_frame.h - f64::from(f32::from(origin.y)),
        };
        let _: () = msg_send![ns_window, setFrameTopLeftPoint: point];
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn move_to(_window: &Window, _origin: gpui::Point<gpui::Pixels>) {}

#[cfg(target_os = "macos")]
fn ns_window(window: &Window) -> Option<*mut objc::runtime::Object> {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(appkit) => {
            let view = appkit.ns_view.as_ptr() as *mut Object;
            // SAFETY: the view belongs to this live window.
            let ns_window: *mut Object = unsafe { msg_send![view, window] };
            (!ns_window.is_null()).then_some(ns_window)
        }
        _ => None,
    }
}

/// Cuts the window to a skin's outline (`width` × `height` in skin points): outside it the
/// desktop shows and clicks go through. A plain rectangle takes the cut away.
#[cfg(target_os = "windows")]
pub fn set_shape(window: &Window, shape: &crate::skin::Shape, width: f32, height: f32) {
    use crate::skin::Shape;
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        CombineRgn, CreateEllipticRgn, CreatePolygonRgn, CreateRectRgn, DeleteObject, HRGN, RGN_OR,
        SetWindowRgn, WINDING,
    };
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    // The size gpui has asked for, in pixels. Not GetClientRect: right after a resize the
    // window may still have its old size there, and the shape came out cut on the right.
    let scale = window.scale_factor();
    let bounds = window.bounds().size;
    let (w, h) = (
        (f32::from(bounds.width) * scale).round() as i32,
        (f32::from(bounds.height) * scale).round() as i32,
    );
    // SAFETY: `hwnd` is this window's live handle; the regions made here are handed to the
    // window (which then owns them) or deleted.
    unsafe {
        if w <= 0 || h <= 0 || width <= 0.0 || height <= 0.0 {
            return;
        }
        let (sx, sy) = (w as f32 / width, h as f32 / height);
        let region: HRGN = match shape {
            Shape::Rect => std::ptr::null_mut(),
            Shape::Ellipse => CreateEllipticRgn(0, 0, w + 1, h + 1),
            Shape::Polygon(points) => {
                let points: Vec<POINT> = points
                    .iter()
                    .map(|(x, y)| POINT {
                        x: (x * sx).round() as i32,
                        y: (y * sy).round() as i32,
                    })
                    .collect();
                CreatePolygonRgn(points.as_ptr(), points.len() as i32, WINDING)
            }
            Shape::Mask(path) => {
                let Ok(picture) = image::open(path) else {
                    return;
                };
                let alpha = picture
                    .resize_exact(w as u32, h as u32, image::imageops::FilterType::Nearest)
                    .to_rgba8();
                let all = CreateRectRgn(0, 0, 0, 0);
                for y in 0..h as u32 {
                    let mut x = 0;
                    while x < w as u32 {
                        if alpha.get_pixel(x, y)[3] < 128 {
                            x += 1;
                            continue;
                        }
                        let start = x;
                        while x < w as u32 && alpha.get_pixel(x, y)[3] >= 128 {
                            x += 1;
                        }
                        let run = CreateRectRgn(start as i32, y as i32, x as i32, y as i32 + 1);
                        CombineRgn(all, all, run, RGN_OR);
                        DeleteObject(run);
                    }
                }
                all
            }
        };
        // A window's outline counts from the corner of the whole window, invisible resize
        // borders included, not from where gpui draws: move it onto the drawing, or it sits a
        // border too far left and the right end comes out cut.
        if !region.is_null() {
            use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, OffsetRgn};
            use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
            let mut outer = windows_sys::Win32::Foundation::RECT::default();
            let mut client = POINT::default();
            if GetWindowRect(hwnd, &mut outer) != 0 && ClientToScreen(hwnd, &mut client) != 0 {
                OffsetRgn(region, client.x - outer.left, client.y - outer.top);
            }
        }
        SetWindowRgn(hwnd, region, 1);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_shape(_window: &Window, _shape: &crate::skin::Shape, _width: f32, _height: f32) {}
