# Hollyland Control

Controls a Hollyland Lark M2 (model 6301) or Lark A1 receiver from Windows, without the phone app.
Speech goes through [Prism](https://github.com/accessware/prismer), so it uses your running screen reader.

Press Alt+Shift+H anywhere to hear the battery status while it is running. The Hotkeys button changes this: choose Set Shortcut, then press the combination.

Escape hides the window in the notification area. Select the icon there to bring the window back, or open its menu to exit.

Settings are in `hollyland-control.toml` next to the program, created on first run:

    hotkey = "Alt+Shift+H"

## Receiver driver (Lark M2 only, once per computer)

The Lark A1 needs no driver change. Do not use Zadig on it.

The M2 receiver's control interface needs the WinUSB driver. Audio is not affected.

1. Plug in the receiver and start [Zadig](https://zadig.akeo.ie).
2. Choose Options, List All Devices, and select "Wireless microphone (Interface 0)".
3. Choose WinUSB and click Replace Driver.

To undo it, open Device Manager and expand Universal Serial Bus devices. Find the "Wireless microphone"
whose Hardware Ids (Properties, Details tab) include `MI_00`. Uninstall it with "Attempt to remove the
driver for this device" ticked, then plug the receiver in again. Without the tick, Windows reuses WinUSB.

## Build requirements

Rust (MSVC), Visual Studio C++ Build Tools, CMake and Ninja.

## What it does

- Battery and connection status of both mics
- Noise cancellation: off, weak, strong
- Mic volume, 1 to 6
- Volume lock (camera receiver only, as in the phone app)
- Microphone level check
- Firmware versions and serial numbers

The Lark A1 has no volume lock, adds a medium noise cancellation level, and also has:

- Channel mode: mono or stereo (in stereo, the USB audio carries different left and right channels)
- Equalizer and reverb
- Mute for each mic, and mic identification
- Automatic power off and indicator light

For the phone speaker setting and firmware updates, use the phone app.

The hooks and formatting also need the nightly toolchain's rustfmt. Set up the pre-commit hooks once:

    cargo install prek
    prek install

They run these checks:

    cargo +nightly fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
