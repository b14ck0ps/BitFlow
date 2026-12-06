# BitFlow — Design

Status: approved 2026-12-06. Implementation plan: [plan.md](plan.md).

## 1. Understanding summary

- **What:** a tiny Windows 11 app that shows live network throughput as two lines of text, `120 KB/s ↑` / `2.4 MB/s ↓`, sitting on the taskbar just left of the tray.
- **Why:** glanceable "is something using my network?" without opening Task Manager.
- **Who:** a single user on their own PC.
- **Stack:** Rust (stable), one dependency: `windows-sys`. No GUI framework, no async runtime.
- **Behaviour:** bytes/second, auto-scaled (B, KB, MB, GB), or megabits/second when **Megabits only** is on; refreshed every 1 s, summed over all physical adapters.
- **Features:** right-click menu with **Start with Windows** (toggle), **Megabits only** (toggle, remembered across restarts) and **Exit**. Bottom or vertical (left/right) taskbar; text shrinks to fit narrow bars.
- **Non-goals (v1):** speed test, adapter picker, drag-to-move, history/graphs, settings file, multi-monitor, top taskbar, installer, auto-update.

## 2. Assumptions

| # | Assumption |
|---|------------|
| A1 | Under 0.1% CPU idle, about 2–3 MB RAM, release exe under 300 KB. |
| A2 | Primary monitor only; taskbar at the bottom (the Windows 11 default). |
| A3 | Reads byte counters only. No packet inspection, no network calls of its own. |
| A4 | Autostart uses `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, so no admin rights. |
| A5 | Recovers its position after Explorer restarts, a resolution change or a DPI change. |
| A6 | Built with `cargo build --release`; no signing, no installer. |
| A7 | Text colour follows the taskbar theme: white on dark, black on light. |
| A8 | Hidden while a fullscreen app (game, video, presentation) is in front. |
| A9 | KB = 1024 bytes (Task Manager convention), label stays "KB". Mb = 10^6 bits (network convention). |
| A10 | The only persisted setting is `Megabits` (DWORD) under `HKCU\Software\BitFlow`; no settings file. |

## 3. Decision log

| # | Decision | Alternatives considered | Why |
|---|----------|-------------------------|-----|
| D1 | Show live traffic | Active speed test; both | User choice. Zero bandwidth, no server, always-on value. |
| D2 | Borderless overlay window inside the taskbar | Tray icon + tooltip; deskband | Deskbands were removed in Windows 11. A tray icon is unreadable at a glance. |
| D3 | `windows-sys` only | Zero crates; GUI/tray crates | User choice. Official, zero-cost bindings with no hand-written struct layouts to get wrong. |
| D4 | Bytes/s by default, optional Mb/s, 1 s refresh | Bits/s only; 0.5 s | Bytes match Task Manager and browsers. Mb/s was added as a toggle: one unit keeps the text width steady, which matters on narrow vertical bars. |
| D5 | Counters from `GetIfTable2`, physical interfaces only | Performance counters (PDH); `GetIfEntry2` per adapter | One call returns every adapter with 64-bit counters. Filtering on `HardwareInterface` drops the filter/WFP/virtual duplicates that would double-count. VPN traffic still rides a physical adapter, so it is counted once. |
| D6 | Rate = Δbytes / real elapsed time (`GetTickCount64`) | Assume exactly 1000 ms | Timers drift and coalesce; real elapsed time keeps the number honest. |
| D7 | Per-pixel alpha via `UpdateLayeredWindow` | Colour-key transparency (`LWA_COLORKEY`) | A colour key leaves coloured fringes on anti-aliased text over the Mica taskbar. Rendering white-on-black and using luminance as alpha gives clean, smooth text with about 20 lines of code. |
| D8 | Overlay is a `WS_CHILD` of `Shell_TrayWnd`, raised to `HWND_TOP` among its children when needed; a hidden top-level control window owns the timer, menu and broadcasts | Topmost popup owned by the taskbar | A child is covered and uncovered with the taskbar in the same frame, so fullscreen apps need no detection. The owned topmost popup lagged behind the taskbar when leaving fullscreen. A layered child needs the Windows 8+ `supportedOS` manifest, embedded by `build.rs`. The child dies with Explorer and is recreated on `TaskbarCreated` or the next tick. Cost: the two threads' input queues are attached, so a hung overlay could stall the taskbar. |
| D9 | No fullscreen detection: the taskbar hides the child with itself | `SHQueryUserNotificationState` polling; `ABN_FULLSCREENAPP` appbar notification | Polling lagged up to 1 s and `QUNS_BUSY` fired for monitor-sized desktop widget layers. `ABN_FULLSCREENAPP` hid instantly but arrived late when fullscreen ended. |
| D10 | Single instance via a named mutex | None | Autostart plus a manual launch would otherwise stack two overlays. |
| D12 | Font size is fitted to the wider of a typical widest rate (`888 KB/s`) and the current text | Fit the current text only; fit the worst case (`1000 KB/s`) | Fitting the current text made the font jump when the unit changed; the worst case made it too small. |
| D11 | Theme read from `...\Themes\Personalize\SystemUsesLightTheme` and re-read on `WM_SETTINGCHANGE` | Always white text | White text is invisible on a light taskbar. |

## 4. Architecture

A single thread with a standard Win32 message loop. No threads, no async.

```
WinMain
 ├─ single-instance mutex ──(exists)──> exit
 ├─ per-monitor-v2 DPI awareness
 ├─ register classes, create hidden control window (WS_POPUP, WS_EX_TOOLWINDOW)
 ├─ SetTimer(1000 ms)
 └─ message loop
      control: WM_TIMER -> net::sample -> rate -> fmt -> render; (re)create the
               overlay child (WS_CHILD, WS_EX_LAYERED|NOACTIVATE) in Shell_TrayWnd,
               keep it placed and on top of the taskbar's children
      overlay: WM_RBUTTONUP -> popup menu (Start with Windows ✓ / Megabits only ✓ / Exit)
      TaskbarCreated,
      WM_DISPLAYCHANGE,
      WM_DPICHANGED     -> taskbar::place
      WM_SETTINGCHANGE  -> re-read theme, re-render
      WM_DESTROY        -> PostQuitMessage
