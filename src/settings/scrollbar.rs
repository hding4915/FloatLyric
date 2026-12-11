//! The vertical scrollbar's thumb geometry, in DIPs.

use super::{SCROLL_BOTTOM, SCROLL_MIN_THUMB, SCROLL_TOP};

/// `(max_scroll, thumb_h, travel)` for the vertical scrollbar, or `None` when content fits.
fn scrollbar_geometry(content_h: f32, viewport_h: f32) -> Option<(f32, f32, f32)> {
    let max_scroll = content_h - viewport_h;
    if max_scroll <= 1.0 {
        return None;
    }
    let track = SCROLL_BOTTOM - SCROLL_TOP;
    let thumb_h = (track * (viewport_h / content_h)).clamp(SCROLL_MIN_THUMB, track);
    let travel = (track - thumb_h).max(0.0);
    Some((max_scroll, thumb_h, travel))
}

/// Vertical scrollbar thumb `(top, bottom)` in DIPs, or `None` when the content fits in the viewport.
pub(super) fn scrollbar_metrics(
    content_h: f32,
    viewport_h: f32,
    scroll: f32,
) -> Option<(f32, f32)> {
    let (max_scroll, thumb_h, travel) = scrollbar_geometry(content_h, viewport_h)?;
    let frac = (scroll / max_scroll).clamp(0.0, 1.0);
    let top = SCROLL_TOP + frac * travel;
    Some((top, top + thumb_h))
}

/// Converts a dragged scrollbar thumb `top` (in DIPs) back into a clamped scroll offset.
pub(super) fn scroll_from_thumb_top(content_h: f32, viewport_h: f32, thumb_top: f32) -> f32 {
    let Some((max_scroll, _, travel)) = scrollbar_geometry(content_h, viewport_h) else {
        return 0.0;
    };
    if travel <= 0.0 {
        return 0.0;
    }
    let frac = ((thumb_top - SCROLL_TOP) / travel).clamp(0.0, 1.0);
    frac * max_scroll
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::H;

    #[test]
    fn scrollbar_hidden_when_content_fits() {
        assert_eq!(scrollbar_metrics(400.0, H, 0.0), None);
        assert_eq!(scrollbar_metrics(H, H, 0.0), None);
    }

    #[test]
    fn scrollbar_thumb_tracks_scroll_and_round_trips() {
        let content_h = 1120.0;
        let (top0, bot0) = scrollbar_metrics(content_h, H, 0.0).unwrap();
        assert_eq!(top0, SCROLL_TOP);
        assert!(bot0 > top0 + SCROLL_MIN_THUMB);

        let max_scroll = content_h - H;
        let (top_end, bot_end) = scrollbar_metrics(content_h, H, max_scroll).unwrap();
        assert!((bot_end - SCROLL_BOTTOM).abs() < 0.01);
        assert!(top_end > top0);

        let mid = max_scroll * 0.4;
        let (top_mid, _) = scrollbar_metrics(content_h, H, mid).unwrap();
        assert!((scroll_from_thumb_top(content_h, H, top_mid) - mid).abs() < 0.01);
        assert_eq!(scroll_from_thumb_top(content_h, H, -100.0), 0.0);
        assert!((scroll_from_thumb_top(content_h, H, 9999.0) - max_scroll).abs() < 0.01);
    }
}
