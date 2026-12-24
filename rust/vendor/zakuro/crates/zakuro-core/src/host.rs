//! where the host runs this program

/// keeps this program off the slow cores of a host that has two kinds, and off the slow clocks Windows gives hidden ones,
/// or lets the host choose again, says how many fast cores it runs on, none where they're all alike or the host won't tell
#[cfg(windows)]
pub fn fast_cores(on: bool) -> Option<usize> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetSystemCpuSetInformation(out: *mut u8, size: u32, needed: *mut u32, process: isize, flags: u32) -> i32;
        fn SetProcessDefaultCpuSets(process: isize, ids: *const u32, count: u32) -> i32;
        fn SetProcessInformation(process: isize, class: i32, value: *const [u32; 3], size: u32) -> i32;
    }
    const POWER_THROTTLING: i32 = 4;
    const EXECUTION_SPEED: u32 = 1;
    // safe bc the process is this one and every buffer is as long as said
    unsafe {
        let process = GetCurrentProcess();
        // version, what's chosen here and what's on, so never throttled, or none of it chosen here
        let throttling = [1, if on { EXECUTION_SPEED } else { 0 }, 0];
        SetProcessInformation(process, POWER_THROTTLING, &throttling, 12);
        if !on {
            SetProcessDefaultCpuSets(process, std::ptr::null(), 0);
            return None;
        }
        let mut size = 0;
        GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut size, process, 0);
        let mut sets = vec![0u8; size as usize];
        if GetSystemCpuSetInformation(sets.as_mut_ptr(), size, &mut size, process, 0) == 0 {
            return None;
        }
        let fast = fastest(&sets)?;
        (SetProcessDefaultCpuSets(process, fast.as_ptr(), fast.len() as u32) != 0).then_some(fast.len())
    }
}

#[cfg(not(windows))]
pub fn fast_cores(_on: bool) -> Option<usize> {
    None
}

/// the ids of the fastest kind of core among SYSTEM_CPU_SET_INFORMATION records, none when there's one kind
fn fastest(mut sets: &[u8]) -> Option<Vec<u32>> {
    let mut cores = Vec::new();
    while let Some(size) = sets.get(..4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).filter(|&size| size >= 20) {
        let Some(set) = sets.get(..size) else { break };
        cores.push((set[18], u32::from_le_bytes(set[8..12].try_into().unwrap())));
        sets = &sets[size..];
    }
    let (slow, fast) = (cores.iter().map(|core| core.0).min()?, cores.iter().map(|core| core.0).max()?);
    (slow != fast).then(|| cores.iter().filter(|core| core.0 == fast).map(|core| core.1).collect())
}

#[cfg(test)]
mod tests {
    use super::fastest;

    #[test]
    fn the_fast_kind_of_core_is_picked() {
        let set = |id: u32, class: u8| {
            let mut out = vec![0; 32];
            out[0] = 32;
            out[8..12].copy_from_slice(&id.to_le_bytes());
            out[18] = class;
            out
        };
        assert_eq!(fastest(&[set(256, 1), set(257, 1), set(258, 0)].concat()), Some(vec![256, 257]));
        assert_eq!(fastest(&[set(256, 0), set(257, 0)].concat()), None);
        assert_eq!(fastest(&[]), None);
        assert_eq!(fastest(&set(256, 1)[..20]), None);
    }
}
