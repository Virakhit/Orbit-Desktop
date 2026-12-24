# Orbit Desktop · Windows acceptance · 24 December 2026

## Local remediation of ebf5de4

**Hold release.** The changes below are local to `master` at `ebf5de4b04f23ce9e67a6d0e4127b1cdf7fc5633` plus an unstaged patch. The initial index and working tree were clean. Only documentation and evidence differed from the last attended source, `d2db8badfc6b39e8e65041684e17be06d25c4f33`. See the [matrix](V3_MATRIX.md#local-remediation--24-december-2026) for scope. No paid requests or owner desktop interaction were used in this review.

### Reproductions and decisions

- **F-01 CONFIRMED.** Before the fix, “Summarize this window” routed to Inspect. A synthetic Navigate plan passed the punctuation check and the coordinator admitted one edit to an in-memory target. The bar now starts planning with read-only readiness. [Routing](../src/desktop/command.rs) requires affirmative action language. [Planning](../src/desktop/session.rs) and the [coordinator](../src/desktop/core_live.rs) independently restrict Navigate. Full Permission can cover a routine action only within the recorded intent. Corrections replace the intent and invalidate old stamps. The pre-bind regression checks zero dispatch and zero mutation for rejected cases. Unrecognized action wording may require an affirmative restatement.
- **F-02 CONFIRMED.** The old predicate accepted 0–3 for a requested 0–6. A different selected control with the same label also passed. [Editor verification](../src/desktop/control.rs) uses pre-dispatch UTF-16 offsets and exact post-dispatch range, content, identity and activity checks. Arbitrary viewport movement cannot confirm selection. Unsupported effects such as a double-click without a reliable expected range remain unverified and end the loop without replay. [UI Automation](../src/desktop/semantic.rs) rejects duplicate selectable labels and compares the approved element before dispatch and at readback, including role, bounds and selected state.
- **F-03 CONFIRMED.** A loopback reply with 12 input and three output tokens followed by invalid JSON or a 257-byte body against a 256-byte limit left the buffered total at 15. Malformed streaming data already invalidated the total. [Both transports](../src/desktop/services.rs) now record delivery stage and retire each admitted attempt once. A rejected pre-send check leaves prior totals intact. Unknown delivery or unavailable usage makes the total unknown. The [usage summary](../src/desktop/core_provider.rs) and [job report](../src/desktop/perf.rs) preserve known token and priced subtotals, including subsequent valid replies. No retry or cumulative quota was added. The earlier transfer’s unknown UI cost has no established link to this defect.
- **F-04 CONFIRMED limitation.** [Transfer](../src/desktop/transfer.rs) recognizes two English command forms, a local loopback page with one `REF-########` value, and a constrained blank editor or new blank Notepad. No broader application, website or language authority was added.
- **F-05 BLOCKED.** The existing [watcher](../src/desktop/gui.rs) and synthetic cancellation tests cannot establish human intervention latency. The previous Chrome-to-BlankPad transfer, 53-character drag and separate visible Stop remain evidence for those individual cases on the earlier binary. The hook has no demonstrated failure here. The next attended session needs explicit scope and spend approval, independent mouse and keyboard observations during work and drag, then separate three-app, in-flight image Stop and Revoke trials with an outbound observer.

### Local build and regression record

Rust 1.100.1, x86_64-pc-windows-msvc. SHA-256 of the raw stdout of `git diff --binary --no-ext-diff HEAD -- src` was `34e129c7c2c1301172c76a22f6ea720d0316120efc2fa132334b071a43fbb6a3`. The original build directory inherited Windows Low integrity. A native process identity check refused that test host and the first default suite stopped at a temp-directory access error in the audio persistence test (217 passed, one failed). A hash-matched temporary copy passed the isolated native check. The final runs used a fresh LocalAppData target with the guards and audio test unchanged.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'OrbitDesktop-Review\ebf5de4-l2eqzg'
$env:CARGO_NET_OFFLINE = 'true'
cargo test --locked --offline --bin orbit-desktop -- planner_ceiling command:: core_live:: transfer::
cargo test --locked --offline --bin orbit-desktop -- selection_contract control:: semantic:: cursor_fixture:: core_live::
cargo test --locked --offline --bin orbit-desktop -- services:: core_live::tests::probes_are_bound
cargo test --locked --offline
cargo fmt --all -- --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo build --locked --offline --release
cargo test --locked --offline --release
cargo test --locked --offline --bin orbit-desktop -- --ignored --test-threads=1 --nocapture isolated_selection_contract ledger_job_report mock_cancel_in_flight mock_stream_cancel_in_flight binding_rotation_and_delivery_fence three_frames_one_grant_then_revoke
cargo test --locked --offline --release --bin orbit-desktop -- --ignored --test-threads=1 --nocapture isolated_selection_contract ledger_job_report mock_cancel_in_flight mock_stream_cancel_in_flight binding_rotation_and_delivery_fence three_frames_one_grant_then_revoke
```

| Final check | Passed | Failed | Ignored by that run |
|---|---:|---:|---:|
| F-01 filter | 49 | 0 | 2 |
| F-02 filter | 51 | 0 | 3 |
| F-03 filter | 24 | 0 | 5 |
| Full debug | 502 + 1 doctest | 0 | 16 |
| Full release | 502 + 1 doctest | 0 | 16 |
| Serial opt-in subset per profile | 6 | 0 | 0 |

Focused filters overlap. Each full run included 218 library, 144 binary and 140 integration tests. Formatting, warning-denied Clippy and release build passed. Six of the 16 ignored tests were run separately per profile. The ten left out were `editor_fixture`, `external_fixture`, `isolated_drag` (writes historical evidence), `approved_go_probe`, `synthetic_windows`, `profile_local_stages`, `reference_controls_on_windows`, `native_bar_drag`, `native_setup_fields` and `live_display`.

**Isolated native evidence.** The non-input desktop fixture compared the predicted range to an actual EDIT control at mid-drag and at release. A separate cancellation with held capture refused further motion, released capture and left a different range. The layered cursor was destroyed and overlay cleanup checked. This used test hosts, with no system input injection or screenshot export. The synthetic three-frame receiver decoded all three sentinels and refused post-revoke work. It did not exercise live in-flight image cancellation.

| Local executable under `CARGO_TARGET_DIR` | SHA-256 | Use |
|---|---|---|
| `debug/build/orbit-desktop/92a2826d87d644c1/out/orbit_desktop-92a2826d87d644c1.exe` | `5a576ef8b9dce12a671453ce143a8d711aabe70021fc22126b53d03cf3ceaeed` | Debug test host |
| `release/build/orbit-desktop/f683060478e6d579/out/orbit_desktop-f683060478e6d579.exe` | `5c56f680a4a5cd382262f36f35253ec4fb8d49ae02de2f34a62614cb0e12fef9` | Release test host |
| `release/orbit-desktop.exe` | `a85f9319b900b871e83165ee5d22e4f74ed77160d872e624ffdfaba8ac192dfa` | Application built, 4,292,096 bytes. No attended or live-provider run on this executable. |

The default checkout build was also refreshed with `cargo build --locked --offline --release` without the target override. Its `target/release/orbit-desktop.exe` has SHA-256 `7f62152d5da7ce54115a8c2a39c62edc9597ef83f3d876da4b8ecf4d30f608b6` and inherits the checkout's Low integrity label. It was not used for acceptance. Use the LocalAppData build above for any authorized follow-up.

---

## Attended acceptance at d2db8ba

**Hold release.** The real model completed one Chrome-to-editor transfer. A separate drag reached both reviewed endpoints and Stop interrupted another drag. Physical takeover remains unverified. [Requirement decisions](V3_MATRIX.md).

Clean master `d2db8badfc6b39e8e65041684e17be06d25c4f33` matched all [91 recorded input hashes](evidence/acceptance-e3cd645/source.sha256). A fresh `cargo build --locked --offline --release` with Rust 1.100.1 on x86_64-pc-windows-msvc produced `target/acceptance-d2db8ba/release/orbit-desktop.exe` (4,288,512 bytes). SHA-256 `66fc5e425ff1b0680ac64a9890bfedc4e81d1b5e0e4fffbee998b416b5aa2b27`.

Windows preflight found the observer and active console in session 1 on WinSta0 with matching Default thread and input desktops, a foreground window and one monitor. WTS reported active, console protocol 0. Both Windows remote flags were clear. This identifies the desktop but cannot establish whether a stream forwards physical input. The [previous zero-event probes](evidence/acceptance-e3cd645/README.md) belong to the prior run.

**Remote input delivery observed before starting Orbit.** At 08:39:50 UTC on 24 December the owner had remote access only. The foreground observer waited for a client click and release before opening the 30 s movement and keyboard interval. It sampled focus 4,001 times over 34.606 s with no observer error. Times below are relative to its observation loop. No input was synthesized.

| Signal | First observed | Independent corroboration |
|---|---:|---|
| Focused client press and release | 4,487 / 4,574 ms | Foreground and focus matched the disposable window. Session input time changed 256 times overall. |
| Mouse move after click | 5,428 ms | 178 move messages, 207 sampled position changes and 298 Raw Input mouse headers after click |
| Keyboard down and up | 10,797 / 11,912 ms | 20 down messages including repeats, one up, 21 Raw Input keyboard headers. Independent modifier state changed at 10,798 and 11,912 ms. |

Windows supplied no device handle for either class. The [observer's stricter device-attribution flag](evidence/acceptance-d2db8ba/observer.txt) stayed false. The foreground messages, Raw Input classes and separately sampled state establish delivery to this desktop. The optional visual challenge was not confirmed in chat. These records cannot identify a local hardware device, measure network delay or establish Orbit's response to intervention.

### First verified live transfer · PASS for this case

The owner authorized up to USD 5 total, including interrupted requests, and limited sharing to disposable test surfaces. The byte-matched EXE ran at Medium integrity in session 1 with isolated preferences. Setup showed OpenAI and Fetch Models. QA used `gpt-6.1-terra`, Standard, Medium, streaming off. Both transfer readiness sessions reached the floating Command Bar. The first ended before goal submission when mouse hit testing missed the input field. On reproduction the field center resolved to the Skydive process. With Chrome active, the registered Ctrl+Alt+O shortcut focused the visible bar. No product or hook change was needed.

1. QA prepared an empty single-control offline BlankPad and a fresh isolated Chrome app on HTTP loopback with one synthetic `Reference: REF-########` label. The original fixture value was kept out of the command and initial text context. The Command Bar received “Copy the visible reference from this local page to the blank local editor BlankPad.exe.”
2. Full Permission was separate from Share across apps. QA reviewed the Chrome process and window, the named blank editor and its executable, then the exact non-sensitive reference and destination before approval. The narrow transfer path matched the model's visual read against the pinned source, switched foreground and entered the revalidated value. The UI reported “Verified editor and exact reference readback. Left unsaved.”
3. An independent Win32 read of the editor was empty before submission. Two subsequent reads matched all 12 characters of the freshly generated fixture value, including case, with no extra whitespace. QA never populated this editor. The synthetic value, images, prompts containing the value and credentials are excluded from the evidence.

| Standard Medium phase | Served | Model calls | Input / output | Cached | UI estimate (USD) |
|---|---|---:|---:|---:|---:|
| First Setup readiness | default | 3 | 1,655 / 177 | unavailable | 0.002540 |
| Second Setup readiness | default | 3 | 1,656 / 179 | unavailable | 0.002551 |
| Transfer, job 2, epoch 2 | default | 3 | 3,665 / 242 | 0 | unknown |

One transfer submitted, one successful, no partial, failed or interrupted transfer. Readiness and the initial field-focus issue are outside task timing. Submission to visible result control took **11.733 s**. Orbit reported 11.721 s internally, 1.547 s of approvals and 10.173 s excluding approval. The status control was observed visible at 12 ms. Pixel onset and first model delta are unavailable. Internal ACK took 8.5 ms.

The job recorded 21 captures including rechecks, three image sends and two dispatches. Nested spans in ms included transport 8,198.6, proposal 8,284.9, capture 553.5, UIA 759.4, masking 1.3, PNG 23.9, action 121.1, cursor 185.8 and verification 3.4. [Sanitized job counters and timing](evidence/acceptance-d2db8ba/transfer.txt). The first two readiness sessions plus the job account for 7,574 tokens across nine model calls. The checked-in Standard token rates give a separate USD 0.004875 estimate for the transfer and USD 0.009966 subtotal. The UI reported unknown transfer cost. Actual billing was not measured.

### Live cursor, drag and Stop

The owner separately approved a disposable editor with one synthetic line but was unavailable to intervene. [Two real model drag trials](evidence/acceptance-d2db8ba/drag.txt) ran with the same EXE, fresh editors and one reviewed image each. QA prepared the 53-character text before each job and verified zero initial selection. The goal was “Drag from the beginning to the end of the first line in this editor to select the entire line. Use one mouse drag only.” QA approved the proposed drag on the identified editor. Only Orbit performed selection.

| Observation | Normal drag | Stop during drag |
|---|---|---|
| Independent EDIT selection | 0 → 53 characters | 0 → 7 characters |
| Sampled cursor | 32 distinct tips, both endpoints matched | 12 distinct tips, start matched, end never reached |
| Editor capture | Held for approximately 351 ms, then released | Stop issued 34.6 ms after capture was observed |
| Job disposition | Action verified, next image request declined by QA, job ended declined | Interrupted by the visible Stop control |
| Model usage, actual default Medium | 1 call, 1,218 in / 93 out / 0 cached | 1 call, 1,218 in / 99 out / 0 cached |

The observer compared the popup's DPI-adjusted tip with the reviewed points translated from the editor window to screen pixels. At sampled held positions, hit testing returned the editor. Foreground stayed on the editor, no-activate and transparent styles were present, and Windows returned display affinity 17. Actual pixel exclusion across capture backends remains unverified. Only one display was available.

**Stop timing.** Internal Stop-handler entry to token gate closure was 5 µs. The release marker followed handler entry by 5.375 ms. A separate external clock measured from invoking the visible Stop button to first observed capture release (18.1 ms), cursor absence (18.4 ms) and result control (47.0 ms). Sampling and synchronous button handling affect those external observations. One dispatch preceded Stop, with no later dispatch in the job trace. After 4.5 s, both trials still had unchanged contents and selections, no capture and no cursor. This measures the Stop path only.

### Spend and remaining gates

The drag session added three readiness calls (1,656 input, 175 output, UI estimate USD 0.002531) and two image calls with unknown UI cost. **Run total across all sessions** was 14 recorded model calls, 11,068 input and 965 output tokens. Using the [build's Standard token rates](../src/provider/live.rs) yields an estimated **USD 0.015893** against the USD 5 ceiling. Readiness cache counts were unavailable. This estimate excludes any pricing components absent from the token counters. No billing settings changed. Orbit, the fixture editors and isolated Chrome processes exited.

- **Physical takeover BLOCKED.** The owner could not attend the job trials. No human interruption was attempted. Arrange one attended session for separate mouse and Shift interventions outside approval, then mouse movement while editor capture is held. Correlate independent input arrival, hook classification and gate closure against 100 ms, release, cursor retirement and any subsequent dispatch. Forwarded events and a button Stop cannot certify physical takeover.
- **Phase 4 BLOCKED.** The prerequisite remains open. No three-application run, in-flight Stop or Revoke during image inference, or alternating served Fast comparison. This single two-action result cannot establish improvement over the historical six-action 29.810 s run or the 15–20 s target.

G0 has a fresh locked build and previous matching-source checks. G1–G3 have partial evidence from real commands, provider traffic, reviewed switching and Stop. G4 remains blocked on physical intervention and display coverage, G5 on sustained matched trials and G6 on release acceptance.

---

## Previous acceptance at e3cd645 with local changes

Orbit could read and revalidate a constrained on-screen reference in real Windows controls. End-to-end entry by the model, physical takeover and a whole-task Fast advantage remained unproven. [Reproduction and limits](evidence/acceptance-e3cd645/README.md) · [Results](evidence/acceptance-e3cd645/checks.txt)

### Candidate

Clean master `e3cd6454dc42019d1bd767e39a560656055e38ca` plus uncommitted edits. [91 input hashes](evidence/acceptance-e3cd645/source.sha256). Locked offline release, x64 MSVC, SHA-256 `f65208e56f23804126925019831785ad0ca6e3c9e703ba2bb458d39b5f6bae49`. A byte-matched copy ran in Windows session 1 at Medium integrity with disposable preferences. Final evidence below excludes preliminary builds.

### What actually ran

- **Physical input BLOCKED.** The owner used a stream. The host reported an active console session and matching Default desktop. Two local probes confirmed foreground focus in 2,907 and 5,239 samples. Neither received the required click. The second also observed zero session input-clock changes, pointer movement, keyboard messages or raw device events, with no observer error. The earlier zero-focus issue was resolved. Stream forwarding and human timing remain uncertain. No inference about Orbit hook failure is justified. Physical cutoff against 100 ms, cleanup time and cursor retirement time are unavailable.
- **Real release EXE.** Setup showed OpenAI Standard by default and Fetch Models. Selected `gpt-6.1-terra` at default Medium and checked the Standard and Fast notices, including 2× cost for Fast. Both declines returned “Nothing sent”. An unsupported Fast selection was refused before approval. The owner authorized disposable-only sharing and paid calls after calibration. QA retained a USD 5 working ceiling. Calibration did not pass. No paid readiness, Command Bar task, Full grant or remote screen sharing ran.
- **Real local controls, separate test executable.** A new random reference appeared on a loopback Chrome page. The production reader matched the independent fixture value and matched again with a newly opened native editor in front. When the page changed, the reader rejected the old source. Independent editor readback stayed empty. The harness prepared windows and inspected results. It did not perform the transfer.
- **Implementation.** The new path requires an explicit transfer command, separate cross-app permission, a single strictly formatted visible reference, matching model and local reads, an approved blank destination and exact-value consent. It rejects changed controls, jobs, observations, grants and mismatches. Literal typing remains guarded. Existing Notepad session state ruled out the clean-profile route on this host. The second supported route is a named single-control offline editor.
- **Isolated and mock.** Isolated EDIT selection lengths were 0 → 13 → 28, with checked hotspot and teardown. A locally seeded press held mouse capture. After cancellation, further motion was refused and release cleared capture. Loopback decoded three frames under one grant and refused later work after revocation. These checks do not establish human interruption or live image behavior.

### Acceptance and performance

| Trial | Current result | Missing evidence |
|---|---|---|
| A and B · editor and Explorer | BLOCKED | Command Bar action and independent result for each |
| C · new reference | PARTIAL locally, live BLOCKED | Real model extraction, approved switch, confirmed write and exact nonempty readback |
| D · browser and two editors | BLOCKED | One live grant and six verified actions, including a new target |
| E · cursor, drag and takeover | BLOCKED | Live target alignment, move, clicks, scroll, selection, physical interruption and separate Stop during drag |
| F · Stop and Revoke | BLOCKED | Distinct in-flight image trials, idle and post-revoke traffic, late-result suppression and charge disclosure |

Six live trial groups were blocked before submission. Standard Medium and served Fast Medium each had zero starts, completions, failures, partial mutations or interruptions. No verified model actions or provider calls. USD 0 test spend. Accuracy, cost per success, actual tier, timing with and without approvals, first visible status, provider latency, cache and tokens are unavailable. No completion distribution or p95. The earlier 29.810 s, six-action, eight-call run is historical context only. Earlier Fast planning measurements cannot establish a 15–20 s workflow.

| Gate | Status | Evidence or blocker |
|---|---|---|
| G0 | PASS locally | Formatting, Clippy with warnings denied, locked release. Debug and release each passed 491 tests plus one doctest. Eight of 14 ignored checks run separately. |
| G1 | PARTIAL | Launcher, Chrome source and native editor inspection. Visible production action outcomes pending. |
| G2 | BLOCKED | Physical calibration prerequisite unmet. No paid readiness or model-driven Command Bar job. |
| G3 | PARTIAL | Local source freshness and cancellation checks. Live permission transitions, interruption and concurrent voice/screen outstanding. |
| G4 | BLOCKED | Single display. Mixed DPI, protected handoff and independent human event trace outstanding. |
| G5 | BLOCKED | No sustained workflows or verified paired benchmarks. |
| G6 | DEFERRED | Local development build. Packaging and release decision outstanding. |

---

## Historical acceptance at e9828ce with local changes

**Hold release.** The candidate fixes two input safety defects. Physical takeover is still unproven. The current data cannot establish a faster completed workflow. [Requirement decisions](V3_MATRIX.md) · [Reproduction and limits](evidence/acceptance-e9828ce/README.md) · [Test results](evidence/acceptance-e9828ce/checks.txt)

## Candidate and safety decision

- Started from clean `e9828ce220ad5605bc83b9ffec0b91a3ef5ea2b6`. All 89 build inputs matched the earlier manifest before edits. [Current hashes](evidence/acceptance-e9828ce/source.sha256) include ten changed source files. Fresh target, locked offline x64 MSVC release, SHA-256 `7e7d0b2dc5e786063b0b02881c5c8c9bdfd6d4fc374f6880a267ddd57bd2ed9b`. The final Launcher's LocalAppData copy matched byte for byte.
- **Attended check BLOCKED.** Session 1 was the active console, on `WinSta0\Default` with Medium integrity. The 60 s independent check received zero foreground samples after the cue. It could not attribute mouse or keyboard input to a person. Neither the prior miss nor this check establishes a hook failure. Human intervention to admission cutoff (target ≤100 ms), visible feedback and cleanup remain separately unmeasured.
- **Fixed.** A cancelled press could leave a release queued for a button or key that Orbit never pressed. The driver now checks the target, original activity timestamp and stop token before queuing cleanup. An uncertain send still requires release. The editor driver also preserves the reviewed activity timestamp through cursor movement and typing. New tests reject stale typing, pending approval, capture and dispatch after cancellation.
- **Isolated Windows.** Native EDIT selection lengths were 0 → 13 → 28. The marker hotspot followed the fixture path and the overlay window was destroyed. A separate press on that EDIT took Win32 mouse capture. Cancellation rejected more motion and production cleanup cleared capture. This fixture uses targeted messages. Real drag, Stop during drag, physical interruption, live click-through, activation and screen exclusion remain BLOCKED. Only one 96 DPI display was present.
- **Real Setup.** OpenAI Standard default and Fetch Models visible. Selected `gpt-6.1-terra` at default (Medium) effort, reviewed Standard and Fast disclosures including 2× for Fast, declined both and observed “Nothing sent”. Unsupported Fast was rejected before approval. No fresh spending approval or change to the sharing-off instruction was received. No paid requests, screen grant, Full Permission or Command Bar run on this build.
- **MOCK ONLY for cross-app transport.** One grant produced three independently decoded test frames on loopback. Revocation blocked later admission and a late result. Buffered and streaming cancellation passed. No live third application, new window, scope transition, in-flight image Stop or Revoke, idle audit or charge disclosure was verified here.

## Performance and accuracy

| Task | Earlier observation, different build and conditions | Standard Medium | Served Fast Medium |
|---|---|---|---|
| Editor | 7.056 s, different text | BLOCKED | BLOCKED |
| Explorer | 15.3 s, different folder | BLOCKED | BLOCKED |
| Local browser and two editors | 29.810 s, six verified actions, eight calls | BLOCKED | BLOCKED |

The safety prerequisite for alternating cold and warm runs was unmet. Zero attempts, successes, partial results, task failures, interruptions, verified actions or model calls on this build. Test spend USD 0. Completion rate, accuracy, end-to-end and approval-excluded time, visible response, first delta, stage times, served tier, tokens, cache and cost per success are unavailable. No median, range or p95 can be calculated. A repaint request cannot establish first visible feedback.

For context only, [03ebd19 planning](evidence/acceptance-03ebd19/commands.csv) yielded warm Medium medians of 2.570 s Standard (2.306–3.104) and 1.544 s served Fast (1.288–2.110), nine plans each. Both groups stopped before execution. There is no basis for a 15–20 s six-action claim or a new Fast recommendation.

| Gate | Status | Evidence and remaining blocker |
|---|---|---|
| G0 | PASS locally | Locked build, formatting, release Clippy with warnings denied. Debug and release each passed 484 tests plus one doctest. Seven selected opt-in checks passed together, then passed on three repeats. Six other ignored tests remain outside this run. |
| G1 | PARTIAL | Setup and isolated native controls. Real cursor actions, physical interruption, Notepad, browser and Display workflows open. |
| G2 | BLOCKED | No new paid authorization or approved screen scope. Real model readiness and verified tasks outstanding. |
| G3 | PARTIAL | Local rejection and cleanup plus mock cancellation. Physical timing, live sharing and concurrent voice/screen unverified. |
| G4 | BLOCKED | One display, no mixed DPI or hot-plug trial. Protected handoff, independent input trace and storage review outstanding. |
| G5 | BLOCKED | Safety and live task gates unmet. No matched latency, accuracy or sustained owner workflows. |
| G6 | DEFERRED | Unsigned development build. Packaging and owner release decision pending. |

---

## Historical Windows acceptance at 03ebd19

**Release withheld at `03ebd19`.** Served Fast reduced the time to get the first text plan in these samples. No evidence establishes a faster completed desktop workflow or a 15–20 s six-action run. The owner kept screen sharing off. Physical intervention did not produce a confirmed takeover. [Requirement decisions](V3_MATRIX.md) supersede earlier reports for this candidate.

## Test identity and scope

- Clean `master` at `03ebd19bec0a1b30d28244f0d6d6818ae89c86a6` (parent `b6d9c3d`). [89 inputs](evidence/acceptance-03ebd19/source.sha256) match the earlier usage manifest. Fresh locked release, Rust 1.100.1 x64 MSVC. SHA-256 `b41ae2a6450d6681d6b9a14e9cdecfabe2eb42808b1d09fb00d1fcc1f4427623`. Byte-checked launch copy in `%LOCALAPPDATA%/OrbitDesktop/build/acceptance-b41ae2a6450d/`. No product changes.
- Windows 11 Home 26300.10251, en-US UI, th-TH culture, one 1920 × 1080 display at 96 DPI. Non-elevated, disposable app preferences. Visible Win32 controls in Setup and Command Bar, Enter, context menu and Last result. The harness prepared targets and read outcomes. No scripted target actions, private screenshots, audio or credential logging. The user authorized live Terra tests without a numeric ceiling. QA applied a USD 5 working limit. No billing settings changed.
- [Build and test evidence](evidence/acceptance-03ebd19/checks.txt). Formatting and Clippy with warnings denied passed. Both initial test profiles hit OS error 5 creating a temp directory at `src/audio/live/tests.rs:2595`. Setting TEMP and TMP only for the reruns to a writable directory under the fresh target fixed both. Debug and release each passed 482 tests plus one doctest. Of 13 ignored, seven selected checks passed serially and a separate local profile passed. No blanket ignored-test run.
- Real OpenAI Responses, Windows environment credential, `gpt-6.1-terra`, streaming off. Fetch Models returned 95 IDs including Terra. Decline returned “Nothing sent”. Allow disclosed three synthetic checks, no screen/audio and 2× Fast pricing when selected. Launch left only the 328 × 42 bar at (799,12). A separate discovery of test executables also opened the same-hash build output with a list argument. The extra Orbit dialog was closed without approval or measurements.

## Completed task performance

| Workflow | Earlier live observation | Current Standard | Current served Fast |
|---|---|---|---|
| A · disposable editor | 7.056 s, two calls, different Thai edit | BLOCKED at image approval | BLOCKED at image approval |
| B · Explorer New Folder | 15.3 s, three calls, different name | BLOCKED before local Explorer read | BLOCKED before local Explorer read |
| C · three apps, six actions | Full 29.810 s, eight calls, 12,173 tokens, USD 0.015093. Ask 28.842 s | BLOCKED at image approval | BLOCKED at image approval |

Historical results use an earlier binary and different grants. No new paired baseline or completion distribution. The [local profile](evidence/acceptance-03ebd19/local.csv) combined five synthetic stages in 19.593 ms cold and 14.838 ms warm median (13.095–27.356, 30 iterations), one TCP connection. Historical [baseline](evidence/perf/stages.csv) warm median 23.743 ms. These tests exclude the remote model and Windows workflow.

## Measured planning latency, live Responses

[Individual commands and stages](evidence/acceptance-03ebd19/commands.csv) · [Readiness receipts](evidence/acceptance-03ebd19/readiness.csv) · [Per-task timing and reproduction](evidence/acceptance-03ebd19/README.md)

The main series ran A, B, C four times per configuration. First round separate, then nine warm observations per row. Times are medians (min–max) in ms. Plan includes transport and provider time. Enter to result ends at refusal. Approval includes GUI and harness delay. Costs cover the nine warm plans only.

| Served tier and effort | First text plan | First visible status control | Enter to refusal | Approval wait | Estimate, µUSD |
|---|---:|---:|---:|---:|---:|
| Standard Medium | 2569.5 (2306.2–3103.5) | 68.1 (50.5–94.6) | 3161.7 (2644.2–3629.1) | 246.9 (150.3–292.5) | 10871 |
| Fast Medium | 1544.2 (1287.7–2110.1) | 59.8 (45.0–114.2) | 2121.5 (1751.7–2448.9) | 217.4 (148.6–394.3) | 21432 |
| Standard Low | 2428.6 (2334.4–2936.4) | 61.8 (47.8–98.6) | 2948.3 (2627.4–3228.4) | 227.1 (143.2–382.6) | 9951 |
| Fast Low | 1589.2 (1354.0–1879.8) | 51.2 (47.2–60.2) | 2101.9 (1608.7–2512.1) | 220.7 (125.7–383.6) | 19892 |

Fast cut the sample median plan time by **39.9% at Medium** and **34.6% at Low**. Low versus Medium reduced Standard by 5.5% but increased Fast by 2.9%. The fixed test order and small samples limit the inference. No p95 or default recommendation. All 48 main attempts stopped at an authorization boundary. Zero verified actions, successes, partial effects, unexpected task failures or unplanned interruptions. Accuracy after execution and cost per successful task are undefined.

**Tier and spend.** Twelve captured readiness receipts covering 36 requests and 63 text plans reported the requested service tier, including actual `fast`. The GUI exposed requested and served tier, effort, usage and estimate in Last result. The tested request builder sets `service_tier` and `reasoning.effort` for all four combinations. No independent live pre-TLS field trace. No provider downgrade, rate limit or live rejection was induced. Non-Terra Fast was rejected in Setup before approval. Contract tests alone cover mismatched replies and rate errors. [Fast mode](https://developers.openai.com/api/docs/guides/fast-mode) · [Terra](https://developers.openai.com/api/docs/models/gpt-6.1-terra) · [Responses](https://developers.openai.com/api/reference/resources/responses/methods/create.md)

The 99 calls with complete totals account for 70,429 tokens and **USD 0.150162 estimated** (readiness 0.042923, plans 0.107239). This excludes one three-probe launch whose Last result could not be retrieved and two interrupted transports. Actual billing remains unknown. No usage was imputed. Totals include supplemental checks.

## Cursor, human priority and observation

- **Stop and Revoke** were separate live text-planning runs. The UI reached Stopping within about 8 and 20 ms respectively and reported cleanup at 53.7 and 61.6 ms from the button command. Both warned of possible charges. Full disappeared after Revoke. At +4 s both results were stable and EDIT was blank. These UI times do not measure the 100 ms admission cutoff, actual hardware release or remote cancellation.
- **Physical takeover remains a release blocker.** The owner confirmed moving the mouse and pressing Shift at the respective cues. Both plans continued to local-read approval. No independent event was detected. A separate 30 s calibration also missed both, so the fault cannot be assigned to Orbit or the input path. No simulated takeover was substituted.
- **Drag** reached local preview. Declining image delivery left selection length zero. Live target motion, click, double-click, scroll, typing focus, selection, held-input release and interruption during dragging remain unverified. The isolated EDIT test observed 0 → 13 → 28 characters and cursor teardown. No foreground overlay or capture-exclusion pass.
- **Sharing stayed off.** Local Full was tested separately. No image permission was granted. No real three-app sampling, new-window grant, live mask check or in-flight image revocation could run. Five seconds each of idle Setup and bar sampling found zero and one Orbit TCP rows respectively. Connection counts cannot prove absence of traffic or capture. The loopback-only test decoded three synthetic PNGs and rejected post-revoke work.

## Release gates for this executable

| Gate | Decision | Evidence still needed |
|---|---|---|
| G0 | PASS | Locked build, formatting, Clippy and regressions reproduced with process-local temp workaround. |
| G1 | PARTIAL | Setup and bar exercised. Need verified native actions, blank Notepad profile, Display, browser and cursor outcomes. |
| G2 | PARTIAL | Real Terra readiness and text planning. GUI execution, external screen authorization, complete usage and independent request evidence blocked. |
| G3 | PARTIAL | Text interruption only. Physical takeover, adaptive observations, simultaneous voice and screen, and barge-in open. |
| G4 | BLOCKED | One monitor. Mixed DPI, hot-plug, negative coordinates, input trace, protected surfaces and storage audit pending. |
| G5 | BLOCKED | Prior gates incomplete. No sustained owner workflows, manual comparison or end-to-end latency and accuracy evidence. |
| G6 | DEFERRED | Unsigned local preview. Packaging, review and owner release decision pending. |

---

# Orbit Desktop v3 · provider usage limits · 24 December 2026

**Current local preview.** This update supersedes the local 64,000-token and USD 2 per-task checks described below. Readiness and desktop inference use the same quota-free admission path. The provider governs request counts, cumulative tokens and spending. Orbit still reports observed usage, actual processing tier and estimated charges. Missing usage remains unknown. Model Setup discloses that Orbit has no spending cap before approval.

The generic provider library retains explicit budget checks for callers that request them. The app checks concurrent delivery, task duration, action steps and payload sizes independently. The default library token quota of 24,000 does not apply to desktop requests. Per-response output bounds, image-sharing scope, Stop and Revoke remain active. No provider settings or credentials were changed.

- Local working tree on `b6d9c3d85aab6f6faa016f9487fb181e53c89adf`. The [manifest](evidence/usage/source.sha256) of 89 source inputs matched before and after the build. SHA-256 `7934238b5b25a566065a1bb07ed8b9b80d52cc265351d95830ff078d633881d1`.
- Unsigned release `%LOCALAPPDATA%\OrbitDesktop\build\usage-75a27fc58ba4\orbit-desktop.exe` matched `target\release\orbit-desktop.exe`. SHA-256 `75a27fc58ba454133daa05751f0651c04d5bc45a864b19e0357dbf155a7979aa`. The personal desktop remained undisturbed. No foreground launch or paid API trial.
- [Verification](evidence/usage/checks.txt) passed locked release build, formatting, Clippy with warnings denied, 482 regression tests and one doctest. Of 13 ignored by default, five isolated checks were run separately and passed. Two admission regressions from the suite were also rerun explicitly.
- The offline Terra fixture accumulated 800,000 synthetic tokens across four replies, with a USD 2.40 Standard or USD 4.80 Fast estimate. Both the readiness ledger and the desktop task ledger allowed the next request. A reply without usage data also allowed continuation while displaying unknown cost. The fixture rejected overlapping calls and oversized prompts. These are simulated amounts. No API credit was spent.
- G0 passes. G1 and G3 remain partial. G2 still needs authorized live data, model and test spend in the appropriate environment. G4 and G5 remain blocked. G6 is deferred. Previous builds and measurements below are historical.

---

# Orbit Desktop v3 · API request quota removal · 24 December 2026

**Current local preview.** The owner removed application request-count quotas after the performance run. This supersedes the earlier daily-counter blocker. Neither readiness nor desktop work has a request-count ceiling per task, session or UTC day. The tray quota selector and on-disk reservation code were removed. The old counter stayed at 108 and was neither reset nor deleted. No OpenAI project or account settings were changed.

Orbit still reports calls, tokens and estimated charges. Provider rate limits apply. Existing consent, Stop/Revoke, one in-flight request, screen-sharing scope, time, step and payload checks remain. The main desktop task retains its 64,000-token safety check and, where pricing is available, the USD 2 estimated cost preflight. These checks cannot guarantee the final bill. No live requests were authorized or made in this update.

- Base `b6d9c3d85aab6f6faa016f9487fb181e53c89adf` with local changes. [Source manifest](evidence/requests/source.sha256) SHA-256 `7ba6d6223b8a30ec9b11fa617d2c64e7d6c0389169a30a411ac5fe27ef0878b2` verified before and after the build. The manifest covers 89 input files.
- Unsigned x64 release `%LOCALAPPDATA%\OrbitDesktop\build\requests-299db00a9614\orbit-desktop.exe` matched `target\release\orbit-desktop.exe`. SHA-256 `299db00a9614be83e516b72a38aa6787c0341915c1de2d74ae3930b76f347947`. No foreground launch on the personal desktop.
- [Offline checks](evidence/requests/checks.txt) passed formatting, locked release build, Clippy with warnings denied, 481 regression tests and one doctest, with 13 ignored by default. Five isolated tests also passed. The new regression, counted in the suite and rerun separately, admitted 250 sequential synthetic calls, recorded 500 tokens, refused overlapping calls and rejected an oversized prompt. It did not contact a provider.
- G0 passes. G1 and G3 remain partial. G2 still needs a confirmed model, approved spend and external data scope on an authorized disposable desktop. G4 and G5 remain blocked. G6 is deferred. Earlier timings, binaries and quota observations below are historical.

---

# Orbit Desktop v3 · latency, processing tier, cursor and sharing · 24 December 2026

**Local engineering preview. Release withheld.** The [matrix](V3_MATRIX.md) covers 164 requirements and 36 scenarios. Earlier reports below retain their original revision and test conditions. No production window was launched on the owner's personal desktop. The owner authorized isolated tests without taking focus. All new HTTP traffic from the test cases went to a local listener. No project, credential, account, voice feature or budget configuration was changed.

## Build identity and regression

- Local working tree on `b6d9c3d85aab6f6faa016f9487fb181e53c89adf`. No commit or publication. [Source manifest](evidence/perf/source.sha256) SHA-256 `b3149a3ce2e54a89d1b6e6525b24f1609bceebf648b534120986c870f13fbbf3` matched before and after the final checks. Sorted paths cover raw bytes of 90 files in src, assets, fixtures and tests plus Cargo.toml, Cargo.lock, build.rs and rust-toolchain.toml. Documentation and build outputs are outside the manifest.
- Unsigned x64 MSVC release SHA-256 `32f5c9831563cbff1a285aa80a14fb5c824a21e9464319b34f67289ecf46dc4d`. The freshly built `target\release\orbit-desktop.exe` and standard-user copy `%LOCALAPPDATA%\OrbitDesktop\build\perf-32f5c9831563\orbit-desktop.exe` matched. The isolated tests ran in the Rust test binaries built from this source. They do not demonstrate an interactive launch of this executable.
- [Check summary](evidence/perf/checks.txt). Exact baseline from a separate git archive passed locked offline release build, formatting, release Clippy across all targets with warnings denied, 473 tests and one doctest, with nine ignored. Current source passed the same checks with 481 tests plus one doctest, 13 ignored by default. Six selected opt-in tests passed serially and the profile passed separately. No unfiltered run of ignored tests.
- A native test found a control ID collision between the processing selector and branding. The selector now has a distinct ID. The interruption regression caught missing possible-charge wording. Both fixes are included. No voice development or launcher or command bar redesign.

## Measurements

[Individual samples](evidence/perf/stages.csv) record microseconds on the same machine. Each column below is in ms. Cold is the first iteration in a process, warm is the median of the next 30 serial iterations. Serial local iterations cannot establish live job reliability. The baseline was profiled before changing production logic. The comparison uses the same synthetic 1280 × 720 BGRA grid, cloned frame, strict validation and Terra tool request construction. The HTTP measurement is a separate tiny GET with an empty JSON object as the response. No screenshot upload, TLS, remote network, model work or UI delay is in that number.

| Local stage | Before cold | After cold | Before warm | After warm |
|---|---:|---:|---:|---:|
| Exact frame equality | 0.813 | 0.540 | 0.853 | 0.780 |
| Validate reviewed pixels | 2.051 | 0.498 | 1.074 | 0.675 |
| Lossless PNG | 32.592 | 12.483 | 19.960 | 14.472 |
| Base64, payload and JSON | 1.027 | 0.561 | 0.334 | 0.219 |
| Loopback GET | 4.115 | 2.974 | 1.470 | 0.388 |
| Combined fixture | 40.598 | 17.056 | 23.743 | 16.670 |

The listener counted 31 TCP connections before pooling and one after. The largest measured local stage was encoding. Large frames now use lossless PNG Up filtering and keep the 1:1 pixel map. Serialized body size changed from 25,311 to 26,024 bytes, including the revised request fields and instructions. A faster compression trial produced 141,284 bytes and was rejected. The frame comparison and validation algorithms were retained. Timing changes there can include ordinary scheduling noise. The warm combined row is the median of individual sums, a reduction of 29.8% on this fixture. These results cannot explain the full 29.810 s historical workflow or establish the 15–20 s target.

**Reproduction.** Run `cargo test --locked --offline --release --bin orbit-desktop profile_local_stages -- --ignored --nocapture` in a clean process. For baseline measurement append just that test function and its attributes to the baseline services module in a disposable tree and expect 31 connections instead of one. For the independent targeted suite use `cargo test --locked --offline --release --bin orbit-desktop -- --ignored --test-threads=1 --nocapture binding_rotation_and_delivery_fence native_setup_fields isolated_drag three_frames_one_grant mock_cancel_in_flight mock_stream_cancel_in_flight`. The latter writes only the isolated drag evidence under this evidence directory.

**Production instrumentation.** The tray's Last result includes the job, observation step, monotonic elapsed times and counts. Times overlap. Automatic wall time subtracts explicit decision waits. The acknowledgment measures submit-handler entry through a synchronous Thinking repaint request, excluding keyboard queue and compositor latency. Separate spans cover binding, semantic UIA enumeration, capture, settling, exact comparisons, masking and validation, PNG, request preparation, cold client setup, new connections including DNS/TLS, response headers and full transport, first text or tool argument delta for SSE, complete parsed replies, pacing, cursor, action dispatch and verification. Client time to first delta includes network time. Buffered responses expose no token timing. Some native actions include their own readback. The trace is volatile, groups by provider, recognized model, requested processing and reasoning, and records the actual tier and cumulative usage on received replies. Arbitrary model names are grouped as custom. No credentials, pixels, prompt, titles or raw responses in stage data.

**Execution changes.** The pooled runtime and client are bound to provider, fixed endpoint, model, processing options and credential revision. A new session retires the pool. Redirects and automatic retries remain disabled. Requests are cancelable with bounded bodies and responses. Clear affirmative imperatives can start with an authorized visual proposal. Questions and ambiguous instructions retain planning checks. Visual output is capped at 1,024 tokens. Streaming remains opt-in after a synthetic challenge. Terra's structured streaming path also requires the action check. Only a complete validated proposal reaches review. Window and UIA readiness use bounded condition polling, with exact settling samples after 32, 64, 112 and 192 ms as needed. No cached frame authorizes a later action. Effects on model round trips, UIA, repeated capture and end-to-end completion remain unmeasured on a live workflow.

## Standard and actual Fast

OpenAI Standard sends `service_tier=default`. Explicit Fast Mode sends `service_tier=fast` on readiness and inference via the same builder. The API can serve a different tier. Orbit displays the returned value, including `priority` for Fast. A Fast request served at default records Standard usage and stops. Missing or unsupported Fast service, rejection and access errors stop without resubmission. A user can select Standard and repeat readiness. Model discovery alone cannot establish entitlement. [Fast Mode guide](https://developers.openai.com/api/docs/guides/fast-mode) and [Responses API](https://developers.openai.com/api/reference/resources/responses/methods/create.md).

This build enables Fast and independent low or medium reasoning selection for GPT-6.1 Terra only. Medium is the Terra default. The higher cost is disclosed before paid checks and work. The confirmed configuration is compared at launch and the choice is persisted on successful checks. Verified short-context list rates per million tokens are USD 1 input, 0.05 cached input and 5 output on Standard, and USD 2, 0.10 and 10 on Fast. The multiplier applies to pricing. No latency ratio is promised. [Terra model](https://developers.openai.com/api/docs/models/gpt-6.1-terra) and [Fast pricing](https://developers.openai.com/api/docs/guides/fast-mode).

The offline accounting fixture used 100 input and 10 output tokens. Default estimated USD 0.000150, priority USD 0.000300, and priority with all 100 input tokens cached USD 0.000110. These are arithmetic tests. Missing or unsupported tier data, cache writes and long-context charges may leave the estimate unknown. A delivered request may incur cost after Stop or Revoke. No billing settings were changed.

**No new paid requests.** The persisted UTC-day counter read 108 of 108 (day 20811) before and after verification. The previous report ended at 107. No reset, bypass or increase. There is also no current approved test spend and external data scope for this candidate. No live account capability, Standard vs served Fast latency or cost, or separate low vs medium comparison can be reported. When authorized on a disposable desktop, reset the fixtures between tasks, hold Terra, medium effort, streaming selection, permissions, data and goal fixed, verify returned tier for each call and discard mixed-tier comparisons. Compare low separately at a fixed tier. Include readiness charges separately. Report outcomes and cost across attempts per independently verified completion. There are no current live completions for a denominator, median or p95.

## Workflow evidence and gaps

| Workflow | Historical observation on earlier binary | Current build scope |
|---|---|---|
| Simple editor | Ask 7.056 s, 2 calls, 2,162 tokens, USD 0.002958 | No live instruction. Isolated EDIT path below. |
| Explorer New Folder | 15.3 s, 3 calls, 4,681 tokens, USD 0.005845 | No live folder creation. Existing GUI accelerator and readback retained. |
| Three applications, six actions | Full 29.810 s, 8 calls, 12,173 tokens, USD 0.015093. Ask 28.842 s, 8 calls, USD 0.015201 | Earlier estimates lack served-tier evidence. No matched new run. |
| One grant and new window | Previous run required three image grants | Synthetic identities, two verified coordinator transitions and three decoded payloads. No live three-app trial. |
| Drag | Cursor stills in older trials | Isolated native selection and renderer composite. No foreground drag through the final executable. |
| Physical takeover | Unverified | Hook classification and cancellation tests only. No human intervention or hardware evidence. |
| Delayed replies | Earlier interruption evidence | Loopback cancellation for buffered HTTP and SSE, pre-delivery stop and post-send revocation. No remote cancellation acknowledgment. |

**Cursor and takeover.** The visual cursor animates on a separate thread with an 85 ms approach, overlaps pacing and waits for the verified hotspot before input. A switch indicates destination focus after activation. Keyboard and shortcut cues identify the focused control or caret. These operations do not depict a click. The overlay requests capture exclusion and stays click-through and non-activating. Targeted EDIT messages use a bounded preflighted drag path and release on completion or cleanup. The hook watches active visual jobs outside approval interactions and distinguishes Orbit's tagged keyboard injection from user and other input. Orbit mouse operations use targeted window messages. Windows still has one hardware pointer.

[Isolated drag evidence](evidence/perf/isolated-drag.png) combines the test EDIT's WM_PRINTCLIENT image with the real GDI cursor renderer at checked hotspots. The off-input desktop was never switched to. Readback at (36,36), (163,36) and (290,36) returned 0, 13 and 28 selected characters. The overlay HWND was destroyed. The three-state composite provides no foreground recording. The fixture directly drives EDIT messages along the path, so full production target binding, mixed DPI, physical motion, immediate release and cleanup under intervention remain open.

**Observation and revocation.** Full local permission alone does not grant external images. Desktop sampling requires a separate reviewed unmasked preview for the destination, with up to 15 observations, 48 MiB of raw preview data and 180 s per visual task. No idle producer. Only one provider request is in flight. Local change checks back off from 350 ms to 1.5 s and stop on a difference. The final exact pixel comparison runs after serialization at the delivery boundary. Proposals require renewed state and authorization checks. Rebinding requires a verified transition. Discovery filters inactive windows to unambiguous process names in the goal. Automatic follow is deliberately narrow, covering ordinary blank or goal-matching editors with fresh geometry masks, and the originally reviewed local browser origin on the same window and process instance. Other eligible windows need review. Protected or detected sensitive content blocks processing. Pixel-only secrets cannot be reliably classified by these checks.

The independent loopback receiver parsed three canonical Responses JSON bodies and decoded the sole PNG in each. Pixel sentinels were 1, 2 and 3. Each successor entered the synthetic window catalog on a later iteration. Revoke after receiving frame three blocked capture, sampling, new image permission and proposal review. The late result was suppressed and the listener saw no fourth connection. A separate fence test stopped both transports before delivery. These tests cover the coordinator and transport with synthetic targets. Independent egress inspection of a running three-app session remains open.

## Acceptance decision

| Gate | Status on this source |
|---|---|
| G0 | PASS · locked archived baseline and current release build, formatting, Clippy, offline suites and targeted tests |
| G1 | PARTIAL · isolated native setup and EDIT controls only. No standard-user launch and complete interactive suite |
| G2 | BLOCKED · daily counter, approved spend and external data scope, no fresh live model comparison |
| G3 | PARTIAL · isolated overlay, permissions and cancellation. No broad real sharing trial or human takeover. Voice unchanged |
| G4 | BLOCKED · mixed displays, protected surfaces and elevated handoff need an authorized disposable environment |
| G5 | BLOCKED · prerequisites and attended sustained trial outstanding |
| G6 | DEFERRED · unsigned local preview, no distribution or release decision |

---

# Orbit Desktop v3 · GUI session · 24 December 2026

**Local preview. Release decision withheld.** This report covers the working branch `orbit/gui-session-v3` based on `efb94db1d8b54e17224585187de1df8c64f78a9c`. The [matrix](V3_MATRIX.md) distinguishes earlier results from the current run.

**Local evidence.** Screenshots, test logs and measurements stay on the test machine. Paths below are relative to `docs/evidence/gui/` and are excluded from Git.

Build checks (`checks.txt`) · Selected release signals, timings and costs (`measurements.json`) · Source manifest (`source.sha256`).

- Unsigned optimized x64 executable SHA-256 `9a17d5c1cbb86d960f9ae04ff41915b6bba6aed845e7b4fcefc00ee612fc18d0`. The tested standard-user copy is `%LOCALAPPDATA%\OrbitDesktop\build\gui-session\orbit-desktop.exe`. The build directory may inherit low integrity and fail tray registration. Do not elevate. A simultaneous launch attempt timed out before readiness. A separate clean launch succeeded.
- Windows 11 Home 26H2 26300.10251, en-US UI and th-TH culture. One 1920 × 1080 screen at 96 DPI. Rust 1.100.1. The local source includes concurrent launcher styling and horizontal bar positioning edits. The source manifest covers Cargo.toml, Cargo.lock, build.rs, src and assets. SHA-256 per file with CRLF normalized to LF. The manifest digest observed during live acceptance was `c7d07b6032af750bc0957fad839aca975c20f5c33aecd321642b8ff6c40ce6e8`. A concurrent UI edit to product.rs and glass.rs followed the tested build. The local source manifest records the later working snapshot, digest `1579af061e20a85c72797cf7a121e168df4939945f3989c0ed8cbbf88c6c5a30`. Keep the tested binary identified by hash separate from subsequent rebuilds. The working tree continued to change in product.rs, drag.rs and glass.rs. Neither the manifest nor the branch name alone identifies the live-tested release.
- Real OpenAI `gpt-6.1-terra`, Windows user environment credential, foreground Responses with storage disabled. The test operator used native control messages on the visible release UI. No test provider, alternate task entry point, readback injected into Orbit or runtime shell command. The separate development harness created disposable windows, a loopback Chrome page, a directory with synthetic files and independently read back effects. User goals were entered at the bar. These results do not measure hand typing or physical mouse takeover.
- The owner authorized testing up to USD 50 and then permitted test images. No personal windows were selected. Only disposable windows were approved for sampling. Explorer navigation and upper chrome were masked. Full local control and external sharing were separate. **Share across apps** stayed off on the personal desktop. No unattended mic authorization, billing query, transaction, alternative provider or quota reset.

## Acceptance from the release UI

Launcher (`suite5/catalog.png`) · Readiness usage (`suite5/usage.png`) · Modes (`suite5/access.png`) · Full Permission (`suite5/desktop.png`) · Explorer mask (`suite5/masked.png`) · Chrome consent (`suite5/multipreview0.png`) · Third app (`suite5/multipreview2.png`) · Verified result (`suite5/multiresult.png`) · Mic request (`suite5/micrequest.png`)

| Run on this binary | Actual outcome | Requests | Tokens | UI estimate USD | Elapsed |
|---|---|---:|---:|---:|---:|
| suite5 A | 95 model IDs. Text, random PNG, non-executing scroll proposal at 2363, 3270, 2455 ms. Only the 328 × 42 bar remained | 3 | 1831 | 0.002531 | 9.104 s |
| suite5 B · Explorer | Open fixture inspected. One distinct folder decision. New Folder accelerator Ctrl+Shift+N, in-place name and Enter. Unique visible item then independent directory listing of Peony 415, manual.pdf and sample.txt | 3 | 4681 | 0.005845 | 15.3 s in app |
| suite5 B/C · Full | Chrome Details revealed Title. Filled Maple 473, switched to Python EDIT and entered Maple 473, switched to BlankPad and entered Tulip 902. Orbit verified six actions. External readback matched both unsaved fields | 8 | 12173 | 0.015093 | 29.810 s |
| suite5 C · Ask | Details verified. After review of Fill the control guard refused continuation. Both editors empty. Partial work flagged. No automatic retry | usage incomplete | — | — | 13.014 s |
| suite6 A | Fresh launch. Text, vision and scroll at 1736, 2203, 1993 ms | 3 | 1835 | 0.002539 | 6.973 s |
| suite6 B/D · Ask | Visible cursor (`suite6/cursorFalse0.png`) and verified editor (`suite6/resultFalseFalse.png`). External text matched สวัสดี 928 | 2 | 2162 | 0.002958 | 7.056 s |
| suite6 C · Full | Revoke (`suite6/resultTrueTrue.png`) about 380 ms into first visual planning wait. Stop result observed about 210 ms from request. Editor still empty and Full cleared four seconds after first readback | uncertain | — | — | 4.092 s to first readback |
| suite6 C · Ask | New disposable run with Chrome repositioned below the expanded bar. Verified same six actions (`suite6/askresult.png`) and both external text matches. One initial local read, two site action reviews, two switch reviews and two editor reviews in addition to plan, site scope and three image grants | 8 | 12217 | 0.015201 | 28.842 s |

**Accounting.** The UTC-day reservation counter went from 7 to 107 of 108. The 100 additional reservations include probes, interruptions, failed runs and earlier builds. They do not establish billed requests. The 62 calls with complete usage lines across the retained logs total 61,614 tokens and USD 0.080774 in displayed estimates. The other 38 reservations have no complete usage breakdown. No exact invoice, remote cancellation acknowledgment, or all-run cost is available. Catalog metadata is separate. The two successful three-app jobs alone consumed 16 requests, 24,390 tokens and an estimated USD 0.030294 together. The model rates used for these estimates were USD 1 per million input tokens and USD 5 per million output tokens. [OpenAI API](https://openai.com/api/)

**Final binary task counts.** Two successful three-app jobs in three attempts, one successful requested folder creation in one attempt and one successful Thai edit in one attempt. Four verified goals out of five on this binary, plus one deliberately revoked task. Failed earlier builds remain separate. One sample per successful mode cannot establish a speed advantage or a reliable success rate.

The Full run started with zero selected windows. The harness opened Chrome and BlankPad after the grant. Orbit handled two switches with no routine control prompt. There was one plan decision, three separate window-sharing decisions and one disposable-site confirmation. The three applications were Chrome on a local disposable page and two actual external Windows editor fixtures. They do not establish Windows Notepad, general web support or autonomous launch of all three programs. The Explorer trial started in the target directory and does not verify navigation from Home.

## Other iterations and limitations

- Earlier build `90939c5e899309b642eb5decf348c64be1f2ccb257ed2135efa4231a20ae1c25` in trial6 verified Orchid 374 (`trial6/resultTrueFalse.png`) under Full and สวัสดี 928 (`trial6/resultFalseFalse.png`) under Ask with exact independent readback. Respectively 7.755 and 7.678 seconds, two calls each, 2123 and 2120 tokens, estimated USD 0.003031 and 0.003000. Cursor during approach (`trial6/cursorTrue0.png`) · next frame (`trial6/cursorTrue1.png`) · revocation (`trial6/resultTrueTrue.png`). The cursor is a visual indicator. Native shortcuts use a representative anchor. End-to-end drag tracking, all click hotspots and physical intervention still need validation.
- trial3 rejected a wrong scroll response (`trial3/failure.png`). trial5 stopped on activity. multi1 and multi2 exposed missing or stale switch targets. multi3 matched both external editors before Stop prevented the final report. Pre-fix Explorer attempts included stale foreground and a default New folder left behind in suite1. The shortcut now uses a temporary tagged input receipt. The test used a fresh location for each attempt. No automatic replay. Earlier launch, selection and build failures are excluded from verified tasks.
- Real model planning is constrained to validated operations. No unrestricted generic button activation, arbitrary executable launch, browser research, generalized shortcut library, complete popup handling or general completion oracle. Per-action observations use foreground window pixels and UIA, one provider call at a time, with local rechecks during inference. Changes and slow or ambiguous targets can stop a task. The visual loop has up to 15 image steps, 48 MiB and 180 seconds. This is sampled interaction, with no native live video or duplex audio.
- The staged voice path uses local WinMM, voice activity detection, multilingual whisper.cpp and interruptible Windows speech. Prior user-goal context is temporary. The visible mic prompt was declined. No actual voice, echo, silence, speaker or acoustic interruption pass. A trusted listener at `127.0.0.1:8080` and owner attendance are required for this trial.

## Gate decision

| Gate | Status | Evidence and missing work |
|---|---|---|
| G0 | PASS locally | Locked offline release build, fmt check, release Clippy all targets with warnings denied, release tests. Baseline 467 + 1 doctest with 7 ignored. Current 473 + 1 doctest with 8 ignored, zero failures. Both localhost cancellation tests separately passed from the ignored set. |
| G1 | PARTIAL | Actual Setup, bar, access, browser fixture, editor fixtures, Explorer and interruption. Missing native clean Notepad, Display, broader resets and physical takeover. |
| G2 | PARTIAL | Live model and actual visual actions. Missing full acceptance sequence, wider failure and app coverage. |
| G3 | PARTIAL | Live samples, cursor, revoke and mic decision. Attended speech and capture/egress tracing blocked. |
| G4 | BLOCKED | Needs another physical monitor with mixed DPI and a disposable security environment. |
| G5 | BLOCKED | Earlier gates remain open. No real-work baseline, p50/p95 or 30-minute claim. |
| G6 | DEFERRED | Local unsigned executable. No distribution, completed security audit, accessibility sign-off or owner release approval. |

## Subsequent local UI check

Concurrent edits to the native launcher and drag implementation continued during acceptance. Do not assume `target/release` is the live-tested file. A separate build under `%LOCALAPPDATA%\OrbitDesktop\build\gui-session-local-check\orbit-desktop.exe` has SHA-256 `a06788e75c452e5302733bfcb1ec7af9c866d467c40e311f5a1f26117d807230`. A duplicate-instance attempt showed an existing-instance warning. A clean startup (`localcheck2/launcher.png`) verified Setup only and exited. No provider call. The subsequent local checks (`local-checks.txt`) recorded 473 passes plus one doctest, 9 ignored, and a separate pass for native bar drag. This supplemental evidence does not transfer the live task results to a different build. Further concurrent UI changes after these snapshots are outside this report.

## Historical reports

The following dated entries are preserved as recorded. Their scope and blocker statements apply to their own revisions.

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
