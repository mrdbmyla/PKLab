use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{class, msg_send, sel};
use objc2_app_kit::{NSWindow, NSWindowOrderingMode};
use objc2_foundation::{NSActivityOptions, NSPoint, NSProcessInfo, NSString};
use std::sync::OnceLock;
use tao::platform::macos::WindowExtMacOS;
use tao::window::Window;

fn native(window: &Window) -> &NSWindow {
    objc2::MainThreadMarker::new().expect("AppKit needs the main thread");
    unsafe { &*window.ns_window().cast::<NSWindow>() }
}

pub(super) fn attach(parent: &Window, game: &Window) {
    let (parent, game) = (native(parent), native(game));
    if game.parentWindow().is_none() {
        unsafe { parent.addChildWindow_ordered(game, NSWindowOrderingMode::Above) };
    }
}

pub(super) fn children(parent: &Window) -> usize {
    native(parent)
        .childWindows()
        .map_or(0, |windows| windows.count())
}

type Asks = Box<dyn Fn() -> bool + Send + Sync>;
static ASKS: OnceLock<Asks> = OnceLock::new();

extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
    usize::from(!ASKS.get().is_some_and(|asks| asks()))
}

pub(super) fn ask_before_quitting(asks: Asks) -> bool {
    objc2::MainThreadMarker::new().expect("AppKit needs the main thread");
    let _ = ASKS.set(asks);
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let delegate: Option<Retained<AnyObject>> = msg_send![&*app, delegate];
        let Some(delegate) = delegate else {
            return false;
        };
        let answer = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize,
            Imp,
        >(should_terminate);
        let added = objc2::ffi::class_addMethod(
            std::ptr::from_ref(delegate.class()).cast_mut(),
            sel!(applicationShouldTerminate:),
            answer,
            c"Q@:@".as_ptr(),
        );
        let nobody: Option<&AnyObject> = None;
        let () = msg_send![&*app, setDelegate: nobody];
        let () = msg_send![&*app, setDelegate: &*delegate];
        added.as_bool()
    }
}

pub(super) fn press_x_and_click(game: &Window) {
    let game = native(game);
    let (x, nothing) = (NSString::from_str("x"), None::<&AnyObject>);
    let (number, now): (isize, f64) = (game.windowNumber(), 0.0);
    let middle = NSPoint::new(
        game.frame().size.width / 2.0,
        game.frame().size.height / 4.0,
    );
    for (key, mouse) in [(10_usize, 1_usize), (11, 2)] {
        unsafe {
            let event: Option<Retained<AnyObject>> = msg_send![
                class!(NSEvent), keyEventWithType: key, location: middle, modifierFlags: 0_usize,
                timestamp: now, windowNumber: number, context: nothing, characters: &*x,
                charactersIgnoringModifiers: &*x, isARepeat: false, keyCode: 7_u16
            ];
            if let Some(event) = event {
                let () = msg_send![game, sendEvent: &*event];
            }
            let event: Option<Retained<AnyObject>> = msg_send![
                class!(NSEvent), mouseEventWithType: mouse, location: middle, modifierFlags: 0_usize,
                timestamp: now, windowNumber: number, context: nothing, eventNumber: 0_isize,
                clickCount: 1_isize, pressure: 1.0_f32
            ];
            if let Some(event) = event {
                let () = msg_send![game, sendEvent: &*event];
            }
        }
    }
}

pub(super) struct Activity(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Activity {
    pub(super) fn start() -> Self {
        Self(
            NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                NSActivityOptions::UserInitiated | NSActivityOptions::IdleDisplaySleepDisabled,
                &NSString::from_str("PKLab game"),
            ),
        )
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}
