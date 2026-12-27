# Build from source

End users only need the [release executable](https://github.com/Jordan231111/Bluestacks-Debloat/releases/latest). These steps are for developers.

## Requirements

- Windows x64.
- [rustup](https://rust-lang.org/tools/install/).
- [MSVC C++ Build Tools and the Windows SDK](https://rust-lang.github.io/rustup/installation/windows-msvc.html).

Clone the repository and run from its root:

```powershell
.\tools\build.ps1
```

The repository pins stable Rust `1.99.1`, uses Rust edition 2024, and locks dependencies in `Cargo.lock`. No unstable Rust language features are used. The MSVC CRT is linked statically.

The build runs formatting checks, Clippy, tests, and an optimized build. Outputs go to `dist/`, including `BluestacksDebloat.exe`, documentation, license notices, and `SHA256SUMS.txt`.

## Individual checks

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --release --locked
```

## Measure automated coverage

Run `pwsh -File tools/coverage.ps1` from an administrator shell with `llvm-cov` and `llvm-profdata` on PATH. Use the LLVM major version reported by `rustc -vV`. This builds the application and tests with Rust coverage instrumentation, including the CLI integration tests. Those tests create temporary fixtures for the player, package state, ADB and recovery data.

The script writes `target/coverage/summary.csv` and `target/coverage/tests.lcov`. The CSV counts mapped production lines under `src`, excluding the separate UI test file and trailing inline test modules. Manual live tests do not contribute to the percentage. Use `cargo clean` to remove the generated build and coverage directories after reviewing the report.

## Optional live copy test

With BlueStacks 5 and BlueStacks X installed, close the players and manager and run the following in an administrator shell.

```powershell
cargo test --release --locked --test live_host_copy -- --ignored
```

This test copies the installed player, configuration and Store directory into temporary storage. It runs the filesystem portion of Maximum there, verifies the backup, restores all three copies and checks that the contents match. It excludes the real registry, shortcuts, Windows hosts file and Android disks. Allow enough temporary space for the Store, the player and recovery files. The regular test suite skips this machine-specific check.

Root payloads are checked into `assets/root` and verified by checksum. Normal builds do not require a local checkout of BluestacksRoot. The import script is only for maintainers updating those payloads; see [their provenance](../assets/root/NOTICE.md).

The Windows GitHub Actions workflow performs the same checks and uploads a build artifact. Releases are published separately after validation.
