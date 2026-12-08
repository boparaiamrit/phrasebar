<p align="center">
  <img src="docs/images/cover.png" alt="phrasebar: type ;; at the end of any sentence in any Windows chat or editor to highlight and rephrase it locally on GPU" width="100%">
</p>

<p align="center">
  <a href="https://github.com/boparaiamrit/phrasebar/releases/latest"><img src="https://img.shields.io/github/v/release/boparaiamrit/phrasebar?color=7c5cff&label=release" alt="Latest release"></a>
  <a href="https://github.com/boparaiamrit/phrasebar/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/boparaiamrit/phrasebar/ci.yml?branch=main&label=CI" alt="CI"></a>
  <img src="https://img.shields.io/badge/Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-native-1f1d2e" alt="Windows, macOS and Linux native">
  <img src="https://img.shields.io/badge/built%20with-Rust-1f1d2e?logo=rust" alt="Built with Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-7c5cff" alt="MIT license"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#how--works-zero-keylogging-security">Zero-Keylogging Security</a> ·
  <a href="#local-open-models-zero-ollama">Open Models</a> ·
  <a href="#portable-mode">Portable mode</a> ·
  <a href="#cli-helpers">CLI</a> ·
  <a href="#build-from-source">Build</a>
</p>

---

**phrasebar** is a single native Rust + GPUI desktop binary for **Windows, macOS, and Linux** that polishes rough sentences and paragraphs **right where you type**. Finish your draft in Slack, WhatsApp, Microsoft Teams, Discord, Chrome, Safari, Firefox, Edge, VS Code, Cursor, Notion, Gmail, or Notepad with **`;;`** (or highlight any text and press **`Ctrl + ;`** / **`⌘ + ;`**) — Phrasebar erases `;;`, **smart-selects your whole chat field or current paragraph cleanly**, floats a **focus-free animated constellation orb** right above your input box, and replaces the text in-place using a **100% local open-weight GGUF model** on your GPU.

No cloud API keys, no monthly subscriptions, no Ollama background daemon, no Electron, and **zero keylogging** — Phrasebar never buffers, logs, or inspects normal typing.

## Highlights

- **Security-first zero-keylogging `;;` trigger (`0-byte` character buffer).** Phrasebar's Windows `WH_KEYBOARD_LL` listener holds **only** a 1-byte semicolon counter (`0` or `1`) and a monotonic timestamp (`size_of::<SemicolonDetector>() <= 16`). Every letter, number, password character, symbol, or `:` (`Shift + ;`) immediately resets the counter to `0` and passes straight through untouched. Text is read from the active input **only** at the exact instant you type `;;`.
- **Deterministic Zero-Drift Smart Selection (`IUIAutomation` + `Ctrl + ;` Manual Highlight).** Never walks backward character-by-character with `Shift + Left` (eliminating wrapped-line, emoji, `\r\n`, and `@mention` drift):
  1. **Chat Boxes & Short Inputs (`<= 600` chars & `<= 2` paragraphs):** uses **`Ctrl + Shift + Home`** (with `Ctrl + A` fallback) to select and polish your **entire draft** in one atomic shortcut.
  2. **Long Documents, Emails & Editors (`> 600` chars or `3+` paragraphs):** uses **`Ctrl + Shift + Up`** once to select **only the current paragraph** back to the previous newline, leaving earlier paragraphs and their rich formatting untouched.
  3. **Manual Override (`Ctrl + ;`):** highlight any phrase, single sentence, or multi-paragraph block yourself and press **`Ctrl + ;`** to polish **only your exact selection**. Native **`Ctrl + Z`** undo works everywhere.
