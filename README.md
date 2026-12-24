# ![Orbit Desktop](docs/images/orbit-hud.webp)

<p align="center">
  <strong>Ask Orbit about the active window by voice or text. Approve edits from the command bar.</strong><br>
  <samp>WINDOWS 11 x64 / RUST / V3 PREVIEW / <a href="LICENSE">MIT</a></samp>
</p>

<p align="center">
  <samp>
    <a href="#quick-start">START</a> ·
    <a href="#controls-and-recovery">CONTROLS</a> ·
    <a href="#model-setup">MODELS</a> ·
    <a href="#privacy-and-cost">PRIVACY</a> ·
    <a href="#build-and-launch">BUILD</a>
  </samp>
</p>

> [!IMPORTANT]
> **Use synthetic data only.** Live models and general desktop control remain unverified in this engineering preview. See the [test results](docs/V3_RESULTS.md) and [coverage matrix](docs/V3_MATRIX.md).
>
> **Stop from any window** &nbsp; <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>End</kbd>

## Quick start

Try counting PDFs in File Explorer. The offline demo runs locally without an API key or model download.

1. [Build and launch Orbit](#build-and-launch) as a standard Windows user. In **Model setup**, select **Offline demo** with `offline-v1` and click **Launch**. The command bar appears with the microphone off.
2. Open a small test folder containing only files, such as `one.pdf`, `two.pdf` and `notes.txt`. Show file extensions and keep the Explorer window entirely on one monitor.
3. Focus Explorer. Press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>O</kbd> or click the bar, type `Count PDFs` and press <kbd>Enter</kbd> once.
4. Read the full permission card. Check the window and requested access. Choose **Allow** to let Orbit read the file names or **Deny** if anything looks wrong.
5. For the three files above, expect **2 PDF names**. Orbit counts the names Explorer exposes to Windows UI Automation. Hidden or unloaded entries can be missing. Click **Done** to collapse the result.

## How approval works

For a text edit, Orbit shows the proposed text and target window before typing. In this [test run](docs/V3_RESULTS.md), Orbit checked the editor contents afterward and left the document unsaved.

| Review the request | Check the result |
| :---: | :---: |
| [![Permission card with the proposed text, target editor and Allow or Deny buttons](docs/evidence/v3/permission.png)](docs/evidence/v3/permission.png) | [![Result card confirming the editor text matched exactly and remained unsaved](docs/evidence/v3/result.png)](docs/evidence/v3/result.png) |

Keep restored documents closed. Use a blank multiline editor for test edits. If you use Notepad, use a clean profile with session restore off. Orbit may read the full text, selection and first visible line locally to check for changes. It can refuse a document that exceeds its readback limit.

### More commands to try

| Command | What to expect |
| --- | --- |
| `Please open Settings and read my display resolution` | Review the capture and click requests before Orbit reads the resolution. |
| `Read the visible controls` | Inspect the controls exposed by a supported test window. |
| `Last result` | Recall a verified result. |
| `Check again` | Repeat a supported read with fresh permission. |

You can also ask Orbit to point to a unique label or type a quoted sentence in a blank editor. Independently verify any model interpretation. Never approve access to sensitive windows or credentials, form submissions, privileged operations or transactions.

## Controls and recovery

| Action | Control |
| --- | --- |
| Open the bar | Click the bar or press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>O</kbd>. |
| Stop a task | Click **Stop** or press <kbd>Esc</kbd> inside Orbit. The bar stays open. |
| Stop from another window | Press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>End</kbd>. If that shortcut is busy, check Setup for <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Pause</kbd>. |
| Exit Orbit | Hover over the bar briefly and click **×** at the upper right, or choose **Exit** in the tray. If work or a draft is pending, choose **Cancel** to stay in Orbit. |

Click the Orbit taskbar icon to recall the bar. Click again while the bar is focused and idle to minimize it. The slide and fade effects respect the Windows animation setting.

Right-click the tray icon for **Settings**, **Pause**, **Resume draft**, **End Session**, **Diagnostics** or **Exit**. Resuming restores text for review and requires new permissions.

**After an interruption**, check the microphone, target window, held keys or buttons and any changes already made. Your input can interrupt a task. Orbit keeps work locked if it cannot confirm cleanup. It does not automatically undo changes, resend commands or recover after a crash.

## Model setup

Start with the [offline setup](docs/evidence/v3/setup.png) or select a provider and enter its exact model ID. For a hosted provider, enter your key only in **API key**. Choose **Text only** before launch to skip images.

**Launch** saves or replaces a supplied key in Windows Credential Manager. **Forget** removes the selected entry. Optional model checks use generated test content and may incur charges. **Decline** skips the requests but leaves the saved key in place. Reopen **Settings** to change models or retry setup. No credentials, purchases or model downloads are included.

| Setup choice | How it works |
| --- | --- |
| Offline demo | Local rules and a deterministic planner handle supported commands without a language model. |
| OpenAI | Uses the Responses API with a supported model ID. Luna and Terra remain unverified on live accounts. |
| Anthropic | Uses the Messages API with an API key and exact model ID. |
| Ollama | Connects to the fixed loopback endpoint on port `11434`. Verify the local service and any forwarding. |
| OpenCode Go | Metadata only. Desktop inference is disabled. |

## Privacy and cost

- **Screen sharing.** Check the text and image destinations separately. Drag over sensitive areas to mask them. **Allow** approves a single image by default. **Allow samples** requires a mask and separate approval for up to six image steps, 48 MiB of raw data and 180 seconds. Masks stay fixed when content moves. Secret detection can miss information. Stop if sensitive content might appear.
- **Local storage.** Orbit saves the last connected model, your offline, streaming and text-only preferences, the UTC day and the reserved request count in `%LOCALAPPDATA%\OrbitDesktop`. Orbit keeps no persistent conversation history.
- **Provider retention.** Each adapter uses a fixed endpoint. Providers, Windows and other apps may retain data. Orbit sends foreground OpenAI Responses requests with storage disabled. This does not guarantee zero retention.
- **Request limits.** Open the tray menu during setup to adjust the defaults of 6 calls per job, 36 per session and 108 per UTC day. Synthetic checks using the shared tracker count toward these limits. Metadata, external audio and other apps fall outside them.
- **Billing.** Request limits do not cap spending. Token counts and cost estimates may be unavailable. A pending call may already have incurred charges when you stop it.

### Voice input

Click the microphone to request permission to record one clip of up to 20 seconds. Run your own multilingual whisper.cpp listener at `127.0.0.1:8080` or use typed commands. Tap the microphone again to finish early. Orbit automatically submits the final transcript as a command after cleanup. Partial transcripts never run.

During a task, clicking the microphone requests an interruption first. The tray menu can enable Windows speech output. Orbit has no wake word, continuous listening, full-duplex audio or video streaming.

## Build and launch

Use Windows 11 x64, Rustup with the MSVC host, Visual Studio C++ Build Tools and a Windows SDK. Rustup reads [the toolchain pin](rust-toolchain.toml). From the repository root in standard-user PowerShell, run

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'OrbitDesktop\integration'
cargo build --release --locked
& "$env:CARGO_TARGET_DIR\release\orbit-desktop.exe" --check-input
```

The optional first-run check asks before exercising two temporary Orbit windows. Leave them visible and wait for the pass message. Then launch the assistant with

```powershell
& "$env:CARGO_TARGET_DIR\release\orbit-desktop.exe"
```

The build directory above avoids inheriting a Low integrity label from the checkout on the test machine. Orbit refuses to automate Settings when running at low or elevated integrity. Leave Windows security settings unchanged.

## Verification

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Ordinary tests skip interactive Windows, transport and billable checks. See the [v3 matrix](docs/V3_MATRIX.md) and [Windows dependency inventory](docs/DEPENDENCIES.md). See the [v3 run record](docs/V3_RESULTS.md) for separate evidence and opt-in commands, the [test plan](docs/TEST_PLAN.md) for broader coverage and [requirements](REQUIREMENTS.md) for the product goals.

## License

[MIT](LICENSE)
