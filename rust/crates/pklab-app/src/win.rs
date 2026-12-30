#![allow(unsafe_code)]
use crate::app::held;
use crate::dual::Screens;
use crate::stage::{cut, grid, pieces, turned, Area, Stage, Wanted};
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

pub fn in_front() -> bool {
    HWND::GetForegroundWindow()
        .is_some_and(|front| front.GetWindowThreadProcessId().1 == std::process::id())
}

pub fn prevent_gamebar_controller_launch() -> io::Result<()> {
    set_gamebar_controller_launch(r"Software\Microsoft\GameBar", false)
}

fn set_gamebar_controller_launch(key: &str, enabled: bool) -> io::Result<()> {
    winsafe::HKEY::CURRENT_USER
        .RegSetKeyValue(
            Some(key),
            Some("UseNexusForGameBarEnabled"),
            winsafe::RegistryValue::Dword(u32::from(enabled)),
        )
        .map_err(other)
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
const F1: u16 = 0x70;
const SHIFT: u16 = 0x10;
const REPEATED: isize = 1 << 30;
const SETTLING: Duration = Duration::from_secs(1);

static STAGE: OnceLock<Arc<Stage>> = OnceLock::new();
static STALE: AtomicBool = AtomicBool::new(true);
static CHOSEN: AtomicBool = AtomicBool::new(false);
static SHIFTED: AtomicBool = AtomicBool::new(false);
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
    match message {
        co::WM::KEYDOWN => stage.ear.key(key, true),
        co::WM::KEYUP => stage.ear.key(key, false),
        _ => {}
    }
    let at = || {
        let part = |shift: u32| i32::from((second >> shift) as i16);
        (part(0), part(16))
    };
    match message {
        co::WM::KEYDOWN | co::WM::KEYUP if key == SHIFT => {
            let down = message == co::WM::KEYDOWN;
            SHIFTED.store(down, Ordering::Relaxed);
            stage.controls.key(key, down);
        }
        co::WM::KEYDOWN if key == F1 => {
            if second & REPEATED == 0 {
                stage.wish(if SHIFTED.load(Ordering::Relaxed) {
                    Wanted::SaveState
                } else {
                    Wanted::LoadState
                });
            }
        }
        co::WM::KEYDOWN if stage.shortcut_key(key, true) => {}
        co::WM::KEYUP if stage.shortcut_key(key, false) => {}
        co::WM::KEYDOWN => stage.controls.key(key, true),
        co::WM::KEYUP => stage.controls.key(key, false),
        co::WM::CHAR => {
            if let Some(letter) = u32::try_from(first).ok().and_then(char::from_u32) {
                stage.ear.letter(letter);
            }
        }
        co::WM::SYSKEYDOWN => {
            stage.controls.key(key, true);
            return false;
        }
        co::WM::SYSKEYUP => {
            stage.controls.key(key, false);
            return false;
        }
        co::WM::SETFOCUS => {
            CHOSEN.store(true, Ordering::Relaxed);
            stage.set_shortcut_focus(true);
        }
        co::WM::KILLFOCUS => {
            stage.set_shortcut_focus(false);
            if is_active(own.GetParent().ok()) {
                if taken_by_page() {
                    stage.tell();
                } else {
                    CHOSEN.store(false, Ordering::Relaxed);
                }
            }
            SHIFTED.store(false, Ordering::Relaxed);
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

type Sheet = Option<(
    winsafe::guard::DeleteObjectGuard<winsafe::HBITMAP>,
    i32,
    i32,
)>;

fn sized(canvas: &mut Sheet, screen: &winsafe::HDC, size: (i32, i32)) -> winsafe::SysResult<()> {
    let same = |known: &(_, i32, i32)| (known.1, known.2) == size;
    if !canvas.as_ref().is_some_and(same) {
        let made = screen.CreateCompatibleBitmap(size.0, size.1)?;
        *canvas = Some((made, size.0, size.1));
    }
    Ok(())
}

#[derive(Default)]
struct Brush {
    bytes: Vec<u8>,
    canvas: Sheet,
    back: Sheet,
}

fn blacken(own: &HWND) -> winsafe::SysResult<()> {
    let (right, bottom) = size_of(own);
    let black = winsafe::HBRUSH::GetStockObject(co::STOCK_BRUSH::BLACK)?;
    let all = RECT {
        left: 0,
        top: 0,
        right,
        bottom,
    };
    own.GetDC()?.FillRect(all, &black)
}

impl Brush {
    fn draw(
        &mut self,
        own: &HWND,
        image: &Image,
        cell: Area,
        screens: &Screens,
    ) -> winsafe::SysResult<()> {
        if image.width == 0 || image.height == 0 {
            return Ok(());
        }
        let size = (cell.width, cell.height);
        let screen = own.GetDC()?;
        let mode = if screens.integer {
            co::STRETCH_MODE::COLORONCOLOR
        } else {
            co::STRETCH_MODE::HALFTONE
        };
        sized(&mut self.back, &screen, size)?;
        let hidden = screen.CreateCompatibleDC()?;
        hidden.SetStretchBltMode(mode)?;
        let width = image.width as usize;
        for piece in pieces((image.width, image.height), size, screens) {
            let (pixels, width) = cut(&image.pixels, width, &piece, screens.integer);
            let (wide, tall) = turned(&pixels, width, piece.rotation, &mut self.bytes);
            let shown = piece.shown;
            self.stretch(&screen, &hidden, (wide as i32, tall as i32), shown)?;
            let Some((back, ..)) = &self.back else {
                return Ok(());
            };
            let _held = hidden.SelectObject(&**back)?;
            screen.BitBlt(
                POINT {
                    x: cell.x + shown.x,
                    y: cell.y + shown.y,
                },
                SIZE {
                    cx: shown.width,
                    cy: shown.height,
                },
                &hidden,
                POINT {
                    x: shown.x,
                    y: shown.y,
                },
                co::ROP::SRCCOPY,
            )?;
        }
        Ok(())
    }

    fn stretch(
        &mut self,
        screen: &winsafe::HDC,
        hidden: &winsafe::HDC,
        from: (i32, i32),
        shown: Area,
    ) -> winsafe::SysResult<()> {
        sized(&mut self.canvas, screen, from)?;
        let (Some((canvas, ..)), Some((back, ..))) = (&self.canvas, &self.back) else {
            return Ok(());
        };
        let mut info = winsafe::BITMAPINFO::default();
        info.bmiHeader.biWidth = from.0;
        info.bmiHeader.biHeight = -from.1;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = co::BI::RGB;
        let rows = from.1.unsigned_abs();
        screen.SetDIBits(canvas, 0, rows, &self.bytes, &info, co::DIB::RGB_COLORS)?;
        let source = screen.CreateCompatibleDC()?;
        let _held = source.SelectObject(&**canvas)?;
        let _back = hidden.SelectObject(&**back)?;
        hidden.StretchBlt(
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
                cx: from.0,
                cy: from.1,
            },
            co::ROP::SRCCOPY,
        )
    }
}

fn paint(raw: isize, stage: &Stage) {
    let own = window(raw);
    let mut brush = Brush::default();
    let mut drawn = vec![];
    while own.IsWindow() {
        let links = stage.links();
        let model = links.first().map(|link| link.model());
        let Some(model) = model.filter(|_| stage.layout().shown()) else {
            std::thread::sleep(REST);
            continue;
        };
        if STALE.swap(false, Ordering::Relaxed) || drawn.len() != links.len() {
            let _ = blacken(&own);
            drawn = vec![None; links.len()];
        }
        let (cells, screens) = grid(links.len(), model, size_of(&own), stage.screens());
        for ((link, cell), drawn) in links.iter().zip(cells).zip(&mut drawn) {
            let image = link.image();
            if *drawn == Some(image.number) {
                continue;
            }
            *drawn = Some(image.number);
            if brush.draw(&own, &image, cell, &screens).is_err() {
                brush = Brush::default();
            }
        }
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
            self.stage.set_shortcut_focus(true);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disables_controller_gamebar_launch_for_current_user() {
        let key = format!("Software\\PKLabTests\\GameBar\\{}", std::process::id());
        let _ = winsafe::HKEY::CURRENT_USER.RegDeleteTree(Some(&key));
        let result = set_gamebar_controller_launch(&key, false);
        let value = winsafe::HKEY::CURRENT_USER
            .RegOpenKeyEx(Some(&key), co::REG_OPTION::default(), co::KEY::QUERY_VALUE)
            .and_then(|key| key.RegQueryValueEx(Some("UseNexusForGameBarEnabled")));
        let _ = winsafe::HKEY::CURRENT_USER.RegDeleteTree(Some(&key));
        assert!(result.is_ok());
        assert!(matches!(value, Ok(winsafe::RegistryValue::Dword(0))));
    }
}
