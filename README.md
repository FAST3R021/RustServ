# RustServ

A fast, modern replacement for Windows `services.msc`, built with Rust and GPUI.

`services.msc` has barely changed in 20 years. RustServ does the same job in one clean window: search, filter, start, stop and inspect every Windows service without digging through old dialogs.

![RustServ](assets/screenshot.png)


## Download

**[⬇ Download RustServ for Windows](https://github.com/FAST3R021/RustServ/releases/download/v1.1/RustServ-Setup.exe)**

Run the installer and you're done. No Rust needed.

Windows 10 / 11, 64-bit.


## Features

- **Instant search** across service names and display names
- **Filters** for Running, Stopped and Disabled, with live counts
- **Start, Stop, Restart, Pause, Resume** from the panel, the menu, or a right click
- **Double click** a row to start or stop it
- **Startup type** switching: Automatic, Manual, Disabled
- **Dependencies** both ways: what a service needs, and what needs it
- **Recovery settings**: first, second and subsequent failure actions
- **Log On account** switching between Local System, Local Service and Network Service
- **Properties window** with General, Log On, Recovery and Dependencies tabs
- **Letter rail** to jump through the list, with a scroll percentage indicator
- **Sortable columns**: Name, Status, Startup, PID
- **Export** the full service list to a text file
- **Clear errors**: if a service stops again by itself, RustServ tells you why
- **Administrator detection** with one-click restart as Administrator

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Ctrl + F | Search |
| Up / Down | Move in the list |
| Page Up / Page Down | Jump 20 services |
| A - Z | Jump to a letter |
| Esc | Close menus and windows |

## Build

You need Rust and the Visual Studio Build Tools (for link.exe).

    git clone https://github.com/FAST3R021/RustServ.git
    cd RustServ
    cargo run --release

Starting and stopping services needs Administrator rights. RustServ detects this and offers to restart itself as Administrator.

## Author

Made by [FAST3R021](https://github.com/FAST3R021)

powershell
git clone https://github.com/FAST3R021/RustServ.git
cd RustServ
cargo run --release
Starting and stopping services needs Administrator rights. RustServ detects this and offers to restart itself as Administrator.

Author
Made by FAST3R021
