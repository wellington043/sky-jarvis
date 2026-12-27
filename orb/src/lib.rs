mod anchor;
mod badge;
pub use badge::{Card, Feed};
pub mod mesh;
mod meter;
mod window;

use crate::mesh::{DEFAULT_TRANSPARENCY, Pulse};
use anchor::{Anchor, Point, Tracker};
use meter::{Envelope, Meters};
use std::{cell::RefCell, env, fs, path::PathBuf, time::Instant};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
use window::Layer;
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Error, PCWSTR, Result, w},
};

const CLASS: PCWSTR = w!("SkyJarvis.VoiceOrb");
const TIMER: usize = 1;
const TRANSPARENCY: [u8; 4] = [40, 60, 80, 95];
const SIZES: [i32; 3] = [112, 156, 224];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Preferences {
    offset: Point,
    logical: i32,
    transparency: u8,
    rotate: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            offset: Point::default(),
            logical: SIZES[1],
            transparency: DEFAULT_TRANSPARENCY,
            rotate: true,
        }
    }
}
impl Preferences {
    fn path() -> Option<PathBuf> {
        env::var_os("SKY_ORB_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("SKY_JARVIS_HOME").map(|s| PathBuf::from(s).join("Orb")))
            .or_else(|| {
                env::var_os("LOCALAPPDATA").map(|s| PathBuf::from(s).join("SkyJarvis").join("Orb"))
            })
            .map(|dir| dir.join("docked-position.txt"))
    }
    fn parse(s: &str) -> Option<Self> {
        let mut a = s.split_whitespace();
        let x = a.next()?.parse().ok()?;
        let y = a.next()?.parse().ok()?;
        let logical = a.next()?.parse().ok()?;
        let transparency = match a.next() {
            None => DEFAULT_TRANSPARENCY,
            Some(v) => v.parse().ok()?,
        };
        let rotate = match a.next() {
            None | Some("1") => true,
            Some("0") => false,
            _ => return None,
        };
        (a.next().is_none() && SIZES.contains(&logical) && TRANSPARENCY.contains(&transparency))
            .then_some(Self {
                transparency,
                rotate,
                offset: Point { x, y },
                logical,
            })
    }
    fn read() -> Self {
        Self::path().map(Self::read_from).unwrap_or_default()
    }
    fn read_from(path: PathBuf) -> Self {
        if let Ok(s) = fs::read_to_string(&path) {
            return Self::parse(&s).unwrap_or_default();
        }
        // The standalone build measured offsets from a different origin.
        let old = fs::read_to_string(path.with_file_name("position.txt"))
            .ok()
            .and_then(|s| Self::parse(&s))
            .unwrap_or_default();
        Self {
            offset: Point::default(),
            ..old
        }
    }
    fn save(&self) {
        if let Some(path) = Self::path()
            && let Some(parent) = path.parent()
            && fs::create_dir_all(parent).is_ok()
        {
            let _ = fs::write(
                path,
                format!(
                    "{} {} {} {} {}\n",
                    self.offset.x,
                    self.offset.y,
                    self.logical,
                    self.transparency,
                    u8::from(self.rotate)
                ),
            );
        }
    }
}

struct Orb {
    layer: Layer,
    prefs: Preferences,
    anchor: Anchor,
    drag: Option<Point>,
    meters: Option<Meters>,
    envelope: Envelope,
    flags: Arc<Flags>,
    last: Instant,
    phase: f32,
    spin_seconds: f64,
    frame_ms: u128,
    demo: Option<Instant>,
}

fn cursor() -> Option<Point> {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p).ok()?;
    }
    Some(Point { x: p.x, y: p.y })
}

