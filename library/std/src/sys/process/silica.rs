//! Children launched from an executable the caller prepared, or by name from
//! a directory of programs the caller's own parent gave it to run.
//! A private endpoint per child carries its exit and kernel fault messages.
//! A child reaches the directories its command names and nothing else, and
//! one started by name those of the caller: no service and no scheduling
//! authority passes on from here.

use crate::ffi::OsStr;
use crate::num::NonZero;
use crate::os::fd::{AsRawFd, FromRawFd};
use crate::os::silica::fs::MetadataExt;
use crate::path::{Path, PathBuf};
use crate::process::StdioPipes;
use crate::sync::atomic::{AtomicU32, Ordering};
use crate::sync::{Arc, Mutex};
use crate::sys::pal::{abi, cvt_errno};
use crate::sys::{AsInner, FromInner};
use crate::thread::{Builder, JoinHandle};
use crate::{env, fmt, fs, io};

#[path = "portable.rs"]
mod portable;
pub use portable::{Command, CommandArgs, EnvKey, ExitCode, Stdio};
pub type ChildPipe = crate::sys::pipe::Pipe;

// mlibc's NativeSpawnEx. All pointer fields borrow data only during spawn.
// The zero defaults select the parent's scheduling context and no grants.
#[repr(C)]
#[derive(Default)]
struct Spawn {
    image: *const u8,
    len: usize,
    prepared: u64,
    interp: *const u8,
    interp_len: usize,
    mem_bits: u8,
    aspace_bits: u8,
    space_bits: u8,
    stack_bits: u8,
    isolated: u32,
    id: u64,
    exit_ep: u64,
    fault_ep: u64,
    sched: u64,
    extra: *const u64,
    extra_count: usize,
    grants: *const u8,
    grant_count: usize,
    args: *const u64,
    options: *const u8,
    options_len: usize,
}

// NativeSpawnEx crosses the runtime boundary by pointer. Check the LP64
// layout at compile time, especially the fields carrying authority.
const _: () = {
    use crate::mem::{offset_of, size_of};
    assert!(size_of::<Spawn>() == 136);
    assert!(offset_of!(Spawn, mem_bits) == 40);
    assert!(offset_of!(Spawn, id) == 48);
    assert!(offset_of!(Spawn, exit_ep) == 56);
    assert!(offset_of!(Spawn, fault_ep) == 64);
    assert!(offset_of!(Spawn, sched) == 72);
    assert!(offset_of!(Spawn, grants) == 96);
    assert!(offset_of!(Spawn, options) == 120);
};

// mlibc's NativeCommand, and the NativeBytes and NativeDir in it. mlibc
// checks every string and refuses one no program could be given.
#[repr(C)]
struct Bytes {
    ptr: *const u8,
    len: usize,
}

impl Bytes {
    fn of(bytes: &[u8]) -> Self {
        Self { ptr: bytes.as_ptr(), len: bytes.len() }
    }
}

#[repr(C)]
struct Dir {
    name: Bytes,
    path: Bytes,
    access: u64,
}

#[repr(C)]
struct Start {
    args: *const Bytes,
    arg_count: usize,
    env: *const Bytes,
    env_count: usize,
    dirs: *const Dir,
    dir_count: usize,
    cwd: Bytes,
    modes: u64,
    event: u64,
    all_dirs: u64,
    fds: [i32; 4],
}

const _: () = {
    use crate::mem::{offset_of, size_of};
    assert!(size_of::<Dir>() == 40);
    assert!(size_of::<Start>() == 104);
    assert!(offset_of!(Start, dirs) == 32);
    assert!(offset_of!(Start, cwd) == 48);
    assert!(offset_of!(Start, modes) == 64);
    assert!(offset_of!(Start, fds) == 88);
};

/// An executable loaded once. The children started from it share its code
/// and constants, so each keeps it until it has been destroyed.
#[derive(Clone)]
pub struct Image(Arc<Prepared>);

struct Prepared(u64);

impl Drop for Prepared {
    fn drop(&mut self) {
        // SAFETY: the one owner of the handle, and no child is left that
        // was started from it.
        unsafe { __silica_sys_native_proc_prepare_free(self.0) };
    }
}

