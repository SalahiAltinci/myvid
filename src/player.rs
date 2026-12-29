//! One player window: the video view, its controller, and the list of open windows.

use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::{self, NonNull};

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send, sel,
};
use objc2_app_kit::{
    NSAlert, NSAnimatablePropertyContainer, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameDarkAqua, NSApplication, NSBackingStoreType, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSCursor, NSDocumentController, NSDragOperation, NSDraggingDestination,
    NSDraggingInfo, NSEvent, NSFloatingWindowLevel, NSMenuItem, NSMenuItemValidation,
    NSNormalWindowLevel, NSPanel, NSPasteboardTypeFileURL, NSPasteboardURLReadingFileURLsOnlyKey,
    NSScreen, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow, NSWindowButton,
    NSWindowDelegate, NSWindowStyleMask,
};
use objc2_av_foundation::{
    AVPlayer, AVPlayerItem, AVPlayerItemDidPlayToEndTimeNotification, AVPlayerItemStatus,
};
use objc2_av_kit::{AVPlaybackSpeed, AVPlayerView, AVPlayerViewControlsStyle};
use objc2_core_media::{CMTime, kCMTimeZero};
use objc2_foundation::{
    NSArray, NSDictionary, NSKeyValueChangeKey, NSKeyValueObservingOptions, NSNotification,
    NSNotificationCenter, NSNumber, NSObjectNSDelayedPerforming,
    NSObjectNSKeyValueObserverRegistration, NSObjectNSThreadPerformAdditions, NSOperationQueue,
    NSPoint, NSRect, NSSize, NSString, NSURL, ns_string,
};

use crate::{app, inspector, layout};

const MIN_WIDTH: f64 = 320.0;
const AUDIO_SIZE: NSSize = NSSize::new(440.0, 48.0);
/// How long the mouse has to rest before the title bar hides, in seconds.
const IDLE_DELAY: f64 = 2.5;
const SKIP_SECONDS: f64 = 10.0;
const VOLUME_STEP: f32 = 0.0625;

thread_local! {
    /// Keeps each controller alive while its window is open.
    static OPEN: RefCell<Vec<Retained<PlayerController>>> = const { RefCell::new(Vec::new()) };
}

/// Opens `url` in a new window, or brings its window forward if it is already open.
pub fn open(url: &NSURL, mtm: MainThreadMarker) {
    let existing = OPEN.with_borrow(|open| open.iter().find(|c| *c.ivars().url == *url).cloned());
    if let Some(controller) = existing {
        controller.ivars().window.makeKeyAndOrderFront(None);
        return;
    }
    let controller = PlayerController::new(url, mtm);
    OPEN.with_borrow_mut(|open| open.push(controller));
}

pub fn any_open() -> bool {
    OPEN.with_borrow(|open| !open.is_empty())
}

define_class!(
    /// An AVPlayerView that takes dropped files and lets the picture drag the window.
    // SAFETY: AVPlayerView may be subclassed, and `keyDown:` passes on what it doesn't handle.
    #[unsafe(super(AVPlayerView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MyVidVideoView"]
    struct VideoView;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for VideoView {}

    // SAFETY: the method signatures match the protocol.
    unsafe impl NSDraggingDestination for VideoView {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            if dropped_files(info).is_empty() {
                NSDragOperation::None
            } else {
                NSDragOperation::Copy
            }
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let files = dropped_files(info);
            app::open_all(&files, self.mtm());
            !files.is_empty()
        }
    }

    impl VideoView {
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            true
        }

        // AVKit's controls handle some keys themselves, such as J, K and L. They would swallow the
        // rest, including menu shortcuts without Command, so offer those to the menu.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let menu = NSApplication::sharedApplication(self.mtm()).mainMenu();
            if !menu.is_some_and(|menu| menu.performKeyEquivalent(event)) {
                // SAFETY: the superclass method has the same signature.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }
);

impl VideoView {
    fn new(frame: NSRect, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        // SAFETY: a constant exported by AppKit.
        this.registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
        this
    }
}

