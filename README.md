# Winux

Winux is a Rust desktop customization app for Windows 11. Its main interface is built with egui and uses a portable `.winux` profile format.

## Run

Install the Rust toolchain, then run the app from this repository:

```sh
cargo run -p winux
```

Check the workspace and run the portable core tests with:

```sh
cargo check --workspace
cargo test -p winux-core
```

## Current features

- Taskbar auto-hide with a saved original setting and restore control.
- Wallpaper changes with a saved original wallpaper and restore control.
- Windows app light/dark theme control with a saved registry value.
- Profile-backed Winux light/dark palette and accent color.
- Clock preview widget stored in the active profile.
- Import and export of `.winux` profile folders containing `rice.toml`.
- Recovery page for restoring supported Windows changes.

Windows system changes are disabled on other operating systems. Editing a profile's `rice.toml` directly is supported; Winux reloads it when the interface refreshes.

## Profile location

The default profile is stored at `%APPDATA%\\Winux\\profiles\\Default.winux` on Windows. The `.winux` folder contains a human-editable `rice.toml` file.
