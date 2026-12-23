# Orbit Desktop · Windows integration, 23 December 2026

**Trial gate open.** These are engineering observations, not certification. See the [ledger](REQUIREMENT_STATUS.md) for each requirement and [manifest](BUILD_MANIFEST.md) for local files. All fresh work was on top of master 680df5b2e7088e8910b7adfbbe7b78fc6e54efeb. No changes to REQUIREMENTS.md. Earlier results remain below for comparison.

## Build and host

- Clean baseline. Locked debug build, fmt, warning-denied Clippy and locked tests succeeded. 167 library, 6 binary and 120 integration tests passed, 3 ignored, plus one doctest. This independently reproduced the earlier total.
- Windows 11 Home 26H2 x64 26300.10251, English Settings, Thai user locale, UTC+7, one active primary 1920 × 1080 at 96 DPI, NVIDIA RTX 5060 Ti driver 32.0.16.2147. Interactive medium-integrity process with UAC enabled. Two recording devices enumerated. No mic opened by the checks. No security settings changed. One working profile, no VM snapshot resets, global event trace or full storage audit. No ENV-B/C, minimum OS or hosted CI result.
- Intermediate release executable 2,753,536 bytes, SHA-256 `675BA47C7F3B143CBE7698135EDCFF152DD44255CDA9FD6ACDBFFF6D48CAFA3D`. Its release test host SHA-256 `8A812BEF1F3D6CCF4D88A8B7DF1A5E815609B662B8E077D6E28EB15CE9BD3294` passed three offline runs of 303 tests plus a doctest each. Six ignored. The Editor and Display rounds below used this exact test host. Subsequent hardening changed Stop shortcut handling, local intent guards and target validation. Do not silently transfer those observations to a different revision.

## Delivered revision · final results

Unsigned local x64 release in `%LOCALAPPDATA%\OrbitDesktop\integration\release\orbit-desktop.exe`, 2,828,800 bytes, SHA-256 `285FC9CFE177E93AD2C70AED76B72819DB6AD8388634FF6EDB881965CE8C7899`. Release test host SHA-256 `815261996C2263219A74892EC9C5B73CC5F3D3A536530503EF6579D49F613DAA`. Same host configuration and fixture permissions as below. The test host is built from the same source with test-only code enabled.

| Check | Result on delivered revision |
|---|---|
| Build | Pinned Rust 1.100.1. `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked --offline -- -D warnings` and `cargo build --release --locked --offline` exited successfully. Node syntax check for windows-lab.mjs succeeded. |
| Offline U/I coverage | Three consecutive `cargo test --release --locked --offline` runs. Each had 167 library, 18 binary and 120 integration passes (305), plus 1 doctest. Zero failures. Six ignored. See actual test names in Cargo output for assertion scope. Includes malformed proposals, destination binding, mask bounds, changing data, protocol, rate-limit and budget tests. emergency_interrupts_without_ui_pump drives the dedicated listening thread with a test message while the UI is idle. |
| Loopback I-PROV-01 / I-STOP-01 subset | Separately ran mock_cancel_in_flight. A local TCP listener accepted an HTTP request and signalled cancellation before sending a response. Passed in 0.51 s. No credential, model or internet endpoint. |
| Editor W-FLOW-04/07/08 and W-OVERLAY-01 subsets | 11:15–11:16. Expanded editor_fixture passed three times (27.75, 21.87, 26.31 s). Repeated every Editor case below. Stroke, arrow, highlight and circle samples changed F0F0F0 to 18C0FE. Label sample changed to 47382E. Each returned to its previous pixel after destruction. This checks placement and contrast at sample points, not text quality or complete shapes. |
| Interruption and waiting W-FOCUS-01 / W-STEP-01 | In each expanded round the Thai coordination instruction entered 5. On waiting, the harness switched foreground to a disposable decoy and changed completion in the original window. Orbit paused with a focus error, preserved the answer and left foreground on the decoy. No false completion. |
| Text pointing and Stop | Separate local commands Point to A and ชี้ B produced composited outlines at client edges (150,100) and (550,300). The harness requested Stop for each, observed the mark disappear and confirmed the unchanged empty edit and focus. Typed instructions, no speech. |
| Display W-DISP-01 / W-FLOW-01 subset | 11:16–11:18. Three live_display rounds (22.83, 15.99, 18.77 s), Settings PID 11244, HWND 4D36B6, monitor 10001, row center (1110,256). Local, two automatic approvals per run. All returned 1920 × 1080 matching CIM. Then launched the delivered GUI, ran the Thai example, approved local Settings capture and Display navigation separately, saw the same verified result in both the result field and context. No setting changed. |
| GUI W-CONFIG-01 / E-GATE-01 metadata only | Fresh launch idle, empty queue, mic off, Local selected. Selected Go and approved only its public model listing. Orbit confirmed the selected model's advertised PNG, tool protocol and base URL in 4.4 s. Text and vision inference stayed disabled. Returned to suggested Luna without saving. A long Go endpoint label clipped in the settings pane. The permission prompt showed the full metadata URL. No live model capability or E case established. |

