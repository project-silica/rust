use crate::ffi::c_void;
use crate::sys::pal::abi;

pub fn fill_bytes(bytes: &mut [u8]) {
    if bytes.is_empty() {
        return;
    }
    let rc =
        unsafe { abi::__silica_sys_getentropy(bytes.as_mut_ptr() as *mut c_void, bytes.len()) };
    assert_eq!(rc, 0, "failed to generate random data on Silica");
}
