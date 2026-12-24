#![allow(unsafe_code)]
use crate::app::held;
use crate::stage::{fit, Area, Stage};
use pklab_play::Image;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use winsafe::prelude::*;
use winsafe::{co, guard::DestroyIconGuard, HWND, POINT, RECT, SIZE};

const ICON: u32 = 0x504B;

pub fn window(raw: isize) -> HWND {
    unsafe { HWND::from_ptr(raw as *mut std::ffi::c_void) }
}

pub fn message(text: &str) {
    let _ = HWND::NULL.MessageBox(text, "PKLab", co::MB::ICONINFORMATION);
}

pub fn open(target: &str) -> io::Result<()> {
    HWND::NULL
        .ShellExecute("open", target, None, None, co::SW::SHOWNORMAL)
        .map(drop)
        .map_err(|error| io::Error::other(error.to_string()))
}

pub fn trash(paths: &[String]) -> bool {
    let mut names = winsafe::WString::from_str_vec(paths);
    let mut work = winsafe::SHFILEOPSTRUCT::default();
    work.wFunc = co::FO::DELETE;
    work.set_pFrom(Some(&mut names));
    work.fFlags =
        co::FOF::ALLOWUNDO | co::FOF::NOCONFIRMATION | co::FOF::NOERRORUI | co::FOF::SILENT;
    winsafe::SHFileOperation(&mut work).is_ok() && !work.fAnyOperationsAborted()
}

pub fn programs() -> Option<Vec<String>> {
    let mut list =
        winsafe::HPROCESSLIST::CreateToolhelp32Snapshot(co::TH32CS::SNAPPROCESS, None).ok()?;
    list.iter_processes()
        .map(|entry| entry.map(|entry| entry.szExeFile()).ok())
        .collect()
}

pub fn flash(raw: isize) {
    let own = window(raw);
    if HWND::GetForegroundWindow().is_some_and(|front| front == own) {
        return;
    }
    let mut info = winsafe::FLASHWINFO::default();
    info.hwnd = own;
    info.dwFlags = co::FLASHW::ALL | co::FLASHW::TIMERNOFG;
    winsafe::FlashWindowEx(&info);
}

#[derive(Default)]
pub struct Tray(Mutex<(Option<DestroyIconGuard>, u64)>);

impl Tray {
    fn data(raw: isize) -> winsafe::NOTIFYICONDATA {
        let mut data = winsafe::NOTIFYICONDATA::default();
        data.hWnd = window(raw);
        data.uID = ICON;
        data
    }

    pub fn show(&self, raw: isize, title: &str, body: &str) -> Option<u64> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if held.0.is_none() {
            let icon = winsafe::HINSTANCE::GetModuleHandle(None)
                .and_then(|own| own.LoadIcon(winsafe::IdIdiStr::Id(1)))
                .or_else(|_| {
                    winsafe::HINSTANCE::NULL.LoadIcon(winsafe::IdIdiStr::Idi(co::IDI::APPLICATION))
                })
                .ok()?;
            let mut data = Self::data(raw);
            data.uFlags = co::NIF::ICON | co::NIF::TIP;
            data.hIcon = unsafe { icon.raw_copy() };
            data.set_szTip("PKLab");
            winsafe::Shell_NotifyIcon(co::NIM::ADD, &data).ok()?;
            held.0 = Some(icon);
        }
        let mut data = Self::data(raw);
        data.uFlags = co::NIF::INFO;
        data.set_szInfo(body);
        data.set_szInfoTitle(title);
        data.dwInfoFlags = co::NIIF::INFO;
        winsafe::Shell_NotifyIcon(co::NIM::MODIFY, &data).ok()?;
        held.1 += 1;
        Some(held.1)
    }

    pub fn hide(&self, raw: isize, shown: u64) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if held.1 == shown && held.0.is_some() {
            let _ = winsafe::Shell_NotifyIcon(co::NIM::DELETE, &Self::data(raw));
            held.0 = None;
        }
    }
}

const LOOK: Duration = Duration::from_millis(2);
const REST: Duration = Duration::from_millis(30);
const HELD: usize = 1;
const SETTLING: Duration = Duration::from_secs(1);

static STAGE: OnceLock<Arc<Stage>> = OnceLock::new();
static STALE: AtomicBool = AtomicBool::new(true);
static CHOSEN: AtomicBool = AtomicBool::new(false);
static WOKEN: Mutex<Option<Instant>> = Mutex::new(None);

fn other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

fn size_of(own: &HWND) -> (i32, i32) {
    let size = own.GetClientRect().unwrap_or_default();
    (size.right, size.bottom)
}

fn is_active(parent: Option<HWND>) -> bool {
    let active = HWND::GetActiveWindow();
    active.is_some() && active == parent
}

fn wake() {
    *held(&WOKEN) = Some(Instant::now());
}