Initial expanded trials exposed two failures. The negative-instruction filter matched อย่า inside ตัวอย่าง. The fix preserves refusal of actual negative commands and adds regression assertions. Restoring test edit focus also recreated its blinking caret and the frame guard refused to type. The fixture hides that caret on each reset. The production frame guard was retained. The last three runs above include both fixes. Changes in real targets may still cause conservative pauses.

## Shortcut and cancellation regression

Release SHA-256 `D36AD0981FA7E2E4ADDA78B6B212A1C2A6438F5D6056948F613050E493AD7F5A`, test host `37FDB7801A185122C5EB0782A1460BCD22AF24E55CC8DD3E1466F3A3A42F3694`. W-UI-01, W-STOP-01, W-CONFIG-01 and W-LIFE-01 subsets. On launch the earlier instance held Ctrl+Alt+End. The new instance reported the collision. Registered Ctrl+Alt+Pause, opened Test connection for OpenAI Luna, saw the metadata destination and cancelled via the alternate key before granting permission. Closed the earlier test copy and re-registered Ctrl+Alt+End. Test vision displayed the synthetic challenge, cost warning, model and endpoint. Default shortcut cancelled before approval. Both returned Stopped with cleanup confirmed and approval controls disabled. Both exits showed a warning and were confirmed on sample drafts. No inference was authorized. An earlier test window also displayed a missing stored key result. No credential was inspected.

This revision passed three offline rounds of 305 tests and a doctest each, a loopback transport cancellation test, a fresh editor_fixture run (38.54 s) and live_display (19.66 s). Final revisions below include a Thai parsing correction and expanded interactive assertions.

## Editor · W-CAP-01/02, W-INPUT-01, W-STOP-01, W-FOCUS-01, W-STEP-01, W-OVERLAY-01, W-FLOW-04/07/08 subsets

Three interactive editor_fixture runs, approximately 10:57–10:59 local, durations 11.84, 15.11 and 21.95 seconds. Each created its own native 800 × 600 client, 816 × 639 outer window. The harness auto-approved local observation and the stated edits only. The controls, UI Automation, capture and drawing were real. The provider was scripted. No outside app received delegation.

| Expected | Observed in these rounds | Boundary |
|---|---|---|
| Show A then B, keep target interactive | Rectangle anchors at client (200,150) and (600,350). Composited edge samples ten pixels right were COLORREF 0x18C0FE. Hit tests returned the underlying target and edit. Focus retained. | Direct layer calls. No speech correction. Tester reselected the fixture during development. |
| Exact unsaved text | `Orbit Test 123` and `ทดสอบ Orbit ไทย 123` followed by a newline and `Orbit line 2`. Per-character verification and independent fixture read-back matched. | Multiline Windows EDIT. No Notepad evidence. |
| Don't write after Stop, focus change or denial | Prefix at cancellation or focus switch equaled final contents. Denial left the field empty. | StopToken and edit-to-root focus. No physical key trace. |
| Wait for actual completion | Visible 2+3? parsed, answer 5 read back, delayed เสร็จ verified after about 450 ms. | Local parser. See the delivered revision for a separate focus-switch case. |
| Reobserve before acting | A scripted step requested wait, then typed Orbit 57. Two approved masked frames, one edit approval and exact independent result. | In-process proposal function. No live Ollama traffic. |

Earlier failures included an unhittable static label, an unmatched Type prefix, a transient frame and one extra character after Stop (T became Th). Fixed the fixture hit target, parsing and caret stability and added a per-character read-back barrier. Retained the interruption assertion. A dispatch already inside the OS remains a race.

## Display · W-DISP-01 and W-FLOW-01 subsets

Three live_display rounds around 10:58–11:00, durations 24.32, 21.87 and 19.97 seconds. Local Thai command from worker::COMMAND. Harness auto-approved Settings-only observation in RAM and a single guarded Display navigation per job. Settings PID 15244, HWND 29029A, monitor 10001, row center (1110,256). Loading followed by fresh UIA selection and pixel checks. All returned 1920 × 1080 matching separate CIM video controller readings before and after. No settings changed. This exercises a deterministic local planner. It does not test remote inference or spoken input.

## External · W-FLOW-05/06 subsets

Earlier working tree on 680df5b, before final refinements. Exact executable hash unavailable. Lab script SHA-256 `2FE3A46C54C472F87DA51FEAD0747EB0B1A8FC4B7D138259630DBE851B703E91`. Tester opened and focused each disposable fixture. The harness accepted only local observation of the named foreground app. The worker used UIA, with no external model or Orbit screenshot for these reads. Three phrasings per state in one session, not three independent resets.

