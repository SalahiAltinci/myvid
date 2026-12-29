//! The Movie Inspector panel (Command-I).

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSFont, NSGridCellPlacement, NSGridView, NSLayoutConstraint,
    NSPanel, NSTextField, NSView, NSWindowStyleMask,
};
use objc2_av_foundation::{AVAssetTrack, AVPlayerItem};
use objc2_core_media::CMFormatDescription;
use objc2_foundation::{
    NSArray, NSByteCountFormatter, NSByteCountFormatterCountStyle, NSPoint, NSRect, NSSize,
    NSString, NSURL,
};

use crate::format;

pub fn build(url: &NSURL, item: &AVPlayerItem, mtm: MainThreadMarker) -> Retained<NSPanel> {
    let rows: Vec<_> = describe(url, item)
        .iter()
        .map(|(label, value)| row(label, value, mtm))
        .collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&rows), mtm);
    grid.setRowSpacing(6.0);
    grid.setColumnSpacing(10.0);
    grid.columnAtIndex(0)
        .setXPlacement(NSGridCellPlacement::Trailing);
    grid.setTranslatesAutoresizingMaskIntoConstraints(false);

    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        NSRect::new(NSPoint::ZERO, NSSize::new(360.0, 200.0)),
        NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::UtilityWindow
            | NSWindowStyleMask::HUDWindow,
        NSBackingStoreType::Buffered,
        true,
    );
    // SAFETY: the panel is owned by a `Retained`, so closing it must not also release it.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setTitle(&NSString::from_str("Movie Inspector"));

    let content = panel.contentView().expect("a new panel has a content view");
    content.addSubview(&grid);
    let margin = 16.0;
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        grid.topAnchor()
            .constraintEqualToAnchor_constant(&content.topAnchor(), margin),
        grid.leadingAnchor()
            .constraintEqualToAnchor_constant(&content.leadingAnchor(), margin),
        content
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&grid.trailingAnchor(), margin),
        content
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&grid.bottomAnchor(), margin),
    ]));
    panel.setContentSize(content.fittingSize());
    panel
}

fn row(label: &str, value: &str, mtm: MainThreadMarker) -> Retained<NSArray<NSView>> {
    let name = NSTextField::labelWithString(&NSString::from_str(label), mtm);
    name.setTextColor(Some(&NSColor::secondaryLabelColor()));
    let text = NSTextField::wrappingLabelWithString(&NSString::from_str(value), mtm);
    text.setPreferredMaxLayoutWidth(300.0);
    for field in [&name, &text] {
        field.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
    }
    NSArray::from_retained_slice(&[
        Retained::into_super(Retained::into_super(name)),
        Retained::into_super(Retained::into_super(text)),
    ])
}

fn describe(url: &NSURL, item: &AVPlayerItem) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    match url.to_file_path() {
        Some(path) => {
            let part = |p: Option<&std::ffi::OsStr>| {
                p.map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            rows.push(("Name", part(path.file_name())));
            rows.push(("Folder", part(path.parent().map(|p| p.as_os_str()))));
            if let Ok(meta) = std::fs::metadata(&path) {
                let size = NSByteCountFormatter::stringFromByteCount_countStyle(
                    meta.len() as i64,
                    NSByteCountFormatterCountStyle::File,
                );
                rows.push(("Size", size.to_string()));
            }
        }
        None => rows.push((
            "Location",
            url.absoluteString()
                .map(|s| s.to_string())
                .unwrap_or_default(),
        )),
    }

    // SAFETY: plain getters on a live player item.
    let (length, tracks) = unsafe { (item.duration().seconds(), item.tracks()) };
    rows.push(("Duration", format::duration(length)));
    for track in &tracks {
        // SAFETY: as above.
        if let Some(track) = unsafe { track.assetTrack() }
            && let Some(row) = describe_track(&track)
        {
            rows.push(row);
        }
    }
    rows
}

/// None for the timecode, metadata and other tracks nobody watches or listens to.
fn describe_track(track: &AVAssetTrack) -> Option<(&'static str, String)> {
    // SAFETY: plain getters on a live track.
    let (kind, formats, bits, fps, language) = unsafe {
        (
            track.mediaType().to_string(),
            track.formatDescriptions(),
            track.estimatedDataRate(),
            track.nominalFrameRate(),
            track.extendedLanguageTag(),
        )
    };
    let label = match kind.as_str() {
        "vide" => "Video",
        "soun" => "Audio",
        "sbtl" | "text" | "clcp" => "Subtitles",
        _ => return None,
    };

    let mut parts = Vec::new();
    if let Some(first) = formats.firstObject() {
        let object: *const AnyObject = &*first;
        // SAFETY: AVAssetTrack documents these elements as CMFormatDescriptions, and `first`
        // keeps this one alive for the call.
        let code = unsafe { (*object.cast::<CMFormatDescription>()).media_sub_type() };
        parts.push(format::codec(code));
    }
    if label == "Video" {
        // SAFETY: plain getter.
        let size = unsafe { track.naturalSize() };
        parts.push(format!("{} × {}", size.width, size.height));
        if fps > 0.0 {
            parts.push(format::frame_rate(fps));
        }
    }
    if bits > 0.0 && label != "Subtitles" {
        parts.push(format::bit_rate(bits));
    }
    if let Some(language) = language {
        parts.push(language.to_string());
    }
    Some((label, parts.join(", ")))
}
