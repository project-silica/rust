use crate::sys::pal::abi;
use crate::{fmt, io};

pub fn errno() -> i32 {
    unsafe { *abi::__errno_location() }
}

#[inline]
pub fn is_interrupted(errno: i32) -> bool {
    errno == abi::EINTR
}

pub fn decode_error_kind(errno: i32) -> io::ErrorKind {
    use io::ErrorKind::*;
    match errno {
        abi::E2BIG => ArgumentListTooLong,
        abi::EADDRINUSE => AddrInUse,
        abi::EADDRNOTAVAIL => AddrNotAvailable,
        abi::EBUSY => ResourceBusy,
        abi::ECONNABORTED => ConnectionAborted,
        abi::ECONNREFUSED => ConnectionRefused,
        abi::ECONNRESET => ConnectionReset,
        abi::EDEADLK => Deadlock,
        abi::EDQUOT => QuotaExceeded,
        abi::EEXIST => AlreadyExists,
        abi::EFBIG => FileTooLarge,
        abi::EHOSTDOWN => HostUnreachable,
        abi::EHOSTUNREACH => HostUnreachable,
        abi::EINTR => Interrupted,
        abi::EINVAL => InvalidInput,
        abi::EISDIR => IsADirectory,
        abi::ELOOP => FilesystemLoop,
        abi::ENOENT => NotFound,
        abi::ENOMEM => OutOfMemory,
        abi::ENOSPC => StorageFull,
        abi::ENOSYS | abi::EOPNOTSUPP | abi::EAFNOSUPPORT | abi::EPROTONOSUPPORT | abi::ESOCKTNOSUPPORT => Unsupported,
        abi::EMLINK => TooManyLinks,
        abi::ENAMETOOLONG => InvalidFilename,
        abi::ENETDOWN => NetworkDown,
        abi::ENETRESET => ConnectionReset,
        abi::ENETUNREACH => NetworkUnreachable,
        abi::ENOTCONN | abi::ESHUTDOWN => NotConnected,
        abi::ENOTDIR => NotADirectory,
        abi::ENOTEMPTY => DirectoryNotEmpty,
        abi::EPIPE => BrokenPipe,
        abi::EROFS => ReadOnlyFilesystem,
        abi::ESPIPE => NotSeekable,
        abi::ESTALE => StaleNetworkFileHandle,
        abi::ETIMEDOUT => TimedOut,
        abi::ETXTBSY => ExecutableFileBusy,
        abi::EXDEV => CrossesDevices,
        abi::EINPROGRESS | abi::EALREADY => InProgress,
        abi::EACCES | abi::EPERM => PermissionDenied,
        abi::EAGAIN => WouldBlock,
        abi::EMSGSIZE => InvalidInput,
        abi::ENOBUFS => OutOfMemory,
        abi::ECANCELED => Interrupted,
        _ => Uncategorized,
    }
}

pub fn format_error(errno: i32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let msg = match errno {
        abi::EPERM => "operation not permitted",
        abi::ENOENT => "no such file or directory",
        abi::ESRCH => "no such process",
        abi::EINTR => "interrupted",
        abi::EIO => "i/o error",
        abi::EBADF => "bad file descriptor",
        abi::EAGAIN => "resource temporarily unavailable",
        abi::ENOMEM => "out of memory",
        abi::EACCES => "permission denied",
        abi::EFAULT => "bad address",
        abi::EBUSY => "device or resource busy",
        abi::EEXIST => "file exists",
        abi::EXDEV => "cross-device link",
        abi::ENOTDIR => "not a directory",
        abi::EISDIR => "is a directory",
        abi::EINVAL => "invalid argument",
        abi::EMFILE | abi::ENFILE => "too many open files",
        abi::ENOTTY => "inappropriate ioctl",
        abi::ENOSPC => "no space left on device",
        abi::ESPIPE => "illegal seek",
        abi::EROFS => "read-only filesystem",
        abi::EPIPE => "broken pipe",
        abi::ERANGE => "result too large",
        abi::ENAMETOOLONG => "file name too long",
        abi::ENOSYS => "function not implemented",
        abi::ENOTEMPTY => "directory not empty",
        abi::EOPNOTSUPP => "operation not supported",
        abi::EAFNOSUPPORT => "address family not supported",
        abi::EADDRINUSE => "address already in use",
        abi::EADDRNOTAVAIL => "address not available",
        abi::ENETUNREACH => "network is unreachable",
        abi::ECONNABORTED => "connection aborted",
        abi::ECONNRESET => "connection reset by peer",
        abi::EISCONN => "already connected",
        abi::ENOTCONN => "not connected",
        abi::ETIMEDOUT => "connection timed out",
        abi::ECONNREFUSED => "connection refused",
        abi::EINPROGRESS => "operation in progress",
        _ => return write!(f, "silica os error {errno}"),
    };
    f.write_str(msg)
}
