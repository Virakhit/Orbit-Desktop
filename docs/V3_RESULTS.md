# Orbit Desktop v3 · Real OpenAI catalog and key selection · 24 December 2026

[Environment](evidence/v3-openai/openai-env.png) · [Manual or saved key](evidence/v3-openai/openai-manual.png) · [Catalog](evidence/v3-openai/openai-catalog.png) · [Refresh](evidence/v3-openai/openai-refresh.png) · [Decline](evidence/v3-openai/openai-declined.png) · [Checks](evidence/v3-openai/checks.txt)

Source and smoke harness **45bb45c**, branch `orbit/v3-scoped-agent`, integrating master 06b8fad with the scoped agent work. Unsigned release x64 SHA-256 **5A3904632EEE8D749EA8DD80615DFD6B85BB1A13D3137B4C7196BA6133B00C95**. The standard-user launch copy matched the build. Windows 11 Home 26H2 26300.10251, en-US UI, th-TH culture, one 1920 × 1080 display at 96 DPI.

## Verified in the visible release

- The harness removed the inherited OpenAI variable only from the child process. Orbit read the Windows user setting. **Fetch Models** and **Refresh** each returned 95 IDs from [OpenAI GET /v1/models](https://developers.openai.com/api/reference/resources/models/methods/list). The saved `gpt-6.1-terra` ID appeared in the response. Typing it narrowed the dropdown to two matches.
- The launcher showed four services and disabled key-source changes during confirmation. **Decline** kept Setup open. Only the environmental credential was used for catalog requests. No inference, desktop sharing, microphone use or billable checks.
- **Enter / saved key** recognized an existing credential and displayed a blank password field. The test declined checks again and verified that switching modes cleared a nonsecret unsaved draft. Switching credential sources cleared the catalog and preserved the model ID. Changing providers cleared the list and hid OpenAI-specific options. The smoke did not write or delete credentials or authenticate a second account.
- The product requires approved real provider readiness. The previous fake HTTP servers and offline launcher option were removed. Isolated Rust test doubles remain for regression coverage. The attended desktop harnesses require a human to select the provider and decide prompts. The historical screenshots below do not establish live model control.

## Gate status for this build

| Gate | Decision | Scope |
|---|---|---|
| G0 | PASS | Locked release build, format, Clippy with warnings denied, 467 tests and one doctest passed. Seven ignored. |
| G1 | PARTIAL | Native setup, credential selection and decline exercised. Command bar after real readiness, both grant workflows and clean Notepad remain untested on this build. |
| G2 | BLOCKED after discovery | Authenticated metadata verified. Pending explicit model, data and budget approval for inference. No live evidence for tool proposals, recovery, streaming, cost or cancellation. |
| G3 | PARTIAL | Staged voice and sampled screens remain unverified with a live model. No duplex transport. |
| G4 | BLOCKED | Physical intervention, mixed DPI and protected desktop testing pending. |
| G5 | NOT RUN | Owner trial pending earlier gates and approval. |
| G6 | WITHHELD | Local unsigned engineering build. No distribution or signing approval. |

## Reproduce the metadata check

With an idle standard-user test desktop, OpenAI selected, a Windows user key and Python with Pillow, set `ORBIT_TEST_EXE` to the release executable. The final line performs authenticated metadata requests and declines readiness. No other harness is needed.

```powershell
cargo fmt --all -- --check
cargo clippy --release --locked --offline --all-targets -- -D warnings
cargo build --release --locked --offline
cargo test --release --locked --offline -j 2
python -B fixtures/bar_openai_catalog.py
```

---

## Historical scoped run at da55ec0

The following evidence and commands apply to the older revision only. Several scripts have since been retired or changed to attended tests.

# Orbit Desktop v3 · scoped agent · 24 December 2026

**Local engineering preview. G2 is BLOCKED.** [Matrix](V3_MATRIX.md) · [Requirements](../REQUIREMENTS.md) · [How to launch](../README.md)

Built in the isolated worktree `orbit-v3-agent` on branch `orbit/v3-scoped-agent` from clean master 4ceb2d4. A separate checkout started changing during the run. Those changes are independent and were left alone. No push, publication, install, real account, microphone, production inference or paid provider request. The release and the byte-for-byte launch copy at %LOCALAPPDATA%\OrbitV3Scoped\orbit-desktop.exe have SHA-256 **DDB3C14D30DC524DD662D596B7142EAAAC5201F5E219174004F3C17D91847558**. Unsigned Windows x64.

## Evidence from the visible product

[Fetch Models](evidence/v3-agent/fetch.png) · [Selected catalog entry](evidence/v3-agent/catalog.png) · [Scope selection](evidence/v3-agent/permission-scope.png) · [Full Permission](evidence/v3-agent/full.png) · [Working](evidence/v3-agent/working.png) · [Readback](evidence/v3-agent/complete.png)

The harness opens the normal executable and uses its real Setup and Command Bar HWNDs. It selects controls, injects draft text into the visible edit, presses Enter, clicks decisions and checks results externally. PrintWindow captures Orbit windows only. The model name and protocol replies in these images come from the test server. The Chrome window, loopback page, UI Automation, desktop activation and independent Win32 EDIT readback are real. No Diagnostics command path or assumption of physical human input.

The same English command requested the Details page, a Title field value of “Orchid 374” and the same text in a second selected window. The fake planner returned one scoped proposal per request. Chrome used a fresh profile, loopback-only test host and a page with no script or form submission. The harness checked the request for /detail and the editor text. Orbit independently checked the new page label, the UIA ValuePattern, foreground identity and full editor contents.

| Mode | Routine control decisions | Other decisions during task | Result as shown by Orbit |
|---|---:|---|---|
| Give Full Permission | 0 | 4 including command-only planning, masked Chrome samples, disposable site scope and one editor image | 4 actions verified, 5 mock task requests, 5.9 s |
| Ask Every Time | 4 including link, fill, switch and edit | Same 4 plus local observation | 4 actions verified, 5 mock task requests, 6.5 s |

Scope selection and readiness are separate from the counts. The table compares one matching pair on this binary. A second English goal with “Slate 2098” under Full and a Thai goal with “ดอกไม้ 65” under Ask also passed with fresh windows and the same scripted proposal logic. This exercises Unicode, scope and readback only. Durations include scripted decisions and are not real inference benchmarks. Unknown token or cost totals are displayed as unknown. The host never supplied a real model, permitted payloads and call or currency limit together.

## Regression checks

[Selected local test output](evidence/v3-agent/checks.txt) includes scoped decisions and native readback. Complete local logs remain under target. The second folder run timed out and needed test-process cleanup. The final folder test used Shell address verification.

| Test | Observed |
|---|---|
| bar_catalog | HTTP 401 classified with no echo of the response body. Typing a display-name fragment reduced two choices to one. Refresh replaced the entries. Switching providers cleared the list. Delayed fetch was cancelled. Manual selection and Decline produced four GETs total and zero POSTs. |
| bar_scoped --ask --deny | After verified navigation and fill, denying the switch kept the browser in front, the editor empty and the HTTP request count constant. |
| bar_scoped --bad-label | The mock used the label coordinates instead of the edit coordinates. One earlier navigation reported, no retry and no editor text. |
| bar_scoped | Revoke during a delayed type proposal against a freshly emptied editor removed the indicator. The server received the request. Its late proposal did not execute. The editor remained blank through the late-response interval. |
| bar_provider | Masked wait and refresh, interruption by Stop and correction, stale preview suppression, exact edit, then three approved scrolls. EM_GETFIRSTVISIBLELINE returned 0, 14, 28 and 42. |
| bar_provider --readiness | Cancelled slow metadata, rejected wrong PNG challenge, blocked visual request in explicit text-only mode. Relaunch restored the selection with no extra request. |
| bar_scenarios | Display matched system metrics. Three prompts each for a folder with three PDFs among five items and a local price page showing 42 USD. Folder file hashes unchanged. Denied mic and observation. Moved target and decoy refused. Emergency Stop left a stable three-character prefix. |
| bar_windows th | Three verified chunks in an unsaved disposable EDIT. External WM_GETTEXT and foreground checks passed. |

## Gates and remaining work

| Gate | Status | Current evidence and gaps |
|---|---|---|
| G0 | PASS | Baseline release tests at 4ceb2d4 passed 460 plus one doctest. Changed locked release build, format, Clippy with warnings denied and release tests passed. 218 library, 106 binary and 139 integration tests total 463, plus one doctest. Seven ignored by default. Two ignored mock transport cancellation tests also passed serially. No new debug or clean CI claim. |
| G1 | PARTIAL | Two-window execution and both permission modes above. Direct Explorer launch verified report.PDF and sample.pdf among three files. The single-display Settings read matched Windows metrics at 1920 × 1080. Thai multiline editor test uses a separate process. Notepad remains BLOCKED pending a clean Windows profile with restore disabled. Seven existing TabState files were counted only. No Notepad launch or reset. |
| G2 | BLOCKED | No owner-approved provider/model, data scope and test budget. Real discovery, inference, live cost, streaming, remote cancellation and model reasoning across phrasings remain unverified. No substituted provider. OpenCode Go remains metadata only. |
| G3 | PARTIAL | Tray language selection cycles auto, Thai and English for local whisper.cpp. Clip approval, partial display, cleanup before automatic final submission, typed correction, microphone interrupt and optional Windows playback share the coordinator. Sequential sampled PNGs, local staged ASR and interruptible playback only. No approved microphone/service trial, acoustic interruption test, continuous listening, simultaneous duplex, native video or verified Thai/English recognition. |
| G4 | BLOCKED | One monitor. Need real multi-DPI and hot-plug environments, a physical intervention trace, protected desktop trials and independent storage and capture instrumentation. |
| G5 | NOT RUN | The sustained owner trial requires prior gates and separate authorization. No measured live success, safety, cost or latency comparison. |
| G6 | WITHHELD | No signed package, distribution, release approval or new independent accessibility, compatibility or supply-chain certification. |

## Limits of the implementation

- Discovery follows the adapter-selected fixed origins. See [OpenAI Models](https://developers.openai.com/api/reference/resources/models/methods/list), [Anthropic Models](https://platform.claude.com/docs/en/api/models/list) and [Ollama OpenAI compatibility](https://docs.ollama.com/api/openai-compatibility). Search is local. Refresh removes the old list, pagination is bounded and the active cache expires on provider or credential changes. Arbitrary custom origins are unsupported. No real credential lifecycle was exercised. Synthetic text, PNG plus structured answer, dry-run scroll and optional text SSE checks do not certify practical computer control.
- A connected model can choose a route from command text and use fresh PNG and filtered UIA evidence. General tasks still face conservative language and sensitive-data filters. A provider answer is labelled interpretation. A bound window and an exact operation are required for dispatch. Desktop work remains limited to supported action types, six provider calls per task including planning, 180 seconds and 48 MiB raw previews. No monetary hard cap. A stopped request may have been billed.
- Full Permission covers up to four selected window identities in this session, never the whole OS. Stop, takeover, Revoke and session replacement invalidate full authority. Named browser actions require a user-confirmed disposable loopback site. Label checks cannot make an arbitrary site trustworthy. No broad browser automation, credentials, payments, external messaging or arbitrary executable launches. Unknown effects stop execution. The specialized Display adapter still has its legacy inner ledger behind the coordinator. Not all historical paths have been consolidated.
- A verified field operation can move focus to the renderer after the same window, origin, UIA element and value are checked. An app switch discards the prior sampling grant. Fixed masks do not track moving content. UI labels are filtered by bounds and masks, with no general secret-detection guarantee. Revoke tests check the cancelled token, stale capture rejection, HTTP calls and editor contents. They do not count every native capture instruction.
- Navigation uses a small set of UIA patterns. Ordinary editor input is targeted and guarded. Exact text still requires a blank multiline editor and user-supplied text. An editor write terminates the current plan. Arbitrary document edits, general menu operations, general multi-step goal verification and autonomous recovery after uncertain dispatch are unsupported. Explorer launch accepts a direct child of the local temp directory in an explicit PDF folder command. Hidden or virtualized entries may be absent.

## Reproduction of this run

Use an unlocked idle standard-user desktop, no concurrent Orbit process, Python with Pillow, Node, Chrome, and free port 11434 for the disposable protocol server. The tests use temporary profiles, reserve the loopback port before selecting Ollama and never require a provider key. Stop if an unexpected foreground window appears. The following commands are local only.

```powershell
$env:TEMP = (New-Item -ItemType Directory -Force target/v3tmp).FullName
$env:TMP = $env:TEMP
$env:PYTHONIOENCODING = "utf-8"
cargo fmt --all -- --check
cargo clippy --release --locked --offline --all-targets -- -D warnings
cargo build --release --locked --offline
cargo test --release --locked --offline -j 2
cargo test --release --locked --offline --bin orbit-desktop "desktop::services::tests::mock_" -- --ignored --test-threads=1
$env:ORBIT_TEST_EXE = Join-Path $env:LOCALAPPDATA "OrbitV3Scoped\orbit-desktop.exe"
New-Item -ItemType Directory -Force (Split-Path $env:ORBIT_TEST_EXE) | Out-Null
[IO.File]::WriteAllBytes($env:ORBIT_TEST_EXE,[IO.File]::ReadAllBytes((Resolve-Path target/release/orbit-desktop.exe)))
Get-FileHash $env:ORBIT_TEST_EXE
python -B -u fixtures/bar_catalog.py
python -B -u fixtures/bar_scoped.py
python -B -u fixtures/bar_scoped.py --ask
python -B -u fixtures/bar_scoped.py --ask --deny
python -B -u fixtures/bar_scoped.py --bad-label
python -B -u fixtures/bar_scoped.py --ask --thai
python -B -u fixtures/bar_scoped.py --variant
python -B -u fixtures/bar_scenarios.py folder
python -B -u fixtures/bar_scenarios.py display files web
python -B -u fixtures/bar_provider.py
python -B -u fixtures/bar_provider.py --readiness
python -B -u fixtures/bar_windows.py th
python -B -u fixtures/bar_scenarios.py negative
```

## Development findings

During early runs the preview mask covered a requested link, a proposal matched a text label instead of an edit, focus moved to Chrome’s renderer, and an expected approval click invalidated sampling. The code now filters obscured labels, verifies action-specific control types, verifies a renderer focus change and resets the activity baseline only on a new decision. A transient overlay check stopped a scroll sequence. Scroll now uses viewport readback without a point marker. Concurrent foreground activity and rapid clicks interrupted some harness runs. The tests were repeated serially. The first Explorer implementation looked for an address toolbar and timed out on Windows 11 breadcrumbs. Shell lookup now matches the specific HWND before reading the URL and rechecks it after the inventory.

---

# Historical record from 4ceb2d4

The following is the preceding run. Its hashes, grant behavior, paths and evidence are historical.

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
