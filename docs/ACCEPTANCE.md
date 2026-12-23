# Display task acceptance · 23 December 2026

The starting checkout was clean on `master` at `bb3b185`. The baseline audit covered the requirements, test plan, existing modules and contract tests. The desktop slice keeps the Rust runtime, job transitions, input coordinator, permission ledger, screen and provider interfaces. Native Win32 controls keep the message loop independent of blocking work without a browser runtime.

## Windows observations

Test machine running Windows 11 Home x64, build 26300.10251, English Settings, one active primary monitor, 96 DPI. The signed-in user ran the app without elevation. The repository's inherited Low integrity label prevented a directly built executable from reading Settings. The successful release build used `%LOCALAPPDATA%\OrbitDesktop\build\release\orbit-desktop.exe`. No Windows permissions or security settings were changed.

| Check | Evidence and outcome |
| --- | --- |
| Synthetic windows first | Two temporary Orbit windows exercised native capture, a scoped left click and Space. Moving focus to the decoy blocked further input. The decoy remained unchecked. A later run interrupted a held press and confirmed release, rejected new input and rejected capture after Stop. |
| Local Display | The interactive worker test and the release GUI both opened Settings, navigated to Display and reported **1920 × 1080 pixels** for the **primary monitor, the only active display**. The GUI used `เปิด Windows Settings ไปที่ Display แล้วบอกความละเอียดหน้าจอปัจจุบัน` with Go off. |
| Source of the result | Windows UI Automation exposed the selected item `1920 × 1080 (Recommended)` in `SystemSettings_Display_Resolution_ComboBox`. Orbit checked window-rendered pixels and the selected control across observations. Neither the monitor bounds nor the recommended suffix supplies the answer. No display setting was changed. |
| Denial and Stop | Denying the navigation request in the GUI ended the job without a click. Stop after local capture approval returned the GUI to a stopped state without a late result. A separate Runtime test blocked a test provider, cancelled it from another thread, discarded its late proposal and retried failed cleanup. |
| OpenCode Go | Three authorized synthetic attempts were made during integration. The first two failed. The third authenticated, read all six colored blocks in a generated PNG correctly and returned the expected single `orbit_step` tool call with `deepseek-v4.1-flash`. No user screenshot was sent or saved by Orbit. |

Orbit opens [Windows Settings](https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-settings) using a fixed `ms-settings:system` launch. Only the verified Display row may receive a UI Automation Invoke. The synthetic mouse and keyboard adapter is restricted to Orbit-owned controls. No desktop-wide input injection is used.

## Automated checks

| Suite | Result |
| --- | --- |
| Baseline offline | 162 library + 120 integration = 282 passed, plus 1 doctest |
| Windows release offline | 167 library + 6 binary + 120 integration = 293 passed, plus 1 doctest. Three interactive or billable tests ignored by default |
| Opt-in checks | Synthetic windows, live local worker and synthetic Go probe each passed separately during development. These are excluded from the offline totals. |

The release executable and tests use the pinned Rust 1.100.1 toolchain. Formatting, Clippy with warnings denied and the locked release build passed locally. The final GUI run returned 1920 × 1080 with OpenCode Go disabled. The tested executable was 2,373,120 bytes with SHA-256 `F4DCE8FEBD6963A78B07C340E002A07BF1448C0818C7015DF718B68A1769762F`. See [the Windows workflow](../.github/workflows/windows.yml) for CI. A hosted CI run remains unverified.

## Reproduction

Follow the [launch guide](../README.md). Run the following in a standard-user PowerShell window in the repository. For `--offline`, first populate the dependency cache with `cargo fetch --locked` if necessary.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'OrbitDesktop\build'
cargo fmt --all -- --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --release --locked --offline
cargo build --release --locked --offline
```

On an interactive test desktop, run the synthetic test first. Keep the test windows visible, and activate the indicated title bar if Windows does not grant focus.

```powershell
cargo test --release --locked --offline --bin orbit-desktop synthetic_windows -- --ignored --nocapture
```

For the local worker test only, the following command explicitly allows opening Settings, reading controls, capturing the Settings window in RAM and approving Display navigation automatically. It requires an unlocked, focused test desktop. To exercise denial or Stop, use the GUI instead.

```powershell
$env:ORBIT_LOCAL_DISPLAY_TEST = 'allow'
try {
    cargo test --release --locked --offline --bin orbit-desktop live_display -- --ignored --nocapture
} finally {
    Remove-Item Env:ORBIT_LOCAL_DISPLAY_TEST
}
```

The separate `approved_go_probe` test is billable. It requires `OPENCODE_API_KEY` and `ORBIT_ALLOW_PROBE=one`. Only opt in for a newly authorized request. Cargo's `--offline` flag only affects Cargo dependency resolution. It does not disable networking in the launched program. See [OpenCode Go](https://opencode.ai/docs/console/go/) and the [inference interface](https://opencode.ai/docs/console/api/inference/).

## Limits of the evidence

- Multiple and mirrored displays were tested with supplied monitor and path counts. No physical multi-monitor, hot-plug or mixed-DPI run was performed. Orbit stops on ambiguity. Thai input was verified against English Settings. Thai Settings remains unverified.
- Tests compared changed pixels and expired observations, checked PNG redaction and rejected multiple or malformed model calls. Real Settings crops were never submitted to Go. Online navigation, live remote cancellation and provider retention are unverified.
- The decoy check covers the designated Windows controls. There was no system-wide input trace. There was no attempt to automate a secure desktop or UAC.
- Stop cannot undo a request already delivered. A stalled OS call can delay cleanup indefinitely. The UI reports unconfirmed cleanup after two seconds and blocks new work until the worker confirms it.
- The broader [test plan](TEST_PLAN.md) includes future milestones. No acceptance claim is made for voice, overlays, general application control or other providers.
