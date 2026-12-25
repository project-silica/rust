//! What this module's parent uses of the `memmap2` crate, which knows only
//! Unix and Windows, over the C library's `mmap`. A file that is only read is
//! mapped from the file service's memory, which all compilers that run share.

use std::ffi::{c_int, c_void};
use std::fs::File;
use std::io;
use std::ops::{Deref, DerefMut};
use std::os::fd::AsRawFd;
use std::ptr::{self, NonNull};

// <sys/mman.h>
const PROT_READ: c_int = 1;
const PROT_WRITE: c_int = 2;
const MAP_PRIVATE: c_int = 1;
const MAP_ANONYMOUS: c_int = 8;

unsafe extern "C" {
    fn mmap(
        at: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn mprotect(at: *mut c_void, len: usize, prot: c_int) -> c_int;
    fn munmap(at: *mut c_void, len: usize) -> c_int;
}

/// Memory of this mapping's own. Empty, it is none.
struct Mapping {
    at: NonNull<u8>,
    len: usize,
}

// SAFETY: it is memory like a `Box<[u8]>`'s.
unsafe impl Send for Mapping {}
// SAFETY: as above.
unsafe impl Sync for Mapping {}

impl Mapping {
    fn new(len: usize, prot: c_int, flags: c_int, fd: c_int) -> io::Result<Mapping> {
        if len == 0 {
            return Ok(Mapping { at: NonNull::dangling(), len });
        }
        // SAFETY: new memory, wherever there is room.
        let at = unsafe { mmap(ptr::null_mut(), len, prot, flags, fd, 0) };
        match NonNull::new(at.cast::<u8>()) {
            Some(at) if at.as_ptr().addr() != usize::MAX => Ok(Mapping { at, len }),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        if self.len != 0 {
            // SAFETY: mapped by `new`, and nobody uses it any more.
            unsafe { munmap(self.at.as_ptr().cast(), self.len) };
        }
    }
}

impl Deref for Mapping {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: mapped to be read for as long as this lives.
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}

pub(super) struct MmapOptions;

impl MmapOptions {
    pub(super) fn new() -> MmapOptions {
        MmapOptions
    }

    /// # Safety
    ///
    /// The file must not change for as long as it is mapped.
    pub(super) unsafe fn map_copy_read_only(&self, file: &File) -> io::Result<Mmap> {
        let len =
            usize::try_from(file.metadata()?.len()).map_err(|_| io::ErrorKind::OutOfMemory)?;
        Mapping::new(len, PROT_READ, MAP_PRIVATE, file.as_raw_fd()).map(Mmap)
    }
}

pub(super) struct Mmap(Mapping);

impl Deref for Mmap {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

pub(super) struct MmapMut(Mapping);

impl MmapMut {
    pub(super) fn map_anon(len: usize) -> io::Result<MmapMut> {
        Mapping::new(len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1).map(MmapMut)
    }

    pub(super) fn flush(&self) -> io::Result<()> {
        Ok(())
    }

    pub(super) fn make_read_only(self) -> io::Result<Mmap> {
        // SAFETY: this mapping's own memory, which is only read from here on.
        if self.0.len != 0
            && unsafe { mprotect(self.0.at.as_ptr().cast(), self.0.len, PROT_READ) } != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Mmap(self.0))
    }
}

impl Deref for MmapMut {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl DerefMut for MmapMut {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: mapped to be written, and borrowed for as long.
        unsafe { std::slice::from_raw_parts_mut(self.0.at.as_ptr(), self.0.len) }
    }
}