impl Image {
    pub fn new(executable: &[u8]) -> io::Result<Self> {
        let mut prepared = 0;
        // SAFETY: borrowed for this call, which copies what it keeps.
        cvt_errno(unsafe {
            __silica_sys_native_proc_load(executable.as_ptr(), executable.len(), &mut prepared)
        })?;
        Ok(Self(Arc::new(Prepared(prepared))))
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let path = crate::path::absolute(path)?;
        let meta = fs::metadata(&path)?;
        let version = [meta.volume(), meta.ino(), meta.len(), meta.modified_ns()];
        let mut programs = PROGRAMS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = programs.iter().position(|(p, v, _)| *p == path && *v == version) {
            let found = programs.remove(at);
            let image = found.2.clone();
            programs.push(found);
            return Ok(image);
        }
        programs.retain(|(p, ..)| *p != path);
        let image = Self::new(&fs::read(&path)?)?;
        if programs.len() == PROGRAMS_KEPT {
            programs.remove(0);
        }
        programs.push((path, version, image.clone()));
        Ok(image)
    }
}

/// A directory of the parent's a command is given.
pub struct DirGrant {
    pub name: String,
    pub path: PathBuf,
    /// As mlibc has it: 0 to read, 1 to change, 2 to run.
    pub access: u64,
}

/// The programs last opened, by path and which file was there. A build
/// starts a few of them, each many times over.
static PROGRAMS: Mutex<Vec<(PathBuf, [u64; 4], Image)>> = Mutex::new(Vec::new());
const PROGRAMS_KEPT: usize = 3;

/// Whether this program may start the one at `path` by its name.
fn may_run(path: &Path) -> io::Result<()> {
    let bytes = path.as_os_str().as_encoded_bytes();
    // SAFETY: borrowed for this call.
    match unsafe { __silica_sys_native_may_run(bytes.as_ptr(), bytes.len()) } {
        abi::ENOTSUP => Err(io::ErrorKind::Unsupported.into()),
        error => cvt_errno(error),
    }
}

unsafe extern "C" {
    fn __silica_sys_native_obj_new(kind: u32, bits: u8, slot: *mut u64) -> u64;
    fn __silica_sys_native_obj_destroy(handle: u64) -> i32;
    fn __silica_sys_native_proc_load(image: *const u8, len: usize, prepared: *mut u64) -> i32;
    fn __silica_sys_native_proc_needs_event(modes: u64, fds: *const i32) -> i32;
    fn __silica_sys_native_may_run(path: *const u8, len: usize) -> i32;
    safe fn __silica_sys_mem_available() -> u64;
    fn __silica_sys_native_proc_prepare_free(prepared: u64) -> i32;
    fn __silica_sys_native_proc_spawn_command(
        spec: *const Spawn,
        command: *const Start,
        handle: *mut u64,
        descriptors: *mut i32,
    ) -> i32;
    fn __silica_sys_native_proc_listen(
        ep: u64,
        event: u64,
        badge: *mut u64,
        label: *mut u64,
        words: *mut u64,
    ) -> i32;
    fn __silica_sys_native_notify_signal(cap: u64) -> i32;
    fn __silica_sys_native_proc_destroy(child: u64) -> i32;
    fn __silica_sys_native_proc_answer_peer_fault(
        child: u64,
        label: u64,
        w0: u64,
        w1: u64,
        w2: u64,
        w3: u64,
    ) -> i32;
    fn __silica_sys_native_raw_recv(
        ep: u64,
        mode: u32,
        ns: u64,
        badge: *mut u64,
        label: *mut u64,
        words: *mut u64,
    ) -> i32;
}

const ENDPOINT: u32 = 6;
const NOTIFICATION: u32 = 7;
const EXIT: u64 = 1;
const FAULT: u64 = 1 << 62;

pub fn getpid() -> u32 {
    // SAFETY: reads only the current process's startup information.
    unsafe { abi::__silica_sys_getpid() as u32 }
}

impl Command {
    pub fn set_image(&mut self, image: Image, memory_bits: u8) {
        self.image = Some((image, memory_bits));
    }

    pub fn grant_dir(&mut self, name: &str, path: PathBuf, access: u64) {
        self.all_dirs = false;
        self.dirs.push(DirGrant { name: name.to_owned(), path, access });
    }

    pub fn grant_all_dirs(&mut self) {
        self.all_dirs = true;
        self.dirs.clear();
    }

