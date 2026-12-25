use crate::ffi::{OsStr, OsString, c_void};
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, SeekFrom};
use crate::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd, RawFd};
use crate::path::{Component, Path, PathBuf};
use crate::sync::Arc;
use crate::sys::fd::FileDesc;
pub use crate::sys::fs::common::{Dir, remove_dir_all};
use crate::sys::helpers::run_path_with_cstr;
use crate::sys::pal::{abi, cvt_errno, unsupported};
use crate::sys::time::{SystemTime, UNIX_EPOCH};
use crate::sys::{AsInner, FromInner, IntoInner};
use crate::{env, fmt, fs, ptr};

#[derive(Debug)]
pub struct File(FileDesc);

impl File {
    fn raw_fd(&self) -> i32 {
        self.0.as_raw_fd()
    }
}

impl AsInner<FileDesc> for File {
    #[inline]
    fn as_inner(&self) -> &FileDesc {
        &self.0
    }
}

impl IntoInner<FileDesc> for File {
    #[inline]
    fn into_inner(self) -> FileDesc {
        self.0
    }
}

impl FromInner<FileDesc> for File {
    #[inline]
    fn from_inner(file_desc: FileDesc) -> Self {
        Self(file_desc)
    }
}

impl AsFd for File {
    #[inline]
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl AsRawFd for File {
    #[inline]
    fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

impl IntoRawFd for File {
    #[inline]
    fn into_raw_fd(self) -> RawFd {
        self.0.into_raw_fd()
    }
}

impl FromRawFd for File {
    #[inline]
    unsafe fn from_raw_fd(raw_fd: RawFd) -> Self {
        unsafe { Self(FileDesc::from_raw_fd(raw_fd)) }
    }
}

impl From<OwnedFd> for File {
    #[inline]
    fn from(fd: OwnedFd) -> Self {
        Self(FileDesc::from_inner(fd))
    }
}

#[derive(Clone)]
pub struct FileAttr {
    stat: abi::SilicaStatAbi,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FilePermissions {
    readonly: bool,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct FileTimes {
    accessed: Option<SystemTime>,
    modified: Option<SystemTime>,
}

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct FileType {
    is_dir: bool,
    is_file: bool,
}

#[derive(Clone, Debug)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
}

#[derive(Debug)]
pub struct DirBuilder {}

pub struct ReadDir {
    fd: i32,
    root: Arc<PathBuf>,
    buf: Vec<u8>,
    pos: usize,
    limit: usize,
    done: bool,
}

impl Drop for ReadDir {
    fn drop(&mut self) {
        unsafe {
            let _ = abi::__silica_sys_close(self.fd);
        }
    }
}

impl fmt::Debug for ReadDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ReadDir").field(&*self.root).finish()
    }
}

pub struct DirEntry {
    root: Arc<PathBuf>,
    name: OsString,
    d_type: u8,
}

impl FileAttr {
    pub fn size(&self) -> u64 {
        self.stat.size
    }

    pub fn volume(&self) -> u64 {
        self.stat.volume
    }

    pub fn ino(&self) -> u64 {
        self.stat.id
    }

    pub fn modified_ns(&self) -> u64 {
        self.stat.modified_ns
    }

    pub fn perm(&self) -> FilePermissions {
        FilePermissions { readonly: self.stat.readonly != 0 }
    }

    pub fn file_type(&self) -> FileType {
        FileType {
            is_dir: self.stat.kind & abi::S_IFMT == abi::S_IFDIR,
            is_file: self.stat.kind & abi::S_IFMT == abi::S_IFREG,
        }
    }

    pub fn modified(&self) -> io::Result<SystemTime> {
        Ok(SystemTime::from_nanos(self.stat.modified_ns))
    }

    pub fn accessed(&self) -> io::Result<SystemTime> {
        unsupported()
    }

    pub fn created(&self) -> io::Result<SystemTime> {
        unsupported()
    }
}

impl FilePermissions {
    pub fn readonly(&self) -> bool {
        self.readonly
    }

    pub fn set_readonly(&mut self, readonly: bool) {
        self.readonly = readonly;
    }
}

impl FileTimes {
    pub fn set_accessed(&mut self, t: SystemTime) {
        self.accessed = Some(t);
    }

