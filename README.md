# Hollyland Control

Controls a Hollyland Lark M2 (model 6301) or Lark A1 receiver from Windows, without the phone app.
Speech goes through [Prism](https://github.com/accessware/prismer), so it uses your running screen reader.

Download it from the [latest release](https://github.com/hexxbyte/hollyland-control/releases/latest): an installer or a
portable zip. The [user manual](doc/readme.md) covers setup and use.

## Build requirements

Rust (MSVC), Visual Studio C++ Build Tools, CMake and Ninja.

## Releases

Every push to `master` replaces the `latest` release, which the program updates itself from. CI signs the files with
the `MINISIGN_KEY` and `MINISIGN_PASSWORD` repository secrets. To package locally, run `cargo release`.

## Development

The hooks and formatting also need the nightly toolchain's rustfmt. Set up the pre-commit hooks once:

    cargo install prek
    prek install

They run these checks:

    cargo +nightly fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