    /// The program this command names: at that path, or by that name in the
    /// first directory of `PATH` that has it.
    fn find_program(&self) -> io::Result<Image> {
        let name = Path::new(&self.program);
        if self.program.as_encoded_bytes().contains(&b'/') {
            may_run(name)?;
            return Image::open(name);
        }
        // Without any it is not a matter of where it looks.
        if let Err(e) = may_run(Path::new("/"))
            && e.kind() == io::ErrorKind::Unsupported
        {
            return Err(e);
        }
        let changed = self.env.iter().find(|(name, _)| *name == OsStr::new("PATH"));
        let path = match changed {
            Some((_, value)) => value.map(OsStr::to_os_string),
            None => env::var_os("PATH").filter(|_| !self.env.does_clear()),
        };
        let mut error = io::ErrorKind::NotFound.into();
        for dir in path.iter().flat_map(|path| env::split_paths(path)) {
            let path = dir.join(name);
            match may_run(&path).and_then(|()| Image::open(&path)) {
                Ok(image) => return Ok(image),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
                Err(e) => error = e,
            }
        }
        Err(error)
    }

    /// `name=value` for every variable the child gets.
    fn environment(&self) -> io::Result<Vec<Vec<u8>>> {
        self.env
            .capture()
            .into_iter()
            .map(|(name, value)| {
                // Joined, a name with a "=" would be another name.
                let name = name.as_encoded_bytes();
                if name.is_empty() || name.contains(&b'=') {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                Ok([name, b"=", value.as_encoded_bytes()].concat())
            })
            .collect()
    }

    pub fn spawn(
        &mut self,
        default: Stdio,
        needs_stdin: bool,
    ) -> io::Result<(Process, StdioPipes)> {
        // No raw descriptor ever crosses the boundary. mlibc lends a frame
        // for each pipe, and for each descriptor of this program's that the
        // child is to use it moves the bytes.
        let stdin = if needs_stdin { &default } else { &Stdio::Null };
        let streams = [
            self.stdin.as_ref().unwrap_or(stdin),
            self.stdout.as_ref().unwrap_or(&default),
            self.stderr.as_ref().unwrap_or(&default),
        ];
        let mut modes = 0;
        let mut descriptors = [0, 1, 2, 0];
        for (i, stream) in streams.into_iter().enumerate() {
            match stream {
                Stdio::MakePipe => modes |= 1 << i,
                Stdio::Null => modes |= 1 << (i + 3),
                Stdio::Inherit => {}
                Stdio::ParentStdout => descriptors[i] = 1,
                Stdio::ParentStderr => descriptors[i] = 2,
                Stdio::InheritFile(file) => descriptors[i] = file.as_raw_fd(),
            }
        }
        let (image, mem_bits) = match &self.image {
            Some((image, mem_bits)) => (image.clone(), *mem_bits),
            None => {
                let image = self.find_program()?;
                // The child pays for all it does from this, and gives it
                // back whole when it ends.
                let half = __silica_sys_mem_available() / 2;
                let mem_bits = half.checked_ilog2().ok_or(io::ErrorKind::OutOfMemory)?;
                (image, mem_bits as u8)
            }
        };
        let args: Vec<_> = self.args.iter().map(|a| Bytes::of(a.as_encoded_bytes())).collect();
        let entries = self.environment()?;
        let env: Vec<_> = entries.iter().map(|e| Bytes::of(e)).collect();
        let all_dirs = self.all_dirs || (self.image.is_none() && self.dirs.is_empty());
        let dirs: Vec<_> = self
            .dirs
            .iter()
            .map(|d| Dir {
                name: Bytes::of(d.name.as_bytes()),
                path: Bytes::of(d.path.as_os_str().as_encoded_bytes()),
                access: d.access,
            })
            .collect();
        let cwd = self.cwd.as_ref().map(|path| Bytes::of(path.as_encoded_bytes()));
        // IDs are local to the parent. Never reuse one on overflow.
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let next = || {
            NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n <= i32::MAX as u32).then_some(n + 1)
            })
            .map_err(|_| io::ErrorKind::ResourceBusy)
        };
        let mut id = next()?;
        if id == getpid() {
            id = next()?;
        }
        let endpoint = Object::new(ENDPOINT)?;
        // SAFETY: the first three of these are read during this call.
        let needs = unsafe { __silica_sys_native_proc_needs_event(modes, descriptors.as_ptr()) };
        if needs < 0 {
            return Err(io::Error::from_raw_os_error(-needs));
        }
        let event = (needs != 0).then(|| Object::new(NOTIFICATION)).transpose()?;
        let note = event.as_ref().map_or(0, |object| object.slot);
        let spec = Spawn {
            prepared: image.0.0,
            mem_bits,
            aspace_bits: 17,
            id: id.into(),
            exit_ep: endpoint.slot,
            fault_ep: endpoint.slot,
            ..Spawn::default()
        };
        let start = Start {
            args: args.as_ptr(),
            arg_count: args.len(),
            env: env.as_ptr(),
            env_count: env.len(),
            dirs: dirs.as_ptr(),
            dir_count: dirs.len(),
            cwd: cwd.unwrap_or(Bytes { ptr: crate::ptr::null(), len: 0 }),
            modes,
            event: note,
            all_dirs: all_dirs.into(),
            fds: descriptors,
        };
        let mut handle = 0;
        let mut fds = [-1; 3];
        // SAFETY: mlibc borrows both records and all they point to, which
        // outlive this call, and keeps none of it. The private endpoint and optional notification outlive the child. Both
        // result slots are live and the descriptor array has three entries.
        cvt_errno(unsafe {
            __silica_sys_native_proc_spawn_command(&spec, &start, &mut handle, fds.as_mut_ptr())
        })?;
        let [stdin, stdout, stderr] = fds.map(|fd| {
            // SAFETY: mlibc transfers each nonnegative descriptor once.
            (fd >= 0).then(|| unsafe { ChildPipe::from_raw_fd(fd) })
        });
        let mut process =
            Process { id, state: State::Running(Child { handle, endpoint, _image: image }) };
        if let Some(event) = event {
            // A reader must see EOF even if nobody calls wait, including
            // when the writer faults without closing its stream. Keep
            // exactly one owner of exit, fault and stream notifications.
            let thread = Builder::new().no_hooks().spawn(move || {
                process.receive(true, note)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
            })?;
            process =
                Process { id, state: State::Watching(Watcher { event, thread: Some(thread) }) };
        }
        Ok((process, StdioPipes { stdin, stdout, stderr }))
    }
}

