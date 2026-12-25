//! Native C ABI bindings to Silica's `mlibc` sysroot (`libc.a` + `__silica_sys_*`).
//!
//! Every capability-scoped I/O, filesystem, network, futex, clock, and entropy
//! operation goes directly through `sysdeps/silica` (`__silica_sys_*`), sharing
//! one unified Untyped heap (`malloc`/`free`/`realloc`/`calloc`), one thread/TLS
//! implementation (`pthread_*`), one descriptor table, and one `environ` with C
//! and C++ code linked into the same Silica process.

#![allow(non_camel_case_types, dead_code)]

use crate::ffi::{c_char, c_int, c_void};

// Every value and structure here is also in the headers of Silica's C library,
// whose build compares the two (`build-sysroot --check-abi`).

// ---- Errors -----------------------------------------------------------------

pub const EPERM: i32 = 18;
pub const ENOENT: i32 = 33;
pub const ESRCH: i32 = 13;
pub const EINTR: i32 = 101;
pub const EIO: i32 = 40;
pub const ENXIO: i32 = 106;
pub const E2BIG: i32 = 109;
pub const ENOEXEC: i32 = 110;
pub const EBADF: i32 = 2;
pub const ECHILD: i32 = 111;
pub const EAGAIN: i32 = 10;
pub const ENOMEM: i32 = 6;
pub const EACCES: i32 = 4;
pub const EFAULT: i32 = 100;
pub const EBUSY: i32 = 14;
pub const EEXIST: i32 = 7;
pub const EXDEV: i32 = 45;
pub const ENODEV: i32 = 44;
pub const ENOTDIR: i32 = 35;
pub const EISDIR: i32 = 36;
pub const EINVAL: i32 = 5;
pub const ENFILE: i32 = 43;
pub const EMFILE: i32 = 102;
pub const ENOTTY: i32 = 3;
pub const ETXTBSY: i32 = 108;
pub const EFBIG: i32 = 103;
pub const ENOSPC: i32 = 39;
pub const ESPIPE: i32 = 104;
pub const EROFS: i32 = 42;
pub const EMLINK: i32 = 107;
pub const EPIPE: i32 = 105;
pub const EDOM: i32 = 96;
pub const ERANGE: i32 = 97;
pub const EDEADLK: i32 = 112;
pub const ENAMETOOLONG: i32 = 38;
pub const ENOSYS: i32 = 1;
pub const ENOTEMPTY: i32 = 37;
pub const ELOOP: i32 = 16;
pub const ENOTSOCK: i32 = 80;
pub const EDESTADDRREQ: i32 = 79;
pub const EPROTO: i32 = 82;
pub const EMSGSIZE: i32 = 74;
pub const EPROTOTYPE: i32 = 81;
pub const ENOPROTOOPT: i32 = 84;
pub const EPROTONOSUPPORT: i32 = 83;
pub const ESOCKTNOSUPPORT: i32 = 86;
pub const ENOTSUP: i32 = 15;
pub const EOPNOTSUPP: i32 = ENOTSUP;
pub const EAFNOSUPPORT: i32 = 85;
pub const EADDRINUSE: i32 = 9;
pub const EADDRNOTAVAIL: i32 = 69;
pub const ENETDOWN: i32 = 71;
pub const ENETUNREACH: i32 = 70;
pub const ENETRESET: i32 = 72;
pub const ECONNABORTED: i32 = 68;
pub const ECONNRESET: i32 = 65;
pub const ENOBUFS: i32 = 75;
pub const EISCONN: i32 = 77;
pub const ENOTCONN: i32 = 78;
pub const ETIMEDOUT: i32 = 11;
pub const ECONNREFUSED: i32 = 66;
pub const EHOSTUNREACH: i32 = 73;
pub const EALREADY: i32 = 8;
pub const EINPROGRESS: i32 = 76;
pub const ESTALE: i32 = 12;
pub const EDQUOT: i32 = 17;
pub const EBADMSG: i32 = 41;
pub const ENOLCK: i32 = 113;
pub const ECANCELED: i32 = 114;

// ---- File, clock, and socket constants --------------------------------------

pub const STDIN_FILENO: i32 = 0;
pub const STDOUT_FILENO: i32 = 1;
pub const STDERR_FILENO: i32 = 2;

pub const CLOCK_REALTIME: i32 = 0;
pub const CLOCK_MONOTONIC: i32 = 1;

pub const AT_FDCWD: i32 = -2;
pub const AT_REMOVEDIR: i32 = 0x1;

