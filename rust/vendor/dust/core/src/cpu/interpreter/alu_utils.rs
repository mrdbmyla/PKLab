mod shifts_common;

// TODO: The specialized x86 handlers have very questionable usefulness, maybe they should be
// scrapped.
// Obscure bugs this has caused so far: 2
// The AArch64 ones are gone: they compared the whole register a shift amount came in, and only its
// low byte counts.
cfg_if::cfg_if! {
    if #[cfg(any(target_arch = "x86_64", target_arch = "x86"))] {
        mod x86;
        pub use x86::*;
    } else {
        mod all;
        pub use all::*;
    }
}

#[cfg(all(test, any(target_arch = "x86_64", target_arch = "x86")))]
mod all;
#[cfg(all(test, any(target_arch = "x86_64", target_arch = "x86")))]
mod tests;
