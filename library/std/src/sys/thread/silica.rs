use crate::ffi::{CStr, c_void};
use crate::num::NonZero;
use crate::sys::pal::abi;
use crate::thread::ThreadInit;
use crate::time::Duration;
use crate::{io, mem, ptr};

// Silica's `mlibc` sysdeps adapts default thread stacks to available Untyped
// memory (64 KiB on small sandboxes, 512 KiB / 2 MiB on larger ones). Keep
// `DEFAULT_MIN_STACK_SIZE` at 64 KiB so small sandboxes don't OOM when callers
// don't request a larger stack.
pub const DEFAULT_MIN_STACK_SIZE: usize = 64 * 1024;

pub struct Thread {
    id: abi::pthread_t,
}

unsafe impl Send for Thread {}
unsafe impl Sync for Thread {}

impl Thread {
    pub unsafe fn new(stack: usize, init: Box<ThreadInit>) -> io::Result<Thread> {
        let mut attr = abi::pthread_attr_t { heap_ptr: ptr::null_mut() };
        let rc = unsafe { abi::pthread_attr_init(&mut attr) };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc));
        }

        // Only override stack size when caller explicitly asks for > 64 KiB;
        // otherwise let mlibc's adaptive stack sizer pick for this sandbox.
        if stack > DEFAULT_MIN_STACK_SIZE {
            let stack = stack.max(DEFAULT_MIN_STACK_SIZE);
            let _ = unsafe { abi::pthread_attr_setstacksize(&mut attr, stack) };
        }

        let data = Box::into_raw(init) as *mut c_void;
        let mut id: abi::pthread_t = ptr::null_mut();
        let rc = unsafe { abi::pthread_create(&mut id, &attr, thread_start, data) };
        unsafe {
            abi::pthread_attr_destroy(&mut attr);
        }

        return if rc != 0 {
            unsafe {
                drop(Box::from_raw(data as *mut ThreadInit));
            }
            Err(io::Error::from_raw_os_error(rc))
        } else {
            Ok(Thread { id })
        };

        extern "C" fn thread_start(data: *mut c_void) -> *mut c_void {
            let init = unsafe { Box::from_raw(data as *mut ThreadInit) };
            let rust_start = init.init();
            rust_start();

            unsafe {
                crate::sys::thread_local::destructors::run();
            }
            crate::rt::thread_cleanup();
            ptr::null_mut()
        }
    }

    pub fn join(self) {
        let id = self.id;
        mem::forget(self);
        let rc = unsafe { abi::pthread_join(id, ptr::null_mut()) };
        assert_eq!(rc, 0, "failed to join thread on Silica");
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        unsafe {
            let _ = abi::pthread_detach(self.id);
        }
    }
}

pub fn available_parallelism() -> io::Result<NonZero<usize>> {
    let n = unsafe { abi::__silica_sys_num_cpus() } as usize;
    Ok(NonZero::new(n).unwrap_or(NonZero::<usize>::MIN))
}

pub fn current_os_id() -> Option<u64> {
    let tid = unsafe { abi::__silica_sys_gettid() };
    u64::try_from(tid).ok()
}

pub fn set_name(name: &CStr) {
    unsafe {
        let _ = abi::__silica_sys_thread_setname(0, name.as_ptr());
    }
}

#[inline]
pub fn sleep(dur: Duration) {
    let mut rem_secs = dur.as_secs();
    let nanos = dur.subsec_nanos() as i64;
    if rem_secs == 0 && nanos == 0 {
        return;
    }
    while rem_secs > i64::MAX as u64 {
        unsafe {
            let _ = abi::__silica_sys_sleep(i64::MAX, 0);
        }
        rem_secs -= i64::MAX as u64;
    }
    unsafe {
        let _ = abi::__silica_sys_sleep(rem_secs as i64, nanos);
    }
}

#[inline]
pub fn yield_now() {
    unsafe { abi::__silica_sys_yield() };
}
