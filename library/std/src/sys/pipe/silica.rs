use crate::ffi::c_void;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut};
use crate::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd, RawFd};
use crate::sys::fd::FileDesc;
use crate::sys::pal::{abi, cvt_errno};
use crate::sys::{FromInner, IntoInner};

#[derive(Debug)]
pub struct Pipe(FileDesc);

impl AsFd for Pipe {
    #[inline]
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl AsRawFd for Pipe {
    #[inline]
    fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

impl IntoRawFd for Pipe {
    #[inline]
    fn into_raw_fd(self) -> RawFd {
        self.0.into_raw_fd()
    }
}

impl FromRawFd for Pipe {
    #[inline]
    unsafe fn from_raw_fd(raw_fd: RawFd) -> Self {
        unsafe { Self(FromRawFd::from_raw_fd(raw_fd)) }
    }
}

impl IntoInner<OwnedFd> for Pipe {
    #[inline]
    fn into_inner(self) -> OwnedFd {
        self.0.into_inner()
    }
}

impl FromInner<OwnedFd> for Pipe {
    #[inline]
    fn from_inner(owned_fd: OwnedFd) -> Self {
        Self(FromInner::from_inner(owned_fd))
    }
}

pub fn pipe() -> io::Result<(Pipe, Pipe)> {
    let mut fds = [-1i32; 2];
    cvt_errno(unsafe { abi::__silica_sys_pipe(fds.as_mut_ptr(), abi::O_CLOEXEC) })?;
    unsafe { Ok((Pipe::from_raw_fd(fds[0]), Pipe::from_raw_fd(fds[1]))) }
}

impl Pipe {
    pub fn try_clone(&self) -> io::Result<Self> {
        let mut newfd: i32 = -1;
        cvt_errno(unsafe {
            abi::__silica_sys_dup(self.0.as_raw_fd(), abi::O_CLOEXEC, &mut newfd)
        })?;
        Ok(unsafe { Pipe::from_raw_fd(newfd) })
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_read(
                self.0.as_raw_fd(),
                buf.as_mut_ptr() as *mut c_void,
                buf.len(),
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn read_buf(&self, mut buf: BorrowedCursor<'_, u8>) -> io::Result<()> {
        let cap = buf.capacity();
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_read(
                self.0.as_raw_fd(),
                buf.as_mut().as_mut_ptr() as *mut c_void,
                cap,
                &mut n,
            )
        })?;
        // SAFETY: kernel/sysdeps initialized `n` bytes in `buf.as_mut()`.
        unsafe {
            buf.advance(n as usize);
        }
        Ok(())
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        let buf = bufs.iter_mut().find(|b| !b.is_empty()).map_or(&mut [][..], |b| &mut **b);
        self.read(buf)
    }

    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn read_to_end(&self, buf: &mut Vec<u8>) -> io::Result<usize> {
        struct Reader<'a>(&'a Pipe);
        impl io::Read for Reader<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0.read(buf)
            }
        }
        io::default_read_to_end(&mut Reader(self), buf, None)
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_write(
                self.0.as_raw_fd(),
                buf.as_ptr() as *const c_void,
                buf.len(),
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        let buf = bufs.iter().find(|b| !b.is_empty()).map_or(&[][..], |b| &**b);
        self.write(buf)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }
}
