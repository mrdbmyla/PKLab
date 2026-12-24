#[cold]
#[inline]
const fn cold() {}

#[inline(always)]
#[must_use]
pub const fn likely(condition: bool) -> bool {
    if !condition {
        cold();
    }
    condition
}

#[inline(always)]
#[must_use]
pub const fn unlikely(condition: bool) -> bool {
    if condition {
        cold();
    }
    condition
}
