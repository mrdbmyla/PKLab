use pklab_play::hunt::GAMES;
use std::path::Path;

const DISK_MARGIN: u64 = 1 << 30;
const CONSOLE_DISK: u64 = 8 << 20;
const CONSOLE_RAM: u64 = 950 << 20;
const GIGA: f64 = (1_u64 << 30) as f64;

fn missing(what: &str, need: u64, free: u64) -> Result<(), String> {
    if free >= need {
        return Ok(());
    }
    let (need, free) = (need as f64 / GIGA, free as f64 / GIGA);
    Err(format!(
        "Pas assez {what} pour le ×4 : {need:.1} Go nécessaires, {free:.1} Go libres"
    ))
}

fn shortage(disk: u64, ram: u64) -> Result<(), String> {
    let games = GAMES as u64;
    let need = games * CONSOLE_DISK + DISK_MARGIN;
    missing("d'espace disque", need, disk)?;
    missing("de mémoire", games * CONSOLE_RAM, ram)
}

#[cfg(windows)]
fn free_disk(base: &Path) -> u64 {
    let mut free = 0;
    let asked = winsafe::GetDiskFreeSpaceEx(base.to_str(), Some(&mut free), None, None);
    asked.map_or(u64::MAX, |()| free)
}

#[cfg(windows)]
fn free_ram() -> u64 {
    let status = winsafe::GlobalMemoryStatusEx();
    status.map_or(u64::MAX, |status| {
        status.ullAvailPhys.min(status.ullAvailPageFile)
    })
}

#[cfg(not(windows))]
fn free_disk(base: &Path) -> u64 {
    let asked = rustix::fs::statvfs(base);
    asked.map_or(u64::MAX, |disk| disk.f_bavail.saturating_mul(disk.f_frsize))
}

#[cfg(any(test, target_os = "linux"))]
fn available(meminfo: &str) -> Option<u64> {
    let line = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?;
    let kilobytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kilobytes.checked_mul(1024)
}

#[cfg(any(test, target_os = "macos"))]
fn mac_available(stats: &str) -> Option<u64> {
    let page_size = stats.lines().find_map(|line| {
        let value = line.split_once("page size of ")?.1;
        value
            .split_once(" bytes")?
            .0
            .parse::<u64>()
            .ok()
            .filter(|size| *size > 0)
    })?;
    let pages = |name: &str| {
        stats
            .lines()
            .find(|line| line.trim().starts_with(name))
            .and_then(|line| line.split_once(':'))
            .and_then(|(_, count)| count.trim().trim_end_matches('.').parse::<u64>().ok())
    };
    let free = pages("Pages free:")?;
    free.checked_add(pages("File-backed pages:")?)?
        .checked_add(pages("Pages purgeable:")?)?
        .checked_mul(page_size)
}

#[cfg(target_os = "linux")]
fn free_ram() -> u64 {
    let read = std::fs::read_to_string("/proc/meminfo").ok();
    read.and_then(|text| available(&text)).unwrap_or(u64::MAX)
}

#[cfg(target_os = "macos")]
fn free_ram() -> u64 {
    std::process::Command::new("/usr/bin/vm_stat")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|stats| mac_available(&stats))
        .unwrap_or(0)
}

pub fn check(base: &Path) -> Result<(), String> {
    shortage(free_disk(base), free_ram())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortage_is_told_like_python() {
        let plenty = 1 << 40;
        assert_eq!(shortage(plenty, plenty), Ok(()));
        let disk = "Pas assez d'espace disque pour le ×4 : 1.0 Go nécessaires, 0.5 Go libres";
        assert_eq!(shortage(1 << 29, 0), Err(disk.into()));
        let error = shortage(plenty, 1 << 30).unwrap_err();
        assert!(error.starts_with("Pas assez de mémoire pour le ×4 : "));
        assert!(error.ends_with(" Go nécessaires, 1.0 Go libres"));
        assert_eq!(shortage(plenty, GAMES as u64 * CONSOLE_RAM), Ok(()));
    }

    #[test]
    fn linux_tells_the_memory_left_in_kilobytes() {
        let text = "MemTotal:       16000 kB\nMemFree:  10 kB\nMemAvailable:    2048 kB\n";
        assert_eq!(available(text), Some(2 << 20));
        for broken in ["", "MemAvailable:", "MemAvailable: x kB", "MemFree: 1 kB"] {
            assert_eq!(available(broken), None, "{broken}");
        }
    }

    #[test]
    fn macos_26_runner_52953955138() {
        let text = concat!(
            "Mach Virtual Memory Statistics: (page size of 16384 bytes)\n",
            "Pages free:                                    50001.\n",
            "Pages inactive:                               150853.\n",
            "Pages speculative:                              9450.\n",
            "Pages purgeable:                                3096.\n",
            "File-backed pages:                            205571.\n",
        );
        assert_eq!(mac_available(text), Some(4_238_016_512));
    }

    #[test]
    fn macos_memory_stats_include_reclaimable_pages() {
        let text = concat!(
            "Mach Virtual Memory Statistics: (page size of 4096 bytes)\n",
            "Pages free: 10.\n",
            "File-backed pages: 5.\n",
            "Pages purgeable: 2.\n",
            "Pages inactive: 3.\n",
            "Pages speculative: 4.\n",
        );
        assert_eq!(mac_available(text), Some(17 * 4096));
    }

    #[test]
    fn file_cache_and_inactive_pages_can_overlap() {
        let stats = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 10.\nPages inactive: 80.\nPages speculative: 5.\nPages purgeable: 6.\n";
        for (cache, expected) in [(120, 136), (20, 36)] {
            let text = format!("{stats}File-backed pages: {cache}.\n");
            assert_eq!(mac_available(&text), Some(expected * 16384));
        }
        assert_eq!(
            mac_available(&format!("{stats}File-backed pages: bad.")),
            None
        );
        assert_eq!(mac_available(stats), None);
        assert_eq!(mac_available("Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 10.\nFile-backed pages: 8.\n"), None);
    }

    #[test]
    fn malformed_macos_memory_stats_are_refused() {
        for broken in [
            "",
            "Mach Virtual Memory Statistics: (page size of x bytes)\nPages free: 1.\nPages inactive: 2.",
            "Mach Virtual Memory Statistics: (page size of 4096 bytes)\nPages free: 1.",
            "Mach Virtual Memory Statistics: (page size of 4096 bytes)\nPages free: 1.\nPages inactive: x.",
            "Mach Virtual Memory Statistics: (page size of 4096 bytes)\nPages free: 1.\nPages inactive: 2.\nPages speculative: x.",
        ] {
            assert_eq!(mac_available(broken), None, "{broken}");
        }
    }

    #[test]
    fn this_computer_answers() {
        assert!((1..u64::MAX).contains(&free_disk(&std::env::temp_dir())));
        assert!((1..u64::MAX).contains(&free_ram()));
    }
}
