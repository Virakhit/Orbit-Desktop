# Orbit Desktop v3 engineering run · 24 December 2026

Local engineering preview. G0 reproduced. G1 incomplete. No production release or real-model acceptance. [Plan](V3_PLAN.md) · [140 requirements and 26 scenarios](V3_MATRIX.md) · [Instructions](../README.md).

## Scope and provenance

The starting checkout was clean on master at acfaceb72193eba84f9475363c03129d17c828c7. After fetching origin/master, I read REQUIREMENTS.md in full at 02ccdc7b8949363ff2dd0f14a084e2d02de8d25e. This was the only upstream file difference. I used `git switch -c orbit/v3-native 02ccdc7`. The acceptance run used the working tree on this branch before commit and merge. No installer, service, security setting change or live account action was involved. No trial charges. The prior v2 results column is historical only.

Windows 11 Home (Core) 26H2 x64, 10.0.26300.10251, standard interactive user, en-US interface and th-TH culture. Single primary 1920 × 1080 at 96 DPI. RTX 5060 Ti, driver 32.0.16.2147. Chrome 159.0.8154.108, Explorer 10.0.26100.10068. WindowsNotepad 11.2609.11.0 installed. Audio inventory included two USB Audio Device entries, NVIDIA High Definition Audio, NVIDIA Virtual Audio Device (Wave Extensible) (WDM) and High Definition Audio Device. No voice capture or speaker trial.

## Reproduction

Rust and Cargo 1.100.1, MSVC x64. Offline commands assume the locked dependencies are cached. From the project directory in PowerShell I ran the following checks. The first five cargo commands were also run at the baseline before changing Rust.

```powershell
$env:TEMP = (New-Item -ItemType Directory -Force target/v3tmp).FullName
$env:TMP = $env:TEMP
$env:CARGO_NET_OFFLINE = 'true'
cargo fmt --all -- --check
cargo clippy --release --locked --offline --all-targets -- -D warnings
cargo build --release --locked --offline
cargo test --release --locked --offline
cargo test --locked --offline
cargo test --release --offline --locked --bin orbit-desktop "desktop::services::tests::mock_" -- --ignored --test-threads=1
cargo clippy --offline --locked --all-targets -- -D warnings
```

The first baseline debug and release runs used the inherited temp directory. Both failed at `audio::live::tests::engine_never_persists_audio_or_transcripts_to_disk` with error 5 creating a directory. A process-local writable temp directory fixed the environment. No assertion was removed. Baseline reruns passed 218 library + 98 binary + 139 integration = 455 and one doctest in each profile. Seven ignored. See local target/base-*.log and target/retry-test-*.log.

The first direct launch under the checkout inherited Low integrity and tray registration failed. The linked release is a byte-for-byte copy created by the standard account in LocalAppData. No elevation or integrity setting changes.

```powershell
$dst = Join-Path $env:LOCALAPPDATA 'OrbitV3Build'
New-Item -Path $dst -ItemType Directory -Force | Out-Null
$exe = Join-Path $dst 'orbit-desktop.exe'
[IO.File]::WriteAllBytes($exe,[IO.File]::ReadAllBytes((Resolve-Path target/release/orbit-desktop.exe)))
Get-FileHash target/release/orbit-desktop.exe,$exe
```

## Interactive commands

Run serially on a dedicated, unlocked, idle test desktop with no Orbit instance. The Python scripts use Pillow, real mouse clicks, shortcut events, WM_SETTEXT in the visible command edit and two Enter keydowns to exercise duplicate submission. No hidden command route. They use a fresh LOCALAPPDATA per process. This isolates Orbit preferences, not the user's Windows profile or vault. Chrome uses a disposable profile via Node. No private documents required. The provider fixture must own the free 127.0.0.1 port 11434 before launch. It receives only synthetic content and disposable pad images, with no authorization header. If any target is unexpected stop immediately with Ctrl+Alt+End. Do not operate the host during a run.