fn dropped_files(info: &ProtocolObject<dyn NSDraggingInfo>) -> Retained<NSArray<NSURL>> {
    // SAFETY: the option takes a boolean NSNumber, and asking only for NSURL means the result
    // holds only NSURLs.
    unsafe {
        let files_only: &AnyObject = &NSNumber::new_bool(true);
        let options =
            NSDictionary::from_slices(&[NSPasteboardURLReadingFileURLsOnlyKey], &[files_only]);
        info.draggingPasteboard()
            .readObjectsForClasses_options(&NSArray::from_slice(&[NSURL::class()]), Some(&options))
            .map(|found| Retained::cast_unchecked(found))
            .unwrap_or_default()
    }
}

pub struct Ivars {
    url: Retained<NSURL>,
    item: Retained<AVPlayerItem>,
    player: Retained<AVPlayer>,
    view: Retained<VideoView>,
    window: Retained<NSWindow>,
    /// None until the size is known, and always for audio files.
    video_size: Cell<Option<NSSize>>,
    ready: Cell<bool>,
    looping: Cell<bool>,
    inspector: OnceCell<Retained<NSPanel>>,
    end_observer: OnceCell<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    tracking: OnceCell<Retained<NSTrackingArea>>,
    /// AVKit's controls while `mouse_idle` has them faded out.
    hidden_controls: RefCell<Option<Retained<NSView>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and there is no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MyVidPlayerController"]
    #[ivars = Ivars]
    pub struct PlayerController;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for PlayerController {}

    // SAFETY: the method signatures match the protocol.
    unsafe impl NSWindowDelegate for PlayerController {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            self.shut_down();
        }

        #[unsafe(method(windowWillEnterFullScreen:))]
        fn will_enter_full_screen(&self, _notification: &NSNotification) {
            // Full screen reuses the title bar, so it must not be left transparent.
            self.set_title_bar_visible(true);
        }
    }

    // SAFETY: the method signature matches the protocol.
    unsafe impl NSMenuItemValidation for PlayerController {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            self.validate(item)
        }
    }

    // Observers and mouse tracking.
    impl PlayerController {
        // AVFoundation may call this on any thread, so it only forwards to the main one.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_value(
            &self,
            _key_path: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _context: *mut std::ffi::c_void,
        ) {
            // SAFETY: `mvItemChanged:` takes one optional object.
            unsafe {
                self.performSelectorOnMainThread_withObject_waitUntilDone(
                    sel!(mvItemChanged:),
                    None,
                    false,
                );
            }
        }

        #[unsafe(method(mvItemChanged:))]
        fn on_item_changed(&self, _: Option<&AnyObject>) {
            self.item_changed();
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.mouse_active();
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, _event: &NSEvent) {
            self.mouse_active();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_title_bar_visible(false);
            self.mouse_idle();
        }

        #[unsafe(method(mvMouseIdle:))]
        fn on_mouse_idle(&self, _: Option<&AnyObject>) {
            self.mouse_idle();
        }
    }

    // Menu actions.
    impl PlayerController {
        #[unsafe(method(mvTogglePlay:))]
        fn toggle_play(&self, _sender: Option<&AnyObject>) {
            if self.is_playing() {
                self.pause();
            } else {
                self.play();
            }
        }

        #[unsafe(method(mvSelectSpeed:))]
        fn select_speed(&self, sender: &NSMenuItem) {
            if let Some(speed) = menu_speed(sender) {
                // SAFETY: plain setter; the view passes the speed on to its player.
                unsafe { self.ivars().view.selectSpeed(&speed) };
            }
        }

        #[unsafe(method(mvToggleLoop:))]
        fn toggle_loop(&self, _sender: Option<&AnyObject>) {
            let looping = &self.ivars().looping;
            looping.set(!looping.get());
        }

        #[unsafe(method(mvNextFrame:))]
        fn next_frame(&self, _sender: Option<&AnyObject>) {
            self.step(1);
        }

        #[unsafe(method(mvPreviousFrame:))]
        fn previous_frame(&self, _sender: Option<&AnyObject>) {
            self.step(-1);
        }

        #[unsafe(method(mvSkipForward:))]
        fn skip_forward(&self, _sender: Option<&AnyObject>) {
            self.seek(self.current_seconds() + SKIP_SECONDS);
        }

        #[unsafe(method(mvSkipBack:))]
        fn skip_back(&self, _sender: Option<&AnyObject>) {
            self.seek(self.current_seconds() - SKIP_SECONDS);
        }

        #[unsafe(method(mvGoToBeginning:))]
        fn go_to_beginning(&self, _sender: Option<&AnyObject>) {
            self.seek(0.0);
        }

        #[unsafe(method(mvGoToEnd:))]
        fn go_to_end(&self, _sender: Option<&AnyObject>) {
            self.pause();
            self.seek(f64::INFINITY);
        }

        #[unsafe(method(mvVolumeUp:))]
        fn volume_up(&self, _sender: Option<&AnyObject>) {
            self.change_volume(VOLUME_STEP);
        }

        #[unsafe(method(mvVolumeDown:))]
        fn volume_down(&self, _sender: Option<&AnyObject>) {
            self.change_volume(-VOLUME_STEP);
        }

        #[unsafe(method(mvToggleMute:))]
        fn toggle_mute(&self, _sender: Option<&AnyObject>) {
            let player = &self.ivars().player;
            // SAFETY: plain property access.
            unsafe { player.setMuted(!player.isMuted()) };
        }

        #[unsafe(method(mvToggleFloat:))]
        fn toggle_float(&self, _sender: Option<&AnyObject>) {
            let window = &self.ivars().window;
            window.setLevel(if window.level() == NSFloatingWindowLevel {
                NSNormalWindowLevel
            } else {
                NSFloatingWindowLevel
            });
        }

        #[unsafe(method(mvActualSize:))]
        fn actual_size(&self, _sender: Option<&AnyObject>) {
            if let Some(size) = self.ivars().video_size.get() {
                self.resize(size, true);
            }
        }

        #[unsafe(method(mvFitToScreen:))]
        fn fit_to_screen(&self, _sender: Option<&AnyObject>) {
            if let Some(size) = self.ivars().video_size.get() {
                let screen = self.screen_area().size;
                self.resize(layout::scale_to_fit(size, screen), true);
            }
        }

        #[unsafe(method(mvIncreaseSize:))]
        fn increase_size(&self, _sender: Option<&AnyObject>) {
            self.resize(layout::scaled(self.ivars().window.frame().size, 1.25), true);
        }

        #[unsafe(method(mvDecreaseSize:))]
        fn decrease_size(&self, _sender: Option<&AnyObject>) {
            self.resize(layout::scaled(self.ivars().window.frame().size, 0.8), true);
        }

        #[unsafe(method(mvToggleInspector:))]
        fn toggle_inspector(&self, _sender: Option<&AnyObject>) {
            let ivars = self.ivars();
            let panel = ivars.inspector.get_or_init(|| {
                let panel = inspector::build(&ivars.url, &ivars.item, self.mtm());
                panel.center();
                panel
            });
            if panel.isVisible() {
                panel.orderOut(None);
            } else {
                panel.orderFront(None);
            }
        }
    }
);

