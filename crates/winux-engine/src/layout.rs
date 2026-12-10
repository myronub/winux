//! Where should each window go? Pure maths, no Windows code, fully testable.

/// A rectangle in screen pixels. (x, y) is the top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
}

/// "Dwindle" layout (the Hyprland default): the first window gets half the screen, the next gets
/// half of what is left, and so on, each time cutting the longer side of the remaining space.
///
/// `gap` is the empty space (pixels) around the screen edge AND between windows.
/// Returns one rectangle per window, in the same order as the windows.
pub fn dwindle(work: Rect, count: usize, gap: i32) -> Vec<Rect> {
    let gap = gap.max(0);
    let mut out = Vec::with_capacity(count);
    // Start with the work area shrunk by the outer gap.
    let mut rest = Rect::new(work.x + gap, work.y + gap, (work.w - 2 * gap).max(1), (work.h - 2 * gap).max(1));

    for i in 0..count {
        let windows_left = count - i;
        if windows_left == 1 {
            out.push(rest); // last window takes everything that remains
            break;
        }
        if rest.w >= rest.h {
            // Wide space: cut left | right. This window takes the left part.
            let w = ((rest.w - gap) / 2).max(1);
            out.push(Rect::new(rest.x, rest.y, w, rest.h));
            let used = w + gap;
            rest = Rect::new(rest.x + used, rest.y, (rest.w - used).max(1), rest.h);
        } else {
            // Tall space: cut top / bottom. This window takes the top part.
            let h = ((rest.h - gap) / 2).max(1);
            out.push(Rect::new(rest.x, rest.y, rest.w, h));
            let used = h + gap;
            rest = Rect::new(rest.x, rest.y + used, rest.w, (rest.h - used).max(1));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };

    #[test]
    fn zero_windows_gives_nothing() {
        assert!(dwindle(WORK, 0, 8).is_empty());
    }

    #[test]
    fn one_window_fills_the_screen_minus_the_gap() {
        assert_eq!(dwindle(WORK, 1, 8), vec![Rect::new(8, 8, 1904, 1024)]);
    }

    #[test]
    fn one_window_no_gap_is_the_whole_screen() {
        assert_eq!(dwindle(WORK, 1, 0), vec![WORK]);
    }

    #[test]
    fn two_windows_split_left_right_with_exactly_one_gap_between() {
        let r = dwindle(WORK, 2, 8);
        assert_eq!(r[0].x, 8);
        assert_eq!(r[1].x - r[0].right(), 8, "gap between windows");
        assert_eq!(r[1].right(), 1920 - 8, "right edge keeps the outer gap");
        assert_eq!(r[0].h, 1024);
        assert_eq!(r[1].h, 1024);
    }

    #[test]
    fn three_windows_second_is_top_right_third_is_bottom_right() {
        let r = dwindle(WORK, 3, 8);
        assert_eq!(r[1].x, r[2].x);
        assert_eq!(r[2].y - r[1].bottom(), 8);
        assert_eq!(r[2].bottom(), 1040 - 8);
    }

    #[test]
    fn no_overlaps_and_everything_inside_the_screen_for_1_to_12_windows() {
        for gap in [0, 4, 8, 20] {
            for n in 1..=12 {
                let r = dwindle(WORK, n, gap);
                assert_eq!(r.len(), n);
                for (i, a) in r.iter().enumerate() {
                    assert!(a.w > 0 && a.h > 0, "n={n} gap={gap} window {i} has no size");
                    assert!(a.x >= WORK.x + gap && a.y >= WORK.y + gap, "n={n} gap={gap} outside top-left");
                    assert!(a.right() <= WORK.right() - gap && a.bottom() <= WORK.bottom() - gap, "n={n} gap={gap} outside bottom-right");
                    for b in &r[i + 1..] {
                        assert!(!a.overlaps(b), "n={n} gap={gap}: {a:?} overlaps {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn works_on_a_screen_that_does_not_start_at_zero() {
        // second monitor to the left of the main one has negative coordinates
        let work = Rect::new(-1920, 100, 1920, 1000);
        let r = dwindle(work, 2, 10);
        assert!(r[0].x >= -1920 + 10);
        assert!(r[1].right() <= -10);
    }

    #[test]
    fn huge_gap_on_tiny_screen_does_not_panic_or_go_negative() {
        for n in 1..=5 {
            for a in dwindle(Rect::new(0, 0, 50, 50), n, 100) {
                assert!(a.w >= 1 && a.h >= 1);
            }
        }
    }
}
