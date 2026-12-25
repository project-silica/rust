//! Silica-specific extensions to general networking, filesystem, FFI, and capability primitives.

#![stable(feature = "rust1", since = "1.0.0")]

pub mod ffi;

pub mod fs {
    //! Silica-specific extensions to primitives in the [`std::fs`] module.
    #![stable(feature = "rust1", since = "1.0.0")]

    use crate::fs::{File, Metadata};
    use crate::io;
    use crate::path::Path;
    use crate::sys::AsInner;

    /// Renames a file or directory, and fails with [`AlreadyExists`] where
    /// there is something by the new name already, whoever put it there and
    /// however late.
    ///
    /// [`AlreadyExists`]: crate::io::ErrorKind::AlreadyExists
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn rename_noreplace<P: AsRef<Path>, Q: AsRef<Path>>(from: P, to: Q) -> io::Result<()> {
        crate::sys::fs::rename_noreplace(from.as_ref(), to.as_ref())
    }

    /// Silica-specific extensions to [`std::fs::File`].
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait FileExt {
        /// Reads a number of bytes starting from a given offset without moving the cursor.
        #[stable(feature = "rust1", since = "1.0.0")]
        fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize>;

        /// Writes a number of bytes starting from a given offset without moving the cursor.
        #[stable(feature = "rust1", since = "1.0.0")]
        fn write_at(&self, buf: &[u8], offset: u64) -> io::Result<usize>;
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    impl FileExt for File {
        fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize> {
            self.as_inner().read_at(buf, offset)
        }

        fn write_at(&self, buf: &[u8], offset: u64) -> io::Result<usize> {
            self.as_inner().write_at(buf, offset)
        }
    }

    /// Silica-specific extensions to [`std::fs::Metadata`].
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait MetadataExt {
        /// Returns which volume this file or directory is on: a number no
        /// other volume has while this one is in use. With [`ino`] it says
        /// which file this is, whatever name it was reached by.
        ///
        /// [`ino`]: MetadataExt::ino
        #[stable(feature = "rust1", since = "1.0.0")]
        fn volume(&self) -> u64;

        /// Returns the Silica object identifier for this file or directory.
        #[stable(feature = "rust1", since = "1.0.0")]
        fn ino(&self) -> u64;

        /// Returns the last modification timestamp in nanoseconds since the epoch.
        #[stable(feature = "rust1", since = "1.0.0")]
        fn modified_ns(&self) -> u64;
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    impl MetadataExt for Metadata {
        fn volume(&self) -> u64 {
            self.as_inner().volume()
        }

        fn ino(&self) -> u64 {
            self.as_inner().ino()
        }

        fn modified_ns(&self) -> u64 {
            self.as_inner().modified_ns()
        }
    }
}

pub mod cap {
    //! Silica capability-handle interop traits.
    #![stable(feature = "rust1", since = "1.0.0")]

    /// A raw capability slot index in the current process's CapSpace.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub type RawCap = u32;

    /// A trait to extract the raw Silica CapSpace slot from a capability-bearing handle.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait AsRawCap {
        /// Extracts the raw CapSpace slot index.
        #[stable(feature = "rust1", since = "1.0.0")]
        fn as_raw_cap(&self) -> RawCap;
    }

    /// A trait to express the ability to consume an object and acquire ownership of its CapSpace slot.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait IntoRawCap {
        /// Consumes this object, returning the raw CapSpace slot index.
        #[stable(feature = "rust1", since = "1.0.0")]
        fn into_raw_cap(self) -> RawCap;
    }