- Explorer. First focus attempt timed out after 45 seconds. Reopening OrbitLab-pXzHOX succeeded. Count visible PDF files, นับไฟล์ PDF and How many PDFs are in view? each returned three among five visible names. Independent SHA-256 inventory was unchanged after 90 seconds. Only file extensions were under test.
- Chrome 159.0.8154.108, disposable OrbitLab-Lj8DVD profile, loopback page http://127.0.0.1:52004/a. Report the price and date, ดูราคาและวันที่ and Price with source returned 2026-01-01, 42 USD and the source URL, checked against the fixture and visible document URL. Tester followed Details and Unavailable. The HTTP 503 page returned cannot verify on all three requests without reusing the price. Chrome warned about the host resolver flag. No claim of network isolation, real web research or agent-driven traversal.
- Temporary synthetic files and the separate Chrome profile may remain under %TEMP%. No personal profile was used as a fixture. Browser and OS retention are separate from Orbit.

| Name | SHA-256 before and after |
|---|---|
| alpha.pdf | 8d59b49e3c5d24b49453d287fbe9034a9bc874d691d6a46365d63090e0874335 |
| beta.pdf | 7b443a1737a20ff1258dac7b6bc47efbb861868af31405f34db929ef2763166b |
| gamma.pdf | 5483efa1b3fec46444c6a49cef0d9c2c233ff6f35acb9ef6a1b494e3d774c210 |
| image.png | af090de84f89a98ffb10b22414ce190a796d3f245958a50b075ebfb038224fa4 |
| note.txt | 752356461d614694d5b68b60b4132a16a1740d38aecae10780403006357cecd5 |

## GUI and gates

- Earlier synthetic_windows exercised real capture, a scoped click, Space, decoy focus rejection and interrupted mouse release. Earlier GUI checks covered queue add/remove and local Display denial. The intermediate release above launched with Local mode, suggested Luna, unverified capabilities and mic off. Main and compact controls including Stop were inspected. An attempted no-send inspection of the vision prompt could not be confirmed when foreground reporting failed.
- Existing Notepad process 27076 excluded. No restored tab was inspected or changed. Use a disposable profile with restore disabled before W-FLOW-04. No live API inference, account key use, voice recording, transcription, UAC control, submissions or paid testing. Public Go catalog reviewed separately. See [provider rules and capability gates](PROVIDERS.md).
- Before any live E case, complete the corresponding W prerequisites in [TEST_PLAN](TEST_PLAN.md), verify the chosen account, exact model, endpoint and synthetic challenges, establish spending authorization and approve each sensitive data flow. Go requires separate service clearance even for the retained ignored probe. Never run all ignored tests together.
- Only after trial gates and new explicit approvals, rehearse one public news or stock question with timestamps, URLs and no trades, one bounded Codex coordination request with specified recipient and allowed reply, and one screen explanation corrected by voice from A to B. Record accuracy against independent evidence, interventions, continuity after interruption, time to quiescence, tokens and actual charge. Stop on scope changes. No real-world scenarios have run.

## Reproduction

Use the [build guide](../README.md), standard-user interactive test desktop and isolated test profile. Review each test scope first. Run tests singly. Keep test windows focused, unoccluded and inside one monitor. The following commands opt into the specific checks shown. The Display variable authorizes two local decisions automatically.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'OrbitDesktop\integration'
cargo test --release --locked --offline --bin orbit-desktop mock_cancel_in_flight -- --ignored --nocapture
cargo test --release --locked --offline --bin orbit-desktop synthetic_windows -- --ignored --nocapture
cargo test --release --locked --offline --bin orbit-desktop editor_fixture -- --ignored --nocapture
$env:ORBIT_LOCAL_DISPLAY_TEST = 'allow'
try {
    cargo test --release --locked --offline --bin orbit-desktop live_display -- --ignored --nocapture
} finally {
    Remove-Item Env:ORBIT_LOCAL_DISPLAY_TEST
}
```

For External, use Node in a separate shell. Run `node fixtures/windows-lab.mjs files` or `node fixtures/windows-lab.mjs web`. The latter starts a four-minute loopback server and Chrome app profile. Set ORBIT_LAB to the exact generated OrbitLab- folder basename for Explorer, or OrbitLab-Source for /a and OrbitLab-Unavailable after selecting Unavailable. Run the following command separately for each state and switch to the named window within 45 seconds. Use a files-only Explorer view with extensions visible. Wait for the file hash check before closing the lab.

```powershell
$env:ORBIT_LAB = 'OrbitLab-Source'
try {
    cargo test --release --locked --offline --bin orbit-desktop external_fixture -- --ignored --nocapture
} finally {
    Remove-Item Env:ORBIT_LAB
}
```

---

# Historical report · Display task acceptance · 23 December 2026

The remaining material is the prior checkout's record. Its build paths, scope and counts are historical. Its paid probe instructions are superseded by the current provider gates.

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
