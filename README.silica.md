# Rust for Silica (`amd64-projectsilica-silica`, `aarch64-projectsilica-silica`)

This repository is Silica's fork of upstream `rust-lang/rust` adding the first-class
`amd64-projectsilica-silica` and `aarch64-projectsilica-silica` targets and native `std` platform
abstraction layer (PAL).

RV64GC uses `riscv64-projectsilica-silica` and the LP64D ABI. Its target metadata advertises only `core` until the runtime and sysroot are qualified.

## Architecture

- **First-class target specifications (`Triple::Silica`):**
  - [compiler/rustc_target/src/spec/base/silica.rs](compiler/rustc_target/src/spec/base/silica.rs)
  - [compiler/rustc_target/src/spec/targets/amd64_projectsilica_silica.rs](compiler/rustc_target/src/spec/targets/amd64_projectsilica_silica.rs)
  - [compiler/rustc_target/src/spec/targets/aarch64_projectsilica_silica.rs](compiler/rustc_target/src/spec/targets/aarch64_projectsilica_silica.rs)
  - Genuine `llvm_target = "amd64-projectsilica-silica"` / `"aarch64-projectsilica-silica"` via `project-silica/llvm-project` (zero `none-elf` or `hermit` masquerades).
  - PIE + ASLR by default: Static PIE (`+crt-static`, `rcrt1.o`, `ET_DYN`, `-static -pie --no-dynamic-linker`) and Dynamic PIE (`-crt-static`, `Scrt1.o`, `--dynamic-linker=ld-silica.so`).
  - Real DWARF stack unwinding (`PanicStrategy::Unwind` over `libunwind.{a,so}`).
  - 128-bit atomics (`max_atomic_width = Some(128)`, `+cmpxchg16b` on AMD64, LSE/outline-atomics on aarch64).
  - `target_os = "silica"`, empty `target_family` (not `unix`), `std::os::silica` (`ffi`, `fs`, `cap`, `prelude`).
- **Native `std` PAL (`library/std/src/sys/*/silica.rs`):**
  - Links directly against `project-silica/mlibc`'s `libc.{a,so}` and `ld-silica.so` (zero dummy archives).
  - Unified Untyped heap, `pthread_create` + `pthread_key_*` TLS destructors (including C-created threads), kernel futex synchronization, capability-confined `std::fs` / `std::io::pipe` / `std::net`, real `std::process::id()`, and `Thread::set_name`.
  - `std::process::Command` requires an explicit static executable image. A command name alone never starts a child.

## Child processes

Build the parent and child with matching Silica runtimes. Enable
`#![feature(silica_process)]` and import
`std::os::silica::process::CommandExt`. The parent selects the immutable
executable bytes and supplies the child's memory from its own authority.
For example, `cmd.image(image, 23)` binds an `Arc<[u8]>` and an 8 MiB
budget. The child shares its parent's scheduling context and receives
no directory or network grants.
Environment entries and arguments are data. They cannot configure grants.
The encoded startup record must fit the 1,534-byte options area.

Use `spawn` and retain the returned handle until `wait`, or use `status`.
The handle owns the child's resources. Dropping an unreaped handle destroys
the child on Silica. `try_wait` checks for completion without blocking.
Both wait methods remember termination and distinguish exit codes from
faults and parent cancellation. Child IDs are local to the parent.

The runtime defaults to empty input and log output. Use `Stdio::null()`
to discard output or `Stdio::piped()` to exchange bytes. Each requested
pipe uses a separate 16 KiB frame paid for by the parent. One receiver
per piped child handles notifications and its private exit and fault
endpoint. A wait preserves bytes already written. A writer whose peer
has closed the stream gets `BrokenPipe`.

Use `Command::output` to capture both streams with empty input. With a
piped child, close any input handle you took and call `wait_with_output`
to drain both outputs concurrently. Like any bounded pipe, a full output
can block the child until its parent reads. Use a separate writer for
large bidirectional transfers. A working directory override and forwarding
arbitrary file descriptors still fail before launch.
Run `./tools/test.sh --arch all --guest toolchain` in the workshop to check
the process lifecycle on AMD64 and Arm64.

## Building from Docs

From this checkout, use a bootstrap configuration pointing at the Silica
LLVM build. Set `omit-git-hash = false` in the rust section to retain
the source revision. Run the target tests on the bootstrap host.

```sh
./x.py --config bootstrap.toml test --stage 1 compiler/rustc_target
```

For a stage 1 compiler, use the same configuration with
`build --stage 1 compiler`. Building and linking applications also requires
matching runtime libraries for the selected target.

## Freestanding links

A program that supplies its own entry point and panic handler says so with
`-Clink-self-contained=no`: the startup objects and C library, which are the
target's self-contained parts, stay out of its link. A program that loads at a
fixed address also uses
`-Cpanic=abort -Crelocation-model=static -Clink-arg=--image-base=0x400000`.
The kernel and loader use Rust's own bare-metal and UEFI targets.
Hosted programs retain the usual startup objects and runtime libraries.