pub const O_RDONLY: i32 = 0x0001;
pub const O_WRONLY: i32 = 0x0002;
pub const O_RDWR: i32 = 0x0003;
pub const O_CREAT: i32 = 0x0010;
pub const O_EXCL: i32 = 0x0020;
pub const O_TRUNC: i32 = 0x0040;
pub const O_APPEND: i32 = 0x0100;
pub const O_NONBLOCK: i32 = 0x0200;
pub const O_DIRECTORY: i32 = 0x0080;
pub const O_CLOEXEC: i32 = 0x0400;

pub const SEEK_SET: i32 = 0;
pub const SEEK_CUR: i32 = 1;
pub const SEEK_END: i32 = 2;

pub const STAT_TARGET_PATH: i32 = 1;
pub const STAT_TARGET_FD: i32 = 2;

pub const S_IFMT: u32 = 0o170000;
pub const S_IFREG: u32 = 0o100000;
pub const S_IFDIR: u32 = 0o040000;

pub const LOCK_SH: i32 = 1;
pub const LOCK_EX: i32 = 2;
pub const LOCK_NB: i32 = 4;
pub const LOCK_UN: i32 = 8;

pub const F_DUPFD: i32 = 1;
pub const F_DUPFD_CLOEXEC: i32 = 2;

pub const DT_DIR: u8 = 4;
pub const DT_REG: u8 = 8;

pub const AF_UNSPEC: i32 = 0;
pub const AF_INET: i32 = 4;
pub const AF_INET6: i32 = 6;
pub const SOCK_STREAM: i32 = 1;
pub const SOCK_DGRAM: i32 = 2;
pub const SOCK_NONBLOCK: i32 = O_NONBLOCK;
pub const SOCK_CLOEXEC: i32 = O_CLOEXEC;

pub const SOL_SOCKET: i32 = 256;
pub const SO_REUSEADDR: i32 = 9;
pub const SO_ERROR: i32 = 3;
pub const SO_KEEPALIVE: i32 = 4;
pub const SO_LINGER: i32 = 5;
pub const SO_RCVTIMEO: i32 = 8;
pub const SO_SNDTIMEO: i32 = 11;
pub const IPPROTO_IP: i32 = 0;
pub const IPPROTO_TCP: i32 = 6;
pub const IPPROTO_UDP: i32 = 17;
pub const IPPROTO_IPV6: i32 = 41;
pub const IP_TTL: i32 = 1;
pub const IPV6_V6ONLY: i32 = 2;
pub const TCP_NODELAY: i32 = 1;
pub const TCP_KEEPIDLE: i32 = 4;
pub const TCP_KEEPINTVL: i32 = 5;
pub const TCP_KEEPCNT: i32 = 6;

pub const SHUT_RD: i32 = 1;
pub const SHUT_WR: i32 = 2;
pub const SHUT_RDWR: i32 = 3;

pub const MSG_PEEK: i32 = 0x1;
pub const FIONBIO: u64 = 1;

pub const POLLIN: i16 = 0x01;
pub const POLLOUT: i16 = 0x02;
pub const POLLERR: i16 = 0x08;
pub const POLLHUP: i16 = 0x10;

