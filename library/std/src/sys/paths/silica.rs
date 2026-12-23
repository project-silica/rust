use crate::ffi::{CStr, OsStr, OsString, c_char};
use crate::path::{self, PathBuf};
use crate::sys::helpers::run_path_with_cstr;
use crate::sys::pal::{abi, cvt_errno};
use crate::{env, fmt, io, iter, slice};

const PATH_SEPARATOR: u8 = b':';

pub fn getcwd() -> io::Result<PathBuf> {
    let mut buf = Vec::with_capacity(512);
    loop {
        let rc =
            unsafe { abi::__silica_sys_getcwd(buf.as_mut_ptr() as *mut c_char, buf.capacity()) };
        if rc == 0 {
            let len = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) }.to_bytes().len();
            unsafe { buf.set_len(len) };
            buf.shrink_to_fit();
            // SAFETY: Silica OsString uses raw bytes encoding.
            return Ok(PathBuf::from(unsafe { OsString::from_encoded_bytes_unchecked(buf) }));
        }
        if rc != abi::ERANGE {
            return Err(io::Error::from_raw_os_error(rc));
        }
        let next = buf.capacity().saturating_mul(2);
        buf.reserve(next);
    }
}

pub fn chdir(p: &path::Path) -> io::Result<()> {
    run_path_with_cstr(p, &|p| cvt_errno(unsafe { abi::__silica_sys_chdir(p.as_ptr()) }))
}

pub type SplitPaths<'a> = iter::Map<
    slice::Split<'a, u8, impl FnMut(&u8) -> bool + 'static>,
    impl FnMut(&[u8]) -> PathBuf + 'static,
>;

#[define_opaque(SplitPaths)]
pub fn split_paths(unparsed: &OsStr) -> SplitPaths<'_> {
    fn is_separator(&b: &u8) -> bool {
        b == PATH_SEPARATOR
    }

    fn into_pathbuf(part: &[u8]) -> PathBuf {
        // SAFETY: Silica OsStr uses raw bytes encoding.
        PathBuf::from(unsafe { OsStr::from_encoded_bytes_unchecked(part) })
    }

    unparsed.as_encoded_bytes().split(is_separator).map(into_pathbuf)
}

#[derive(Debug)]
pub struct JoinPathsError;

pub fn join_paths<I, T>(paths: I) -> Result<OsString, JoinPathsError>
where
    I: Iterator<Item = T>,
    T: AsRef<OsStr>,
{
    let mut joined = Vec::new();
    for (i, path) in paths.enumerate() {
        let bytes = path.as_ref().as_encoded_bytes();
        if i > 0 {
            joined.push(PATH_SEPARATOR);
        }
        if bytes.contains(&PATH_SEPARATOR) {
            return Err(JoinPathsError);
        }
        joined.extend_from_slice(bytes);
    }
    // SAFETY: Silica OsString uses raw bytes encoding.
    Ok(unsafe { OsString::from_encoded_bytes_unchecked(joined) })
}

impl fmt::Display for JoinPathsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "path segment contains separator `{}`", char::from(PATH_SEPARATOR))
    }
}

impl crate::error::Error for JoinPathsError {}

/// The file this program was started from, by the name its parent gave it.
///
/// No service knows the path of a program: its parent read the file, and names
/// it in the first argument. A name without a directory was looked for in
/// `PATH`, as `Command` and `posix_spawnp` do.
pub fn current_exe() -> io::Result<PathBuf> {
    let is_file = |path: &PathBuf| path.metadata().is_ok_and(|m| m.is_file());
    let named = |name: PathBuf| {
        if name.as_os_str().as_encoded_bytes().contains(&b'/') {
            return Some(name).filter(is_file);
        }
        let dirs = env::var_os("PATH")?;
        env::split_paths(&dirs)
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(|dir| dir.join(&name))
            .find(is_file)
    };
    match env::args_os().next().map(PathBuf::from).and_then(named) {
        Some(path) => path::absolute(path),
        None => Err(io::const_error!(
            io::ErrorKind::NotFound,
            "no file has the name this program was started by"
        )),
    }
}

pub fn temp_dir() -> PathBuf {
    env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").filter(|s| !s.is_empty()).map(PathBuf::from)
}
