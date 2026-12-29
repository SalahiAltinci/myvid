//! The menu bar.
//!
//! Items have no target, so AppKit sends each action up the responder chain: first to the
//! front window's `PlayerController` (its window delegate), then to the `AppDelegate`.
//! Our own actions start with `mv` so AVPlayerView can't answer them by accident.

use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuDelegate, NSMenuItem};
use objc2_av_kit::AVPlaybackSpeed;
use objc2_foundation::NSString;

const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();
const CMD: NSEventModifierFlags = NSEventModifierFlags::Command;
const OPT: NSEventModifierFlags = NSEventModifierFlags::Option;
const SHIFT: NSEventModifierFlags = NSEventModifierFlags::Shift;
const CTRL: NSEventModifierFlags = NSEventModifierFlags::Control;

// AppKit's function-key characters (NSUpArrowFunctionKey and friends).
const UP: &str = "\u{F700}";
const DOWN: &str = "\u{F701}";
const LEFT: &str = "\u{F702}";
const RIGHT: &str = "\u{F703}";

struct Builder {
    menu: Retained<NSMenu>,
    mtm: MainThreadMarker,
}

impl Builder {
    fn new(title: &str, mtm: MainThreadMarker) -> Self {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        Self { menu, mtm }
    }

    fn item(
        &self,
        title: &str,
        action: Sel,
        key: &str,
        modifiers: NSEventModifierFlags,
    ) -> Retained<NSMenuItem> {
        // SAFETY: every action passed in takes one object argument, as menu actions must.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        item.setKeyEquivalentModifierMask(modifiers);
        self.menu.addItem(&item);
        item
    }

    fn separator(&self) {
        self.menu.addItem(&NSMenuItem::separatorItem(self.mtm));
    }

    fn submenu(&self, submenu: &NSMenu) {
        let item = NSMenuItem::new(self.mtm);
        item.setTitle(&submenu.title());
        item.setSubmenu(Some(submenu));
        self.menu.addItem(&item);
    }
}

pub fn install(
    app: &NSApplication,
    recent_delegate: &ProtocolObject<dyn NSMenuDelegate>,
    mtm: MainThreadMarker,
) {
    let window = window_menu(mtm);
    let bar = Builder::new("", mtm);
    for menu in [
        &app_menu(mtm),
        &file_menu(recent_delegate, mtm),
        &edit_menu(mtm),
        &view_menu(mtm),
        &playback_menu(mtm),
        &window,
    ] {
        bar.submenu(menu);
    }
    app.setMainMenu(Some(&bar.menu));
    app.setWindowsMenu(Some(&window));
}

fn app_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let m = Builder::new("MyVid", mtm);
    m.item("About MyVid", sel!(orderFrontStandardAboutPanel:), "", NONE);
    m.separator();
    m.item("Hide MyVid", sel!(hide:), "h", CMD);
    m.item("Hide Others", sel!(hideOtherApplications:), "h", CMD | OPT);
    m.item("Show All", sel!(unhideAllApplications:), "", NONE);
    m.separator();
    m.item("Quit MyVid", sel!(terminate:), "q", CMD);
    m.menu
}

fn file_menu(
    recent_delegate: &ProtocolObject<dyn NSMenuDelegate>,
    mtm: MainThreadMarker,
) -> Retained<NSMenu> {
    let recent = Builder::new("Open Recent", mtm);
    recent.menu.setDelegate(Some(recent_delegate));

    let m = Builder::new("File", mtm);
    m.item("Open File…", sel!(mvOpenFile:), "o", CMD);
    m.item("Open Location…", sel!(mvOpenLocation:), "l", CMD);
    m.submenu(&recent.menu);
    m.separator();
    m.item("Close Window", sel!(performClose:), "w", CMD);
    m.menu
}

/// Needed for copy and paste to work in the Open Location field.
fn edit_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let m = Builder::new("Edit", mtm);
    m.item("Cut", sel!(cut:), "x", CMD);
    m.item("Copy", sel!(copy:), "c", CMD);
    m.item("Paste", sel!(paste:), "v", CMD);
    m.item("Select All", sel!(selectAll:), "a", CMD);
    m.menu
}

fn view_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let m = Builder::new("View", mtm);
    m.item(
        "Enter Full Screen",
        sel!(toggleFullScreen:),
        "f",
        CTRL | CMD,
    );
    m.item("Float on Top", sel!(mvToggleFloat:), "", NONE);
    m.separator();
    m.item("Actual Size", sel!(mvActualSize:), "1", CMD);
    m.item("Fit to Screen", sel!(mvFitToScreen:), "3", CMD);
    // Otherwise AppKit may move "+" to a different key on non-US keyboards.
    let bigger = m.item("Increase Size", sel!(mvIncreaseSize:), "+", CMD);
    bigger.setAllowsAutomaticKeyEquivalentLocalization(false);
    // The same key without Shift on a US keyboard.
    let bigger = m.item("Increase Size", sel!(mvIncreaseSize:), "=", CMD);
    bigger.setAllowsAutomaticKeyEquivalentLocalization(false);
    bigger.setHidden(true);
    bigger.setAllowsKeyEquivalentWhenHidden(true);
    m.item("Decrease Size", sel!(mvDecreaseSize:), "-", CMD);
    m.menu
}

fn playback_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let speeds = Builder::new("Playback Speed", mtm);
    // SAFETY: plain getters.
    let defaults = unsafe { AVPlaybackSpeed::systemDefaultSpeeds() };
    for speed in &defaults {
        // SAFETY: as above.
        let name = unsafe { speed.localizedNumericName() }.to_string();
        let item = speeds.item(&name, sel!(mvSelectSpeed:), "", NONE);
        // SAFETY: `mvSelectSpeed:` reads this back as an AVPlaybackSpeed, which it is.
        unsafe { item.setRepresentedObject(Some(&speed)) };
    }

    let m = Builder::new("Playback", mtm);
    m.item("Play", sel!(mvTogglePlay:), " ", NONE);
    m.submenu(&speeds.menu);
    m.item("Loop", sel!(mvToggleLoop:), "l", CMD | OPT);
    m.separator();
    m.item("Next Frame", sel!(mvNextFrame:), RIGHT, NONE);
    m.item("Previous Frame", sel!(mvPreviousFrame:), LEFT, NONE);
    m.item(
        "Skip Forward 10 Seconds",
        sel!(mvSkipForward:),
        RIGHT,
        SHIFT,
    );
    m.item("Skip Back 10 Seconds", sel!(mvSkipBack:), LEFT, SHIFT);
    m.item("Go to Beginning", sel!(mvGoToBeginning:), LEFT, OPT);
    m.item("Go to End", sel!(mvGoToEnd:), RIGHT, OPT);
    m.separator();
    m.item("Volume Up", sel!(mvVolumeUp:), UP, NONE);
    m.item("Volume Down", sel!(mvVolumeDown:), DOWN, NONE);
    m.item("Mute", sel!(mvToggleMute:), "m", NONE);
    m.separator();
    m.item(
        "Play Automatically on Open",
        sel!(mvToggleAutoplay:),
        "",
        NONE,
    );
    m.menu
}

fn window_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let m = Builder::new("Window", mtm);
    m.item("Show Movie Inspector", sel!(mvToggleInspector:), "i", CMD);
    m.separator();
    m.item("Minimize", sel!(performMiniaturize:), "m", CMD);
    m.item("Zoom", sel!(performZoom:), "", NONE);
    m.item("Bring All to Front", sel!(arrangeInFront:), "", NONE);
    m.menu
}
