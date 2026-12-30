// winit meldet am iPhone nur den Bereich zwischen Kamera und Strich unten als Fenster,
// gezeichnet wird aber auf den ganzen Bildschirm. Die echten Maße kommen daher von UIKit.

use std::cell::RefCell;
use std::time::Duration;

use eframe::egui::{self, Rect};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, msg_send_id};
use objc2_foundation::CGRect;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

thread_local! {
    static ANSICHT: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

pub fn merken(cc: &eframe::CreationContext<'_>) {
    let Ok(RawWindowHandle::UiKit(h)) = cc.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    // SAFETY: winit liefert hier seine lebende UIView, `retain` hält sie am Leben.
    let ansicht = unsafe { Retained::retain(h.ui_view.as_ptr().cast::<AnyObject>()) };
    ANSICHT.with(|a| *a.borrow_mut() = ansicht);
}

fn rechteck(r: CGRect) -> Rect {
    Rect::from_min_size(
        egui::pos2(r.origin.x as f32, r.origin.y as f32),
        egui::vec2(r.size.width as f32, r.size.height as f32),
    )
}

/// Der ganze Bildschirm in Punkten.
pub fn flaeche() -> Option<Rect> {
    ANSICHT.with(|a| {
        let a = a.borrow();
        // SAFETY: `bounds` gibt es an jeder UIView, egui läuft am Hauptthread.
        let r: CGRect = unsafe { msg_send![a.as_deref()?, bounds] };
        (r.size.height > 0.0).then(|| rechteck(r))
    })
}

/// Höhe von Statusleiste und Kamera oben, von Strich oder Tastatur unten.
pub fn raender(ctx: &egui::Context) -> (f32, f32) {
    let Some(ganz) = flaeche() else {
        return (0.0, 0.0);
    };
    let (frei, tastatur) = ANSICHT.with(|a| {
        let a = a.borrow();
        let Some(a) = a.as_deref() else {
            return (Rect::ZERO, Rect::ZERO);
        };
        // SAFETY: beide Hilfen gibt es seit iOS 15, das ist die Mindestversion der App.
        unsafe {
            let frei: Retained<AnyObject> = msg_send_id![a, safeAreaLayoutGuide];
            let tastatur: Retained<AnyObject> = msg_send_id![a, keyboardLayoutGuide];
            (
                rechteck(msg_send![&frei, layoutFrame]),
                rechteck(msg_send![&tastatur, layoutFrame]),
            )
        }
    });
    if frei.height() <= 0.0 {
        return (0.0, 0.0);
    }
    let mut unten = ganz.bottom() - frei.bottom();
    if tastatur.top() > 0.0 {
        unten = unten.max(ganz.bottom() - tastatur.top());
    }
    if unten > 120.0 {
        // iOS meldet nicht, wenn die Tastatur wieder verschwindet.
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    (frei.top(), unten)
}
