# Agent instructions

This is Silica's fork of `rust-lang/rust`: the Silica targets, `std` for Silica
and the fixes the Silica toolchain needs. The workshop's `AGENTS.md` governs
work here, as in every Silica repository: agents decide, build, test, commit and
land through pull requests to `project-silica/rust`.

- **Nothing from here goes upstream.** Never open a pull request or an issue, or
  comment, on a `rust-lang` repository. Changes here are written with LLMs, and
  upstream's [LLM usage policy] governs anything sent there. That policy,
  including the copies under `src/tools/`, does not apply to work that stays in
  this fork.
- **Keep the difference from upstream small.** Put Silica code in Silica's own
  files (`silica.rs`) where there is a place for one. Change shared code only to
  fix its defect, and say in the commit what was wrong.
- **Fix a fault where it is.** Reproduce it first, then show that the same
  command or test passes.
- **Take care where a mistake is unsound:** type checking, borrow checking, MIR,
  layout, constant evaluation and code generation. Such a change needs a test
  that fails without it.
- **Build with `./tools/toolchain.sh` from the workshop root.** `std` is tested on
  Silica itself: `./tools/test.sh --guest hosted`.

[LLM usage policy]: https://forge.rust-lang.org/policies/llm-usage.html

## Repository guidance

Upstream's guides describe the code shared with it.
Start with [`CONTRIBUTING.md`](CONTRIBUTING.md) and route specialized work as follows:

- Standard library: [std-dev-guide]
- Compiler: [rustc-dev-guide]
- Build or run rustc: [building and running rustc]
- Tests: [running tests], [adding tests], and [compiletest directives]
- Formatting or tidy: [formatting and tidy]
- Architecture or layout: [compiler architecture] and [repository layout]
- Subtrees, submodules, or tools: [external repositories]

[rustc-dev-guide]: src/doc/rustc-dev-guide/
[std-dev-guide]: https://std-dev-guide.rust-lang.org/
[building and running rustc]: src/doc/rustc-dev-guide/src/building/how-to-build-and-run.md
[running tests]: src/doc/rustc-dev-guide/src/tests/running.md
[adding tests]: src/doc/rustc-dev-guide/src/tests/adding.md
[compiletest directives]: src/doc/rustc-dev-guide/src/tests/directives.md
[formatting and tidy]: src/doc/rustc-dev-guide/src/conventions.md#formatting
[compiler architecture]: src/doc/rustc-dev-guide/src/overview.md
[repository layout]: src/doc/rustc-dev-guide/src/compiler-src.md
[suggested workflows]: src/doc/rustc-dev-guide/src/building/suggested.md

[`x.py` is the build tool for this repository][building and running rustc].
Invoke it as `./x`, the default entry point for builds, tests, and formatting.
Do not invoke Cargo directly unless the relevant in-tree documentation
explicitly requires it.

`./x` takes a very long time to create its initial build cache.
Reuse existing caches if possible.
Note that `check` and `build` do not share a Cargo cache.
See [suggested workflows] for more information.

There are many tests and running all of them takes a long time.
By default, only run the tests that are likely impacted by your change.
See [running tests] under "Running a subset".

