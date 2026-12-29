//! Window sizing arithmetic, kept free of AppKit so it can be tested.

use objc2_foundation::{NSPoint, NSRect, NSSize};

/// Scales `video` to the largest size that fits in `bounds`, enlarging it if needed.
pub fn scale_to_fit(video: NSSize, bounds: NSSize) -> NSSize {
    let scale = (bounds.width / video.width).min(bounds.height / video.height);
    scaled(video, scale)
}

/// Like [`scale_to_fit`], but never larger than `video` itself.
pub fn shrink_to_fit(video: NSSize, bounds: NSSize) -> NSSize {
    if video.width <= bounds.width && video.height <= bounds.height {
        video
    } else {
        scale_to_fit(video, bounds)
    }
}

pub fn scaled(size: NSSize, scale: f64) -> NSSize {
    NSSize::new((size.width * scale).round(), (size.height * scale).round())
}

/// A rect of `size` centered on `center`, moved as little as needed to stay inside `bounds`.
pub fn centered_rect(center: NSPoint, size: NSSize, bounds: NSRect) -> NSRect {
    let clamp = |wanted: f64, low: f64, room: f64| wanted.min(low + room).max(low);
    let x = clamp(
        center.x - size.width / 2.0,
        bounds.origin.x,
        bounds.size.width - size.width,
    );
    let y = clamp(
        center.y - size.height / 2.0,
        bounds.origin.y,
        bounds.size.height - size.height,
    );
    NSRect::new(NSPoint::new(x.round(), y.round()), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: NSSize = NSSize::new(1500.0, 900.0);

    #[test]
    fn small_video_keeps_its_size() {
        let video = NSSize::new(640.0, 360.0);
        assert_eq!(shrink_to_fit(video, SCREEN), video);
    }

    #[test]
    fn large_video_shrinks_and_keeps_its_shape() {
        let size = shrink_to_fit(NSSize::new(3840.0, 2160.0), SCREEN);
        assert_eq!(size, NSSize::new(1500.0, 844.0));
    }

    #[test]
    fn portrait_video_is_limited_by_height() {
        let size = shrink_to_fit(NSSize::new(1080.0, 1920.0), SCREEN);
        assert_eq!(size, NSSize::new(506.0, 900.0));
    }

    #[test]
    fn fit_to_screen_enlarges() {
        let size = scale_to_fit(NSSize::new(320.0, 180.0), SCREEN);
        assert_eq!(size, NSSize::new(1500.0, 844.0));
    }

    #[test]
    fn rect_is_pushed_back_on_screen() {
        let bounds = NSRect::new(NSPoint::new(0.0, 50.0), SCREEN);
        let rect = centered_rect(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 300.0), bounds);
        assert_eq!(rect.origin, NSPoint::new(0.0, 50.0));
        let rect = centered_rect(
            NSPoint::new(1500.0, 950.0),
            NSSize::new(400.0, 300.0),
            bounds,
        );
        assert_eq!(rect.origin, NSPoint::new(1100.0, 650.0));
    }
}
