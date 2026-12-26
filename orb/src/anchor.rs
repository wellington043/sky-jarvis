//! Only measure the compositor's window region. No screen capture, focus or clicks.
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Gdi::*,
    },
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
impl Point {
    pub fn offset(self, p: Point) -> Self {
        Self {
            x: self.x.saturating_add(p.x),
            y: self.y.saturating_add(p.y),
        }
    }
    pub fn delta(self, p: Point) -> Self {
        Self {
            x: self.x.saturating_sub(p.x),
            y: self.y.saturating_sub(p.y),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Anchor {
    pub skydive: u32,
    pub work: RECT,
    pub input: RECT,
    pub dpi: i32,
}

#[derive(Default)]
pub struct Tracker {
    target: Option<(HWND, u32)>,
}

impl Tracker {
    pub fn read(&mut self) -> Option<Anchor> {
        if self.target.is_none() {
            self.target = sky_jarvis_control::composer().ok().flatten();
        }
        let (hwnd, pid) = self.target?;
        let mut current = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut current));
            if current != pid || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                self.target = None;
                return None;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            if cloaked != 0 {
                return None;
            }
            let mut host = RECT::default();
            GetWindowRect(hwnd, &mut host).ok()?;
            // WinUI may keep a monitor-wide HWND fixed while moving just the
            // rounded, interactive part. Its HRGN is relative to the HWND.
            let region = CreateRectRgn(0, 0, 0, 0);
            if region.is_invalid() {
                return None;
            }
            let mut bounds = RECT::default();
            let kind = GetWindowRgn(hwnd, region);
            let _ = GetRgnBox(region, &mut bounds);
            let _ = DeleteObject(region.into());
            let input = input_rect(host, kind, bounds)?;
            let screen = MonitorFromRect(&input, MONITOR_DEFAULTTONULL);
            let mut monitor = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(screen, &mut monitor).as_bool() {
                return None;
            }
            // On monitor changes WinUI briefly removes the clipping region.
            // The transparent full-width host is not an input in that frame.
            if input == host
                && host.right - host.left >= monitor.rcMonitor.right - monitor.rcMonitor.left
            {
                return None;
            }
            let mut dpi = 96;
            let mut unused = 0;
            let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
            Some(Anchor {
                skydive: pid,
                input,
                work: monitor.rcWork,
                dpi: (dpi as i32).clamp(96, 384),
            })
        }
    }
}

fn input_rect(host: RECT, kind: GDI_REGION_TYPE, bounds: RECT) -> Option<RECT> {
    let rect = match kind {
        NULLREGION => return None,
        SIMPLEREGION | COMPLEXREGION => RECT {
            left: (host.left + bounds.left).max(host.left),
            top: (host.top + bounds.top).max(host.top),
            right: (host.left + bounds.right).min(host.right),
            bottom: (host.top + bounds.bottom).min(host.bottom),
        },
        // A regular rectangular window has no explicit clipping region.
        _ => host,
    };
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}

impl Anchor {
    pub fn clamp(self, p: Point, diameter: i32) -> Point {
        let w = self.work;
        Point {
            x: p.x.clamp(w.left, (w.right - diameter).max(w.left)),
            y: p.y.clamp(w.top, (w.bottom - diameter).max(w.top)),
        }
    }

    // The transparent margin of the mesh can overlap the bar. The layer
    // clips this margin so even the brightest particles cannot intercept clicks.
    pub fn home(self, diameter: i32) -> Point {
        let a = self.input;
        let margin = diameter * 14 / 100;
        let gap = 3 * self.dpi / 96;
        let above = a.top - self.work.top;
        let below = self.work.bottom - a.bottom;
        let x = (a.left + a.right - diameter) / 2;
        let y = if below >= diameter - margin + gap || below >= above {
            a.bottom + gap - margin
        } else {
            a.top - gap + margin - diameter
        };
        self.clamp(Point { x, y }, diameter)
    }

    pub fn clip(self, pos: Point, size: i32) -> RECT {
        let a = self.input;
        RECT {
            left: (a.left - pos.x).clamp(0, size),
            top: (a.top - pos.y).clamp(0, size),
            right: (a.right - pos.x).clamp(0, size),
            bottom: (a.bottom - pos.y).clamp(0, size),
        }
    }

    pub fn place(self, offset: Point, size: i32) -> Point {
        let home = self.home(size);
        let mut p = self.clamp(home.offset(offset), size);
        // A saved displacement may put the orb inside a newly expanded bar.
        // Keep its center reachable for subsequent dragging and reset.
        let center = Point {
            x: p.x + size / 2,
            y: p.y + size / 2,
        };
        let a = self.input;
        if (a.left..a.right).contains(&center.x) && (a.top..a.bottom).contains(&center.y) {
            p.y = home.y;
        }
        p
    }
    pub fn size(self, logical: i32) -> i32 {
        (logical.clamp(112, 232) * self.dpi / 96).clamp(112, 448)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }
    fn sample() -> Anchor {
        Anchor {
            skydive: 1,
            input: rect(-1080, 26, -840, 62),
            work: rect(-1920, 0, 0, 1040),
            dpi: 96,
        }
    }
    #[test]
    fn follows_visible_region_within_fixed_host_and_hides_when_empty() {
        let host = rect(-1920, 0, 0, 240);
        let a = sample();
        assert_eq!(
            input_rect(host, COMPLEXREGION, rect(840, 26, 1080, 62)),
            Some(a.input)
        );
        let mut b = a;
        b.input = input_rect(host, SIMPLEREGION, rect(400, 26, 800, 100)).unwrap();
        assert_eq!(b.home(224).delta(a.home(224)), Point { x: -360, y: 38 });
        assert!(input_rect(host, NULLREGION, RECT::default()).is_none());
        assert!(input_rect(host, SIMPLEREGION, rect(0, 0, 0, 2)).is_none());
        assert_eq!(
            input_rect(host, GDI_REGION_TYPE(0), RECT::default()),
            Some(host)
        );
    }
    #[test]
    fn expanded_input_does_not_swallow_a_displaced_orb() {
        let mut a = sample();
        a.input.bottom = 390;
        let home = a.home(156);
        assert_eq!(a.place(Point { x: 0, y: -180 }, 156), home);
    }
    #[test]
    fn centers_on_bar_preserves_drag_and_flips_near_bottom() {
        let mut a = sample();
        let home = a.home(224);
        assert_eq!(home, Point { x: -1072, y: 34 });
        assert_eq!(a.clip(home, 224), rect(0, 0, 224, 28));
        let offset = Point { x: 35, y: 40 };
        assert_eq!(a.place(offset, 224), home.offset(offset));
        a.input = rect(-1560, 952, -1360, 1000);
        let above = a.home(224);
        assert_eq!(above.x + 112, -1460);
        assert!(above.y + 190 < a.input.top);
        assert_eq!(a.place(Point::default(), 224), above);
        a.dpi = 144;
        assert_eq!(a.size(224), 336);
        assert_eq!(a.home(a.size(224)).x + 168, -1460);
        assert_eq!(
            a.place(
                Point {
                    x: i32::MAX,
                    y: i32::MIN
                },
                156
            ),
            Point { x: -156, y: 0 }
        );
    }
    #[test]
    #[ignore = "requires the real Skydive input"]
    fn report_position() {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let a = Tracker::default().read().expect("open Skydive");
        println!("{a:?} -> {:?}", a.home(a.size(224)));
    }
}