// ---- ABI structs ------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SilicaStatAbi {
    pub volume: u64,
    pub id: u64,
    pub size: u64,
    pub modified_ns: u64,
    pub kind: u32,
    pub readonly: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SilicaPollfdAbi {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SockaddrIn {
    pub sin_family: u16,
    pub sin_port: u16,
    pub sin_addr: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SockaddrIn6 {
    pub sin6_family: u16,
    pub sin6_port: u16,
    pub sin6_flowinfo: u32,
    pub sin6_addr: [u8; 16],
    pub sin6_scope_id: u32,
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct SockaddrStorage {
    pub raw: [u8; 32],
}

impl Default for SockaddrStorage {
    fn default() -> Self {
        Self { raw: [0; 32] }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SilicaDnsAddrAbi {
    pub v6: u8,
    pub _pad: [u8; 7],
    pub addr: [u8; 16],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Timeval {
    pub tv_sec: i64,
    pub tv_usec: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Linger {
    pub l_onoff: i32,
    pub l_linger: i32,
}

/// Matches `struct dirent` header emitted by `__silica_sys_read_entries`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DirentHeader {
    pub d_ino: u64,
    pub d_off: i64,
    pub d_reclen: u16,
    pub d_type: u8,
}

/// Matches `mlibc` `typedef struct __mlibc_thread_data *pthread_t`.
pub type pthread_t = *mut c_void;

/// Matches `mlibc` `typedef __mlibc_uintptr pthread_key_t`.
pub type pthread_key_t = usize;

/// Matches `mlibc` `typedef struct { void *__heap_ptr; } pthread_attr_t`.
#[repr(C)]
pub struct pthread_attr_t {
    pub heap_ptr: *mut c_void,
}

// ---- External symbols provided by mlibc (`libc.a`) --------------------------

unsafe extern "C" {
    // Heap (unified Untyped allocator via mlibc -> __silica_sys_{malloc,free,realloc})
    pub fn malloc(size: usize) -> *mut c_void;
    pub fn calloc(nmemb: usize, size: usize) -> *mut c_void;
    pub fn realloc(ptr: *mut c_void, size: usize) -> *mut c_void;
    pub fn free(ptr: *mut c_void);
    pub fn posix_memalign(memptr: *mut *mut c_void, alignment: usize, size: usize) -> c_int;

    // Process exit / abort / errno
    pub fn exit(status: c_int) -> !;
    pub fn abort() -> !;
    pub fn __errno_location() -> *mut c_int;

    // Environment (shared with C/C++ in mlibc)
    pub static mut environ: *const *const c_char;
    pub fn getenv(name: *const c_char) -> *const c_char;
    pub fn setenv(name: *const c_char, value: *const c_char, overwrite: c_int) -> c_int;
    pub fn unsetenv(name: *const c_char) -> c_int;

    // Threads (shared with C++ std::thread & PT_TLS in mlibc)
    pub fn pthread_attr_init(attr: *mut pthread_attr_t) -> c_int;
    pub fn pthread_attr_destroy(attr: *mut pthread_attr_t) -> c_int;
    pub fn pthread_attr_setstacksize(attr: *mut pthread_attr_t, stacksize: usize) -> c_int;
    pub fn pthread_create(
        thread: *mut pthread_t,
        attr: *const pthread_attr_t,
        start_routine: extern "C" fn(*mut c_void) -> *mut c_void,
        arg: *mut c_void,
    ) -> c_int;
    pub fn pthread_join(thread: pthread_t, retval: *mut *mut c_void) -> c_int;
    pub fn pthread_detach(thread: pthread_t) -> c_int;
    pub fn pthread_key_create(
        key: *mut pthread_key_t,
        destructor: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    pub fn pthread_key_delete(key: pthread_key_t) -> c_int;
    pub fn pthread_getspecific(key: pthread_key_t) -> *mut c_void;
    pub fn pthread_setspecific(key: pthread_key_t, value: *const c_void) -> c_int;

    // Core Silica sysdeps
    pub fn __silica_sys_yield();
    pub fn __silica_sys_getpid() -> i32;
    pub fn __silica_sys_gettid() -> i32;
    pub fn __silica_sys_thread_setname(tid: i32, name: *const c_char) -> i32;
    pub fn __silica_sys_thread_getname(tid: i32, buf: *mut c_char, len: usize) -> i32;
    pub fn __silica_sys_clock_get(clock: i32, secs: *mut i64, nanos: *mut i64) -> i32;
    pub fn __silica_sys_sleep(secs: i64, nanos: i64) -> i32;
    pub fn __silica_sys_getentropy(buf: *mut c_void, len: usize) -> i32;
    pub fn __silica_sys_num_cpus() -> u64;

    // Futex
    pub fn __silica_sys_futex_wait(
        word: *const i32,
        expected: i32,
        has_timeout: i32,
        secs: i64,
        nanos: i64,
    ) -> i32;
    pub fn __silica_sys_futex_wake(word: *const i32, all: i32) -> i32;

    // Capability-confined filesystem and descriptors
    pub fn __silica_sys_openat(
        dirfd: i32,
        path: *const c_char,
        flags: i32,
        mode: u32,
        fd_out: *mut i32,
    ) -> i32;
    pub fn __silica_sys_read(fd: i32, buf: *mut c_void, count: usize, out: *mut isize) -> i32;
    pub fn __silica_sys_pread(
        fd: i32,
        buf: *mut c_void,
        count: usize,
        offset: i64,
        out: *mut isize,
    ) -> i32;
    pub fn __silica_sys_write(fd: i32, buf: *const c_void, count: usize, out: *mut isize) -> i32;
    pub fn __silica_sys_pwrite(
        fd: i32,
        buf: *const c_void,
        count: usize,
        offset: i64,
        out: *mut isize,
    ) -> i32;
    pub fn __silica_sys_seek(fd: i32, offset: i64, whence: i32, new_offset: *mut i64) -> i32;
    pub fn __silica_sys_close(fd: i32) -> i32;
    pub fn __silica_sys_stat(
        target: i32,
        fd: i32,
        path: *const c_char,
        flags: i32,
        out: *mut SilicaStatAbi,
    ) -> i32;
    pub fn __silica_sys_read_entries(
        fd: i32,
        buf: *mut c_void,
        max_size: usize,
        bytes_read: *mut usize,
    ) -> i32;
    pub fn __silica_sys_dup(fd: i32, flags: i32, newfd: *mut i32) -> i32;
    pub fn __silica_sys_fcntl(fd: i32, cmd: i32, arg: i64, result: *mut i32) -> i32;
    pub fn __silica_sys_fsync(fd: i32) -> i32;
    pub fn __silica_sys_copy(from: i32, to: i32, copied: *mut u64) -> i32;
    pub fn __silica_sys_ftruncate(fd: i32, size: u64) -> i32;
    pub fn __silica_sys_mkdirat(dirfd: i32, path: *const c_char, mode: u32) -> i32;
    pub fn __silica_sys_unlinkat(dirfd: i32, path: *const c_char, flags: i32) -> i32;
    pub fn __silica_sys_renameat(
        olddirfd: i32,
        old_path: *const c_char,
        newdirfd: i32,
        new_path: *const c_char,
        replace: i32,
    ) -> i32;
    pub fn __silica_sys_flock(fd: i32, operation: i32) -> i32;
    pub fn __silica_sys_getcwd(buf: *mut c_char, size: usize) -> i32;
    pub fn __silica_sys_chdir(path: *const c_char) -> i32;
    pub fn __silica_sys_pipe(fds: *mut i32, flags: i32) -> i32;

    // Capability-scoped networking and polling
    pub fn __silica_sys_socket(family: i32, ty: i32, protocol: i32, fd_out: *mut i32) -> i32;
    pub fn __silica_sys_bind(fd: i32, addr: *const c_void, addrlen: u32) -> i32;
    pub fn __silica_sys_listen(fd: i32, backlog: i32) -> i32;
    pub fn __silica_sys_accept(
        fd: i32,
        newfd: *mut i32,
        addr: *mut c_void,
        addrlen: *mut u32,
        flags: i32,
    ) -> i32;
    pub fn __silica_sys_connect(fd: i32, addr: *const c_void, addrlen: u32) -> i32;
    pub fn __silica_sys_sendto(
        fd: i32,
        buf: *const c_void,
        len: usize,
        flags: i32,
        addr: *const c_void,
        addrlen: u32,
        out: *mut isize,
    ) -> i32;
    pub fn __silica_sys_recvfrom(
        fd: i32,
        buf: *mut c_void,
        len: usize,
        flags: i32,
        addr: *mut c_void,
        addrlen: *mut u32,
        out: *mut isize,
    ) -> i32;
    pub fn __silica_sys_shutdown(fd: i32, how: i32) -> i32;
    pub fn __silica_sys_sockname(
        fd: i32,
        addr: *mut c_void,
        max_len: u32,
        actual_len: *mut u32,
        of_peer: i32,
    ) -> i32;
    pub fn __silica_sys_getsockopt(
        fd: i32,
        level: i32,
        optname: i32,
        buf: *mut c_void,
        len: *mut u32,
    ) -> i32;
    pub fn __silica_sys_setsockopt(
        fd: i32,
        level: i32,
        optname: i32,
        buf: *const c_void,
        len: u32,
    ) -> i32;
    pub fn __silica_sys_poll(
        fds: *mut SilicaPollfdAbi,
        count: usize,
        timeout_ns: i64,
        num_events: *mut i32,
    ) -> i32;
    pub fn __silica_sys_ioctl(fd: i32, request: u64, arg: *mut c_void, result: *mut i32) -> i32;
    pub fn __silica_sys_dns_lookup(
        hostname: *const c_char,
        addrs_be: *mut u32,
        max_addrs: usize,
        out_count: *mut usize,
    ) -> i32;
    pub fn __silica_sys_dns_lookup_v2(
        hostname: *const c_char,
        family: i32,
        out_addrs: *mut SilicaDnsAddrAbi,
        max_addrs: usize,
        out_count: *mut usize,
    ) -> i32;
}
