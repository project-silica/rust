//! Platform abstraction layer for Silica.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod abi;

use crate::io;

pub fn unsupported<T>() -> io::Result<T> {
    Err(unsupported_err())
}

pub fn unsupported_err() -> io::Error {
    io::Error::UNSUPPORTED_PLATFORM
}

pub fn abort_internal() -> ! {
    unsafe { abi::abort() }
}

/// Convert a `__silica_sys_*` direct errno return (`0` on success, positive errno on error).
#[inline]
pub fn cvt_errno(rc: i32) -> io::Result<()> {
    if rc == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(rc)) }
}

// SAFETY: must be called only once during runtime initialization.
pub unsafe fn init(argc: isize, argv: *const *const u8, _sigpipe: u8) {
    unsafe {
        crate::sys::args::init(argc, argv);
    }
}

// SAFETY: must be called only once during runtime cleanup.
pub unsafe fn cleanup() {
    unsafe {
        crate::sys::thread_local::destructors::run();
    }
}