```powershell
$env:PYTHONIOENCODING = 'utf-8'
python -B -u fixtures/bar_windows.py en
python -B -u fixtures/bar_windows.py th
python -B -u fixtures/bar_windows.py quote
python -B -u fixtures/bar_scenarios.py negative
python -B -u fixtures/bar_provider.py
python -B -u fixtures/bar_provider.py --stress
python -B -u fixtures/bar_provider.py --readiness
python -B -u fixtures/bar_scenarios.py display files web
python -B -u fixtures/bar_scenarios.py tray
python -B -u fixtures/bar_scenarios.py guide
python -B -u fixtures/bar_scenarios.py addition
python -B -u fixtures/bar_scenarios.py variants
python -B -u fixtures/bar_scenarios.py latency
```

All 13 final interactive commands exited successfully. Local logs and window captures are under target/v3. Screenshots use PrintWindow on Orbit-owned HWNDs only. They show actual controls and sizes. They do not attest to desktop composition, monitor placement or a human typing on a physical keyboard. Shell and foreground checks are separate.


## Build and test outcomes

Both `target/release/orbit-desktop.exe` and `%LOCALAPPDATA%\OrbitV3Build\orbit-desktop.exe` hashed to **8D21EF0617EBFF9E45CCE7E51546BF21D99790934C98C99A16617C673772075C** (SHA-256). Use the latter on this PC. Unsigned local build. Source hashes are in target/v3/source.sha256 (63 files, manifest SHA-256 8900fc339cf5bd4d5af6928e9071f9b3a838f6a0147b24d3bbfa778e6125ab82). Only this working tree and executable were tested.

| Check | Final outcome |
|---|---|
| Formatting, debug and release Clippy with warnings denied, locked release build | Passed |
| Debug | 218 library + 101 binary + 139 integration = 458 passed, 0 failed, 7 ignored, 1 additional doctest passed |
| Release | Same totals as debug |
| Two ignored transport tests run explicitly, serial release | mock_cancel_in_flight and mock_stream_cancel_in_flight both passed |
| Other five ignored | interactive::editor_fixture, interactive::external_fixture, native::synthetic_windows and worker::tests::live_display were not rerun via their internal entry points. The standalone bar runs below have separate evidence. model::tests::approved_go_probe was excluded as billable. |

Local targets include final-fmt---all.log, final-clippy---release.log, final-clippy-debug.log, final-build---release.log, final-test---locked.log, final-test---release.log and final-http.log under target.

## Native results

All cases below used the launcher's supported configuration and visible bar. The offline planner is deterministic Rust. The separate protocol tests use a synthetic HTTP server. Real Windows applications, UI Automation and targeted control messages were used in both. Neither exercises a production language model.

| Case | Observed result and evidence |
|---|---|
| Fresh launch | Invalid offline ID remained in Setup. Corrected ID revealed just the 334 × 42 pill at (793,16) with no bar activation. Each test enumerated visible unowned Orbit windows. The launcher was hidden, the console stayed out of the flow. |
| bar_windows en, th, quote | English, Thai and quoted goals produced three distinct exact unsaved multiline EDIT contents in separate processes. Each had local read consent and a bounded edit card. The worker used 4, 3 and 4 readback-checked chunks respectively, with one final result each despite duplicate Enter. Reported duration 1.7, 1.4 and 1.6 s including scripted decisions. n=3 only. WM_GETTEXT in the harness and original foreground agreed. Done collapsed the card to 42 px. |
| negative | Denied local mic and observation. Replaced a pending edit and stopped it. Changing foreground to a new editor left both blank. Moving the original invalidated its prompt. Read and recheck each sought fresh consent. Ctrl+Alt+End interrupted typing after three characters. The prefix stayed unchanged for another 1.1 s. No undo promised. |
| bar_provider | Fake Ollama-compatible 127.0.0.1:11434, model orbit-disposable. Decline made zero requests. Metadata, randomized text and six-color synthetic PNG challenge, mask checked on two samples, wait and refresh, late correction, Stop and an approved model-proposed literal edit passed. Separate changed-editor test observed zero new POSTs after preview. |
| bar_provider --readiness | Cancelled delayed metadata, stayed on Setup after the late response. A wrong PNG challenge failed visibly. Explicit Text only blocked a subsequent image command and allowed a text request. On restart, Setup restored model and text-only flag without contacting the mock. |
| bar_provider --stress | Ten corrections and ten Stops during delayed proposed edits in one session. The independent edit check stayed empty in all 20 cases through the late-response window. A new, explicitly approved edit then succeeded. See final-stress.log. |
| Changed document and replan | A single scroll instruction used local read approval, one drag mask and sampling grant, then a three-page operation grant. Four images went to the mock. The external harness independently queried EM_GETFIRSTVISIBLELINE at each request and saw 0 → 14 → 28 → 42. 105 document lines remained intact. No extra Run, frame approval or scroll approval between pages. Mock-reported tokens are invented test values. |
| Display | The bar requested local scope and one navigation click. The selected resolution in real Settings matched independent system metrics of 1920 × 1080. No resolution change. The specialized Display path retains its own restrictive permission ledger inside the job. |
| Explorer | Three English/Thai phrasings for each of three disposable inventories. Counts matched 3/5, 1/3 and 6/8 names. Independent SHA-256 manifests stayed unchanged. This covers small folders with visible extensions only. |
| Local Chrome | Three phrasings for each of three source pages. 42 USD on 2026-01-01, 317 USD on 2026-10-24 and 9 USD on 2025-09-09 matched the page and current loopback URL. The harness opened each browser fixture. Orbit inspected the active document. The unavailable source returned no fabricated quote on all three prompts. No autonomous search or navigation claim. |
| Guide | In one session, read visible labels, point at Notes, Stop, highlight the label again, move its control, confirm automatic stale-guide dismissal and approve an exact edit. Text remained empty until the edit step. |
| Coordination | Three fresh external windows showed different addition questions. The harness checked exact answers 5, 49 and 114, waited 650 ms and changed a visible completion label. Orbit waited for that label and rechecked the edit. Synthetic arithmetic only, no communication with another person or account. |
| Tray | Located the real shell icon, opened its menu, checked the owning PID, chose Settings, observed Setup only and relaunched to the pill. Test cleanup used WM_CLOSE and checked exit. No simulated tray message or Diagnostics action. |