impl PlayerController {
    /// Starts loading `url`. The window appears once the movie is ready, at the right size.
    fn new(url: &NSURL, mtm: MainThreadMarker) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(640.0, 360.0));
        // SAFETY: the item is new, so it isn't attached to another player.
        let (item, player) = unsafe {
            let item = AVPlayerItem::playerItemWithURL(url, mtm);
            let player = AVPlayer::playerWithPlayerItem(Some(&item), mtm);
            (item, player)
        };

        let view = VideoView::new(frame, mtm);
        // SAFETY: plain setters.
        unsafe {
            view.setPlayer(Some(&player));
            view.setControlsStyle(AVPlayerViewControlsStyle::Floating);
            view.setAllowsPictureInPicturePlayback(true);
            view.setShowsSharingServiceButton(true);
        }

        let window = make_window(url, frame, mtm);
        window.setContentView(Some(&view));
        window.setInitialFirstResponder(Some(&view));

        let this = Self::alloc(mtm).set_ivars(Ivars {
            url: url.retain(),
            item,
            player,
            view,
            window,
            video_size: Cell::new(None),
            ready: Cell::new(false),
            looping: Cell::new(false),
            inspector: OnceCell::new(),
            end_observer: OnceCell::new(),
            tracking: OnceCell::new(),
            hidden_controls: RefCell::new(None),
        });
        // SAFETY: NSObject's init has this signature.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.start_observing();
        if !url.isFileURL() {
            // The network can be slow, so show something right away.
            this.ivars().window.center();
            this.ivars().window.makeKeyAndOrderFront(None);
        }
        this
    }

    fn start_observing(&self) {
        let ivars = self.ivars();
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(self)));

        for key in [ns_string!("status"), ns_string!("presentationSize")] {
            // SAFETY: `shut_down` removes these before the controller goes away.
            unsafe {
                ivars.item.addObserver_forKeyPath_options_context(
                    self,
                    key,
                    NSKeyValueObservingOptions::Initial,
                    ptr::null_mut(),
                );
            }
        }

        let weak = Weak::from_retained(&self.retain());
        let at_end = RcBlock::new(move |_: NonNull<NSNotification>| {
            if let Some(this) = weak.load()
                && this.ivars().looping.get()
            {
                this.play();
            }
        });
        // SAFETY: the main queue means the block runs on the main thread, where the controller
        // has to be used.
        let observer = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(AVPlayerItemDidPlayToEndTimeNotification),
                Some(&ivars.item),
                Some(&NSOperationQueue::mainQueue()),
                &at_end,
            )
        };
        let _ = ivars.end_observer.set(observer);

        // SAFETY: tracking areas don't retain their owner, so `shut_down` removes this one.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::MouseMoved
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(self),
                None,
            )
        };
        if let Some(frame) = self.frame_view() {
            frame.addTrackingArea(&tracking);
            let _ = ivars.tracking.set(tracking);
        }
    }

    fn shut_down(&self) {
        let ivars = self.ivars();
        self.cancel_idle_timer();
        // SAFETY: undoes exactly what `start_observing` registered; windowWillClose: comes once.
        unsafe {
            ivars.player.pause();
            ivars.view.setPlayer(None);
            for key in [ns_string!("status"), ns_string!("presentationSize")] {
                ivars.item.removeObserver_forKeyPath(self, key);
            }
            if let Some(observer) = ivars.end_observer.get() {
                NSNotificationCenter::defaultCenter().removeObserver(observer.as_ref());
            }
        }
        if let (Some(frame), Some(tracking)) = (self.frame_view(), ivars.tracking.get()) {
            frame.removeTrackingArea(tracking);
        }
        if let Some(panel) = ivars.inspector.get() {
            panel.close();
        }

        let this = OPEN.with_borrow_mut(|open| {
            let index = open.iter().position(|c| ptr::eq(&**c, self))?;
            Some(open.remove(index))
        });
        if let Some(this) = this {
            // AppKit is still using the window and its delegate, so free them after this event.
            let _ = Retained::autorelease_ptr(this);
        }
    }

    // MARK: Loading

    fn item_changed(&self) {
        let ivars = self.ivars();
        // SAFETY: plain getters.
        let (status, closed) = unsafe { (ivars.item.status(), ivars.view.player().is_none()) };
        if closed {
            // This call was already on its way when the window closed.
            return;
        }
        if status == AVPlayerItemStatus::Failed {
            self.report_failure();
        } else if status == AVPlayerItemStatus::ReadyToPlay {
            self.update_layout();
            if !ivars.ready.replace(true) {
                self.became_ready();
            }
        }
    }

    fn became_ready(&self) {
        let ivars = self.ivars();
        if ivars.url.isFileURL() {
            NSDocumentController::sharedDocumentController(self.mtm())
                .noteNewRecentDocumentURL(&ivars.url);
        }
        ivars.window.makeKeyAndOrderFront(None);
        self.mouse_active();
        if app::autoplay() {
            self.play();
        }
    }

    fn report_failure(&self) {
        let ivars = self.ivars();
        let alert = NSAlert::new(self.mtm());
        let title = format!("“{}” can’t be opened.", ivars.window.title());
        alert.setMessageText(&NSString::from_str(&title));
        // SAFETY: plain getter.
        if let Some(error) = unsafe { ivars.item.error() } {
            let mut reason = error.localizedDescription().to_string();
            if let Some(more) = error.localizedFailureReason() {
                reason = format!("{reason}\n\n{more}");
            }
            alert.setInformativeText(&NSString::from_str(&reason));
        }
        // Closing first runs `shut_down`, so later notifications can't show a second alert.
        ivars.window.close();
        alert.runModal();
    }

    // MARK: Window

    /// Matches the window to the movie: its shape for video, a slim bar for audio.
    fn update_layout(&self) {
        let ivars = self.ivars();
        // SAFETY: plain getter.
        let size = unsafe { ivars.item.presentationSize() };
        if size.width <= 0.0 || size.height <= 0.0 {
            // A stream may only find out its size later, and then takes the path below.
            if ivars.video_size.get().is_none() && !ivars.ready.get() {
                self.set_audio_style(true);
                ivars.window.setContentSize(AUDIO_SIZE);
                ivars.window.center();
            }
            return;
        }

        let previous = ivars.video_size.replace(Some(size));
        if previous == Some(size) {
            return;
        }
        ivars.window.setContentAspectRatio(size);
        ivars
            .window
            .setContentMinSize(layout::scaled(size, MIN_WIDTH / size.width));
        if previous.is_none() {
            self.set_audio_style(false);
            self.resize_around(middle(self.screen_area()), size, false);
            self.avoid_other_windows();
        }
    }

    /// Video runs under the title bar and has floating controls. Audio has only the controls, so
    /// they go below the title bar.
    fn set_audio_style(&self, audio: bool) {
        let ivars = self.ivars();
        let mask = ivars.window.styleMask();
        let (mask, controls) = if audio {
            (
                mask - NSWindowStyleMask::FullSizeContentView,
                AVPlayerViewControlsStyle::Inline,
            )
        } else {
            (
                mask | NSWindowStyleMask::FullSizeContentView,
                AVPlayerViewControlsStyle::Floating,
            )
        };
        ivars.window.setStyleMask(mask);
        // SAFETY: plain setter.
        unsafe { ivars.view.setControlsStyle(controls) };
    }

    fn resize(&self, size: NSSize, animate: bool) {
        self.resize_around(middle(self.ivars().window.frame()), size, animate);
    }

    /// Centers the window on a point, keeping it on screen and no smaller than the minimum.
    fn resize_around(&self, center: NSPoint, size: NSSize, animate: bool) {
        let screen = self.screen_area();
        let size = if size.width < MIN_WIDTH {
            layout::scaled(size, MIN_WIDTH / size.width)
        } else {
            size
        };
        let size = layout::shrink_to_fit(size, screen.size);
        let frame = layout::centered_rect(center, size, screen);
        self.ivars()
            .window
            .setFrame_display_animate(frame, true, animate);
    }

    /// Shifts a new window down and right until it no longer exactly covers another one.
    fn avoid_other_windows(&self) {
        let window = &self.ivars().window;
        let taken: Vec<NSPoint> = OPEN.with_borrow(|open| {
            open.iter()
                .filter(|c| !ptr::eq(&***c, self))
                .map(|c| c.ivars().window.frame().origin)
                .collect()
        });
        let mut origin = window.frame().origin;
        while taken.contains(&origin) {
            origin = NSPoint::new(origin.x + 24.0, origin.y - 24.0);
        }
        window.setFrameOrigin(origin);
    }

    /// The part of the screen not covered by the menu bar and Dock.
    fn screen_area(&self) -> NSRect {
        let window = &self.ivars().window;
        window
            .screen()
            .or_else(|| NSScreen::mainScreen(self.mtm()))
            .map_or(window.frame(), |screen| screen.visibleFrame())
    }

    fn is_full_screen(&self) -> bool {
        self.ivars()
            .window
            .styleMask()
            .contains(NSWindowStyleMask::FullScreen)
    }

    fn mouse_active(&self) {
        self.set_title_bar_visible(true);
        self.show_controls();
        self.restart_idle_timer();
    }

    fn mouse_idle(&self) {
        if !self.is_playing() || self.mouse_is_busy() {
            // Look again later: playback can start without the mouse moving.
            self.restart_idle_timer();
            return;
        }
        self.set_title_bar_visible(false);
        self.hide_controls();
        let window = &self.ivars().window;
        let size = window.frame().size;
        if window.isKeyWindow() && self.mouse_is_in(NSRect::new(NSPoint::ZERO, size)) {
            NSCursor::setHiddenUntilMouseMoves(true);
        }
    }

    /// Whether the mouse is on the title bar, dragging something, or in a popover.
    fn mouse_is_busy(&self) -> bool {
        let window = &self.ivars().window;
        let on_title_bar = !self.is_full_screen()
            && self
                .title_bar()
                .is_some_and(|bar| self.mouse_is_in(bar.frame()));
        // In full screen the title bar is a child window too, but as wide as its parent.
        let has_popover = window.childWindows().is_some_and(|children| {
            children.iter().any(|child| {
                child.isVisible() && child.frame().size.width < window.frame().size.width
            })
        });
        on_title_bar || has_popover || NSEvent::pressedMouseButtons() != 0
    }

    /// Whether the mouse is in `area`, given in the window's coordinates.
    fn mouse_is_in(&self, area: NSRect) -> bool {
        let mouse = self.ivars().window.mouseLocationOutsideOfEventStream();
        let (x, y) = (mouse.x - area.origin.x, mouse.y - area.origin.y);
        (0.0..=area.size.width).contains(&x) && (0.0..=area.size.height).contains(&y)
    }

    fn restart_idle_timer(&self) {
        self.cancel_idle_timer();
        // SAFETY: `mvMouseIdle:` takes one optional object, and `shut_down` cancels the call.
        unsafe {
            self.performSelector_withObject_afterDelay(sel!(mvMouseIdle:), None, IDLE_DELAY);
        }
    }

    fn cancel_idle_timer(&self) {
        // SAFETY: only cancels calls that `restart_idle_timer` scheduled on this object.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(
                self,
                sel!(mvMouseIdle:),
                None,
            );
        }
    }

    /// Fades the title bar, which lies over the picture. Audio windows always show theirs.
    fn set_title_bar_visible(&self, visible: bool) {
        let ivars = self.ivars();
        if !visible && (self.is_full_screen() || ivars.video_size.get().is_none()) {
            return;
        }
        if let Some(bar) = self.title_bar() {
            bar.animator()
                .setAlphaValue(if visible { 1.0 } else { 0.0 });
        }
    }

    /// The whole title bar: the buttons sit in a view inside it, and it draws the background.
    fn title_bar(&self) -> Option<Retained<NSView>> {
        let button = self
            .ivars()
            .window
            .standardWindowButton(NSWindowButton::CloseButton)?;
        // SAFETY: plain getters.
        unsafe { button.superview()?.superview() }
    }

    /// The view around both the title bar and the video.
    fn frame_view(&self) -> Option<Retained<NSView>> {
        // SAFETY: plain getter.
        unsafe { self.ivars().view.superview() }
    }

    /// Fades out AVKit's floating controls. AVKit does this too, but never while the mouse rests
    /// on them, so they would stay up for the whole movie after a click on one.
    fn hide_controls(&self) {
        let ivars = self.ivars();
        if ivars.video_size.get().is_none() {
            return;
        }
        let Some(controls) = self.floating_controls() else {
            return;
        };
        controls.animator().setAlphaValue(0.0);
        ivars.hidden_controls.replace(Some(controls));
    }

    fn show_controls(&self) {
        if let Some(controls) = self.ivars().hidden_controls.take() {
            controls.animator().setAlphaValue(1.0);
        }
    }

    /// The layer of the player view that holds AVKit's controls. There is no public way to get
    /// it, so this goes by its class name. If macOS ever renames it, AVKit's own hiding remains.
    fn floating_controls(&self) -> Option<Retained<NSView>> {
        let content = self.ivars().view.subviews().firstObject()?;
        content
            .subviews()
            .iter()
            .find(|layer| layer.class().name() == c"AVEventPassthroughView")
    }

    // MARK: Playback

    fn is_playing(&self) -> bool {
        // SAFETY: plain getter.
        unsafe { self.ivars().player.rate() != 0.0 }
    }

    /// Plays at the chosen speed, from the start if the movie has ended.
    fn play(&self) {
        // SAFETY: plain getter.
        let end = unsafe { self.ivars().item.duration().seconds() };
        if self.current_seconds() >= end {
            self.seek(0.0);
        }
        // SAFETY: no preconditions.
        unsafe { self.ivars().player.play() };
    }

    fn pause(&self) {
        // SAFETY: no preconditions.
        unsafe { self.ivars().player.pause() };
    }

    fn step(&self, frames: isize) {
        self.pause();
        // SAFETY: no preconditions.
        unsafe { self.ivars().item.stepByCount(frames) };
    }

    fn current_seconds(&self) -> f64 {
        // SAFETY: plain getter.
        unsafe { self.ivars().player.currentTime().seconds() }
    }

    /// Seeks to the exact time, limited to the movie's length. Live streams have no length.
    fn seek(&self, seconds: f64) {
        let ivars = self.ivars();
        // SAFETY: plain getters and a seek with a valid time.
        unsafe {
            let end = ivars.item.duration().seconds();
            let seconds = if end.is_finite() {
                seconds.min(end)
            } else {
                seconds
            };
            if seconds.is_finite() {
                let time = CMTime::with_seconds(seconds.max(0.0), 60_000);
                ivars.player.seekToTime_toleranceBefore_toleranceAfter(
                    time,
                    kCMTimeZero,
                    kCMTimeZero,
                );
            }
        }
    }

    fn change_volume(&self, by: f32) {
        let player = &self.ivars().player;
        // SAFETY: plain property access.
        unsafe {
            player.setMuted(false);
            player.setVolume((player.volume() + by).clamp(0.0, 1.0));
        }
    }

    // MARK: Menus

    /// Updates the item's title and checkmark, and says whether it can be chosen now.
    fn validate(&self, item: &NSMenuItem) -> bool {
        let ivars = self.ivars();
        let Some(action) = item.action() else {
            return false;
        };
        let check = |on: bool| {
            item.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        };

        if action == sel!(mvTogglePlay:) {
            item.setTitle(if self.is_playing() {
                ns_string!("Pause")
            } else {
                ns_string!("Play")
            });
        } else if action == sel!(mvToggleLoop:) {
            check(ivars.looping.get());
        } else if action == sel!(mvToggleMute:) {
            // SAFETY: plain getter.
            check(unsafe { ivars.player.isMuted() });
        } else if action == sel!(mvToggleFloat:) {
            check(ivars.window.level() == NSFloatingWindowLevel);
        } else if action == sel!(mvSelectSpeed:) {
            // SAFETY: plain getters.
            unsafe {
                let current = ivars.view.selectedSpeed().map(|speed| speed.rate());
                check(menu_speed(item).map(|speed| speed.rate()) == current);
            }
        } else if action == sel!(mvToggleInspector:) {
            let visible = ivars.inspector.get().is_some_and(|p| p.isVisible());
            item.setTitle(if visible {
                ns_string!("Hide Movie Inspector")
            } else {
                ns_string!("Show Movie Inspector")
            });
        } else if [
            sel!(mvActualSize:),
            sel!(mvFitToScreen:),
            sel!(mvIncreaseSize:),
            sel!(mvDecreaseSize:),
        ]
        .contains(&action)
        {
            return ivars.video_size.get().is_some() && !self.is_full_screen();
        }
        ivars.ready.get()
    }
}