- **Focus-free floating constellation animation at your caret (`WindowKind::PopUp`).** A frameless `WS_EX_NOACTIVATE` dark-glass capsule floats right above your active text caret (`GetGUIThreadInfo` + multi-monitor DPI scaling) with an 8-bead orbiting constellation ring, central sparkle emblem, and sweeping comet ribbon — never stealing focus from your chat box.
- **Self-contained local `llama.cpp` Vulkan / Metal / CPU engine — zero Ollama needed.** Downloads and manages official `llama.cpp` GPU binaries (`127.0.0.1` loopback only) and verified state-of-the-art open GGUF weights (**Google Gemma 4 `E4B` & `E2B`**, **Alibaba Qwen 3.5 `4B`, `2B`, `0.8B` & `9B`**, **Gemma 3 `4B`**, and **Sarvam Translate `4B`**) directly from Hugging Face in one click.
- **Five instant tone presets + inline translation.** Switch anytime between **Natural & Clear**, **Professional**, **Concise**, **Warm & Friendly**, and **Grammar Fix Only**, plus optional inline output translation (`English`, `Hindi`, `Punjabi`, `Spanish`, `French`, `German`).
- **Starts automatically at Windows Sign-In by default.** Installs cleanly per-user (`%LOCALAPPDATA%\phrasebar\bin\phrasebar.exe`) with zero UAC prompt, pre-warms your chosen GGUF model silently in the system tray at login, and keeps first-`;` latency down to **~120–220 ms** on GPU.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/images/studio.png" alt="Studio & Playground: live floating constellation caret indicator, 5 rephrase tone presets, trailing sentence scope, and interactive sandbox"><br><sub><b>Studio & Playground.</b> Live preview of the non-focus-stealing caret constellation capsule, 5 tone presets, Trailing Sentence vs. Whole Paragraph scope, and interactive local sandbox.</sub></td>
    <td width="50%"><img src="docs/images/models.png" alt="Open Models: Google Gemma 4 E4B/E2B, Qwen 3.5 4B/2B/0.8B/9B, and Sarvam Translate 4B local GGUF downloader"><br><sub><b>Local Open Models (Zero Ollama).</b> 1-click Hugging Face GGUF downloader & built-in `llama.cpp` Vulkan/Metal GPU manager (`Gemma 4 E4B`, `Qwen 3.5 4B`, `Gemma 4 E2B`, `Qwen 3.5 2B/0.8B/9B` & `Sarvam 4B`).</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/privacy.png" alt="Privacy & ;; Trigger: 16-byte zero-keylogging state machine, live streak meter, double-semicolon timing window, and password field protection"><br><sub><b>Privacy & `;;` Trigger.</b> Provable 0-byte keystroke buffer inspector, `;;` timing speed (`400 / 650 / 950 ms`), automatic password-field skip (`ES_PASSWORD`), and personal author rule.</sub></td>
    <td width="50%"><img src="docs/images/system.png" alt="System, GPU & Windows Sign-In: default login autostart, startup GPU pre-warm, Vulkan acceleration, and sanitized engine activity log"><br><sub><b>System, GPU & Startup.</b> Default Windows Sign-In autostart, background GPU model pre-warming, Dark/System/Light appearance, and zero-text sanitized engine telemetry.</sub></td>
  </tr>
</table>

## Install