### Failures during development

* The initial temp denial and Low integrity launch are described above. Test timing, stale approvals, maximized Settings borders and a Clippy warning on pixel iteration were also corrected during the run.
* A guide was cleared early on intermittent cross-process repaints. A narrow Win32 caret mask accounts for the reported IME rectangle. BGRX padding is normalized. Pixel-derived marks still require an exact frame. Local named guidance continuously checks the actual unique visible UIA label and rectangle. The combined scenario passed after this change.
* An earlier mock run received a request in a stale-edit experiment. The initial harness did not independently confirm its cross-process text change. The replacement uses WM_SETTEXT plus WM_GETTEXT, counts POST attempts before parsing and checks zero new attempts. The runtime now compares editor text, first visible line and selection around frame validation. A mismatch rejects the step. Other window classes do not have this complete semantic guard. No retry of an uncertain operation.


## Screenshots from the test binary

[Setup](evidence/v3/setup.png) · [Idle](evidence/v3/idle.png) · [Permission](evidence/v3/permission.png) · [Active](evidence/v3/active.png) · [Result](evidence/v3/result.png)

The five native window captures use only disposable data. A separate timed run measured hotkey injection to foreground bar recognition using GetForegroundWindow, one discarded warm-up plus 30 samples. Nearest-rank p50 was 7.76 ms, p95 was 10.66 ms. This measures focus acquisition and does not measure the first painted frame, acoustic latency or agent response time.

## Acceptance decision

| Gate | Status | Remaining evidence |
|---|---|---|
| G0 | PASS | Baseline and changed build reproduced with local temp workaround. V2 was used only to inventory old implementation and tests. |
| G1 | PARTIAL | Native launcher, bar, local tasks, scoped approvals, denial, typed correction, delayed coordination, Stop, guide, browser, masks and readback exercised. WindowsNotepad has seven existing TabState .bin files. Count only, contents not read. Did not launch, reset, delete or interact with restored tabs. Need a clean test account or VM. A standalone EDIT cannot satisfy WEB-002. Wider annotation layouts and repeated complete workflow resets still pending. |
| G2 | BLOCKED | No selected live provider, authorization for paid checks or release of actual fixture content. No real inference, live billing or end-to-end model claim. Go inference withheld. The fake server is not Ollama. |
| G3 | PARTIAL | Local staged partial/final plumbing, interrupt request, optional playback, masked sampled observations and typed interruption implemented. No approved multilingual whisper.cpp service and device trial, no live speech correction, simultaneous microphone and screen trial, acoustic interruption or native duplex. No claim of continuous video. |
| G4 | BLOCKED | One monitor only. No real 144 DPI, mixed or negative topology, unplug, physical takeover trace, disposable UAC or full security/storage canary trial. |
| G5 | NOT RUN | Requires the previous gates and separate owner authorization. Short fixture runs cannot establish the 30-minute workload, three human workflows, latency or cost comparisons. |
| G6 | WITHHELD | Local unsigned preview only. No installer, signing, publication, independent accessibility/compatibility audit or owner release decision. |

