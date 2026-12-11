use core::slice::memchr;

pub use super::common::Env;
use crate::ffi::{CStr, OsStr, OsString};
use crate::io;
use crate::sync::{PoisonError, RwLock};
use crate::sys::helpers::run_with_cstr;
use crate::sys::pal::abi;

static ENV_LOCK: RwLock<()> = RwLock::new(());

fn env_read_lock() -> impl Drop {
    ENV_LOCK.read().unwrap_or_else(PoisonError::into_inner)
}

pub fn env() -> Env {
    let _guard = env_read_lock();
    let mut result = Vec::new();
    unsafe {
        let mut environ = abi::environ;
        if !environ.is_null() {
            while !(*environ).is_null() {
                if let Some(kv) = parse(CStr::from_ptr(*environ).to_bytes()) {
                    result.push(kv);
                }
                environ = environ.add(1);
            }
        }
    }
    return Env::new(result);

    fn parse(input: &[u8]) -> Option<(OsString, OsString)> {
        if input.is_empty() {
            return None;
        }
        let pos = memchr::memchr(b'=', &input[1..]).map(|p| p + 1)?;
        // SAFETY: Silica OsString uses raw bytes encoding.
        unsafe {
            Some((
                OsString::from_encoded_bytes_unchecked(input[..pos].to_vec()),
                OsString::from_encoded_bytes_unchecked(input[pos + 1..].to_vec()),
            ))
        }
    }
}

pub fn getenv(k: &OsStr) -> Option<OsString> {
    run_with_cstr(k.as_encoded_bytes(), &|k| {
        let _guard = env_read_lock();
        let v = unsafe { abi::getenv(k.as_ptr()) };
        if v.is_null() {
            Ok(None)
        } else {
            let bytes = unsafe { CStr::from_ptr(v) }.to_bytes().to_vec();
            // SAFETY: Silica OsString uses raw bytes encoding.
            Ok(Some(unsafe { OsString::from_encoded_bytes_unchecked(bytes) }))
        }
    })
    .ok()
    .flatten()
}

pub unsafe fn setenv(k: &OsStr, v: &OsStr) -> io::Result<()> {
    run_with_cstr(k.as_encoded_bytes(), &|k| {
        run_with_cstr(v.as_encoded_bytes(), &|v| {
            let _guard = ENV_LOCK.write().unwrap_or_else(PoisonError::into_inner);
            if unsafe { abi::setenv(k.as_ptr(), v.as_ptr(), 1) } == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        })
    })
}

pub unsafe fn unsetenv(n: &OsStr) -> io::Result<()> {
    run_with_cstr(n.as_encoded_bytes(), &|nbuf| {
        let _guard = ENV_LOCK.write().unwrap_or_else(PoisonError::into_inner);
        if unsafe { abi::unsetenv(nbuf.as_ptr()) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    })
}