    /// A trait to express the ability to construct an object from a raw CapSpace slot.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait FromRawCap {
        /// Constructs a new instance of `Self` from the given raw CapSpace slot.
        ///
        /// # Safety
        ///
        /// The caller must ensure the slot holds a valid, exclusively owned capability
        /// of the type expected by `Self`.
        #[stable(feature = "rust1", since = "1.0.0")]
        unsafe fn from_raw_cap(cap: RawCap) -> Self;
    }

    /// A borrowed reference to a Silica CapSpace slot.
    #[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
    #[repr(transparent)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub struct BorrowedCap<'a> {
        cap: RawCap,
        _marker: crate::marker::PhantomData<&'a ()>,
    }

    impl BorrowedCap<'_> {
        /// Borrows a raw Silica CapSpace slot for the lifetime `'a`.
        ///
        /// # Safety
        ///
        /// The capability in `cap` must remain valid and live for at least `'a`.
        #[inline]
        #[rustc_const_stable(feature = "rust1", since = "1.0.0")]
        #[stable(feature = "rust1", since = "1.0.0")]
        pub const unsafe fn borrow_raw(cap: RawCap) -> Self {
            Self { cap, _marker: crate::marker::PhantomData }
        }
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    impl AsRawCap for BorrowedCap<'_> {
        #[inline]
        fn as_raw_cap(&self) -> RawCap {
            self.cap
        }
    }

    /// A trait to borrow the Silica capability slot from an underlying object.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait AsCap {
        /// Borrows the capability slot.
        #[stable(feature = "rust1", since = "1.0.0")]
        fn as_cap(&self) -> BorrowedCap<'_>;
    }
}

/// Explicit executable authority for native children.
#[stable(feature = "rust1", since = "1.0.0")]
pub mod process {
    use crate::os::fd::{AsFd, AsRawFd, BorrowedFd, IntoRawFd, OwnedFd, RawFd};
    use crate::path::Path;
    use crate::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
    use crate::sys::{AsInner, AsInnerMut, IntoInner};
    use crate::{fmt, io};

    /// An executable made ready to start: a static ELF program, checked and
    /// loaded once. Every command given a clone of it shares its code and
    /// constants, so starting another costs only what it writes to.
    ///
    /// It holds memory of this program's until the last clone is dropped and
    /// the last child started from it has ended and been waited for or
    /// dropped.
    #[derive(Clone)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub struct Image(crate::sys::process::Image);

    impl Image {
        /// Loads `executable`, the bytes of an ELF file, which are not used
        /// after this returns.
        #[stable(feature = "rust1", since = "1.0.0")]
        pub fn new(executable: &[u8]) -> io::Result<Image> {
            crate::sys::process::Image::new(executable).map(Image)
        }

        /// The executable in the file at `path`.
        ///
        /// The last few opened are kept. Opening one of them again costs no
        /// more than a look at whether its file has changed, as long as it
        /// has not. A program to be started many times need not be held.
        #[stable(feature = "rust1", since = "1.0.0")]
        pub fn open<P: AsRef<Path>>(path: P) -> io::Result<Image> {
            crate::sys::process::Image::open(path.as_ref()).map(Image)
        }
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    impl fmt::Debug for Image {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("Image").finish_non_exhaustive()
        }
    }