    pub fn set_modified(&mut self, t: SystemTime) {
        self.modified = Some(t);
    }

    fn set_on(&self, set: impl FnOnce(u64) -> i32) -> io::Result<()> {
        let Some(modified) = self.modified else {
            return if self.accessed.is_some() { unsupported() } else { Ok(()) };
        };
        let since = modified.sub_time(&UNIX_EPOCH).ok();
        let nanos = since.and_then(|since| u64::try_from(since.as_nanos()).ok());
        cvt_errno(set(nanos.ok_or(io::const_error!(
            io::ErrorKind::InvalidInput,
            "a file's time is from 1970 to 2554",
        ))?))
    }
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.is_dir
    }

    pub fn is_file(&self) -> bool {
        self.is_file
    }

    pub fn is_symlink(&self) -> bool {
        false
    }
}

impl OpenOptions {
    pub fn new() -> OpenOptions {
        OpenOptions {
            read: false,
            write: false,
            append: false,
            truncate: false,
            create: false,
            create_new: false,
        }
    }

    pub fn read(&mut self, read: bool) {
        self.read = read;
    }
    pub fn write(&mut self, write: bool) {
        self.write = write;
    }
    pub fn append(&mut self, append: bool) {
        self.append = append;
    }
    pub fn truncate(&mut self, truncate: bool) {
        self.truncate = truncate;
    }
    pub fn create(&mut self, create: bool) {
        self.create = create;
    }
    pub fn create_new(&mut self, create_new: bool) {
        self.create_new = create_new;
    }

    fn access_mode(&self) -> io::Result<i32> {
        match (self.read, self.write, self.append) {
            (true, false, false) => Ok(abi::O_RDONLY),
            (false, true, false) => Ok(abi::O_WRONLY),
            (true, true, false) => Ok(abi::O_RDWR),
            (false, _, true) => Ok(abi::O_WRONLY | abi::O_APPEND),
            (true, _, true) => Ok(abi::O_RDWR | abi::O_APPEND),
            (false, false, false) => Err(io::Error::from_raw_os_error(abi::EINVAL)),
        }
    }

    fn creation_mode(&self) -> io::Result<i32> {
        match (self.write, self.append) {
            (true, false) => {}
            (false, false) => {
                if self.truncate || self.create || self.create_new {
                    return Err(io::Error::from_raw_os_error(abi::EINVAL));
                }
            }
            (_, true) => {
                if self.truncate && !self.create_new {
                    return Err(io::Error::from_raw_os_error(abi::EINVAL));
                }
            }
        }
        Ok(match (self.create, self.truncate, self.create_new) {
            (false, false, false) => 0,
            (true, false, false) => abi::O_CREAT,
            (false, true, false) => abi::O_TRUNC,
            (true, true, false) => abi::O_CREAT | abi::O_TRUNC,
            (_, _, true) => abi::O_CREAT | abi::O_EXCL,
        })
    }
}

impl File {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<File> {
        let flags = abi::O_CLOEXEC | opts.access_mode()? | opts.creation_mode()?;
        run_path_with_cstr(path, &|cpath| {
            let mut fd: i32 = -1;
            cvt_errno(unsafe {
                abi::__silica_sys_openat(abi::AT_FDCWD, cpath.as_ptr(), flags, 0o666, &mut fd)
            })?;
            Ok(unsafe { File::from_raw_fd(fd) })
        })
    }

    pub fn file_attr(&self) -> io::Result<FileAttr> {
        let mut st = abi::SilicaStatAbi::default();
        cvt_errno(unsafe {
            abi::__silica_sys_stat(
                abi::STAT_TARGET_FD,
                self.raw_fd(),
                crate::ptr::null(),
                0,
                &mut st,
            )
        })?;
        Ok(FileAttr { stat: st })
    }

    pub fn fsync(&self) -> io::Result<()> {
        cvt_errno(unsafe { abi::__silica_sys_fsync(self.raw_fd()) })
    }

    pub fn datasync(&self) -> io::Result<()> {
        self.fsync()
    }