impl Orb {
    fn new(anchor: Anchor, flags: Arc<Flags>) -> Result<Self> {
        let prefs = Preferences::read();
        Ok(Self {
            layer: Layer::new(anchor.size(prefs.logical))?,
            prefs,
            anchor,
            meters: Meters::new().ok(),
            envelope: Envelope::default(),
            drag: None,
            flags,
            last: Instant::now(),
            phase: 0.,
            spin_seconds: 0.,
            frame_ms: 0,
            demo: None,
        })
    }
    fn pos(&self) -> Point {
        self.anchor.place(self.prefs.offset, self.layer.size)
    }
    fn reset(&mut self) {
        self.prefs.offset = Point::default();
        self.prefs.save();
    }
    fn move_to(&mut self, point: Point) {
        let d = self.layer.size;
        self.prefs.offset = self.anchor.clamp(point, d).delta(self.anchor.home(d));
    }
    fn resize(&mut self, size: i32) -> Result<()> {
        let before = self.pos();
        let old = self.layer.size;
        let d = self.anchor.size(size);
        self.layer = Layer::new(d)?;
        self.prefs.logical = size;
        if self.prefs.offset != Point::default() {
            let shift = (old - d) / 2;
            self.move_to(before.offset(Point { x: shift, y: shift }));
        }
        self.prefs.save();
        Ok(())
    }
    fn begin_drag(&mut self, mouse: Point) {
        self.drag = Some(mouse.delta(self.pos()));
    }
    fn drag_to(&mut self, mouse: Point) {
        if let Some(grab) = self.drag {
            self.move_to(mouse.delta(grab));
        }
    }
    fn end_drag(&mut self) {
        if self.drag.take().is_some() {
            self.prefs.save();
        }
    }
    fn tick(&mut self, hwnd: HWND, anchor: Anchor) -> Result<()> {
        let now = Instant::now();
        if self.drag.is_none() {
            let changed = self.anchor.input != anchor.input
                || self.anchor.work != anchor.work
                || self.anchor.dpi != anchor.dpi
                || self.anchor.skydive != anchor.skydive;
            if !changed && self.last.elapsed().as_millis() < self.frame_ms {
                return Ok(());
            }
            self.anchor = anchor;
            let size = anchor.size(self.prefs.logical);
            if self.layer.size != size {
                self.layer = Layer::new(size)?;
            }
        }
        let dt = now.duration_since(self.last).as_secs_f32().min(0.12);
        if self.prefs.rotate {
            self.spin_seconds =
                (self.spin_seconds + now.duration_since(self.last).as_secs_f64()).rem_euclid(60.);
        }
        self.last = now;
        let raw = if let Some(m) = self.meters.as_mut() {
            m.set_targets([Some(self.anchor.skydive), Some(std::process::id())]);
            m.sample()
        } else {
            Pulse::default()
        };
        let mut pulse = self.envelope.update(dt, raw);
        if let Some(start) = self.demo {
            let elapsed = start.elapsed().as_secs_f32();
            if elapsed < 6. {
                pulse = Pulse::demo(elapsed);
            } else {
                self.demo = None;
            }
        }
        let speed = if self.demo.is_some() {
            1.
        } else {
            0.33 + 1.2 * pulse.strength()
        };
        self.phase = (self.phase + dt * speed).rem_euclid(std::f32::consts::TAU);
        self.layer.paint(
            hwnd,
            (self.pos(), self.anchor),
            self.phase,
            pulse,
            self.prefs.transparency,
            self.spin_seconds,
        )?;
        self.frame_ms = if self.demo.is_some() || pulse.strength() > 0.018 || self.drag.is_some() {
            30
        } else {
            70
        };

        Ok(())
    }
}

thread_local! {static APP:RefCell<Option<Orb>>=const{RefCell::new(None)};}
fn with_orb<R>(f: impl FnOnce(&mut Orb) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(f))
}

