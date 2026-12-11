#![allow(dead_code)]

pub use super::common::Args;
use crate::ffi::{CStr, OsString, c_char};
use crate::ptr;
use crate::sync::atomic::{Atomic, AtomicIsize, AtomicPtr, Ordering};

static ARGC: Atomic<isize> = AtomicIsize::new(0);
static ARGV: Atomic<*mut *const u8> = AtomicPtr::new(ptr::null_mut());

pub unsafe fn init(argc: isize, argv: *const *const u8) {
    ARGC.store(argc, Ordering::Relaxed);
    ARGV.store(argv as *mut _, Ordering::Relaxed);
}

pub fn args() -> Args {
    let argc = ARGC.load(Ordering::Relaxed);
    let argv = ARGV.load(Ordering::Relaxed) as *const *const c_char;
    if argc <= 0 || argv.is_null() {
        return Args::new(Vec::new());
    }

    let mut vec = Vec::with_capacity(argc as usize);
    for i in 0..argc {
        let ptr = unsafe { argv.offset(i).read() };
        if ptr.is_null() {
            break;
        }
        let cstr = unsafe { CStr::from_ptr(ptr) };
        let bytes = cstr.to_bytes().to_vec();
        // SAFETY: Silica OsString uses raw bytes encoding (`sys/os_str/bytes.rs`).
        vec.push(unsafe { OsString::from_encoded_bytes_unchecked(bytes) });
    }
    Args::new(vec)
}