    fn flock(&self, operation: i32) -> io::Result<()> {
        cvt_errno(unsafe { abi::__silica_sys_flock(self.raw_fd(), operation) })
    }

    fn try_flock(&self, operation: i32) -> Result<(), TryLockError> {
        self.flock(operation | abi::LOCK_NB).map_err(|e| match e.kind() {
            io::ErrorKind::WouldBlock => TryLockError::WouldBlock,
            _ => TryLockError::Error(e),
        })
    }

    pub fn lock(&self) -> io::Result<()> {
        self.flock(abi::LOCK_EX)
    }

    pub fn lock_shared(&self) -> io::Result<()> {
        self.flock(abi::LOCK_SH)
    }

    pub fn try_lock(&self) -> Result<(), TryLockError> {
        self.try_flock(abi::LOCK_EX)
    }

    pub fn try_lock_shared(&self) -> Result<(), TryLockError> {
        self.try_flock(abi::LOCK_SH)
    }

    pub fn unlock(&self) -> io::Result<()> {
        self.flock(abi::LOCK_UN)
    }

    pub fn truncate(&self, size: u64) -> io::Result<()> {
        cvt_errno(unsafe { abi::__silica_sys_ftruncate(self.raw_fd(), size) })
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_read(
                self.raw_fd(),
                buf.as_mut_ptr() as *mut c_void,
                buf.len(),
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize> {
        let off = i64::try_from(offset).map_err(|_| io::Error::from_raw_os_error(abi::EINVAL))?;
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_pread(
                self.raw_fd(),
                buf.as_mut_ptr() as *mut c_void,
                buf.len(),
                off,
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn write_at(&self, buf: &[u8], offset: u64) -> io::Result<usize> {
        let off = i64::try_from(offset).map_err(|_| io::Error::from_raw_os_error(abi::EINVAL))?;
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_pwrite(
                self.raw_fd(),
                buf.as_ptr() as *const c_void,
                buf.len(),
                off,
                &mut n,
            )
        })?;
        Ok(n as usize)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        let mut total = 0usize;
        for slice in bufs.iter_mut() {
            if slice.is_empty() {
                continue;
            }
            match self.read(&mut **slice) {
                Ok(0) => break,
                Ok(n) => {
                    total += n;
                    if n < slice.len() {
                        break;
                    }
                }
                Err(_) if total > 0 => return Ok(total),
                Err(e) => return Err(e),
            }
        }
        Ok(total)
    }

    pub fn is_read_vectored(&self) -> bool {
        true
    }

    pub fn read_buf(&self, mut cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        let cap = cursor.capacity();
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_read(
                self.raw_fd(),
                cursor.as_mut().as_mut_ptr() as *mut c_void,
                cap,
                &mut n,
            )
        })?;
        unsafe {
            cursor.advance(n as usize);
        }
        Ok(())
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        let mut n: isize = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_write(self.raw_fd(), buf.as_ptr() as *const c_void, buf.len(), &mut n)
        })?;
        Ok(n as usize)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        let mut total = 0usize;
        for slice in bufs.iter() {
            if slice.is_empty() {
                continue;
            }
            match self.write(&**slice) {
                Ok(0) => break,
                Ok(n) => {
                    total += n;
                    if n < slice.len() {
                        break;
                    }
                }
                Err(_) if total > 0 => return Ok(total),
                Err(e) => return Err(e),
            }
        }
        Ok(total)
    }

    pub fn is_write_vectored(&self) -> bool {
        true
    }

    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn seek(&self, pos: SeekFrom) -> io::Result<u64> {
        let (whence, offset) = match pos {
            SeekFrom::Start(off) => {
                let off =
                    i64::try_from(off).map_err(|_| io::Error::from_raw_os_error(abi::EINVAL))?;
                (abi::SEEK_SET, off)
            }
            SeekFrom::End(off) => (abi::SEEK_END, off),
            SeekFrom::Current(off) => (abi::SEEK_CUR, off),
        };
        let mut new_offset: i64 = 0;
        cvt_errno(unsafe {
            abi::__silica_sys_seek(self.raw_fd(), offset, whence, &mut new_offset)
        })?;
        Ok(new_offset as u64)
    }

    pub fn size(&self) -> Option<io::Result<u64>> {
        match self.file_attr() {
            Ok(attr) if attr.file_type().is_file() => Some(Ok(attr.size())),
            Ok(_) => None,
            Err(err) => Some(Err(err)),
        }
    }

    pub fn tell(&self) -> io::Result<u64> {
        self.seek(SeekFrom::Current(0))
    }

    pub fn duplicate(&self) -> io::Result<File> {
        let mut newfd: i32 = -1;
        cvt_errno(unsafe {
            abi::__silica_sys_fcntl(self.raw_fd(), abi::F_DUPFD_CLOEXEC, 3, &mut newfd)
        })?;
        Ok(unsafe { File::from_raw_fd(newfd) })
    }

    pub fn set_permissions(&self, _perm: FilePermissions) -> io::Result<()> {
        unsupported()
    }

    pub fn set_times(&self, times: FileTimes) -> io::Result<()> {
        times.set_on(|at| unsafe {
            abi::__silica_sys_set_modified(abi::STAT_TARGET_FD, self.raw_fd(), ptr::null(), at)
        })
    }
}