fn menu(hwnd: HWND) -> Result<()> {
    let Some(point) = cursor() else { return Ok(()) };
    let size = with_orb(|a| a.prefs.logical);
    let transparency = with_orb(|a| a.prefs.transparency);
    unsafe {
        let m = CreatePopupMenu()?;
        let selected = (|| -> Result<i32> {
            AppendMenuW(m, MF_STRING, 1, w!("Voltar à entrada do Skydive"))?;
            AppendMenuW(m, MF_STRING, 2, w!("Simular fala por 6 segundos"))?;
            AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null())?;
            for (index, name) in [w!("Pequeno"), w!("Médio"), w!("Grande")]
                .into_iter()
                .enumerate()
            {
                let style = if size == Some(SIZES[index]) {
                    MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(m, style, index + 3, name)?;
            }
            AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null())?;
            let options = CreatePopupMenu()?;
            if let Err(error) = AppendMenuW(m, MF_POPUP, options.0 as usize, w!("Transparência")) {
                let _ = DestroyMenu(options);
                return Err(error);
            }
            for (index, label) in [w!("40%"), w!("60%"), w!("80%"), w!("95%")]
                .into_iter()
                .enumerate()
            {
                let style = if transparency == Some(TRANSPARENCY[index]) {
                    MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(options, style, 10 + index, label)?;
            }
            AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null())?;
            let checked = if with_orb(|a| a.prefs.rotate) == Some(true) {
                MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(m, checked, 7, w!("Rotação lenta"))?;
            AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null())?;
            AppendMenuW(m, MF_STRING, 6, w!("Ocultar Orb"))?;
            Ok(TrackPopupMenu(
                m,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                point.x,
                point.y,
                None,
                hwnd,
                None,
            )
            .0)
        })();
        let _ = DestroyMenu(m);
        match selected? {
            1 => {
                with_orb(Orb::reset);
            }
            2 => {
                with_orb(|a| a.demo = Some(Instant::now()));
            }
            i @ 3..=5 => {
                with_orb(|a| a.resize(SIZES[i as usize - 3])).transpose()?;
            }
            i @ 10..=13 => {
                with_orb(|a| {
                    a.prefs.transparency = TRANSPARENCY[i as usize - 10];
                    a.prefs.save();
                });
            }
            7 => {
                with_orb(|a| {
                    a.prefs.rotate = !a.prefs.rotate;
                    a.prefs.save();
                });
            }
            6 => {
                with_orb(|a| a.flags.enabled.store(false, Ordering::Release));
            }
            _ => {}
        }
    }
    Ok(())
}