## Architecture and limits

* Setup and the floating command bar are independent native windows. A single UI pump owns their lifetime. The tray exposes the old developer console explicitly. Work runs on background threads with a shared coordinator, emergency token and irrevocable stop for the running job. User corrections cancel the prior job and start a new revision of work after cleanup. No forced automatic replay after uncertain dispatch.
* Local routing is conservative and heuristic. It understands selected Thai and English requests. It cannot resolve arbitrary applications, converse about arbitrary prior work, execute general multi-app plans or research arbitrary websites. It rejects unsupported actions or reports uncertainty. Display still has extra runtime and ledger logic. Not all legacy paths have been consolidated.
* Tool output is checked against a versioned step, job, target, revision, bounds and policy. A screenshot difference alone cannot prove success. The editor grant is for a literal text in a focused blank document, up to 86 steps over 60 seconds. Repeated scroll requires the same point and direction within 30 seconds. More general pointer and keyboard operations lack semantic verification and cannot be safely chained. Manual recovery may be necessary after interrupted input.
* Bounded sampling uses explicit masks and current-window checks, with at most six proposals, 48 MiB of raw previews and 180 seconds. The mask stays at fixed positions. Changing content can move outside a mask. No proof of autonomous sensitive-data detection or prevention of retention by third-party services. No new capture allowed on uncertain target identity. Capture of protected controls can fail closed.
* The request counter reserves before transport. UTC day and count persist. Cost estimation can be unavailable. No guaranteed monetary cap or live comparison. Provider selection or chat success cannot unlock visual control. Protocol references reviewed include the [OpenAI model description](https://developers.openai.com/api/docs/models/gpt-6-luna), [function calling](https://developers.openai.com/api/docs/guides/function-calling), [Anthropic Messages API overview](https://platform.claude.com/docs/en/api/overview) and [OpenCode Go](https://opencode.ai/docs/console/go/). These references establish no account entitlement, terms clearance or actual capability on this computer.

## Local supply-chain review

```powershell
cargo metadata --locked --offline --filter-platform x86_64-pc-windows-msvc --format-version 1 > target/v3-metadata.json
python target/audit_v3.py
```

The local helper compared 107 metadata packages with [the existing license inventory](DEPENDENCIES.md). No missing or changed entries. It considered 43 nonwithdrawn matching-name advisory records in the local RustSec advisory-db checkout at 16b8ab8efae40c926b5a94e9412c0475ac6dbd00. No candidate remained after the version filter. The helper uses Python packaging specifiers, which can differ from Cargo semver. Its text scan looks for a short list of key formats in tracked and untracked nonignored files. No match was reported. Neither cargo-audit nor Gitleaks was installed. This limited local check cannot certify dependency safety, storage, the working directory or Git history. The helper and downloaded database are local build artifacts. Cargo.lock is unchanged.

## Ordered work to close acceptance

1. Complete G1 on an isolated Windows profile with a verified fresh Notepad document. Cover multiline text, multiple tabs, crash and recovery. Repeat target changes, overlays, physical intervention and timing with an independent event trace.
2. Broaden the specific application adapters and evidence checks. Add semantic action outcomes, disambiguation, bounded application switching, complete Explorer inventories and actual browser navigation. Preserve explicit new authority for each destination or different risk. General recipient delegation and provider web search are absent.
3. Obtain a selected model, explicit probe and data limits and approved non-sensitive test surfaces. Run G2 with real independent readback. Calibrate quotas and pricing. Complete text and image capability error recovery.
4. With authorized devices, exercise English and Thai voice, overlap, interrupt, mute and cleanup on changing screens. Complete the second display, scaling, accessibility, storage and fault matrix.
5. Only after those prerequisites, run the sustained owner trial, compare measured outcomes and costs, review dependencies with dedicated tools and obtain a release decision before packaging or publishing.