Download the verified package for your operating system from the [latest release](https://github.com/boparaiamrit/phrasebar/releases/latest):

| System | Installer *(starts at login by default)* | Or portable archive |
| --- | --- | --- |
| Windows 10 & 11 (x64) | `phrasebar-<version>-windows-x64-setup.exe` | `phrasebar-<version>-windows-x64.zip` |
| macOS (Apple Silicon `arm64`) | `phrasebar-<version>-macos-arm64.dmg` | — |
| Ubuntu 24.04+, Debian 13+ (x64) | `phrasebar-<version>-linux-x64.deb` | `phrasebar-<version>-linux-x64.tar.gz` |
| Fedora 40+, RHEL 10+ (x64) | `phrasebar-<version>-linux-x64.rpm` | `phrasebar-<version>-linux-x64.tar.gz` |

Each release is built, unit-tested, and installer/package smoke-tested natively on Windows, macOS, and Linux by GitHub Actions before it is published.

- **Windows:** Run `phrasebar-<version>-windows-x64-setup.exe` (no administrator rights needed). Installs to `%LOCALAPPDATA%\phrasebar\bin`, adds a Start Menu shortcut, and registers **Start at Windows Sign-In** (`--background`) automatically.
- **macOS:** Open the `.dmg`, drag **Phrasebar** to `Applications`, right-click → **Open** on first launch, and grant **Accessibility** permission in *System Settings → Privacy & Security → Accessibility* (enables global `;;` and `⌘;` / `⌘V` replacement; local GGUF inference runs natively on **Apple Metal GPU**).
- **Linux:**
  ```bash
  sudo apt install ./phrasebar-<version>-linux-x64.deb   # Ubuntu, Debian
  sudo dnf install ./phrasebar-<version>-linux-x64.rpm   # Fedora, RHEL
  ```
  *(For auto-selection & paste on Linux, install `xdotool` on X11 or `wtype` on Wayland; local GGUF inference runs on **Vulkan GPU** with automatic CPU fallback.)*

## Quick start

1. Launch **Phrasebar** — click **Download & Warm Up** once (or just type `;;` anywhere and Phrasebar downloads the built-in `llama.cpp` Vulkan runner + your selected open model automatically).
2. Click into any chat or text box (Slack, WhatsApp, Teams, Chrome, VS Code, Notepad) and type naturally:
   ```text
   hey can u check why prod deploy failed and let me know asap;;
   ```
3. The instant you press the second `;`:
   - `;;` vanishes and your sentence highlights in place.
   - The floating constellation orb shimmers right above your cursor for ~150 ms.
   - Your sentence becomes:
     ```text
     Hey, could you check why the production deploy failed and let me know as soon as possible?
     ```
4. Press **`Ctrl+Z`** anytime in any app to revert to your exact original typing, or press **`Esc`** while the orb is spinning to cancel mid-flight.

## How `;;` Works (Zero-Keylogging Security)

Traditional grammar tools attach invasive continuous text hooks or stream every paragraph you write to cloud servers. Phrasebar enforces four strict local security boundaries:

| Boundary | Guarantee in `src/trigger.rs` & `src/rewrite.rs` |
| --- | --- |
| **0-Byte Keystroke Buffer** | `SemicolonDetector` stores only `count: u8` (`0` or `1`) and `first_at_ms: u64`. No `String`, no `Vec<char>`, and no keystroke decoding ever runs on normal keys. |
| **Password Field Exclusion** | Automatically checks both Windows UI Automation `CurrentIsPassword` (Chrome, Edge, Electron `<input type="password">`) and Win32 `ES_PASSWORD` (`0x0020`), skipping password boxes completely. |
| **Question-Safe Prompt Isolation** | Wraps input inside structured JSON (`text_to_rephrase`) with few-shot question-preservation rules so questions (`"can u check logs;;"`) are **rephrased**, never answered. |
| **100% Loopback & Zero Disk History** | `llama-server` binds strictly to `127.0.0.1` (`--no-webui`), your prior clipboard is restored after paste, and engine logs record only millisecond latency — never your sentences. |

## Local Open Models (Zero Ollama)

Switch models anytime from **Open Models (GGUF)** in Phrasebar Studio:

| Open Model | Size | Best for |
| --- | --- | --- |
| **Gemma 4 · E4B** *(default)* | ~4.64 GB | Google DeepMind's newest Gemma 4 Edge-4B Instruct (~4.5B active) · top-of-the-art natural tone & prose clarity |
| **Qwen 3.5 · 4B** | ~2.55 GB | Alibaba's newest 4B dense model *(Qwen 4 currently starts at `35B-A3B` MoE)* · blazing fast across 100+ languages |
| **Gemma 4 · E2B** | ~2.89 GB | Compact on-device Google Gemma 4 Edge-2B Instruct · fast Gemma 4 prose polish in under 3 GB |
| **Qwen 3.5 · 2B** | ~1.19 GB | Ultra-snappy 1.2 GB daily driver · sub-150 ms chat & email polishing with minimal VRAM |
| **Qwen 3.5 · 0.8B** | ~508 MB | Tiny 508 MB download · instant on any CPU-only laptop or integrated GPU |
| **Gemma 3 · 4B** | ~2.37 GB | Compact 2.4 GB dense Google Gemma 3 4B Instruct for 4–6 GB VRAM GPUs |
| **Qwen 3.5 · 9B** | ~5.29 GB | Heavyweight frontier nuance for multi-paragraph emails on 8–16 GB+ GPUs & Apple Silicon |
| **Sarvam Translate · 4B** | ~2.37 GB | Sarvam AI Gemma-3 4B · Indian English, Hinglish, Hindi, Punjabi & 22 Indic languages |

*(If you also use [voicebar](https://github.com/boparaiamrit/voicebar), Phrasebar automatically detects any shared GGUF weights or `llama-server` already downloaded in `%LOCALAPPDATA%\voicebar` so nothing is downloaded twice.)*

## Portable mode

Create an empty `portable.txt` file or a `phrasebar-data\` folder next to `phrasebar.exe` to keep all settings, `llama.cpp` binaries, and `.gguf` models self-contained beside the executable.

## CLI helpers

```powershell
phrasebar --version                                                  # print version
phrasebar --download-llm --model=gemma4-e4b                          # pre-download llama.cpp + Gemma 4 E4B
phrasebar --download-llm --model=qwen3.5-4b                          # pre-download llama.cpp + Qwen 3.5 4B
"hey can u check why prod deploy failed asap" | phrasebar --rewrite-stdin
"pls share the build report tmrw" | phrasebar --rewrite-stdin --style=professional
phrasebar --diag                                                     # inspect live status (zero user text)
```

## Build from source

```powershell
$env:CARGO_PROFILE_RELEASE_PANIC = 'unwind'
cargo test --release -j 4
Remove-Item Env:CARGO_PROFILE_RELEASE_PANIC

cargo build --release -j 4
```

## Layout

```text
src/
  main.rs          single-instance lifecycle, Per-Monitor DPI v2, background ;; worker, CLI & tray loop
  trigger.rs       0-byte WH_KEYBOARD_LL ;; detector, caret screen locator & sentence selection/paste
  overlay.rs       non-activating floating constellation caret capsule (WindowKind::PopUp, 60 fps)
  app_views.rs     Windows 11 Mica GPUI Studio (Playground, Open Models, Privacy & ;; Trigger, System)
  llama_engine.rs  self-contained built-in llama.cpp (b13045 Vulkan/CPU) manager & Hugging Face GGUF puller
  rewrite.rs       127.0.0.1 OpenAI-compatible sentence rephraser with question-safe prompt & 5 tone presets
  tray.rs          4-state procedural 32x32 RGBA system tray icon (;; + sparkle) & quick tone menu
  config.rs        open model catalog, default Windows Sign-In autostart, portable mode & atomic JSON config
  ui.rs            Violet-Indigo + Electric-Emerald GPUI Kit design tokens and controls
assets/            procedural SVG, 512x512 supersampled PNG, multi-size Windows .ico & Inter/JetBrains Mono
packaging/         Inno Setup 6 per-user Windows x64 installer (default Start-at-Login)
tools/             gen_icon.py & make_docs.py automated screenshot + 2000x1000 cover banner pipeline
```

## License

[MIT](LICENSE) © Amritpal Singh
