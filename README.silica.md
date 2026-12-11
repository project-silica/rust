# Rust for Silica (`x86_64-unknown-silica`)

This repository is Silica's fork of upstream `rust-lang/rust` adding the native
`x86_64-unknown-silica` target and `std` platform abstraction layer (PAL).

## Architecture

- **Target specification:**
  - [compiler/rustc_target/src/spec/base/silica.rs](compiler/rustc_target/src/spec/base/silica.rs)
  - [compiler/rustc_target/src/spec/targets/x86_64_unknown_silica.rs](compiler/rustc_target/src/spec/targets/x86_64_unknown_silica.rs)
  - Static ELF (`ET_EXEC`, base `0x400000`, 4 KiB page alignment, `-z separate-loadable-segments`, `--eh-frame-hdr`), `x86-64-v3 +ermsb`, `LocalExec` TLS, `PanicStrategy::Abort`, `rust-lld` linker, `crt1.o`/`crti.o`/`-lc`/`crtn.o`.
  - `target_os = "silica"`, empty `target_family` (not `unix`).
- **Native `std` PAL (`library/std/src/sys/*/silica.rs`):**
  - Links directly against `project-silica/mlibc`'s `libc.a` (`__silica_sys_*` + `mlibc`).
  - **Unified heap:** `std::alloc::System` delegates to `malloc`/`calloc`/`realloc`/`free`/`posix_memalign`, sharing the process's single Untyped buddy+slab heap with C and C++ code.
  - **Threads & TLS:** `std::thread` spawns via `pthread_create` (interoperating with C++ `std::thread` and `PT_TLS`), runs `thread_local!` destructors on exit, and uses Silica's kernel futex (`__silica_sys_futex_{wait,wake}`) for `Mutex`, `Condvar`, `RwLock`, `Once`, and `Parker`.
  - **Capability-confined I/O:** `std::fs`, `std::io::pipe`, `std::net::{TcpListener, TcpStream, ToSocketAddrs}` operate strictly within granted Silica directory, TCP, and DNS capabilities (`..` traversal and read-only writes fail closed with `PermissionDenied`).
  - **Deleted legacy:** `std::process::Command` returns `ErrorKind::Unsupported` (no ambient `fork`/`exec`).

## Building from Docs

1. Build the `mlibc` C/C++ sysroot first (see `project-silica/mlibc`'s `README.silica.md`):
   ```bash
   cd ../mlibc/tools/build-sysroot
   cargo run --release -- --with-cxx
   ```
   This installs the sysroot at `../../target/sysroot-x86_64-silica/`.

2. Create a `bootstrap.toml` (for example in `../target/rust-bootstrap.toml`) using the matching host LLVM (`23.1.x`):
   ```toml
   change-id = "ignore"

   [build]
   build-dir = "/path/to/silica/target/rust-build"
   host = ["x86_64-unknown-linux-gnu"]
   target = ["x86_64-unknown-linux-gnu", "x86_64-unknown-silica"]
   submodules = false
   docs = false
   extended = false

   [llvm]
   download-ci-llvm = false
   link-shared = true

   [rust]
   download-rustc = false
   lld = false
   optimize = true
   debug = false

   [target.x86_64-unknown-linux-gnu]
   llvm-config = "/usr/bin/llvm-config"
   llvm-has-rust-patches = false
   ```

3. Initialize `library/backtrace` and build stage-1 `rustc` + `std`:
   ```bash
   git submodule update --init --depth 1 library/backtrace
   ./x.py --config ../target/rust-bootstrap.toml build --stage 1 compiler library/std \
     --target x86_64-unknown-linux-gnu,x86_64-unknown-silica
   ```

4. Install `rust-lld` and the `mlibc` sysroot archives into the stage-1 toolchain and link it with `rustup`:
   ```bash
   STAGE1=../target/rust-build/x86_64-unknown-linux-gnu/stage1
   mkdir -p "$STAGE1/lib/rustlib/x86_64-unknown-linux-gnu/bin" \
            "$STAGE1/lib/rustlib/x86_64-unknown-silica/lib/self-contained"
   ln -sf /usr/bin/lld "$STAGE1/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
   cp ../target/sysroot-x86_64-silica/lib/{crt1.o,crti.o,crtn.o,libc.a,libm.a,libpthread.a,libunwind.a,libc++abi.a,libc++.a} \
      "$STAGE1/lib/rustlib/x86_64-unknown-silica/lib/self-contained/"
   rustup toolchain link silica-x86_64 "$STAGE1"
   ```

5. Build a native Silica `std` binary:
   ```bash
   cd tests/silica/test_std
   cargo +silica-x86_64 build --release --target x86_64-unknown-silica
   ```
