# Rust for Silica (`x86_64-unknown-silica`, `aarch64-unknown-silica`)

This repository is Silica's fork of upstream `rust-lang/rust` adding the first-class
`x86_64-unknown-silica` and `aarch64-unknown-silica` targets and native `std` platform
abstraction layer (PAL).

## Architecture

- **First-class target specifications (`Triple::Silica`):**
  - [compiler/rustc_target/src/spec/base/silica.rs](compiler/rustc_target/src/spec/base/silica.rs)
  - [compiler/rustc_target/src/spec/targets/x86_64_unknown_silica.rs](compiler/rustc_target/src/spec/targets/x86_64_unknown_silica.rs)
  - [compiler/rustc_target/src/spec/targets/aarch64_unknown_silica.rs](compiler/rustc_target/src/spec/targets/aarch64_unknown_silica.rs)
  - Genuine `llvm_target = "x86_64-unknown-silica"` / `"aarch64-unknown-silica"` via `project-silica/llvm-project` (zero `none-elf` or `hermit` masquerades).
  - PIE + ASLR by default: Static PIE (`+crt-static`, `rcrt1.o`, `ET_DYN`, `-static -pie --no-dynamic-linker`) and Dynamic PIE (`-crt-static`, `Scrt1.o`, `--dynamic-linker=ld-silica.so`).
  - Real DWARF stack unwinding (`PanicStrategy::Unwind` over `libunwind.{a,so}`).
  - 128-bit atomics (`max_atomic_width = Some(128)`, `+cmpxchg16b` on x86_64, LSE/outline-atomics on aarch64).
  - `target_os = "silica"`, empty `target_family` (not `unix`), `std::os::silica` (`ffi`, `fs`, `cap`, `prelude`).
- **Native `std` PAL (`library/std/src/sys/*/silica.rs`):**
  - Links directly against `project-silica/mlibc`'s `libc.{a,so}` and `ld-silica.so` (zero dummy archives).
  - Unified Untyped heap, `pthread_create` + `pthread_key_*` TLS destructors (including C-created threads), kernel futex synchronization, capability-confined `std::fs` / `std::io::pipe` / `std::net`, real `std::process::id()`, and `Thread::set_name`.
  - Deleted legacy: `std::process::Command` returns `ErrorKind::Unsupported` (no ambient `fork`/`exec`).

## Building from Docs

Use the single canonical offline entrypoint from the workshop root:

```bash
./tools/toolchain.sh
```

This builds `project-silica/llvm-project`, native `compiler-rt` builtins, both `x86_64-unknown-silica` and `aarch64-unknown-silica` `mlibc` + `libunwind`/`libc++abi`/`libc++` sysroots, stage-1 `rustc` + `std`, links `rustup toolchain link silica-x86_64`, and runs `./tools/check-target-purity.sh`.
