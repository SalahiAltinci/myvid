//! The application delegate: launching, opening files and URLs, and recent items.

use std::ffi::OsString;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationDelegate,
    NSControlStateValueOff, NSControlStateValueOn, NSDocumentController, NSMenu, NSMenuDelegate,
    NSMenuItem, NSMenuItemValidation, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSTextField,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSNotification, NSPoint, NSRect, NSSize, NSString, NSURL,
    NSUserDefaults, ns_string,
};
use objc2_uniform_type_identifiers::UTTypeAudiovisualContent;

use crate::{menu, player};

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and there is no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MyVidAppDelegate"]
    pub struct AppDelegate;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: the method signatures match the protocol.
    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationWillFinishLaunching:))]
        fn will_finish_launching(&self, _notification: &NSNotification) {
            let mtm = self.mtm();
            menu::install(
                &NSApplication::sharedApplication(mtm),
                ProtocolObject::from_ref(self),
                mtm,
            );
            open_arguments(mtm);
        }

        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            NSApplication::sharedApplication(self.mtm()).activate();
        }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            open_all(urls, self.mtm());
        }

        // Called when the app starts without a document from Finder, and when its Dock icon is
        // clicked with no window open.
        #[unsafe(method(applicationOpenUntitledFile:))]
        fn open_untitled(&self, _app: &NSApplication) -> bool {
            if !player::any_open() {
                show_open_panel(self.mtm());
            }
            true
        }

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn supports_secure_restorable_state(&self, _app: &NSApplication) -> bool {
            true
        }
    }

    // SAFETY: the method signature matches the protocol.
    unsafe impl NSMenuDelegate for AppDelegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            fill_recent_menu(menu, self.mtm());
        }
    }

    // SAFETY: the method signature matches the protocol.
    unsafe impl NSMenuItemValidation for AppDelegate {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            if item.action() == Some(sel!(mvToggleAutoplay:)) {
                item.setState(if autoplay() {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
            }
            true
        }
    }

    impl AppDelegate {
        #[unsafe(method(mvOpenFile:))]
        fn open_file(&self, _sender: Option<&AnyObject>) {
            show_open_panel(self.mtm());
        }

        #[unsafe(method(mvOpenLocation:))]
        fn open_location(&self, _sender: Option<&AnyObject>) {
            ask_for_location(self.mtm());
        }

        #[unsafe(method(mvOpenRecent:))]
        fn open_recent(&self, sender: &NSMenuItem) {
            if let Some(url) = sender
                .representedObject()
                .and_then(|object| object.downcast::<NSURL>().ok())
            {
                player::open(&url, self.mtm());
            }
        }

        #[unsafe(method(mvToggleAutoplay:))]
        fn toggle_autoplay(&self, _sender: Option<&AnyObject>) {
            NSUserDefaults::standardUserDefaults().setBool_forKey(!autoplay(), autoplay_key());
        }
    }
);

impl AppDelegate {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init has this signature.
        unsafe { msg_send![super(this), init] }
    }
}

fn autoplay_key() -> &'static NSString {
    ns_string!("PlayAutomaticallyOnOpen")
}

/// On unless the user has turned it off.
pub fn autoplay() -> bool {
    let defaults = NSUserDefaults::standardUserDefaults();
    defaults.objectForKey(autoplay_key()).is_none() || defaults.boolForKey(autoplay_key())
}

/// Opens the files and web addresses given on the command line.
fn open_arguments(mtm: MainThreadMarker) {
    // AppKit would otherwise try to open them itself, and drop them without telling the delegate.
    // SAFETY: the key takes a string.
    unsafe {
        NSUserDefaults::standardUserDefaults().registerDefaults(&NSDictionary::from_slices(
            &[ns_string!("NSTreatUnknownArgumentsAsOpen")],
            &[ns_string!("NO") as &AnyObject],
        ));
    }
    let is_option = |argument: &OsString| argument.as_encoded_bytes().starts_with(b"-");
    for argument in std::env::args_os().skip(1).filter(|a| !is_option(a)) {
        let url = match argument.to_str() {
            Some(text) if is_web_address(text) => NSURL::URLWithString(&NSString::from_str(text)),
            _ => std::path::absolute(&argument)
                .ok()
                .and_then(NSURL::from_file_path),
        };
        if let Some(url) = url {
            player::open(&url, mtm);
        }
    }
}

fn is_web_address(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

pub fn open_all(urls: &NSArray<NSURL>, mtm: MainThreadMarker) {
    for url in urls {
        player::open(&url, mtm);
    }
}

fn show_open_panel(mtm: MainThreadMarker) {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setAllowsMultipleSelection(true);
    // SAFETY: a constant exported by UniformTypeIdentifiers.
    let playable = unsafe { UTTypeAudiovisualContent };
    panel.setAllowedContentTypes(&NSArray::from_slice(&[playable]));
    let handler = RcBlock::new({
        let panel = panel.clone();
        move |response: NSModalResponse| {
            if response == NSModalResponseOK {
                open_all(&panel.URLs(), mtm);
            }
        }
    });
    panel.beginWithCompletionHandler(&handler);
}

fn ask_for_location(mtm: MainThreadMarker) {
    let field = NSTextField::initWithFrame(
        NSTextField::alloc(mtm),
        NSRect::new(NSPoint::ZERO, NSSize::new(320.0, 24.0)),
    );
    field.setPlaceholderString(Some(ns_string!("https://example.com/movie.mp4")));

    let alert = NSAlert::new(mtm);
    alert.setMessageText(ns_string!("Open Location"));
    alert.setInformativeText(ns_string!("Enter the address of a movie or HLS stream."));
    alert.addButtonWithTitle(ns_string!("Open"));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    alert.setAccessoryView(Some(&field));
    alert.window().setInitialFirstResponder(Some(&field));
    if alert.runModal() != NSAlertFirstButtonReturn {
        return;
    }

    let text = field.stringValue().to_string();
    let text = text.trim();
    match NSURL::URLWithString(&NSString::from_str(text)).filter(|_| is_web_address(text)) {
        Some(url) => player::open(&url, mtm),
        None => {
            let alert = NSAlert::new(mtm);
            alert.setMessageText(ns_string!("That address can’t be opened."));
            alert.setInformativeText(ns_string!("It has to start with http:// or https://."));
            alert.runModal();
        }
    }
}

fn fill_recent_menu(menu: &NSMenu, mtm: MainThreadMarker) {
    menu.removeAllItems();
    let add = |title: &NSString, action| {
        // SAFETY: both actions used below take one object argument.
        unsafe { menu.addItemWithTitle_action_keyEquivalent(title, Some(action), ns_string!("")) }
    };
    let recent = NSDocumentController::sharedDocumentController(mtm).recentDocumentURLs();
    for url in &recent {
        if let Some(name) = url.lastPathComponent() {
            let item = add(&name, sel!(mvOpenRecent:));
            // SAFETY: `mvOpenRecent:` checks the type before using it.
            unsafe { item.setRepresentedObject(Some(&url)) };
        }
    }
    if !recent.is_empty() {
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    // With nothing to clear, NSDocumentController disables this item itself.
    let clear = add(ns_string!("Clear Menu"), sel!(clearRecentDocuments:));
    // SAFETY: NSDocumentController implements `clearRecentDocuments:` and lives forever.
    unsafe {
        clear.setTarget(Some(&NSDocumentController::sharedDocumentController(mtm)));
    }
}