fn taken_by_page() -> bool {
    let settling = held(&WOKEN).is_some_and(|woken| woken.elapsed() < SETTLING);
    let clicked = [co::VK::LBUTTON, co::VK::RBUTTON, co::VK::MBUTTON]
        .into_iter()
        .any(winsafe::GetAsyncKeyState);
    settling && !clicked
}

fn heard(stage: &Stage, own: &HWND, message: co::WM, first: usize, second: isize) -> bool {
    let key = u16::try_from(first).unwrap_or_default();
    let at = || {
        let part = |shift: u32| i32::from((second >> shift) as i16);
        (part(0), part(16))
    };
    match message {
        co::WM::KEYDOWN => stage.controls.key(key, true),
        co::WM::KEYUP => stage.controls.key(key, false),
        co::WM::SYSKEYDOWN => {
            stage.controls.key(key, true);
            return false;
        }
        co::WM::SYSKEYUP => {
            stage.controls.key(key, false);
            return false;
        }
        co::WM::SETFOCUS => CHOSEN.store(true, Ordering::Relaxed),
        co::WM::KILLFOCUS => {
            if is_active(own.GetParent().ok()) {
                if taken_by_page() {
                    stage.tell();
                } else {
                    CHOSEN.store(false, Ordering::Relaxed);
                }
            }
            stage.leave();
        }
        co::WM::LBUTTONDOWN => {
            own.SetFocus();
            std::mem::forget(own.SetCapture());
            stage.press(at(), size_of(own));
        }
        co::WM::MOUSEMOVE if first & HELD != 0 => stage.slide(at(), size_of(own)),
        co::WM::LBUTTONUP => {
            drop(own.SetCapture());
            stage.lift();
        }
        co::WM::ERASEBKGND => {}
        co::WM::PAINT => {
            drop(own.BeginPaint());
            STALE.store(true, Ordering::Relaxed);
        }
        _ => return false,
    }
    true
}

extern "system" fn answer(own: HWND, message: co::WM, first: usize, second: isize) -> isize {
    let known = STAGE
        .get()
        .is_some_and(|stage| heard(stage, &own, message, first, second));
    if known {
        return isize::from(message == co::WM::ERASEBKGND);
    }
    unsafe { own.DefWindowProc(winsafe::msg::Wm::new(message, first, second)) }
}

#[derive(Default)]
struct Brush {
    bytes: Vec<u8>,
    canvas: Option<(
        winsafe::guard::DeleteObjectGuard<winsafe::HBITMAP>,
        u32,
        u32,
    )>,
}

fn sides(size: (i32, i32), shown: Area) -> [RECT; 4] {
    let side = |left, top, right, bottom| RECT {
        left,
        top,
        right,
        bottom,
    };
    let (right, bottom) = (shown.x + shown.width, shown.y + shown.height);
    [
        side(0, 0, size.0, shown.y),
        side(0, bottom, size.0, size.1),
        side(0, shown.y, shown.x, bottom),
        side(right, shown.y, size.0, bottom),
    ]
}

impl Brush {
    fn draw(&mut self, own: &HWND, image: &Image, stale: bool) -> winsafe::SysResult<()> {
        let size = size_of(own);
        let screen = own.GetDC()?;
        let black = winsafe::HBRUSH::GetStockObject(co::STOCK_BRUSH::BLACK)?;
        if image.width == 0 || image.height == 0 {
            let all = Area::default();
            return sides(size, all)
                .into_iter()
                .try_for_each(|side| screen.FillRect(side, &black));
        }
        let shown = fit((image.width, image.height), size.0, size.1);
        self.bytes.clear();
        self.bytes.extend(image.pixels.iter().flat_map(|pixel| {
            let [red, green, blue, _] = pixel.to_le_bytes();
            [blue, green, red, 0]
        }));
        let (width, height) = (image.width as i32, image.height as i32);
        let same = |known: &(_, u32, u32)| (known.1, known.2) == (image.width, image.height);
        if !self.canvas.as_ref().is_some_and(same) {
            let made = screen.CreateCompatibleBitmap(width, height)?;
            self.canvas = Some((made, image.width, image.height));
        }
        let Some((canvas, ..)) = &self.canvas else {
            return Ok(());
        };
        let mut info = winsafe::BITMAPINFO::default();
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = co::BI::RGB;
        screen.SetDIBits(
            canvas,
            0,
            image.height,
            &self.bytes,
            &info,
            co::DIB::RGB_COLORS,
        )?;
        let source = screen.CreateCompatibleDC()?;
        let _held = source.SelectObject(&**canvas)?;
        if stale {
            for side in sides(size, shown) {
                screen.FillRect(side, &black)?;
            }
        }
        screen.SetStretchBltMode(co::STRETCH_MODE::COLORONCOLOR)?;
        screen.StretchBlt(
            POINT {
                x: shown.x,
                y: shown.y,
            },
            SIZE {
                cx: shown.width,
                cy: shown.height,
            },
            &source,
            POINT::default(),
            SIZE {
                cx: width,
                cy: height,
            },
            co::ROP::SRCCOPY,
        )
    }
}

