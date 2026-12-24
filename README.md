# Hollyland Control

Controls a Hollyland Lark M2 receiver (model 6301) from Windows, without the phone app.
Speech goes through [Prism](https://github.com/accessware/prismer), so it uses your running screen reader.

Press Alt+Shift+H anywhere to hear the battery status while it is running. The Hotkeys button changes this: choose Set Shortcut, then press the combination.

Settings are in `hollyland-control.toml` next to the program, created on first run:

    hotkey = "Alt+Shift+H"

## Receiver driver (once per computer)

The receiver's control interface needs the WinUSB driver. Audio is not affected.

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

For the phone speaker setting and firmware updates, use the phone app.