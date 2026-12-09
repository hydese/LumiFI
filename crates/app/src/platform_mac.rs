//! What LumiFi asks of its NSWindows directly (see `platform`). Everything here takes the window
//! as a pointer, so it can also run outside gpui's update: several of these calls make AppKit call
//! gpui back at once, which gpui only hears when it isn't in the middle of something.

#![allow(clippy::missing_safety_doc)]

use objc::runtime::{NO, Object, YES};
use objc::{class, msg_send, sel, sel_impl};

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct NSRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NSPoint {
    pub x: f64,
    pub y: f64,
}

/// NSWindowAbove.
const ABOVE: isize = 1;

/// A window kept alive while a task waits to act on it.
pub struct Held(*mut Object);

impl Held {
    /// # Safety
    /// `window` is a live NSWindow.
    pub unsafe fn new(window: *mut Object) -> Self {
        // SAFETY: promised by the caller.
        let window: *mut Object = unsafe { msg_send![window, retain] };
        Self(window)
    }

    /// gpui guesses a scale of 2 for a window that isn't on a screen yet and only hears the real
    /// one when it changes: on a screen that isn't Retina everything stayed at half size. Telling
    /// the view again makes gpui read it.
    pub fn read_scale(&self) {
        // SAFETY: the window is retained; the views are its own.
        unsafe {
            let responder: *mut Object = msg_send![self.0, contentView];
            if responder.is_null() {
                return;
            }
            let views: *mut Object = msg_send![responder, subviews];
            let count: usize = msg_send![views, count];
            for i in 0..count {
                let view: *mut Object = msg_send![views, objectAtIndex: i];
                let _: () = msg_send![view, viewDidChangeBackingProperties];
            }
        }
    }

    /// The title bar macOS slides in at full screen takes the window's own colour instead of
    /// white, as LumiPDF does. `dark` is the look of its buttons and text; `None` follows the
    /// system.
    pub fn dress(&self, (r, g, b): (f32, f32, f32), dark: Option<bool>) {
        // SAFETY: the window is retained; colours and appearances are AppKit's own objects.
        unsafe {
            let colour: *mut Object = msg_send![class!(NSColor),
                colorWithSRGBRed: f64::from(r)
                green: f64::from(g)
                blue: f64::from(b)
                alpha: 1.0f64];
            let _: () = msg_send![self.0, setBackgroundColor: colour];
            let look: *mut Object = match dark {
                None => std::ptr::null_mut(),
                Some(dark) => {
                    let name: &[u8] = if dark {
                        b"NSAppearanceNameDarkAqua\0"
                    } else {
                        b"NSAppearanceNameAqua\0"
                    };
                    let name: *mut Object =
                        msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()];
                    msg_send![class!(NSAppearance), appearanceNamed: name]
                }
            };
            let _: () = msg_send![self.0, setAppearance: look];
            // gpui makes it opaque (and white) at full screen.
            let _: () = msg_send![self.0, setTitlebarAppearsTransparent: YES];
        }
    }

    /// Attaches this window to `parent`: macOS moves them as one, without waiting for LumiFi.
    pub fn attach_to(&self, parent: &Held) {
        // SAFETY: both windows are retained.
        unsafe {
            let spaces: usize = msg_send![parent.0, collectionBehavior];
            let _: () = msg_send![self.0, setCollectionBehavior: spaces];
            let _: () = msg_send![parent.0, addChildWindow: self.0 ordered: ABOVE];
            let level: isize = msg_send![parent.0, level];
            let _: () = msg_send![self.0, setLevel: level];
        }
    }

    /// Puts this attached window `gap` under its parent (or above it), as wide as it. In AppKit's
    /// own coordinates, the same on every screen.
    pub fn place_by_parent(&self, height: f64, gap: f64, above: bool) {
        // SAFETY: the window is retained, its parent lives while attached; NSRect is four doubles,
        // passed and returned by value.
        unsafe {
            let parent = parent(self.0);
            if parent.is_null() {
                return;
            }
            let by: NSRect = msg_send![parent, frame];
            let now: NSRect = msg_send![self.0, frame];
            let wanted = beside(by, height, gap, above);
            if now != wanted {
                let _: () = msg_send![self.0, setFrame: wanted display: YES];
            }
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: balances the retain in `new`.
        unsafe {
            let _: () = msg_send![self.0, release];
        }
    }
}

// The windows given to the functions below are live NSWindows.

/// No shadow: macOS draws with it a thin outline around the window's square, besides the border
/// LumiFi draws around its own round shape.
pub unsafe fn no_shadow(window: *mut Object) {
    // SAFETY: promised by the caller.
    unsafe {
        let _: () = msg_send![window, setHasShadow: NO];
    }
}

/// The level of a window and of the ones attached to it.
pub unsafe fn set_level(window: *mut Object, level: isize) {
    // SAFETY: promised by the caller; the children are live while they are in the list.
    unsafe {
        let _: () = msg_send![window, setLevel: level];
        let children: *mut Object = msg_send![window, childWindows];
        if children.is_null() {
            return;
        }
        let count: usize = msg_send![children, count];
        for i in 0..count {
            let child: *mut Object = msg_send![children, objectAtIndex: i];
            let _: () = msg_send![child, setLevel: level];
        }
    }
}

/// Before an attached window closes.
pub unsafe fn detach(child: *mut Object) {
    // SAFETY: promised by the caller.
    unsafe {
        let parent = parent(child);
        if !parent.is_null() {
            let _: () = msg_send![parent, removeChildWindow: child];
        }
    }
}

/// The window this one is attached to, or null.
pub unsafe fn parent(window: *mut Object) -> *mut Object {
    // SAFETY: promised by the caller.
    unsafe { msg_send![window, parentWindow] }
}

/// Cocoa counts from the bottom: "under" is a smaller y.
fn beside(by: NSRect, height: f64, gap: f64, above: bool) -> NSRect {
    NSRect {
        x: by.x,
        y: if above {
            by.y + by.h + gap
        } else {
            by.y - gap - height
        },
        w: by.w,
        h: height,
    }
}

/// Moves the window with the mouse button that is down now; an attached window moves the one it is
/// attached to, and goes with it.
pub unsafe fn drag(window: *mut Object) {
    // SAFETY: promised by the caller; the current event is the mouse-down gpui is handling, which
    // is what performWindowDragWithEvent expects.
    unsafe {
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let mut event: *mut Object = msg_send![app, currentEvent];
        if event.is_null() {
            return;
        }
        let parent = parent(window);
        if parent.is_null() {
            let _: () = msg_send![window, performWindowDragWithEvent: event];
            return;
        }
        // The same press, as seen from the other window.
        let at: NSPoint = msg_send![event, locationInWindow];
        let at: NSPoint = msg_send![window, convertPointToScreen: at];
        let at: NSPoint = msg_send![parent, convertPointFromScreen: at];
        let kind: usize = msg_send![event, type];
        let flags: usize = msg_send![event, modifierFlags];
        let time: f64 = msg_send![event, timestamp];
        let number: isize = msg_send![parent, windowNumber];
        let event_number: isize = msg_send![event, eventNumber];
        let clicks: isize = msg_send![event, clickCount];
        let none: *mut Object = std::ptr::null_mut();
        event = msg_send![class!(NSEvent),
            mouseEventWithType: kind
            location: at
            modifierFlags: flags
            timestamp: time
            windowNumber: number
            context: none
            eventNumber: event_number
            clickCount: clicks
            pressure: 1.0f32];
        if !event.is_null() {
            let _: () = msg_send![parent, performWindowDragWithEvent: event];
        }
    }
}