fn paint(raw: isize, stage: &Stage) {
    let own = window(raw);
    let mut brush = Brush::default();
    let mut drawn = 0;
    while own.IsWindow() {
        let link = stage.link().filter(|_| stage.layout().shown());
        let Some(link) = link else {
            std::thread::sleep(REST);
            continue;
        };
        let image = link.image();
        let stale = STALE.swap(false, Ordering::Relaxed);
        if stale || image.number != drawn {
            drawn = image.number;
            if brush.draw(&own, &image, stale).is_err() {
                brush = Brush::default();
            }
        }
        drop(image);
        std::thread::sleep(LOOK);
    }
}

fn keep_off(parent: &HWND, own: &HWND) {
    let mut next = parent.GetWindow(co::GW::CHILD).ok();
    while let Some(page) = next {
        if page != *own {
            let style = page.style() | co::WS::CLIPSIBLINGS;
            page.set_style(style);
            let _ = page.SetWindowPos(
                winsafe::HwndPlace::None,
                POINT::default(),
                SIZE::default(),
                co::SWP::NOMOVE
                    | co::SWP::NOSIZE
                    | co::SWP::NOZORDER
                    | co::SWP::NOACTIVATE
                    | co::SWP::FRAMECHANGED,
            );
        }
        next = page.GetWindow(co::GW::HWNDNEXT).ok();
    }
}

pub struct Canvas {
    own: HWND,
    parent: HWND,
    stage: Arc<Stage>,
    shown: bool,
}

impl Canvas {
    pub fn new(parent: isize, stage: &Arc<Stage>) -> io::Result<Self> {
        let parent = window(parent);
        let _ = STAGE.set(Arc::clone(stage));
        let instance = winsafe::HINSTANCE::GetModuleHandle(None).map_err(other)?;
        let mut name = winsafe::WString::from_str("PKLabGame");
        let mut class = winsafe::WNDCLASSEX::default();
        class.style = co::CS::HREDRAW | co::CS::VREDRAW;
        class.lpfnWndProc = Some(answer);
        class.hInstance = unsafe { instance.raw_copy() };
        class.hCursor = winsafe::HINSTANCE::NULL
            .LoadCursor(winsafe::IdIdcStr::Idc(co::IDC::ARROW))
            .map(|mut cursor| cursor.leak())
            .map_err(other)?;
        class.set_lpszClassName(Some(&mut name));
        let class = unsafe { winsafe::RegisterClassEx(&class) }.map_err(other)?;
        let own = unsafe {
            HWND::CreateWindowEx(
                co::WS_EX::NoValue,
                winsafe::AtomStr::Atom(class),
                None,
                co::WS::CHILD | co::WS::CLIPSIBLINGS,
                POINT::default(),
                SIZE { cx: 50, cy: 50 },
                Some(&parent),
                winsafe::IdMenu::None,
                &instance,
                None,
            )
        }
        .map_err(other)?;
        keep_off(&parent, &own);
        let (raw, scene) = (own.ptr() as isize, Arc::clone(stage));
        std::thread::Builder::new()
            .name("pklab-image".into())
            .spawn(move || paint(raw, &scene))?;
        Ok(Self {
            own,
            parent,
            stage: Arc::clone(stage),
            shown: false,
        })
    }

    pub fn arrange(&mut self, scale: f64) {
        let layout = self.stage.layout();
        let shown = self.stage.link().is_some() && layout.shown();
        if !shown {
            if std::mem::take(&mut self.shown) {
                let focused = HWND::GetFocus().is_some_and(|focus| focus == self.own);
                self.own.ShowWindow(co::SW::HIDE);
                if focused {
                    self.parent.SetFocus();
                }
            }
            return;
        }
        let (width, height) = size_of(&self.parent);
        let area = layout.area(width, height, scale);
        STALE.store(true, Ordering::Relaxed);
        let _ = self.own.SetWindowPos(
            winsafe::HwndPlace::Place(co::HWND_PLACE::TOP),
            POINT {
                x: area.x,
                y: area.y,
            },
            SIZE {
                cx: area.width,
                cy: area.height,
            },
            co::SWP::NOACTIVATE | co::SWP::SHOWWINDOW,
        );
        if !std::mem::replace(&mut self.shown, true) {
            CHOSEN.store(true, Ordering::Relaxed);
            wake();
        }
        self.focus();
    }

    pub fn come_back(&self) {
        wake();
        self.focus();
    }

    fn focus(&self) {
        let wanted = self.shown && CHOSEN.load(Ordering::Relaxed);
        if wanted
            && !self.stage.layout().blocked()
            && is_active(Some(window(self.parent.ptr() as isize)))
        {
            self.own.SetFocus();
        }
    }
}