    /// What a child may do in a directory it is given.
    #[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub enum DirAccess {
        /// Read its files and list its directories.
        #[stable(feature = "rust1", since = "1.0.0")]
        Read,
        /// Create, change and delete them as well.
        #[stable(feature = "rust1", since = "1.0.0")]
        ReadWrite,
        /// Read it, and start the programs in it by name.
        ///
        /// A child given such a directory can use a [`Command`] that has no
        /// [`Image`], as programs written for other systems do. The program
        /// is the one at the command's path, or the first of that name in
        /// the directories of `PATH`, and it has to be in a directory given
        /// this way: starting one from elsewhere fails with
        /// [`PermissionDenied`]. It gets half of the memory the child has
        /// left and, unless the command names some directory, every one the
        /// child has with the same rights, and its network. So it can do
        /// nothing the child could not do itself.
        ///
        /// [`PermissionDenied`]: crate::io::ErrorKind::PermissionDenied
        #[stable(feature = "rust1", since = "1.0.0")]
        Run,
    }

    /// Silica-specific child configuration.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait CommandExt {
        /// Bind an executable and a memory grant of `2^memory_bits` bytes
        /// from the parent to this command.
        ///
        /// The command name is only the child's first argument. Spawning
        /// never searches for or opens that name. Without an image it does,
        /// among the programs this one was given to [run], and fails with
        /// [`Unsupported`] if it was given none. The child shares the
        /// parent's scheduling context. Of the parent's files it is given
        /// the directories named with [`grant_dir`] and no others, and it has
        /// no network without [`grant_network`]. It has no other grants.
        /// Retain its handle until termination.
        /// Dropping the handle releases the child's resources and stops it
        /// if it is still running.
        ///
        /// Arguments and environment entries are data, even when their
        /// names resemble grants. Use [`Command::env_clear`] before adding
        /// entries when the child should not receive the parent environment.
        /// Together with the names of the directories they can be 2 MiB
        /// long; [`spawn`] fails with [`ArgumentListTooLong`] beyond that.
        ///
        /// Use [`Command::output`] to drain standard output and standard
        /// error together. Each piped stream uses a separate 16 KiB frame
        /// supplied by the parent. A stream that is inherited, or a file or
        /// pipe of this program's, is not the child's to hold: this program
        /// moves the bytes while the child runs, takes input only when the
        /// child waits for some, and has passed on all its output when
        /// waiting for it returns.
        ///
        /// [run]: DirAccess::Run
        /// [`Unsupported`]: crate::io::ErrorKind::Unsupported
        /// [`grant_dir`]: CommandExt::grant_dir
        /// [`grant_network`]: CommandExt::grant_network
        /// [`spawn`]: Command::spawn
        /// [`ArgumentListTooLong`]: crate::io::ErrorKind::ArgumentListTooLong
        #[stable(feature = "rust1", since = "1.0.0")]
        fn image(&mut self, executable: &Image, memory_bits: u8) -> &mut Self;

        /// Give the child the directory at `path`, with all that is in it,
        /// as `/name`. It reaches nothing beside or above that directory,
        /// and only with [`DirAccess::ReadWrite`] does it change anything
        /// in it.
        ///
        /// `name` is a path without the leading slash that no other
        /// directory of this command has, and a command has at most 32 of
        /// them. With more than one component, the directories on the way
        /// are there to be listed and hold nothing else: a child given
        /// `"home/me/work"` sees `me` in `/home` and `work` in that.
        ///
        /// It may be inside another directory the child is given to read,
        /// to let it change just that: `"work"` to read and `"work/target"`
        /// to change. Both have to be the same directories in the parent's
        /// tree, or spawning fails with [`InvalidInput`].
        /// It fails with [`PermissionDenied`] for [`DirAccess::ReadWrite`]
        /// to a directory the parent can only read.
        ///
        /// [`Command::current_dir`] is a path in the parent's tree, like
        /// every path a parent uses. The child starts in the same directory
        /// by the child's name for it, and spawning fails with
        /// [`PermissionDenied`] if it was not given that directory. Without
        /// `current_dir` the child starts where the parent is if it was
        /// given that, and in `/`, among its directories, if not.
        ///
        /// ```no_run
        /// # #[cfg(target_os = "silica")]
        /// # fn build() -> std::io::Result<()> {
        /// use std::os::silica::process::{CommandExt, DirAccess, Image};
        /// use std::process::Command;
        ///
        /// let rustc = Image::new(&std::fs::read("/bin/rustc")?)?;
        /// Command::new("rustc")
        ///     .image(&rustc, 30)
        ///     .grant_dir("src", "/work/hello/src", DirAccess::Read)
        ///     .grant_dir("out", "/work/hello/target", DirAccess::ReadWrite)
        ///     .args(["/src/main.rs", "--out-dir", "/out"])
        ///     .status()?;
        /// # Ok(())
        /// # }
        /// ```
        ///
        /// [`InvalidInput`]: crate::io::ErrorKind::InvalidInput
        /// [`PermissionDenied`]: crate::io::ErrorKind::PermissionDenied
        #[stable(feature = "rust1", since = "1.0.0")]
        fn grant_dir<P: AsRef<Path>>(
            &mut self,
            name: &str,
            path: P,
            access: DirAccess,
        ) -> &mut Self;

        /// Give the child every directory this program was given, by the
        /// same names and with the same rights, in place of any named
        /// before with [`grant_dir`]. A command without an [`image`] that names no
        /// directory does this by itself.
        ///
        /// [`grant_dir`]: CommandExt::grant_dir
        /// [`image`]: CommandExt::image
        #[stable(feature = "rust1", since = "1.0.0")]
        fn grant_all_dirs(&mut self) -> &mut Self;

        /// Give the child every directory this program was given, by the
        /// same names, to read and not to change, in place of any named
        /// before with [`grant_dir`].
        ///
        /// [`grant_dir`]: CommandExt::grant_dir
        #[stable(feature = "rust1", since = "1.0.0")]
        fn grant_all_dirs_to_read(&mut self) -> &mut Self;

        /// Let the child use the network as this program may, which is not
        /// at all if this program may not. What is taken from this program
        /// is taken from the child.
        ///
        /// A command without an [`image`] that names no directory does this
        /// by itself. Any other child has no network without it.
        ///
        /// [`image`]: CommandExt::image
        #[stable(feature = "rust1", since = "1.0.0")]
        fn grant_network(&mut self) -> &mut Self;
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    impl CommandExt for Command {
        fn image(&mut self, executable: &Image, memory_bits: u8) -> &mut Self {
            self.as_inner_mut().set_image(executable.0.clone(), memory_bits);
            self
        }

        fn grant_dir<P: AsRef<Path>>(
            &mut self,
            name: &str,
            path: P,
            access: DirAccess,
        ) -> &mut Self {
            let access = match access {
                DirAccess::Read => 0,
                DirAccess::ReadWrite => 1,
                DirAccess::Run => 2,
            };
            self.as_inner_mut().grant_dir(name, path.as_ref().to_path_buf(), access);
            self
        }

        fn grant_all_dirs(&mut self) -> &mut Self {
            self.as_inner_mut().grant_all_dirs(false);
            self
        }

        fn grant_all_dirs_to_read(&mut self) -> &mut Self {
            self.as_inner_mut().grant_all_dirs(true);
            self
        }

        fn grant_network(&mut self) -> &mut Self {
            self.as_inner_mut().grant_network();
            self
        }
    }

    /// Stops a child from any thread, also while another waits for it.
    #[derive(Clone)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub struct Stopper(crate::sys::process::Stopper);

    impl Stopper {
        /// Ends the child, which whoever waits for it learns. It does nothing
        /// if the child has ended.
        #[stable(feature = "rust1", since = "1.0.0")]
        pub fn stop(&self) -> io::Result<()> {
            self.0.stop()
        }
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    impl fmt::Debug for Stopper {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("Stopper").finish_non_exhaustive()
        }
    }

    /// Silica-specific extensions to [`std::process::Child`].
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait ChildExt {
        /// What stops this child while a thread is in [`Child::wait`], which
        /// [`Child::kill`] cannot. A child without a piped stream has none,
        /// and nor has one that has been waited for: [`Unsupported`].
        ///
        /// [`Unsupported`]: crate::io::ErrorKind::Unsupported
        #[stable(feature = "rust1", since = "1.0.0")]
        fn stopper(&self) -> io::Result<Stopper>;
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    impl ChildExt for Child {
        fn stopper(&self) -> io::Result<Stopper> {
            self.as_inner().stopper().map(Stopper)
        }
    }

    macro_rules! impl_child_stream_fds {
        ($($stream:ident)*) => {$(
            #[stable(feature = "process_extensions", since = "1.2.0")]
            impl AsRawFd for $stream {
                #[inline]
                fn as_raw_fd(&self) -> RawFd {
                    self.as_inner().as_raw_fd()
                }
            }

            #[stable(feature = "into_raw_os", since = "1.4.0")]
            impl IntoRawFd for $stream {
                #[inline]
                fn into_raw_fd(self) -> RawFd {
                    self.into_inner().into_raw_fd()
                }
            }

            #[stable(feature = "io_safety", since = "1.63.0")]
            impl AsFd for $stream {
                #[inline]
                fn as_fd(&self) -> BorrowedFd<'_> {
                    self.as_inner().as_fd()
                }
            }

            #[stable(feature = "io_safety", since = "1.63.0")]
            impl From<$stream> for OwnedFd {
                /// Takes ownership of the stream's file descriptor.
                #[inline]
                fn from(stream: $stream) -> OwnedFd {
                    stream.into_inner().into_inner()
                }
            }
        )*};
    }
    impl_child_stream_fds! { ChildStdin ChildStdout ChildStderr }
}

pub mod prelude {
    //! A prelude for conveniently writing Silica-specific code.
    #![stable(feature = "rust1", since = "1.0.0")]

    #[doc(no_inline)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub use super::cap::{AsCap, AsRawCap, BorrowedCap, FromRawCap, IntoRawCap, RawCap};
    #[doc(no_inline)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub use super::ffi::{OsStrExt, OsStringExt};
    #[doc(no_inline)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub use super::fs::{FileExt, MetadataExt};
}
