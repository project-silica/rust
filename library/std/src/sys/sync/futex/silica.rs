use crate::sync::atomic::Atomic;
use crate::sys::pal::abi;
use crate::time::Duration;

pub type Futex = Atomic<Primitive>;
pub type Primitive = u32;

pub type SmallFutex = Atomic<SmallPrimitive>;
pub type SmallPrimitive = u32;

pub fn futex_wait(futex: &Atomic<u32>, expected: u32, timeout: Option<Duration>) -> bool {
    let (has_timeout, secs, nanos) = match timeout {
        Some(dur) => match i64::try_from(dur.as_secs()) {
            Ok(s) => (1, s, dur.subsec_nanos() as i64),
            Err(_) => (1, i64::MAX, 999_999_999),
        },
        None => (0, 0, 0),
    };
    let rc = unsafe {
        abi::__silica_sys_futex_wait(
            futex.as_ptr().cast::<i32>(),
            expected as i32,
            has_timeout,
            secs,
            nanos,
        )
    };
    rc != abi::ETIMEDOUT
}

#[inline]
pub fn futex_wake(futex: &Atomic<u32>) -> bool {
    unsafe {
        abi::__silica_sys_futex_wake(futex.as_ptr().cast::<i32>(), 0);
    }
    // `__silica_sys_futex_wake` does not report a wake count; returning `false`
    // is conservatively sound for `RwLock::wake_writer` (matches Fuchsia/FreeBSD).
    false
}

#[inline]
pub fn futex_wake_all(futex: &Atomic<u32>) {
    unsafe {
        abi::__silica_sys_futex_wake(futex.as_ptr().cast::<i32>(), 1);
    }
}