struct Object {
    object: u64,
    slot: u64,
}

impl Object {
    fn new(kind: u32) -> io::Result<Self> {
        let mut slot = 0;
        // SAFETY: the output slot belongs to this invocation.
        let object = unsafe { __silica_sys_native_obj_new(kind, 0, &mut slot) };
        if object == 0 {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        Ok(Self { object, slot })
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: unique owner, after the child has been destroyed.
        unsafe { __silica_sys_native_obj_destroy(self.object) };
    }
}

struct Child {
    handle: u64,
    endpoint: Object,
    // Dropped after the child is destroyed, which `Child::drop` does.
    _image: Image,
}

impl Child {
    fn destroy(&mut self) -> io::Result<()> {
        let handle = crate::mem::take(&mut self.handle);
        if handle == 0 {
            return Ok(());
        }
        // SAFETY: this consumes the unique runtime handle exactly once.
        cvt_errno(unsafe { __silica_sys_native_proc_destroy(handle) })
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        // An unreaped child is backed by this owner's Untyped.
        let _ = self.destroy();
    }
}

struct Watcher {
    event: Object,
    thread: Option<JoinHandle<io::Result<ExitStatus>>>,
}

impl Watcher {
    fn cancel(&self) -> io::Result<()> {
        // SAFETY: the unbadged, parent-only slot is owned until join.
        // The child can only signal data readiness on its badged grant.
        cvt_errno(unsafe { __silica_sys_native_notify_signal(self.event.slot) })
    }

    fn join(&mut self) -> io::Result<ExitStatus> {
        let thread = self.thread.take().ok_or_else(|| io::Error::from_raw_os_error(abi::EIO))?;
        thread.join().map_err(|_| io::Error::from_raw_os_error(abi::EIO))?
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        if self.thread.is_some() {
            let _ = self.cancel();
            let _ = self.join();
        }
    }
}

enum State {
    Running(Child),
    Watching(Watcher),
    Ended(ExitStatus),
    Lost,
}

pub struct Process {
    id: u32,
    state: State,
}

impl Process {
    pub fn id(&self) -> u32 {
        self.id
    }

    fn finish(&mut self, status: ExitStatus) -> io::Result<ExitStatus> {
        if let State::Running(mut child) = crate::mem::replace(&mut self.state, State::Lost) {
            child.destroy()?;
        }
        self.state = State::Ended(status);
        Ok(status)
    }

    pub fn kill(&mut self) -> io::Result<()> {
        if self.try_wait()?.is_none() {
            if let State::Watching(watcher) = &self.state {
                watcher.cancel()?;
                self.wait()?;
            } else {
                self.finish(ExitStatus::Killed)?;
            }
        }
        Ok(())
    }