unsafe extern "system" fn dispatch(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN => {
                if let Some(p) = cursor() {
                    with_orb(|a| a.begin_drag(p));
                    SetCapture(hwnd);
                }
            }
            WM_MOUSEMOVE if GetCapture() == hwnd => {
                if let Some(p) = cursor() {
                    let pos = with_orb(|a| {
                        a.drag_to(p);
                        a.pos()
                    });
                    if let Some(at) = pos {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            at.x,
                            at.y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
            }
            WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED => {
                with_orb(Orb::end_drag);
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
            }
            WM_LBUTTONDBLCLK => {
                with_orb(Orb::reset);
            }
            WM_RBUTTONUP => {
                let _ = menu(hwnd);
            }
            WM_DESTROY => {
                let _ = KillTimer(Some(hwnd), TIMER);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        LRESULT(0)
    }
}

fn create_window(class: PCWSTR) -> Result<HWND> {
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(dispatch),
            hCursor: LoadCursorW(None, IDC_SIZEALL)?,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_win32());
        }
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class,
            w!("Sky Orb"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

#[derive(Default)]
struct Flags {
    feed: Feed,
    enabled: AtomicBool,
    stop: AtomicBool,
}

/// The panel owns the only overlay. Audio and drawing stay off egui's thread.
pub struct Controller {
    flags: Arc<Flags>,
    worker: thread::JoinHandle<()>,
}

impl Controller {
    pub fn start(enabled: bool) -> std::io::Result<Self> {
        Self::with_feed(enabled, Feed::default())
    }
    pub fn with_feed(enabled: bool, feed: Feed) -> std::io::Result<Self> {
        let flags = Arc::new(Flags {
            feed,
            ..Flags::default()
        });
        flags.enabled.store(enabled, Ordering::Release);
        let control = flags.clone();
        let worker = thread::Builder::new()
            .name("sky-orb".into())
            .spawn(move || {
                let _ = run(control);
            })?;
        Ok(Self { flags, worker })
    }
    pub fn enabled(&self) -> bool {
        self.flags.enabled.load(Ordering::Acquire)
    }
    pub fn set_enabled(&self, enabled: bool) {
        self.flags.enabled.store(enabled, Ordering::Release);
    }
    pub fn failed(&self) -> bool {
        self.worker.is_finished()
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.flags.stop.store(true, Ordering::Release);
    }
}

// Track position at the display's usual cadence even when rendering at idle speed.
// When the bar disappears or the toggle is off, release the meters and the DIB.
fn refresh(hwnd: HWND, flags: &Arc<Flags>, tracker: &mut Tracker) -> Result<u32> {
    let next = if flags.enabled.load(Ordering::Acquire) {
        tracker.read()
    } else {
        None
    };
    let Some(anchor) = next else {
        if APP.with(|app| app.borrow_mut().take()).is_some() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        return Ok(150);
    };
    if let Some(result) = with_orb(|orb| orb.tick(hwnd, anchor)) {
        result?;
    } else {
        let mut orb = Orb::new(anchor, flags.clone())?;
        orb.tick(hwnd, anchor)?;
        APP.with(|app| *app.borrow_mut() = Some(orb));
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
    Ok(16)
}

fn message_loop(hwnd: HWND, flags: Arc<Flags>) -> Result<()> {
    let mut message = MSG::default();
    let mut tracker = Tracker::default();
    let mut period = 0;
    let mut badge = badge::Badge::new().ok();
    loop {
        if flags.stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let next = refresh(hwnd, &flags, &mut tracker)?;
        if let Some(view) = &mut badge {
            if let Some((a, p, size)) = with_orb(|orb| (orb.anchor, orb.pos(), orb.layer.size)) {
                if view.tick(&flags.feed, a, p, size).is_err() {
                    view.hide();
                }
            } else {
                view.hide();
            }
        }
        if period != next {
            if unsafe { SetTimer(Some(hwnd), TIMER, next, None) } == 0 {
                return Err(Error::from_win32());
            }
            period = next;
        }
        unsafe {
            loop {
                match GetMessageW(&mut message, None, 0, 0).0 {
                    -1 => return Err(Error::from_win32()),
                    0 => return Ok(()),
                    _ => {}
                }
                if message.message == WM_TIMER && message.hwnd == hwnd && message.wParam.0 == TIMER
                {
                    break;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

fn run(flags: Arc<Flags>) -> Result<()> {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if FindWindowW(CLASS, PCWSTR::null()).is_ok() {
            return Ok(());
        }
        let hwnd = create_window(CLASS)?;
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = message_loop(hwnd, flags);
        let _ = DestroyWindow(hwnd);
        APP.with(|a| {
            a.borrow_mut().take();
        });
        if com {
            CoUninitialize();
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn verify_hidden_surface_and_drag() -> Result<()> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let anchor = Anchor {
                skydive: 0,
                work: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                input: RECT {
                    left: 840,
                    top: 25,
                    right: 1080,
                    bottom: 62,
                },
                dpi: 96,
            };
            let mut orb = Orb::new(anchor, Arc::new(Flags::default()))?;
            orb.demo = Some(Instant::now());
            assert!(orb.meters.is_some());
            let hwnd = create_window(w!("SkyJarvis.OrbTest"))?;
            let flags = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let expected = (WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST).0;
            assert_eq!(flags & expected, expected);
            orb.tick(hwnd, anchor)?;
            let before = orb.pos();
            let center = Point {
                x: orb.layer.size / 2,
                y: orb.layer.size / 2,
            };
            let target = Point {
                x: orb.anchor.work.left + 75,
                y: orb.anchor.work.top + 120,
            };
            orb.begin_drag(before.offset(center));
            orb.drag_to(target.offset(center));
            assert_eq!(orb.pos(), target);
            orb.tick(hwnd, anchor)?;
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect)?;
            assert_eq!((rect.left, rect.top), (target.x, target.y));
            assert_eq!(rect.right - rect.left, orb.layer.size);
            assert!(!IsWindowVisible(hwnd).as_bool());
            DestroyWindow(hwnd)?;
            drop(orb);
            CoUninitialize();
        }
        Ok(())
    }
    #[test]
    fn imports_only_appearance_from_the_standalone_orb() {
        let dir = env::temp_dir().join(format!(
            "sky-orb-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let old = dir.join("position.txt");
        let current = dir.join("docked-position.txt");
        fs::write(&old, "100 30 224 60 0").unwrap();
        let prefs = Preferences::read_from(current.clone());
        assert_eq!(
            prefs,
            Preferences {
                offset: Point::default(),
                logical: 224,
                transparency: 60,
                rotate: false
            }
        );
        fs::write(&current, "-50 20 156 95 1").unwrap();
        let prefs = Preferences::read_from(current.clone());
        assert_eq!(prefs.offset, Point { x: -50, y: 20 });
        assert!(prefs.rotate);
        fs::remove_file(old).unwrap();
        fs::remove_file(current).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    #[ignore = "requires visible Skydive and no other Orb running"]
    fn live_toggle_preserves_anchor() -> Result<()> {
        use std::time::Duration;
        fn wait_for(predicate: impl Fn() -> bool) {
            for _ in 0..60 {
                if predicate() {
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
            panic!("overlay did not reach the expected state");
        }
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            assert!(FindWindowW(CLASS, PCWSTR::null()).is_err());
            let mut tracker = Tracker::default();
            let anchor = (0..30)
                .find_map(|_| {
                    thread::sleep(Duration::from_millis(16));
                    tracker.read()
                })
                .expect("open Skydive first");
            let prefs = Preferences::read();
            let size = anchor.size(prefs.logical);
            let home = anchor.place(prefs.offset, size);
            let controller = Controller::start(true).unwrap();
            wait_for(|| {
                FindWindowW(CLASS, PCWSTR::null()).is_ok_and(|h| IsWindowVisible(h).as_bool())
            });
            let hwnd = FindWindowW(CLASS, PCWSTR::null())?;
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            assert_eq!(pid, std::process::id());
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect)?;
            assert_eq!(
                (rect.left, rect.top, rect.right - rect.left),
                (home.x, home.y, size)
            );
            controller.set_enabled(false);
            wait_for(|| !IsWindowVisible(hwnd).as_bool());
            controller.set_enabled(true);
            wait_for(|| IsWindowVisible(hwnd).as_bool());
            let mut restored = RECT::default();
            GetWindowRect(hwnd, &mut restored)?;
            assert_eq!(restored, rect);
            assert!(!controller.failed());
            drop(controller);
            wait_for(|| !IsWindow(Some(hwnd)).as_bool());
        }
        Ok(())
    }
    #[test]
    fn only_accepts_known_sizes_and_numeric_offsets() {
        assert_eq!(
            Preferences::parse("23 -7 156\n").unwrap().offset,
            Point { x: 23, y: -7 }
        );
        assert!(Preferences::parse("25 30 999999").is_none());
        assert!(Preferences::parse("25 30 112 0").is_none());
        assert_eq!(Preferences::parse("-128 32 224").unwrap().transparency, 80);
        assert_eq!(Preferences::parse("37 -9 224 95").unwrap().transparency, 95);
        assert!(Preferences::parse("37 -9 224 95").unwrap().rotate);
        assert!(!Preferences::parse("37 -9 224 95 0").unwrap().rotate);
    }
}
