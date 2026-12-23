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
    use crate::process::Command;
    use crate::sync::Arc;
    use crate::sys::AsInnerMut;

    /// Silica-specific child configuration.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub trait CommandExt {
        /// Bind an immutable static ELF image and a memory grant of
        /// `2^memory_bits` bytes from the parent to this command.
        ///
        /// The command name is only the child's first argument. Spawning
        /// never searches for or opens that name. The child shares the
        /// parent's scheduling context and receives no application grants.
        /// Retain its handle until termination. Dropping the handle releases
        /// the child's resources and stops it if it is still running.
        ///
        /// Arguments and environment entries are data, even when their
        /// names resemble grants. Use [`Command::env_clear`] before adding
        /// entries when the child should not receive the parent environment.
        /// The startup record must fit in the process information page.
        ///
        /// Use [`Command::output`] to drain standard output and standard
        /// error together. Each piped stream uses a separate 16 KiB frame
        /// supplied by the parent. The default input is empty and the
        /// default output goes to the log. Setting a working directory or
        /// forwarding a file descriptor is unsupported.
        #[stable(feature = "rust1", since = "1.0.0")]
        fn image(&mut self, executable: Arc<[u8]>, memory_bits: u8) -> &mut Self;
    }

    #[stable(feature = "rust1", since = "1.0.0")]
    impl CommandExt for Command {
        fn image(&mut self, executable: Arc<[u8]>, memory_bits: u8) -> &mut Self {
            self.as_inner_mut().set_image(executable, memory_bits);
            self
        }
    }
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
