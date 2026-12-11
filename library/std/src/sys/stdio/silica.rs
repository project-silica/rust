use crate::ffi::c_void;
use crate::io;
use crate::sys::pal::{abi, cvt_errno};

pub const STDIN_BUF_SIZE: usize = crate::sys::io::DEFAULT_BUF_SIZE;

pub struct Stdin;
pub struct Stdout;
pub struct Stderr;

impl Stdin {
    pub const fn new() -> Stdin {
        Stdin
    }
}

impl io::Read for Stdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        let rc = unsafe {
            abi::__silica_sys_read(
                abi::STDIN_FILENO,
                buf.as_mut_ptr() as *mut c_void,
                buf.len(),
                &mut n,
            )
        };
        cvt_errno(rc)?;
        Ok(n as usize)
    }
}

impl Stdout {
    pub const fn new() -> Stdout {
        Stdout
    }
}

impl io::Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        let rc = unsafe {
            abi::__silica_sys_write(
                abi::STDOUT_FILENO,
                buf.as_ptr() as *const c_void,
                buf.len(),
                &mut n,
            )
        };
        cvt_errno(rc)?;
        Ok(n as usize)
    }

    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Stderr {
    pub const fn new() -> Stderr {
        Stderr
    }
}

impl io::Write for Stderr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        let rc = unsafe {
            abi::__silica_sys_write(
                abi::STDERR_FILENO,
                buf.as_ptr() as *const c_void,
                buf.len(),
                &mut n,
            )
        };
        cvt_errno(rc)?;
        Ok(n as usize)
    }

    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn panic_output() -> Option<impl io::Write> {
    Some(Stderr::new())
}

pub fn is_ebadf(err: &io::Error) -> bool {
    err.raw_os_error() == Some(abi::EBADF)
}
