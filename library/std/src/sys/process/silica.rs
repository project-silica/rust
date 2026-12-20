//! Children launched from an immutable image supplied by the caller.
//! A private endpoint per child carries its exit and kernel fault messages.
//! No namespace, service grants or scheduling authority are minted here.

use crate::num::NonZero;
use crate::process::StdioPipes;
use crate::sync::atomic::{AtomicU32, Ordering};
use crate::sys::pal::{abi, cvt_errno};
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
    fn __silica_sys_native_proc_spawn_ex(spec: *const Spawn, handle: *mut u64) -> i32;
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
        _needs_stdin: bool,
    ) -> io::Result<(Process, StdioPipes)> {
        // A local descriptor is not a transferable capability. Refuse an
        // unsupported redirect before the executable can have side effects.
        if self.cwd.is_some()
            || !matches!(self.stdin.as_ref().unwrap_or(&default), Stdio::Inherit | Stdio::Null)
            || !matches!(
                self.stdout.as_ref().unwrap_or(&default),
                Stdio::Inherit | Stdio::ParentStdout
            )
            || !matches!(
                self.stderr.as_ref().unwrap_or(&default),
                Stdio::Inherit | Stdio::ParentStderr
            )
        {
            return Err(io::ErrorKind::Unsupported.into());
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
        let mut ep = 0;
        // SAFETY: the output slot is live and belongs to this invocation.
        let object = unsafe { __silica_sys_native_obj_new(ENDPOINT, 0, &mut ep) };
        if object == 0 {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        let endpoint = Endpoint { object, ep };
        let spec = Spawn {
            image: image.as_ptr(),
            len: image.len(),
            mem_bits: *mem_bits,
            aspace_bits: 17,
            id: id.into(),
            exit_ep: ep,
            fault_ep: ep,
            options: options.as_ptr(),
            options_len: options.len(),
            ..Spawn::default()
        };
        let mut handle = 0;
        // SAFETY: all inputs are borrowed for this call. Empty slices
        // have null pointers and zero lengths. The endpoint outlives it.
        cvt_errno(unsafe { __silica_sys_native_proc_spawn_ex(&spec, &mut handle) })?;
        let process = Process { id, state: State::Running(Child { handle, endpoint }) };
        Ok((process, StdioPipes { stdin: None, stdout: None, stderr: None }))
    }
}

struct Endpoint {
    object: u64,
    ep: u64,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        // SAFETY: unique owner, after the child has been destroyed.
        unsafe { __silica_sys_native_obj_destroy(self.object) };
    }
}

struct Child {
    handle: u64,
    endpoint: Endpoint,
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

enum State {
    Running(Child),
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
            self.finish(ExitStatus::Killed)?;
        }
        Ok(())
    }

    fn receive(&mut self, block: bool) -> io::Result<Option<ExitStatus>> {
        let child = match &self.state {
            State::Ended(status) => return Ok(Some(*status)),
            State::Lost => return Err(io::Error::from_raw_os_error(abi::EIO)),
            State::Running(child) => child,
        };
        loop {
            let (mut badge, mut label, mut words) = (0, 0, [0; 4]);
            // SAFETY: the owned endpoint stays live. The receive ABI
            // writes a badge, label and at most four message words.
            let rc = unsafe {
                __silica_sys_native_raw_recv(
                    child.endpoint.ep,
                    block.into(),
                    0,
                    &mut badge,
                    &mut label,
                    words.as_mut_ptr(),
                )
            };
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
        self.receive(true)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.receive(false)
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

pub fn output(_cmd: &mut Command) -> io::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn read_output(_: ChildPipe, _: &mut Vec<u8>, _: ChildPipe, _: &mut Vec<u8>) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