impl DirBuilder {
    pub fn new() -> DirBuilder {
        DirBuilder {}
    }

    pub fn mkdir(&self, p: &Path) -> io::Result<()> {
        run_path_with_cstr(p, &|cpath| {
            cvt_errno(unsafe { abi::__silica_sys_mkdirat(abi::AT_FDCWD, cpath.as_ptr(), 0o777) })
        })
    }
}

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;

    fn next(&mut self) -> Option<io::Result<DirEntry>> {
        const NAME_OFFSET: usize = 19;
        loop {
            if self.pos < self.limit {
                let slice = &self.buf[self.pos..self.limit];
                if slice.len() < NAME_OFFSET + 1 {
                    self.pos = self.limit;
                    continue;
                }
                let reclen = u16::from_ne_bytes([slice[16], slice[17]]) as usize;
                let d_type = slice[18];
                if reclen < NAME_OFFSET + 1 || reclen > slice.len() {
                    self.pos = self.limit;
                    continue;
                }
                let name_bytes = &slice[NAME_OFFSET..reclen];
                let nul = name_bytes.iter().position(|&b| b == 0).unwrap_or(name_bytes.len());
                let raw = &name_bytes[..nul];
                self.pos += reclen;
                if raw == b"." || raw == b".." {
                    continue;
                }
                let name = unsafe { OsString::from_encoded_bytes_unchecked(raw.to_vec()) };
                return Some(Ok(DirEntry { root: Arc::clone(&self.root), name, d_type }));
            }

            if self.done {
                return None;
            }

            let mut bytes_read: usize = 0;
            let rc = unsafe {
                abi::__silica_sys_read_entries(
                    self.fd,
                    self.buf.as_mut_ptr() as *mut c_void,
                    self.buf.len(),
                    &mut bytes_read,
                )
            };
            if rc != 0 {
                self.done = true;
                return Some(Err(io::Error::from_raw_os_error(rc)));
            }
            if bytes_read == 0 {
                self.done = true;
                return None;
            }
            self.pos = 0;
            self.limit = bytes_read;
        }
    }
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    pub fn file_name(&self) -> OsString {
        self.name.clone()
    }

    pub fn metadata(&self) -> io::Result<FileAttr> {
        stat(&self.path())
    }

    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(FileType { is_dir: self.d_type == abi::DT_DIR, is_file: self.d_type == abi::DT_REG })
    }
}

pub fn readdir(p: &Path) -> io::Result<ReadDir> {
    let fd = run_path_with_cstr(p, &|cpath| {
        let mut fd: i32 = -1;
        cvt_errno(unsafe {
            abi::__silica_sys_openat(
                abi::AT_FDCWD,
                cpath.as_ptr(),
                abi::O_RDONLY | abi::O_DIRECTORY | abi::O_CLOEXEC,
                0,
                &mut fd,
            )
        })?;
        Ok(fd)
    })?;
    Ok(ReadDir {
        fd,
        root: Arc::new(p.to_path_buf()),
        buf: vec![0u8; 4096],
        pos: 0,
        limit: 0,
        done: false,
    })
}