fn middle(rect: NSRect) -> NSPoint {
    NSPoint::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

fn menu_speed(item: &NSMenuItem) -> Option<Retained<AVPlaybackSpeed>> {
    item.representedObject()?.downcast().ok()
}

fn make_window(url: &NSURL, frame: NSRect, mtm: MainThreadMarker) -> Retained<NSWindow> {
    // SAFETY: `setReleasedWhenClosed(false)` below leaves ownership to the `Retained`.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable
                | NSWindowStyleMask::FullSizeContentView,
            NSBackingStoreType::Buffered,
            true,
        )
    };
    // SAFETY: see above.
    unsafe { window.setReleasedWhenClosed(false) };
    if url.isFileURL() {
        // Also puts the file's icon and its folder menu in the title bar.
        window.setRepresentedURL(Some(url));
    }
    let title = url
        .lastPathComponent()
        .filter(|name| name.length() > 0)
        .or_else(|| url.absoluteString())
        .unwrap_or_default();
    window.setTitle(&title);
    window.setBackgroundColor(Some(&NSColor::blackColor()));
    window.setMovableByWindowBackground(true);
    // SAFETY: a constant exported by AppKit.
    let dark = unsafe { NSAppearanceNameDarkAqua };
    window.setAppearance(NSAppearance::appearanceNamed(dark).as_deref());
    window
}
