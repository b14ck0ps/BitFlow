# BitFlow — Implementation Plan

Design: [design.md](design.md). Each step ends in a runnable state with a check.

## Step 1 — Scaffold
- `cargo init --name bitflow` (binary). Add `.gitignore` (`/target`).
- `Cargo.toml`:
  - dependency `windows-sys` (latest, pinned) with features: `Win32_Foundation`, `Win32_UI_WindowsAndMessaging`, `Win32_Graphics_Gdi`, `Win32_NetworkManagement_IpHelper`, `Win32_NetworkManagement_Ndis`, `Win32_System_Registry`, `Win32_UI_Shell`, `Win32_UI_HiDpi`, `Win32_System_LibraryLoader`, `Win32_System_Threading`, `Win32_System_SystemInformation`.
  - `[profile.release]`: `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, `opt-level = 3`.
- `main.rs`: `#![windows_subsystem = "windows"]` (release only, via `cfg_attr(not(debug_assertions), …)` so debug keeps a console for prints).
- **Check:** `cargo build --release` succeeds.

## Step 2 — Spike: taskbar placement (risk R1)
- `taskbar.rs`: `find()` returns the taskbar rect and tray rect. Print both in a debug build.
- Pure `place(taskbar, tray: Option<RECT>, width) -> RECT` with unit tests for both branches.
- **Check:** on this PC, the printed `TrayNotifyWnd` rect matches the visible tray. If it doesn't, tune the fallback constant before continuing.

## Step 3 — Counters and formatting (pure core)
- `fmt.rs`: `format_rate(f64) -> String` with tests (see design §9).
- `net.rs`: `struct Totals { rx: u64, tx: u64 }`, `totals() -> Option<Totals>` via `GetIfTable2` with a `keep(row)` filter, then `FreeMibTable`. Add `rate(prev, cur, elapsed_ms) -> (f64, f64)` with tests.
- **Check:** `cargo test` passes. A debug build prints rates every second, compared against Task Manager during a download.

## Step 4 — Overlay window and rendering
- `main.rs`: named mutex `Local\BitFlow` for a single instance; `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`; register two classes; create a hidden `WS_POPUP` control window that owns the 1000 ms timer and gets broadcasts; create the overlay as a `WS_CHILD` of `Shell_TrayWnd` with `WS_EX_LAYERED | WS_EX_NOACTIVATE`; message loop. `build.rs` embeds `bitflow.manifest` (Windows 10 `supportedOS`), which layered child windows require.
- `render.rs`: create a 32-bpp top-down DIB section and a DPI-scaled Segoe UI font. Draw white-on-black with `DrawTextW` (right-aligned, two lines). Convert per pixel: alpha = max(R, G, B); colour = theme colour premultiplied by alpha. Then `UpdateLayeredWindow`. Skip the update if the text and rect are unchanged.
- Each tick: recreate the overlay if its taskbar parent changed; `SetWindowPos(HWND_TOP, …, SWP_NOACTIVATE|SWP_SHOWWINDOW)` only if it moved, is hidden, or is no longer the taskbar's top child. Skip the taskbar children of our own process when dodging widgets.
- **Check:** text appears left of the tray, is readable, and stays on top after clicking the taskbar.

## Step 5 — Robustness
- `RegisterWindowMessageW("TaskbarCreated")`, plus `WM_DISPLAYCHANGE` and `WM_DPICHANGED`, call `place()`, which rebuilds the font for the new DPI.
- Theme: read `SystemUsesLightTheme`; on `WM_SETTINGCHANGE` with `lParam == "ImmersiveColorSet"`, re-read and re-render.
- Fullscreen: nothing to do; the overlay is covered along with the taskbar.
- **Check:** restart Explorer (`Stop-Process -Name explorer`), switch light/dark, set 150% scaling, play a fullscreen video. The overlay recovers or hides correctly each time.

## Step 6 — Menu and autostart
- `autostart.rs`: `is_enabled()` and `set(on)` on `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `BitFlow` = `"<quoted exe path>"` (from `GetModuleFileNameW`).
- `WM_RBUTTONUP`: `SetForegroundWindow`, then `TrackPopupMenu` with "Start with Windows" (checked from `is_enabled()`) and "Exit". Exit calls `DestroyWindow`, which posts quit.
- **Check:** toggle on, confirm in `regedit`; sign out and back in and it starts; toggle off and the value is gone; Exit quits cleanly; a second launch exits immediately.

## Step 7 — Final verification
- `cargo test`; `cargo clippy -- -D warnings`; `cargo build --release`; record the exe size (target under 300 KB).
- Run for 10 minutes: CPU about 0% and memory steady in Task Manager.
- Run the full manual checklist in design §9.
- Add a short `README.md` covering build, run and autostart.
