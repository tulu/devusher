//! Pure geometry: where the sidebar, the toolbar and the active tab go, and
//! the conversion of those rectangles to Cocoa coordinates. No GUI calls, so
//! everything here is compiled and tested on every platform.

use wry::dpi::{LogicalPosition, LogicalSize};
use wry::Rect;

pub const SIDEBAR_WIDTH: u32 = 240;
pub const TOOLBAR_HEIGHT: u32 = 40;

/// A rectangle in logical pixels, top-left based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Bounds {
    pub fn to_rect(self) -> Rect {
        Rect {
            position: LogicalPosition::new(self.x, self.y).into(),
            size: LogicalSize::new(self.width, self.height).into(),
        }
    }
}

/// Where each webview goes, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub sidebar: Bounds,
    pub toolbar: Bounds,
    pub content: Bounds,
}

/// Layout for a window of the given logical size: the sidebar is a
/// fixed-width column on the left; to its right, a fixed-height toolbar sits
/// on top and the content (the active tab) fills the rest.
pub fn layout(width: u32, height: u32) -> Layout {
    let sidebar_width = SIDEBAR_WIDTH.min(width);
    let right_width = width - sidebar_width;
    let toolbar_height = TOOLBAR_HEIGHT.min(height);
    Layout {
        sidebar: Bounds {
            x: 0,
            y: 0,
            width: sidebar_width,
            height,
        },
        toolbar: Bounds {
            x: sidebar_width,
            y: 0,
            width: right_width,
            height: toolbar_height,
        },
        content: Bounds {
            x: sidebar_width,
            y: toolbar_height,
            width: right_width,
            height: height - toolbar_height,
        },
    }
}

/// An `NSRect` in the parent view's coordinate space, in points.
// Only the macOS platform code uses `Frame` and `cocoa_frame` outside tests;
// they stay here so the math is tested on every platform.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Converts top-left based `bounds` into a frame inside a parent view that is
/// `parent_height` points tall. Cocoa views put the origin at the bottom-left
/// unless they are flipped; tao's content view (`TaoView`) is not flipped.
#[allow(dead_code)]
pub fn cocoa_frame(bounds: Bounds, parent_height: f64, parent_flipped: bool) -> Frame {
    let height = f64::from(bounds.height);
    let y = if parent_flipped {
        f64::from(bounds.y)
    } else {
        parent_height - f64::from(bounds.y) - height
    };
    Frame {
        x: f64::from(bounds.x),
        y,
        width: f64::from(bounds.width),
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_toolbar_and_content_are_laid_out_as_designed() {
        let l = layout(1400, 900);
        assert_eq!(
            l.sidebar,
            Bounds {
                x: 0,
                y: 0,
                width: 240,
                height: 900
            }
        );
        assert_eq!(
            l.toolbar,
            Bounds {
                x: 240,
                y: 0,
                width: 1160,
                height: 40
            }
        );
        assert_eq!(
            l.content,
            Bounds {
                x: 240,
                y: 40,
                width: 1160,
                height: 860
            }
        );
    }

    #[test]
    fn the_three_areas_always_tile_the_window() {
        for width in [0, 1, 239, 240, 241, 800, 2560] {
            for height in [0, 1, 39, 40, 41, 700] {
                let l = layout(width, height);
                assert_eq!(l.sidebar.x, 0);
                assert_eq!(l.sidebar.height, height);
                assert_eq!(l.toolbar.x, l.sidebar.width);
                assert_eq!(l.content.x, l.sidebar.width);
                assert_eq!(l.sidebar.width + l.toolbar.width, width);
                assert_eq!(l.toolbar.width, l.content.width);
                assert_eq!(l.toolbar.y, 0);
                assert_eq!(l.content.y, l.toolbar.height);
                assert_eq!(l.toolbar.height + l.content.height, height);
            }
        }
    }

    #[test]
    fn sidebar_never_exceeds_a_narrow_window() {
        let l = layout(100, 500);
        assert_eq!(l.sidebar.width, 100);
        assert_eq!(l.content.width, 0);
        assert_eq!(l.toolbar.width, 0);
    }

    #[test]
    fn toolbar_never_exceeds_a_short_window() {
        let l = layout(800, 10);
        assert_eq!(l.toolbar.height, 10);
        assert_eq!(l.content.height, 0);
    }

    fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn cocoa_frames_flip_y_against_an_unflipped_parent() {
        let l = layout(1400, 900);
        assert_eq!(
            cocoa_frame(l.sidebar, 900.0, false),
            frame(0.0, 0.0, 240.0, 900.0)
        );
        assert_eq!(
            cocoa_frame(l.toolbar, 900.0, false),
            frame(240.0, 860.0, 1160.0, 40.0)
        );
        assert_eq!(
            cocoa_frame(l.content, 900.0, false),
            frame(240.0, 0.0, 1160.0, 860.0)
        );
    }

    #[test]
    fn cocoa_frames_handle_odd_sizes() {
        let l = layout(1401, 901);
        assert_eq!(
            cocoa_frame(l.toolbar, 901.0, false),
            frame(240.0, 861.0, 1161.0, 40.0)
        );
        assert_eq!(
            cocoa_frame(l.content, 901.0, false),
            frame(240.0, 0.0, 1161.0, 861.0)
        );
        // A parent half a point taller than the rounded layout keeps the
        // toolbar glued to the top edge.
        assert_eq!(
            cocoa_frame(l.toolbar, 901.5, false),
            frame(240.0, 861.5, 1161.0, 40.0)
        );
    }

    #[test]
    fn cocoa_frames_keep_y_in_a_flipped_parent() {
        let l = layout(1001, 777);
        assert_eq!(
            cocoa_frame(l.toolbar, 777.0, true),
            frame(240.0, 0.0, 761.0, 40.0)
        );
        assert_eq!(
            cocoa_frame(l.content, 777.0, true),
            frame(240.0, 40.0, 761.0, 737.0)
        );
    }

    #[test]
    fn cocoa_frames_tile_the_parent_for_any_size() {
        for width in [0, 1, 239, 240, 241, 999, 2561] {
            for height in [0, 1, 39, 40, 41, 701] {
                let l = layout(width, height);
                let parent = f64::from(height);
                let sidebar = cocoa_frame(l.sidebar, parent, false);
                let toolbar = cocoa_frame(l.toolbar, parent, false);
                let content = cocoa_frame(l.content, parent, false);
                assert_eq!(sidebar.y, 0.0);
                assert_eq!(sidebar.height, parent);
                assert_eq!(content.y, 0.0);
                assert_eq!(toolbar.y, content.height);
                assert_eq!(toolbar.y + toolbar.height, parent);
                assert_eq!(toolbar.x, sidebar.width);
                assert_eq!(content.x, sidebar.width);
                assert_eq!(sidebar.width + content.width, f64::from(width));
            }
        }
    }
}
