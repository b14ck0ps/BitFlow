# BitFlow

Live network throughput as two lines of text on the Windows 11 taskbar, left of the tray
(and left of other programs' taskbar widgets).

![BitFlow on the taskbar: upload and download speed](assets/screenshot.png)

## Why does this exist?

I had one simple question: *"what is eating my internet?"*

So I went looking for a tiny network speed meter. A brave journey. Here is what I found:

- **Contestant #1:** paid, with 47 features. I wanted two numbers. It wanted a relationship.
- **Contestant #2:** a "widget" that also showed the weather, my CPU, the moon phase and probably
  my horoscope. Sir, I asked about the internet.
- **Contestant #3:** built on something so hungry that it ate RAM like it was an all-you-can-eat
  buffet. A speed meter should not need its own speed meter.

At this point a reasonable person would give up and open Task Manager.

I am not that person.

I had a little chat with Claude Opus, one thing led to another, and now I own a whole Rust
project whose entire job is to show an up arrow and a down arrow. One dependency
(`windows-sys`), a tiny exe, zero horoscopes.

Did I save time? Absolutely not. Am I proud? Unreasonably. :p

## Build and run

```powershell
cargo build --release
```

The exe is `target/release/bitflow.exe`.
A debug build keeps a console and prints placement and rates every second.

Right-click the readout for the menu:

- **Start with Windows**: adds or removes `BitFlow` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
  If you move the exe, toggle it off and on again.
- **Megabits only**: shows every rate in Mb/s instead of auto-scaled bytes. Saved as `Megabits` under `HKCU\Software\BitFlow`.
- **Exit**

Bottom taskbar on the primary monitor only. See [spec/design.md](spec/design.md).
