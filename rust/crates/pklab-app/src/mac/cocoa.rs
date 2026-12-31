use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{NSWindow, NSWindowOrderingMode};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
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
