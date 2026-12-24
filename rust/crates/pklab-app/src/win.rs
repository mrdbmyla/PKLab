#![allow(unsafe_code)]
use std::io;
use std::sync::{Mutex, PoisonError};
use winsafe::prelude::*;
use winsafe::{co, guard::DestroyIconGuard, HWND};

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
