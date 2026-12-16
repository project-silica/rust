use crate::ffi::c_void;
use crate::mem;
use crate::sys::pal::abi;

pub type Key = abi::pthread_key_t;

#[inline]
pub fn create(dtor: Option<unsafe extern "C" fn(*mut u8)>) -> Key {
    let mut key: Key = 0;
    if unsafe { abi::pthread_key_create(&mut key, mem::transmute(dtor)) } != 0 {
        rtabort!("out of TLS keys");
    }
    key
}

#[cold]
fn fail() -> ! {
    rtabort!("Unexpected TLS failure")
}

#[inline]
pub unsafe fn set(key: Key, value: *mut u8) {
    let r = unsafe { abi::pthread_setspecific(key, value as *const c_void) };
    if r != 0 {
        fail()
    }
}

#[inline]
#[cfg(any(not(target_thread_local), test))]
pub unsafe fn get(key: Key) -> *mut u8 {
    unsafe { abi::pthread_getspecific(key) as *mut u8 }
}

#[inline]
pub unsafe fn destroy(key: Key) {
    let r = unsafe { abi::pthread_key_delete(key) };
    if r != 0 {
        fail()
    }
}
