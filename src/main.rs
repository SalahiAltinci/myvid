//! MyVid: a QuickTime-style video player for macOS.
//!
//! Decoding and the floating controls come from AVFoundation and AVKit, the
//! same frameworks QuickTime Player is built on, called through `objc2`.

mod app;
mod format;
mod inspector;
mod layout;
mod menu;
mod player;

use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

fn main() {
    let mtm = MainThreadMarker::new().expect("main() runs on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    // Without this, a binary started outside an .app bundle gets no Dock icon or menu bar.
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    // NSApplication holds its delegate weakly, so it has to stay alive here.
    let delegate = app::AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}