pub fn unlink(p: &Path) -> io::Result<()> {
    run_path_with_cstr(p, &|cpath| {
        cvt_errno(unsafe { abi::__silica_sys_unlinkat(abi::AT_FDCWD, cpath.as_ptr(), 0) })
    })
}

fn rename_to(old: &Path, new: &Path, replace: bool) -> io::Result<()> {
    run_path_with_cstr(old, &|cold| {
        run_path_with_cstr(new, &|cnew| {
            cvt_errno(unsafe {
                abi::__silica_sys_renameat(
                    abi::AT_FDCWD,
                    cold.as_ptr(),
                    abi::AT_FDCWD,
                    cnew.as_ptr(),
                    replace as i32,
                )
            })
        })
    })
}

pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    rename_to(old, new, true)
}

pub fn rename_noreplace(old: &Path, new: &Path) -> io::Result<()> {
    rename_to(old, new, false)
}

pub fn set_perm(_p: &Path, _perm: FilePermissions) -> io::Result<()> {
    unsupported()
}

pub fn set_perm_nofollow(_p: &Path, _perm: FilePermissions) -> io::Result<()> {
    unsupported()
}

pub fn set_times(p: &Path, times: FileTimes) -> io::Result<()> {
    run_path_with_cstr(p, &|cpath| {
        times.set_on(|at| unsafe {
            abi::__silica_sys_set_modified(abi::STAT_TARGET_PATH, -1, cpath.as_ptr(), at)
        })
    })
}

pub fn set_times_nofollow(p: &Path, times: FileTimes) -> io::Result<()> {
    set_times(p, times)
}

pub fn rmdir(p: &Path) -> io::Result<()> {
    run_path_with_cstr(p, &|cpath| {
        cvt_errno(unsafe {
            abi::__silica_sys_unlinkat(abi::AT_FDCWD, cpath.as_ptr(), abi::AT_REMOVEDIR)
        })
    })
}

pub fn readlink(_p: &Path) -> io::Result<PathBuf> {
    unsupported()
}

pub fn symlink(_original: &Path, _link: &Path) -> io::Result<()> {
    unsupported()
}

pub fn link(_src: &Path, _dst: &Path) -> io::Result<()> {
    unsupported()
}

pub fn stat(p: &Path) -> io::Result<FileAttr> {
    run_path_with_cstr(p, &|cpath| {
        let mut st = abi::SilicaStatAbi::default();
        cvt_errno(unsafe {
            abi::__silica_sys_stat(abi::STAT_TARGET_PATH, abi::AT_FDCWD, cpath.as_ptr(), 0, &mut st)
        })?;
        Ok(FileAttr { stat: st })
    })
}

pub fn lstat(p: &Path) -> io::Result<FileAttr> {
    stat(p)
}

pub fn canonicalize(p: &Path) -> io::Result<PathBuf> {
    let _ = stat(p)?;
    let base = if p.is_absolute() { p.to_path_buf() } else { env::current_dir()?.join(p) };
    let mut parts: Vec<&OsStr> = Vec::new();
    for comp in base.components() {
        match comp {
            Component::RootDir => parts.clear(),
            Component::CurDir => {}
            Component::ParentDir => {
                if parts.pop().is_none() {
                    return Err(io::Error::from_raw_os_error(abi::EACCES));
                }
            }
            Component::Normal(s) => parts.push(s),
            Component::Prefix(_) => {}
        }
    }
    let mut out = PathBuf::from("/");
    for part in parts {
        out.push(part);
    }
    let _ = stat(&out)?;
    Ok(out)
}

pub fn exists(path: &Path) -> io::Result<bool> {
    match stat(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    let mut reader = fs::File::open(from)?;
    let metadata = reader.metadata()?;
    if !metadata.is_file() {
        return Err(crate::sys::fs::common::NOT_FILE_ERROR);
    }
    let mut writer = fs::File::create(to)?;
    let mut copied = 0;
    match unsafe { abi::__silica_sys_copy(reader.as_raw_fd(), writer.as_raw_fd(), &mut copied) } {
        abi::ENOTSUP => io::copy(&mut reader, &mut writer),
        error => cvt_errno(error).map(|()| copied),
    }
}