```

### Modules (`src/`)

| File | Responsibility | Pure / testable |
|------|----------------|-----------------|
| `main.rs` | Entry, window class, message loop, menu, wiring | no |
| `net.rs` | `totals() -> (rx, tx)` via `GetIfTable2`; `rate(prev, cur, ms)` | `rate` and the row filter: yes |
| `fmt.rs` | `format_rate(bytes_per_sec)`, `format_mbps(bytes_per_sec)` -> String | yes |
| `taskbar.rs` | Find the taskbar and tray rects, compute our rect, light/dark theme | rect maths: yes |
| `render.rs` | Draw two lines into a 32-bpp DIB, build alpha, `UpdateLayeredWindow` | no |
| `autostart.rs` | `is_enabled()`, `set(bool)` on the HKCU Run key | no |
| `settings.rs` | `megabits()`, `set_megabits(bool)` on `HKCU\Software\BitFlow` | no |

## 5. Data flow (each tick)

1. `GetIfTable2` returns the interface rows. Keep a row if it is `HardwareInterface`, not loopback, and `OperStatus == Up`. Collect `InOctets` and `OutOctets` per adapter (keyed by `InterfaceLuid`), then `FreeMibTable`.
2. `rate = Σ cur.saturating_sub(prev) * 1000 / elapsed_ms` over adapters present in both samples. An adapter that comes up mid-run does not add its lifetime count as a spike; one that resets reads 0.
3. Format each rate: below 1 KB shows `512 B/s`; below 10 of a unit shows one decimal (`2.4 MB/s`); otherwise none (`120 KB/s`).
4. Render `up ↑` on top and `down ↓` below, right-aligned, in Segoe UI Variable Text, 14 px scaled for DPI: semibold values, dimmed regular arrows.
5. If the frame is unchanged and the window is still in place, skip `UpdateLayeredWindow`.

## 6. Placement

- `FindWindowW("Shell_TrayWnd")` gives the taskbar rect. The child `TrayNotifyWnd` gives the left edge of the tray.
- Our rect is the full taskbar height, a fixed width (enough for `1023 KB/s ↓` at the current DPI), and its right edge sits 4 px left of the tray.
- Visible taskbar child windows owned by processes other than Explorer (third-party widgets) are dodged: if one overlaps our rect, we move 4 px left of it. Re-checked every tick. Children at least half the taskbar wide are ignored.
- **Fallback:** if `TrayNotifyWnd` is missing or empty (Windows 11 builds vary), use the right edge of the taskbar minus a DPI-scaled default tray width. **Risk R1**, checked by the spike in plan step 2.

## 7. Error handling and edge cases

| Case | Behaviour |
|------|-----------|
| `GetIfTable2` fails | Keep the last text, retry next tick |
| No adapters up | Show `0 B/s` |
| Counter goes backwards | Show 0 for that tick (saturating) |
| Explorer restarts | `TaskbarCreated` message, then re-place |
| Taskbar not found | Hide the window and retry placement each tick |
| Taskbar auto-hide | Not handled in v1; the overlay stays visible at the bottom edge (accepted) |
| Fullscreen app in front | Covered together with the taskbar; nothing to do |
| Registry write fails | Menu check state reflects the real registry value afterwards |
| Second launch | Mutex exists, so exit silently |
| Exe moved after enabling autostart | Run entry is stale; toggling off and on fixes it (accepted) |

## 8. Risks

- **R1:** Tray position lookup on Windows 11 is not a documented API. Mitigated by the fallback width and the spike in plan step 2.
- **R2:** Overlapping the tray when it grows (new icons, input indicator). Re-placing every tick limits overlap to at most 1 s.
- **R3:** Future Windows taskbar redesigns can break placement. Accepted for a personal tool.

## 9. Testing strategy

- **Unit tests (`cargo test`):** `format_rate` boundaries (0, 1023, 1024, 10 239, 1 MiB, GiB); `rate` with a normal delta, a counter reset and a zero elapsed guard; the row filter excludes loopback and non-hardware rows; placement maths with and without a tray rect.
- **Manual check:** start a large download and compare `↓` against Task Manager's Ethernet/Wi-Fi graph (within about 10%). Also: toggle the light/dark theme, restart Explorer, play a fullscreen video, change display scaling to 150%, toggle Start with Windows and log out and back in, launch twice.
