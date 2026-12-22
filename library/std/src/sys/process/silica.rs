//! Children launched from an immutable image supplied by the caller.
//! A private endpoint per child carries its exit and kernel fault messages.
//! No namespace, service grants or scheduling authority are minted here.

use crate::num::NonZero;
use crate::os::fd::{AsRawFd, FromRawFd};
use crate::process::StdioPipes;
use crate::sync::atomic::{AtomicU32, Ordering};
use crate::sys::pal::{abi, cvt_errno};
use crate::sys::{AsInner, FromInner};
use crate::thread::{Builder, JoinHandle};
use crate::{fmt, io};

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

unsafe extern "C" {
    fn __silica_sys_native_obj_new(kind: u32, bits: u8, slot: *mut u64) -> u64;
    fn __silica_sys_native_obj_destroy(handle: u64) -> i32;
    fn __silica_sys_native_proc_spawn_stdio(
        spec: *const Spawn,
        handle: *mut u64,
        modes: u64,
        event: u64,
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
const PIPE_MASK: u64 = 0b111;
const EXIT: u64 = 1;
const FAULT: u64 = 1 << 62;
const OPTIONS_MAX: usize = 4096 - 2560 - 2;

pub fn getpid() -> u32 {
    // SAFETY: reads only the current process's startup information.
    unsafe { abi::__silica_sys_getpid() as u32 }
}

// Startup options also name capabilities. Keep all data out of that
// grammar, including whitespace, equals signs, empty arguments and bytes
// outside UTF-8. mlibc decodes the record after grant initialization.
fn word(out: &mut Vec<u8>, tag: u8, parts: &[&[u8]]) -> io::Result<()> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    if out.len() > OPTIONS_MAX - 2 {
        return Err(io::Error::from_raw_os_error(abi::E2BIG));
    }
    out.extend([b' ', tag]);
    for part in parts {
        if part.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if part.len() > OPTIONS_MAX.saturating_sub(out.len()) / 2 {
            return Err(io::Error::from_raw_os_error(abi::E2BIG));
        }
        for &b in *part {
            out.extend([HEX[(b >> 4) as usize], HEX[(b & 15) as usize]]);
        }
    }
    Ok(())
}

impl Command {
    pub fn set_image(&mut self, image: crate::sync::Arc<[u8]>, memory_bits: u8) {
        self.image = Some((image, memory_bits));
    }

    fn startup(&self) -> io::Result<Vec<u8>> {
        let mut out = b"command-v1".to_vec();
        for arg in &self.args {
            word(&mut out, b'a', &[arg.as_encoded_bytes()])?;
        }
        for (key, value) in self.env.capture() {
            let name = key.as_encoded_bytes();
            if name.is_empty() || name.contains(&b'=') {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            word(&mut out, b'e', &[name, b"=", value.as_encoded_bytes()])?;
        }
        Ok(out)
    }

    pub fn spawn(
        &mut self,
        default: Stdio,
        needs_stdin: bool,
    ) -> io::Result<(Process, StdioPipes)> {
        if self.cwd.is_some() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        // No raw descriptor ever crosses the boundary. mlibc lends a
        // frame for each pipe and verifies the inherited destinations.
        let stdin = if needs_stdin { &default } else { &Stdio::Null };
        let streams = [
            self.stdin.as_ref().unwrap_or(stdin),
            self.stdout.as_ref().unwrap_or(&default),
            self.stderr.as_ref().unwrap_or(&default),
        ];
        let mut modes = 0;
        for (i, stream) in streams.into_iter().enumerate() {
            match (i, stream) {
                (_, Stdio::MakePipe) => modes |= 1 << i,
                (_, Stdio::Null) => modes |= 1 << (i + 3),
                (_, Stdio::Inherit) | (1, Stdio::ParentStdout) | (2, Stdio::ParentStderr) => {}
                _ => return Err(io::ErrorKind::Unsupported.into()),
            }
        }
        let (image, mem_bits) = self.image.as_ref().ok_or(io::ErrorKind::Unsupported)?;
        let options = self.startup()?;
        if image.is_empty() {
            return Err(io::Error::from_raw_os_error(abi::ENOEXEC));
        }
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
        let event = (modes & PIPE_MASK != 0).then(|| Object::new(NOTIFICATION)).transpose()?;
        let note = event.as_ref().map_or(0, |object| object.slot);
        let spec = Spawn {
            image: image.as_ptr(),
            len: image.len(),
            mem_bits: *mem_bits,
            aspace_bits: 17,
            id: id.into(),
            exit_ep: endpoint.slot,
            fault_ep: endpoint.slot,
            options: options.as_ptr(),
            options_len: options.len(),
            ..Spawn::default()
        };
        let mut handle = 0;
        let mut fds = [-1; 3];
        // SAFETY: mlibc borrows the spawn data for this call. The private
        // endpoint and optional notification outlive the child. Both
        // result slots are live and the descriptor array has three entries.
        cvt_errno(unsafe {
            __silica_sys_native_proc_spawn_stdio(&spec, &mut handle, modes, note, fds.as_mut_ptr())
        })?;
        let [stdin, stdout, stderr] = fds.map(|fd| {
            // SAFETY: mlibc transfers each nonnegative descriptor once.
            (fd >= 0).then(|| unsafe { ChildPipe::from_raw_fd(fd) })
        });
        let mut process = Process { id, state: State::Running(Child { handle, endpoint }) };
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