    fn receive(&mut self, block: bool, note: u64) -> io::Result<Option<ExitStatus>> {
        let child = match &mut self.state {
            State::Watching(watcher) => {
                if !block && watcher.thread.as_ref().is_some_and(|t| !t.is_finished()) {
                    return Ok(None);
                }
                let result = watcher.join();
                self.state = State::Lost;
                return self.finish(result?).map(Some);
            }
            State::Ended(status) => return Ok(Some(*status)),
            State::Lost => return Err(io::Error::from_raw_os_error(abi::EIO)),
            State::Running(child) => child,
        };
        loop {
            let (mut badge, mut label, mut words) = (0, 0, [0; 4]);
            // SAFETY: the owned endpoint stays live. The receive ABI
            // writes a badge, label and at most four message words.
            let rc = unsafe {
                if note != 0 {
                    __silica_sys_native_proc_listen(
                        child.endpoint.slot,
                        note,
                        &mut badge,
                        &mut label,
                        words.as_mut_ptr(),
                    )
                } else {
                    __silica_sys_native_raw_recv(
                        child.endpoint.slot,
                        block.into(),
                        0,
                        &mut badge,
                        &mut label,
                        words.as_mut_ptr(),
                    )
                }
            };
            if note != 0 && rc == abi::ECANCELED {
                return self.finish(ExitStatus::Killed).map(Some);
            }
            if !block && rc == abi::EAGAIN {
                return Ok(None);
            }
            cvt_errno(rc)?;
            let status = if badge == u64::from(self.id) && label == EXIT {
                ExitStatus::Exited(words[0] as i32)
            } else if badge == (FAULT | u64::from(self.id)) {
                // SAFETY: the message came from this child's private fault endpoint.
                let handled = unsafe {
                    __silica_sys_native_proc_answer_peer_fault(
                        child.handle,
                        label,
                        words[0],
                        words[1],
                        words[2],
                        words[3],
                    )
                };
                if handled != 0 {
                    if !block {
                        return Ok(None);
                    }
                    continue;
                }
                ExitStatus::Faulted
            } else {
                return Err(io::ErrorKind::InvalidData.into());
            };
            return self.finish(status).map(Some);
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.receive(true, 0)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.receive(false, 0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitStatus {
    Exited(i32),
    Killed,
    Faulted,
}

impl Default for ExitStatus {
    fn default() -> Self {
        Self::Exited(0)
    }
}

impl ExitStatus {
    pub fn exit_ok(&self) -> Result<(), ExitStatusError> {
        if *self == Self::Exited(0) { Ok(()) } else { Err(ExitStatusError(*self)) }
    }

    pub fn code(&self) -> Option<i32> {
        if let Self::Exited(code) = *self { Some(code) } else { None }
    }
}

impl fmt::Display for ExitStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited(code) => write!(f, "exit status: {code}"),
            Self::Killed => f.write_str("child destroyed by parent"),
            Self::Faulted => f.write_str("unhandled child fault"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExitStatusError(ExitStatus);

impl From<ExitStatusError> for ExitStatus {
    fn from(error: ExitStatusError) -> Self {
        error.0
    }
}

impl ExitStatusError {
    pub fn code(self) -> Option<NonZero<i32>> {
        self.0.code().and_then(NonZero::new)
    }
}

pub fn output(cmd: &mut Command) -> io::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let child = crate::process::Child::from_inner(cmd.spawn(Stdio::MakePipe, false)?);
    let out = child.wait_with_output()?;
    Ok((*out.status.as_inner(), out.stdout, out.stderr))
}

pub fn read_output(
    out: ChildPipe,
    stdout: &mut Vec<u8>,
    err: ChildPipe,
    stderr: &mut Vec<u8>,
) -> io::Result<()> {
    let mut fds = [&out, &err].map(|pipe| abi::SilicaPollfdAbi {
        fd: pipe.as_raw_fd(),
        events: abi::POLLIN,
        revents: 0,
    });
    let mut buf = [0; 4096];
    let dest = [stdout, stderr];
    loop {
        let mut ready = 0;
        // SAFETY: both pipe descriptors and the writable poll records
        // remain valid until the wait returns.
        cvt_errno(unsafe { abi::__silica_sys_poll(fds.as_mut_ptr(), fds.len(), -1, &mut ready) })?;
        // Drain at most one chunk per ready stream per pass. A hangup
        // can still have unread bytes. Only a zero-length read is EOF.
        for (i, pipe) in [&out, &err].into_iter().enumerate() {
            if fds[i].revents == 0 {
                continue;
            }
            let n = pipe.read(&mut buf)?;
            if n == 0 {
                let other = 1 - i;
                [&out, &err][other].read_to_end(dest[other])?;
                return Ok(());
            }
            dest[i].try_reserve(n).map_err(|_| io::ErrorKind::OutOfMemory)?;
            dest[i].extend_from_slice(&buf[..n]);
        }
    }
}
