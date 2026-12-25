#![allow(missing_docs)]
#![stable(feature = "rust1", since = "1.0.0")]

pub mod ffi;

pub mod fs {
    #![stable(feature = "rust1", since = "1.0.0")]

    use crate::fs::{File, Metadata};
    use crate::io;
    use crate::path::Path;
    use crate::sys::AsInner;

    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn rename_noreplace<P: AsRef<Path>, Q: AsRef<Path>>(from: P, to: Q) -> io::Result<()> {
        crate::sys::fs::rename_noreplace(from.as_ref(), to.as_ref())
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait FileExt {
        #[stable(feature = "rust1", since = "1.0.0")]
        fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize>;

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

    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait MetadataExt {
        #[stable(feature = "rust1", since = "1.0.0")]
        fn volume(&self) -> u64;

        #[stable(feature = "rust1", since = "1.0.0")]
        fn ino(&self) -> u64;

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
    #![stable(feature = "rust1", since = "1.0.0")]

    #[stable(feature = "rust1", since = "1.0.0")]
    pub type RawCap = u32;

    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait AsRawCap {
        #[stable(feature = "rust1", since = "1.0.0")]
        fn as_raw_cap(&self) -> RawCap;
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait IntoRawCap {
        #[stable(feature = "rust1", since = "1.0.0")]
        fn into_raw_cap(self) -> RawCap;
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait FromRawCap {
        #[stable(feature = "rust1", since = "1.0.0")]
        unsafe fn from_raw_cap(cap: RawCap) -> Self;
    }

    #[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
    #[repr(transparent)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub struct BorrowedCap<'a> {
        cap: RawCap,
        _marker: crate::marker::PhantomData<&'a ()>,
    }

    impl BorrowedCap<'_> {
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

    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait AsCap {
        #[stable(feature = "rust1", since = "1.0.0")]
        fn as_cap(&self) -> BorrowedCap<'_>;
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
pub mod process {
    use crate::os::fd::{AsFd, AsRawFd, BorrowedFd, IntoRawFd, OwnedFd, RawFd};
    use crate::path::Path;
    use crate::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
    use crate::sys::{AsInner, AsInnerMut, IntoInner};
    use crate::{fmt, io};

    #[derive(Clone)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub struct Image(crate::sys::process::Image);

    impl Image {
        #[stable(feature = "rust1", since = "1.0.0")]
        pub fn new(executable: &[u8]) -> io::Result<Image> {
            crate::sys::process::Image::new(executable).map(Image)
        }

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

    #[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub enum DirAccess {
        #[stable(feature = "rust1", since = "1.0.0")]
        Read,
        #[stable(feature = "rust1", since = "1.0.0")]
        ReadWrite,
        #[stable(feature = "rust1", since = "1.0.0")]
        Run,
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait CommandExt {
        #[stable(feature = "rust1", since = "1.0.0")]
        fn image(&mut self, executable: &Image, memory_bits: u8) -> &mut Self;

        #[stable(feature = "rust1", since = "1.0.0")]
        fn grant_dir<P: AsRef<Path>>(
            &mut self,
            name: &str,
            path: P,
            access: DirAccess,
        ) -> &mut Self;

        #[stable(feature = "rust1", since = "1.0.0")]
        fn grant_all_dirs(&mut self) -> &mut Self;

        #[stable(feature = "rust1", since = "1.0.0")]
        fn grant_all_dirs_to_read(&mut self) -> &mut Self;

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

    #[derive(Clone)]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub struct Stopper(crate::sys::process::Stopper);

    impl Stopper {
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

    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait ChildExt {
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
