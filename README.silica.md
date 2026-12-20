# Rust for Silica (`x86_64-projectsilica-silica`, `aarch64-projectsilica-silica`)

This repository is Silica's fork of upstream `rust-lang/rust` adding the first-class
`x86_64-projectsilica-silica` and `aarch64-projectsilica-silica` targets and native `std` platform
abstraction layer (PAL).

RV64GC uses `riscv64-projectsilica-silica` and the LP64D ABI. Its target metadata advertises only `core` until the runtime and sysroot are qualified.

## Architecture

- **First-class target specifications (`Triple::Silica`):**
  - [compiler/rustc_target/src/spec/base/silica.rs](compiler/rustc_target/src/spec/base/silica.rs)
  - [compiler/rustc_target/src/spec/targets/x86_64_projectsilica_silica.rs](compiler/rustc_target/src/spec/targets/x86_64_projectsilica_silica.rs)
  - [compiler/rustc_target/src/spec/targets/aarch64_projectsilica_silica.rs](compiler/rustc_target/src/spec/targets/aarch64_projectsilica_silica.rs)
  - Genuine `llvm_target = "x86_64-projectsilica-silica"` / `"aarch64-projectsilica-silica"` via `project-silica/llvm-project` (zero `none-elf` or `hermit` masquerades).
  - PIE + ASLR by default: Static PIE (`+crt-static`, `rcrt1.o`, `ET_DYN`, `-static -pie --no-dynamic-linker`) and Dynamic PIE (`-crt-static`, `Scrt1.o`, `--dynamic-linker=ld-silica.so`).
  - Real DWARF stack unwinding (`PanicStrategy::Unwind` over `libunwind.{a,so}`).
  - 128-bit atomics (`max_atomic_width = Some(128)`, `+cmpxchg16b` on x86_64, LSE/outline-atomics on aarch64).
  - `target_os = "silica"`, empty `target_family` (not `unix`), `std::os::silica` (`ffi`, `fs`, `cap`, `prelude`).
- **Native `std` PAL (`library/std/src/sys/*/silica.rs`):**
  - Links directly against `project-silica/mlibc`'s `libc.{a,so}` and `ld-silica.so` (zero dummy archives).
  - Unified Untyped heap, `pthread_create` + `pthread_key_*` TLS destructors (including C-created threads), kernel futex synchronization, capability-confined `std::fs` / `std::io::pipe` / `std::net`, real `std::process::id()`, and `Thread::set_name`.
  - Deleted legacy: `std::process::Command` returns `ErrorKind::Unsupported` (no ambient `fork`/`exec`).

## Building from Docs

From this checkout, use a bootstrap configuration pointing at the Silica
LLVM build. Set `omit-git-hash = false` in the rust section to retain
the source revision. Run the target tests on the bootstrap host.

```sh
./x.py --config bootstrap.toml test --stage 1 --target x86_64-unknown-linux-gnu compiler/rustc_target
```

For a stage 1 compiler, use the same configuration with
`build --stage 1 compiler`. Building and linking applications also requires
matching runtime libraries for the selected target.

## Freestanding links

Silica kernel profiles set `target_env="kernel"`. They supply their own entry
point and never link the hosted C runtime. A raw task on a built-in Silica
target supplies its own entry and panic handler and opts out of native
libraries with `-Zlink-native-libraries=no`. For fixed-address tasks use
`-Cpanic=abort -Crelocation-model=static -Clink-arg=--image-base=0x400000`.
Hosted programs retain the usual startup objects and runtime libraries.
