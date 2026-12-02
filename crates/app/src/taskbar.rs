//! Windows: the buttons under the window's preview on the taskbar (previous, play/pause, next).
//! Elsewhere nothing happens.

use gpui::{App, Window};

use crate::playback::playback;

/// What a taskbar button asks for.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Previous,
    PlayPause,
    Next,
}

/// Adds the buttons to `window`'s taskbar preview and starts listening to them.
pub fn install(window: &Window, cx: &mut App) {
    #[cfg(target_os = "windows")]
    {
        let Some(clicks) = win::install(window) else {
            return;
        };
        let audio = playback(cx);
        cx.spawn(async move |cx| {
            let mut clicks = clicks;
            while let Some(button) = clicks.recv().await {
                let _ = audio.update(cx, |p, cx| match button {
                    Button::Previous => p.previous(cx),
                    Button::PlayPause => p.toggle_play(cx),
                    Button::Next => p.next(cx),
                });
            }
        })
        .detach();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, cx, playback);
    }
}

/// Shows play or pause on the middle button.
pub fn set_playing(playing: bool) {
    #[cfg(target_os = "windows")]
    win::set_playing(playing);
    #[cfg(not(target_os = "windows"))]
    let _ = playing;
}

#[cfg(target_os = "windows")]
mod win {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Mutex, OnceLock};

    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, ReleaseDC,
    };
    use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, RegisterWindowMessageW, SM_CXSMICON,
        WM_COMMAND,
    };
    use windows_sys::core::GUID;

    use super::Button;

    const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56fdf344_fd6d_11d0_958a_006097c9a090);
    const IID_ITASKBAR_LIST3: GUID = GUID::from_u128(0xea1afb91_9e28_4b86_90e9_9e9f8a5eefaf);
    const THB_ICON: u32 = 0x2;
    const THB_TOOLTIP: u32 = 0x4;
    const THB_FLAGS: u32 = 0x8;
    const THBF_ENABLED: u32 = 0;
    const THBN_CLICKED: usize = 0x1800;
    /// Button ids (the WM_COMMAND low word).
    const ID_PREVIOUS: u32 = 0x4c01;
    const ID_PLAY: u32 = 0x4c02;
    const ID_NEXT: u32 = 0x4c03;
    const SUBCLASS_ID: usize = 0x4c75_6d69;

    #[repr(C)]
    struct ThumbButton {
        mask: u32,
        id: u32,
        bitmap: u32,
        icon: HICON,
        tip: [u16; 260],
        flags: u32,
    }

    /// The part of ITaskbarList3's table of functions used here.
    type HrInit = unsafe extern "system" fn(*mut c_void) -> i32;
    type ThumbBarButtons =
        unsafe extern "system" fn(*mut c_void, HWND, u32, *const ThumbButton) -> i32;

    struct Taskbar {
        list: usize,
        windows: Vec<usize>,
        icons: [usize; 4],
    }

    static TASKBAR: Mutex<Option<Taskbar>> = Mutex::new(None);
    static SENDER: OnceLock<UnboundedSender<Button>> = OnceLock::new();
    static CREATED_MESSAGE: AtomicU32 = AtomicU32::new(0);
    static PLAYING: AtomicBool = AtomicBool::new(false);

    fn hwnd(window: &Window) -> Option<HWND> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(win) => Some(win.hwnd.get() as HWND),
            _ => None,
        }
    }

    unsafe fn function<T>(object: *mut c_void, index: usize) -> T {
        // SAFETY (caller): `object` is a live COM object whose table has an entry at `index`
        // of type `T`.
        unsafe {
            let table = *(object as *const *const usize);
            std::mem::transmute_copy(&*table.add(index))
        }
    }

    pub fn install(window: &Window) -> Option<UnboundedReceiver<Button>> {
        let hwnd = hwnd(window)?;
        let mut first = None;
        let mut taskbar = TASKBAR.lock().ok()?;
        if taskbar.is_none() {
            let mut list: *mut c_void = std::ptr::null_mut();
            // SAFETY: plain COM creation; gpui has initialised COM on this (the main) thread.
            let made = unsafe {
                CoCreateInstance(
                    &CLSID_TASKBAR_LIST,
                    std::ptr::null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_ITASKBAR_LIST3,
                    &mut list,
                )
            };
            if made < 0 || list.is_null() {
                log::warn!("taskbar buttons unavailable ({made:#x})");
                return None;
            }
            // SAFETY: `list` is a live ITaskbarList3; HrInit is entry 3.
            unsafe { function::<HrInit>(list, 3)(list) };
            let name: Vec<u16> = "TaskbarButtonCreated\0".encode_utf16().collect();
            // SAFETY: `name` ends with a nul.
            CREATED_MESSAGE.store(
                unsafe { RegisterWindowMessageW(name.as_ptr()) },
                Ordering::Relaxed,
            );
            *taskbar = Some(Taskbar {
                list: list as usize,
                windows: Vec::new(),
                icons: [
                    icon(Shape::Previous) as usize,
                    icon(Shape::Play) as usize,
                    icon(Shape::Pause) as usize,
                    icon(Shape::Next) as usize,
                ],
            });
            let (sender, receiver) = unbounded_channel();
            let _ = SENDER.set(sender);
            first = Some(receiver);
        }
        if let Some(taskbar) = taskbar.as_mut()
            && !taskbar.windows.contains(&(hwnd as usize))
        {
            taskbar.windows.push(hwnd as usize);
            // SAFETY: `hwnd` is the window's live handle; the procedure lives for the program.
            unsafe { SetWindowSubclass(hwnd, Some(procedure), SUBCLASS_ID, 0) };
            add_buttons(taskbar, hwnd);
        }
        first
    }

    fn buttons(taskbar: &Taskbar) -> [ThumbButton; 3] {
        let playing = PLAYING.load(Ordering::Relaxed);
        let make = |id: u32, icon: usize, tip: &str| {
            let mut text = [0u16; 260];
            for (slot, unit) in text.iter_mut().zip(tip.encode_utf16()) {
                *slot = unit;
            }
            ThumbButton {
                mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                id,
                bitmap: 0,
                icon: icon as HICON,
                tip: text,
                flags: THBF_ENABLED,
            }
        };
        let (play_icon, play_tip) = if playing {
            (taskbar.icons[2], crate::i18n::t("Pausa"))
        } else {
            (taskbar.icons[1], crate::i18n::t("Riproduci"))
        };
        [
            make(ID_PREVIOUS, taskbar.icons[0], crate::i18n::t("Precedente")),
            make(ID_PLAY, play_icon, play_tip),
            make(ID_NEXT, taskbar.icons[3], crate::i18n::t("Successivo")),
        ]
    }

    fn add_buttons(taskbar: &Taskbar, hwnd: HWND) {
        let list = taskbar.list as *mut c_void;
        let buttons = buttons(taskbar);
        // SAFETY: `list` is a live ITaskbarList3; ThumbBarAddButtons is entry 15. It fails
        // harmlessly before the taskbar button exists; "TaskbarButtonCreated" retries.
        unsafe { function::<ThumbBarButtons>(list, 15)(list, hwnd, 3, buttons.as_ptr()) };
    }

    pub fn set_playing(playing: bool) {
        if PLAYING.swap(playing, Ordering::Relaxed) == playing {
            return;
        }
        let Ok(taskbar) = TASKBAR.lock() else { return };
        let Some(taskbar) = taskbar.as_ref() else {
            return;
        };
        let list = taskbar.list as *mut c_void;
        let buttons = buttons(taskbar);
        for &hwnd in &taskbar.windows {
            // SAFETY: as in `add_buttons`; ThumbBarUpdateButtons is entry 16.
            unsafe {
                function::<ThumbBarButtons>(list, 16)(list, hwnd as HWND, 3, buttons.as_ptr())
            };
        }
    }

    unsafe extern "system" fn procedure(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if message == WM_COMMAND && (wparam >> 16) & 0xffff == THBN_CLICKED {
            let button = match (wparam & 0xffff) as u32 {
                ID_PREVIOUS => Some(Button::Previous),
                ID_PLAY => Some(Button::PlayPause),
                ID_NEXT => Some(Button::Next),
                _ => None,
            };
            if let Some(button) = button {
                if let Some(sender) = SENDER.get() {
                    let _ = sender.send(button);
                }
                return 0;
            }
        }
        let created = CREATED_MESSAGE.load(Ordering::Relaxed);
        if created != 0
            && message == created
            && let Ok(taskbar) = TASKBAR.lock()
            && let Some(taskbar) = taskbar.as_ref()
        {
            add_buttons(taskbar, hwnd);
        }
        // SAFETY: passes the message on to the window's own procedure.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    #[derive(Clone, Copy)]
    enum Shape {
        Previous,
        Play,
        Pause,
        Next,
    }

    /// Whether the point (0..1 each way) is inside the shape.
    fn inside(shape: Shape, x: f32, y: f32) -> bool {
        let triangle = |left: f32, right: f32, x: f32, y: f32, pointing_right: bool| {
            if x < left || x > right {
                return false;
            }
            let t = (x - left) / (right - left);
            let half = if pointing_right { 1.0 - t } else { t } * 0.34;
            (y - 0.5).abs() <= half
        };
        match shape {
            Shape::Play => triangle(0.28, 0.82, x, y, true),
            Shape::Pause => {
                (0.16..=0.84).contains(&y)
                    && ((0.24..=0.42).contains(&x) || (0.58..=0.76).contains(&x))
            }
            Shape::Next => {
                triangle(0.2, 0.68, x, y, true)
                    || ((0.68..=0.8).contains(&x) && (0.16..=0.84).contains(&y))
            }
            Shape::Previous => {
                triangle(0.32, 0.8, x, y, false)
                    || ((0.2..=0.32).contains(&x) && (0.16..=0.84).contains(&y))
            }
        }
    }

    /// A small white icon of `shape`, smoothed by sampling each pixel 4×4 times.
    fn icon(shape: Shape) -> HICON {
        // SAFETY: plain GDI calls on objects made here.
        unsafe {
            let size = GetSystemMetrics(SM_CXSMICON).max(16);
            let mut header: BITMAPINFO = std::mem::zeroed();
            header.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let dc = GetDC(std::ptr::null_mut());
            let mut bits: *mut c_void = std::ptr::null_mut();
            let color = CreateDIBSection(
                dc,
                &header,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            ReleaseDC(std::ptr::null_mut(), dc);
            if color.is_null() || bits.is_null() {
                return std::ptr::null_mut();
            }
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
            let n = size as f32;
            for py in 0..size {
                for px in 0..size {
                    let mut hits = 0u32;
                    for sy in 0..4 {
                        for sx in 0..4 {
                            let x = (px as f32 + (sx as f32 + 0.5) / 4.0) / n;
                            let y = (py as f32 + (sy as f32 + 0.5) / 4.0) / n;
                            hits += u32::from(inside(shape, x, y));
                        }
                    }
                    let alpha = hits * 255 / 16;
                    // Premultiplied white.
                    pixels[(py * size + px) as usize] =
                        (alpha << 24) | (alpha << 16) | (alpha << 8) | alpha;
                }
            }
            let mask_bits = vec![0u8; ((size + 15) / 16 * 2 * size) as usize];
            let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr() as *const c_void);
            let info = ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask,
                hbmColor: color,
            };
            let icon = CreateIconIndirect(&info);
            DeleteObject(mask);
            DeleteObject(color);
            icon
        }
    }
}
