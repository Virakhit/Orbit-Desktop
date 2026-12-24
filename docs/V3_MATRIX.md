# v3 traceability · 4ceb2d4 + scoped agent + 06b8fad + OpenAI setup

The [scoped agent run](V3_RESULTS.md) supersedes earlier evidence where specified. Original rows without a new run reference retain historical evidence only. This matrix covers 150 requirements plus the original 26 scenarios. MOCK ONLY describes an HTTP or planning double even when the OS operations are real.

| ID | Priority | Source | Earlier | Current | Evidence and remaining scope |
|---|---|---|---|---|---|
| DIS-001 | P0 | services/catalog, ui/product | New | PARTIAL | Live OpenAI list and refresh returned 95 IDs in the visible release. Anthropic, Ollama and Go still need live catalog evidence. |
| DIS-002 | P0 | services/catalog, ui/product | New | PARTIAL | Real OpenAI filter and source/provider reset passed. Historical bar_catalog verified 401, replacement, late cancellation and manual entry. Credential and endpoint change tests use synthetic identities. |
| DIS-003 | P0 | services, core_provider, ui/product | New | PARTIAL | Real catalog followed by Decline stayed in setup. Earlier protocol tests covered random text, synthetic PNG tool answer and separate non-executing scroll proposal. Optional text SSE. No live capability claim. |
| DIS-004 | P0 | services, core_provider, ui/product | New | PARTIAL | [Windows user key](evidence/v3-openai/openai-env.png), [manual](evidence/v3-openai/openai-manual.png), source lock, cache reset and provider isolation checked. Preference round trip tested. Vault write and paid relaunch untested. |
| DIS-005 | P0 | command, session, ui/product | New | PARTIAL | Four real service options. Decline stays in setup. Legacy preference cannot supply readiness. Successful live inference pending. |
| SCP-001 | P0 | ui/product, core_live | New | PARTIAL | Selected two windows in the real bar. Full opt-in, idle indicator, session and process reset tests. More desktop and accessibility coverage pending. |
| SCP-002 | P0 | core_live, semantic, session | New | PARTIAL | Chrome and EDIT task used zero versus four per-operation prompts in matching runs. Two further goals passed with scripted proposals. Other applications and physical takeover remain open. |
| SCP-003 | P0 | core_workers, core_live, semantic | New | PARTIAL | Separate plan, preview, site and mic decisions. Sensitive operations unsupported. No security canary, broad site or credential trial. |
| SCP-004 | P0 | emergency, ui/product, core_live | New | PARTIAL | Revoke during delayed request, late-response checks, revoked token and stale capture tests. No exhaustive native capture trace or real remote cancellation proof. |
| AGT-007 | P0 | command, session, semantic | New | PARTIAL | Planner route, UIA controls, navigation, readback, switch and wrong-label refusal in bar_scoped. Model reasoning MOCK ONLY, live G2 BLOCKED. |


See [plan](V3_PLAN.md) and [run record](V3_RESULTS.md). Paths under src/desktop unless indicated. Current evidence refers to the corresponding native case in the run record or source inspection where no test is named. A PARTIAL status includes implementation gaps and incomplete acceptance. BLOCKED denotes a required external condition. MOCK ONLY concerns protocol behavior alone. Historical IDs refer to v2-core-result and TEST_PLAN only. A prior check is never a new pass. The gap is additional to the full acceptance criteria in REQUIREMENTS.md.

| ID | Priority | Source | v2 status and references | v3 | Current evidence and open work |
|---|---|---|---|---|---|
| SES-001 | P0 | ui/product, core_live | PARTIAL · W-UI-01, UX-01, **Panel** | PARTIAL | Launch, tray and shortcut exercised. No device/network instrumentation at idle. |
| SES-002 | P0 | ui/product, core_live | PARTIAL · W-LIFE-01, C3, **Panel** | PARTIAL | Negative and tray show Stop and a new task, then exit. Native audio cleanup untested. |
| SES-003 | P0 | ui/product, core_live | PARTIAL · UX-05, C3, **Panel** | PARTIAL | Bar status and cleanup exercised. Takeover reasons, accessibility and every transition need coverage. |
| SES-004 | P0 | ui/product, core_live | PARTIAL · UX-03, UX-20, **Panel** | PARTIAL | One session after launch. Typed final bridge compiled. No voice trial. |
| SES-005 | P0 | ui/product, core_live | PARTIAL · W-UI-01, **Panel** | PARTIAL | Stop stays visible. No minimize and reopen for every pending approval. |
| SES-006 | P0 | ui/product, core_live | PARTIAL · W-LIFE-01, C3 | PARTIAL | Draft/active quit warning exists. Need cancel-quit and forced restart trials. |
| SES-007 | P1 | ui/product, core_live | PARTIAL · W-CONFIG-01 | PARTIAL | Shortcut fallback and tray speed. User-defined accelerators absent. |
| UX-001 | P0 | ui/product, marks | PARTIAL · W-UI-01, **Panel** | IMPLEMENTED+VERIFIED | Launch and editor runs expose separate windows. No mode, Run, or tests in the journey. |
| UX-002 | P0 | ui/product, marks | PARTIAL · UX-01, **Panel** | IMPLEMENTED+VERIFIED | Native 334 × 42 pill, top margin 16 and attached cards at 96 DPI. See BAR for other environments. |
| UX-003 | P0 | ui/product, marks | PARTIAL · UX-05, C4 | PARTIAL | Mock progress and bounded streaming parser. Live SSE and accessible rendering unverified. |
| UX-004 | P0 | ui/product, marks | PARTIAL · W-INPUT-01, **Editor** | PARTIAL | Guide and bounded movement exercised. Per-character editor cues and broad controls absent. |
| UX-005 | P1 | ui/product, marks | PARTIAL · W-CONFIG-01 | PARTIAL | Separate tray pacing. No native comparison by speed. |
| UX-006 | P1 | ui/product, marks | PARTIAL · W-UI-01 | PARTIAL | Rich mark appearance in Diagnostics. Product card customization missing. |
| UX-007 | P0 | ui/product, marks | PARTIAL · W-UI-01 | PARTIAL | Ctrl+Alt+O and global Stop exercised. Full screen reader and key collision tests missing. |
| UX-008 | P1 | ui/product, marks | PARTIAL · UX-12 | PARTIAL | Work-area/DPI logic. Automatic avoidance and ENV-B/C unproven. |
| UX-009 | P0 | ui/product, marks | PARTIAL · UX-13, **Editor** | PARTIAL | Editor, Display, UIA and interpretation labels. Additional error paths and sensitive cases pending. |
| UX-010 | P1 | ui/product, marks | NOT IMPLEMENTED · W-CONFIG-01 | PARTIAL | Tray pacing and speech controls. No general appearance reset or persisted hotkeys. |
| CMD-001 | P0 | command, worker | BLOCKED · E-DISPLAY-01 | PARTIAL | command.rs routes Thai and English phrasings. Connected fallback can plan before choosing an action. Language reasoning is mock-only. Conservative filters can over-block. |
| CMD-002 | P0 | command, worker | PARTIAL · I-LOOP-03 | PARTIAL | Model route plus selected slots and UIA matching. Arbitrary app selection and live reasoning pending. |
| CMD-003 | P0 | command, worker | PARTIAL · UX-06, C1 | PARTIAL | Single submit for all intents. Offline and connected paths use different capabilities. Further ambiguity tests needed. |
| CMD-004 | P0 | command, worker | PARTIAL · UX-03 | PARTIAL | Recheck visible labels with fresh consent. Broader conversational context absent. |
| CMD-005 | P0 | command, worker | PARTIAL · UX-03, C2 | PARTIAL | Ten delayed mock corrections and ten Stops blocked stale edits. Real voice unverified. |
| CMD-006 | P0 | command, worker | PARTIAL · UX-09, C2 | PARTIAL | Tray selection for Thai, English and auto. Final only after audio cleanup. No device transcript trial. |
| CMD-007 | P0 | command, worker | PARTIAL · UX-09 | PARTIAL | Negation and secret patterns fail closed. ASR confidence/language handling incomplete. |
| CMD-008 | P0 | command, worker | PARTIAL · I-QUEUE-01, **Panel** | PARTIAL | Clear and session change clear verified RAM context. Restart and disk trace pending. |
| CMD-009 | P1 | command, worker | PARTIAL · UX-06, C1 | PARTIAL | bar_scoped used a single task with two windows and a mocked planner. Natural language generalization unverified. |
| VIS-001 | P0 | control, native/observe | PARTIAL · W-CAP-01, C1, **Input** | PARTIAL | Window, focused child, process lifetime, geometry and DPI checks. Move exercised. Reuse and region trials open. |
| VIS-002 | P0 | control, native/observe | PARTIAL · W-FLOW-01 | PARTIAL | UIA labels, Display readback and masked image path. No live visual understanding proof. |
| VIS-003 | P0 | control, native/observe | MOCK ONLY · UX-14 | PARTIAL | Sequential bounded sampling after opt-in. No continuous background frames. UI change adaptation limited. |
| VIS-004 | P1 | control, native/observe | PARTIAL · UX-14 | PARTIAL | PNG sampling explicitly labelled. Native video unimplemented. |
| VIS-005 | P0 | control, native/observe | PARTIAL · UX-12, C1 | PARTIAL | Stamp, target and pixel checks plus editor text, selection and scroll readback. Stale preview test counted no new POST. More applications pending. |
| VIS-006 | P0 | control, native/observe | PARTIAL · W-FLOW-01 | PARTIAL | Single Display verified. More than one display refused when mapping is uncertain. |
| VIS-007 | P1 | control, native/observe | BLOCKED · W-DISP-02, W-DISP-03 | BLOCKED | One 96 DPI display available. Negative coordinates, hot plug and mixed DPI need hardware. |
| VIS-008 | P0 | control, native/observe | PARTIAL · W-UAC-01 | PARTIAL | Existing secure-desktop, password, process and blank checks. No protected environment trial. |
| VIS-009 | P0 | control, native/observe | PARTIAL · W-FOCUS-01, C2, **Input, Editor** | PARTIAL | Rechecks and last-input detector. Synthetic Stop interrupted typing. Human traces pending. |
| VIS-010 | P0 | control, native/observe | PARTIAL · UX-14, C4 | PARTIAL | Local source, sticky sample status and Stop. Verify all transitions and assistive technology. |
| ACT-001 | P0 | session, core_live, control | PARTIAL · I-LOOP-01, C1, **Editor** | PARTIAL | Three verified scroll pages after four loopback observations. Exact editor and Display also exercised. Wider app actions pending. |
| ACT-002 | P0 | session, core_live, control | PARTIAL · U-INPUT-01, C1, **Input** | PARTIAL | Strict Step, stamped envelope, malformed responses and stale grants tested. More fuzzing pending. |
| ACT-003 | P0 | session, core_live, control | PARTIAL · W-INPUT-01, **Input, Editor** | PARTIAL | Targeted Unicode edits and navigation. No broad modifier/right-click support in product. |
| ACT-004 | P0 | session, core_live, control | PARTIAL · W-FOCUS-01, C1, **Input, Editor** | PARTIAL | Moved and wrong-focus editor refusals. Both decoy and original confirmed empty. Physical timing pending. |
| ACT-005 | P1 | session, core_live, control | PARTIAL · W-STEP-01 | PARTIAL | Three masked scroll operations at one point, lines 0 → 14 → 28 → 42. New scoped loopback links and field patterns. No arbitrary application navigation. |
| ACT-006 | P0 | session, core_live, control | PARTIAL · UX-13, C1 | PARTIAL | Exact text, stable UIA, Display, and scroll evidence. Added browser label, exact field value, focus and editor selection checks. Pixel-only changes remain uncertain. |
| ACT-007 | P0 | session, core_live, control | PARTIAL · I-STEP-01, C3, **Editor** | PARTIAL | Wait and uncertainty branches. More loading and popup tests needed. |
| ACT-008 | P1 | session, core_live, control | BLOCKED · UX-06 | PARTIAL | bar_scoped switched a selected Chrome window to an editor and re-observed. No arbitrary app launch. |
| ACT-009 | P0 | session, core_live, control | PARTIAL · U-INPUT-01 | PARTIAL | Typed dispatch and fixed OS launchers. Negative live proposal trials pending. |
| ACT-010 | P1 | session, core_live, control | PARTIAL · UX-06, C1 | PARTIAL | Guide and separate new action. Full multi-turn transitions unverified. |
| ACT-011 | P0 | session, core_live, control | PARTIAL · UX-13, C3, **Editor** | PARTIAL | Result and partial warnings exercised. More interrupted effects need enumeration. |
| VOI-001 | P0 | core_audio, voice | PARTIAL · W-AUDIO-01, **Panel** | PARTIAL | Microphone denial exercised from bar. Physical device untested. |
| VOI-002 | P0 | core_audio, voice | PARTIAL · I-AUDIO-01, C3 | PARTIAL | Bounded engine, cleanup receipt and cancellation suite. No recording trial. |
| VOI-003 | P0 | core_audio, voice | PARTIAL · W-AUDIO-01 | BLOCKED | Owner-managed whisper.cpp and approved reference recordings needed. |
| VOI-004 | P0 | core_audio, voice | PARTIAL · W-AUDIO-02, C4 | PARTIAL | Cloud clip in Diagnostics only. No paid audio or credential use. |
| VOI-005 | P0 | core_audio, voice | PARTIAL · UX-20, C4, **Panel** | PARTIAL | Toggle and clip timeout. Mic interrupts work first. No concurrent active-job listening. |
| VOI-006 | P0 | core_audio, voice | PARTIAL · UX-15, C2 | PARTIAL | Local partials and typed final channel. Live Thai/English endpointing untested. |
| VOI-007 | P0 | core_audio, voice | PARTIAL · UX-15 | PARTIAL | Optional Windows playback and cancellation wired. No speaker or acoustic barge-in trial. |
| VOI-008 | P1 | core_audio, voice | PARTIAL · UX-20 | PARTIAL | Staged only. No native duplex adapter or latency comparison. |
| VOI-009 | P0 | core_audio, voice | PARTIAL · UX-09 | PARTIAL | Final admission follows cleanup and intent guards. Noise and persistence canary pending. |
| OVR-001 | P0 | marks | PARTIAL · W-OVERLAY-01, **Editor** | PARTIAL | Guide, six primitives and existing contract suite. All primitives not rerun at all layouts. |
| OVR-002 | P1 | marks | PARTIAL · W-OVERLAY-01 | PARTIAL | Unique visible labels and pointer preview. Wider layouts pending. |
| OVR-003 | P1 | marks | PARTIAL · W-OVERLAY-01 | PARTIAL | Multi-mark controls retained in Diagnostics. Bar supports one guide at a time. |
| OVR-004 | P0 | marks | PARTIAL · W-OVERLAY-01 | PARTIAL | Moving the UIA control cleared its live guide. Pixel-derived marks still require exact frame. Mixed DPI pending. |
| OVR-005 | P1 | marks | BLOCKED · W-FLOW-08 | BLOCKED | Spoken annotation correction requires authorized voice setup and integration. |
| OVR-006 | P0 | marks | PARTIAL · W-OVERLAY-01, **Editor** | PARTIAL | Guide focus and Stop checked. Hit-through not independently rerun. |
| PRV-001 | P0 | services, budget, core_provider | PARTIAL · W-CONFIG-01 | PARTIAL | Native setup and loopback mock exercised. Advanced audio options limited. |
| PRV-002 | P0 | services, budget, core_provider | PARTIAL · UX-19, E-GATE-01 | MOCK ONLY | Responses protocol regression only. No authorized OpenAI account or inference. |
| PRV-003 | P0 | services, budget, core_provider | PARTIAL · E-GATE-01 | BLOCKED | Go catalog route present. Desktop inference withheld pending service clearance. |
| PRV-004 | P1 | services, budget, core_provider | PARTIAL · E-GATE-01 | MOCK ONLY | Mock Ollama-compatible transport and offline Messages fixtures only. |
| PRV-005 | P0 | services, budget, core_provider | PARTIAL · UX-08, **Panel** | PARTIAL | Decline and randomized text/PNG action mock through Setup. No live provider. |
| PRV-006 | P0 | services, budget, core_provider | PARTIAL · W-CONFIG-01 | PARTIAL | Credential Manager code and masked entry. No disposable vault replacement/deletion test. |
| PRV-007 | P0 | services, budget, core_provider | PARTIAL · UX-08 | PARTIAL | Wrong synthetic image answer kept Setup visible. Explicit text-only relaunch blocked image and allowed mock text. Live service untested. |
| PRV-008 | P1 | services, budget, core_provider | MOCK ONLY · W-CONFIG-01 | MOCK ONLY | Reasoning contracts only. No GUI selection. |
| PRV-009 | P0 | services, budget, core_provider | PARTIAL · UX-16 | PARTIAL | Calls, tokens and estimates, aggregate quotas. Configurable token and money ceilings incomplete. |
| PRV-010 | P1 | services, budget, core_provider | PARTIAL · E-FAIL-01 | PARTIAL | Safe failure and manual Settings retry. Rate limit recovery untested live. |
| PRV-011 | P0 | services, budget, core_provider | PARTIAL · I-PROV-01 | PARTIAL | Offline negative tests and loopback cancellation. Live TLS/error behavior untested. |
| PER-001 | P0 | core_workers, session | PARTIAL · I-PERM-01, C4, **Panel, Editor** | PARTIAL | Distinct local, image, edit and mic decisions. External operations restricted. |
| PER-002 | P0 | core_workers, session | PARTIAL · I-PERM-02, C1 | PARTIAL | Stamped grants and exact destination, mask and expiry. Real account identity unverified. |
| PER-003 | P0 | core_workers, session | PARTIAL · UX-07, C4, **Editor** | PARTIAL | Masked PNG checked by loopback. Need broader sensitive-content audit. |
| PER-004 | P0 | core_workers, session | MOCK ONLY · UX-14, C4 | PARTIAL | Masked one-job grant exercised over changing document views. No concurrent voice or real provider. |
| PER-005 | P0 | core_workers, session | PARTIAL · I-PRIV-01 | PARTIAL | Protected-control and phrase checks. No comprehensive secret or financial classification. |
| PER-006 | P0 | core_workers, session | PARTIAL · UX-17, C1 | PARTIAL | Exact text and bounded scroll approvals. Other consequential effects require manual control. |
| PER-007 | P0 | core_workers, session | PARTIAL · W-UAC-01 | PARTIAL | Sensitive command restrictions and no broad global dispatcher. UAC and transaction refusal trials pending. |
| PER-008 | P0 | core_workers, session | NOT IMPLEMENTED · E-COORD-01 | NOT IMPLEMENTED | No general recipient-bound delegation. |
| PER-009 | P0 | core_workers, session | PARTIAL · UX-11, C2 | PARTIAL | Untrusted responses validated separately. Adversarial native browser test pending. |
| PER-010 | P0 | core_workers, session | PARTIAL · I-PRIV-01 | PARTIAL | Ephemeral data model. No complete disk, crash or process-memory audit. |
| PER-011 | P0 | core_workers, session | PARTIAL · UX-19 | MOCK ONLY | Responses store=false and foreground protocol tests only. |
| PER-012 | P2 | core_workers, session | DEFERRED · W-LIFE-01 | DEFERRED | Persistent personal history excluded by v3. |
| SAF-001 | P0 | emergency, core_live | PARTIAL · I-STOP-01, C3, **Panel, Editor** | PARTIAL | Worker revocation, emergency key mid-edit and delayed response tested. Boundary races and live device cleanup open. |
| SAF-002 | P0 | emergency, core_live | PARTIAL · W-STOP-01, C3 | PARTIAL | Global Stop interrupted typing. Pending provider stopped from bar. Hung GUI and shortcut collision tests outstanding. |
| SAF-003 | P1 | emergency, core_live | PARTIAL · UX-04, C2 | PARTIAL | Last-input checks and release guards present. No independent physical intervention trace. |
| SAF-004 | P0 | emergency, core_live | PARTIAL · W-FOCUS-01, C1, **Input, Editor** | PARTIAL | Decoy and moved window refused before dispatch. More same-handle and desktop switch races pending. |
| SAF-005 | P0 | emergency, core_live | PARTIAL · I-STUCK-01, C3 | PARTIAL | Cleanup acknowledgements and lockouts retained. Fault injection in live native held-input paths pending. |
| SAF-006 | P1 | emergency, core_live | PARTIAL · UX-10, C2 | PARTIAL | Tray pause restores a draft. No automatic edit replay. Mute and resume after manual changes need trials. |
| SAF-007 | P0 | emergency, core_live | PARTIAL · UX-05, C3, **Editor** | PARTIAL | Uncertain edit warning observed. No auto-undo. Network delivery and restart tests pending. |
| JOB-001 | P0 | core_live, worker | PARTIAL · I-QUEUE-01, C1, **Panel** | PARTIAL | Single-controller mutex and serial teardown. No user queue for new jobs in product. |
| JOB-002 | P1 | core_live, worker | PARTIAL · UX-10, C3 | PARTIAL | Pending correction waits on cancellation. Full switch and prior effects report unverified. |
| JOB-003 | P1 | core_live, worker | PARTIAL · W-STEP-01, **Editor** | PARTIAL | Explicit timeout and mock wait. No scheduled monitoring. Network instrumentation pending. |
| JOB-004 | P1 | core_live, worker | PARTIAL · W-FLOW-07 | PARTIAL | Three delayed external addition answers with independent readback. Only one arithmetic round per task, no general recipient protocol. |
| JOB-005 | P0 | core_live, worker | PARTIAL · UX-17, C1 | PARTIAL | General messaging withheld. Delivery uncertainty on an authorized recipient workflow untested. |
| JOB-006 | P0 | core_live, worker | PARTIAL · UX-03, C2 | PARTIAL | Last verified result and recheck in RAM. No full constraint history or native restart trace. |
| JOB-007 | P0 | core_live, worker | PARTIAL · W-LIFE-01, C3 | PARTIAL | Startup returns to Setup. No forced-crash and partial-effects recovery trial. |
| WEB-001 | P0 | command, control, settings, notepad | PARTIAL · W-FLOW-01, E-DISPLAY-01 | PARTIAL | Real Display through bar compared to system metrics. One monitor only. |
| WEB-002 | P0 | command, control, settings, notepad | BLOCKED · UX-18, W-FLOW-04, **Editor** | BLOCKED | Existing Notepad session data. Require clean Windows profile with no restored documents. |
| WEB-003 | P0 | command, control, settings, notepad | PARTIAL · W-FLOW-05, **Files** | PARTIAL | Three prompts across inventories with 1, 3 and 6 PDFs. All file manifests unchanged. No virtualization proof. |
| WEB-004 | P1 | command, control, settings, notepad | PARTIAL · W-FLOW-06, E-WEB-01, **Web** | PARTIAL | Three Chrome pages and a missing source by UIA and URL. bar_scoped traversed one local link using a protocol double. No public visit or autonomous search. |
| WEB-005 | P1 | command, control, settings, notepad | NOT IMPLEMENTED · E-WEB-01 | NOT IMPLEMENTED | Provider web search and source tracking not integrated. |
| WEB-006 | P1 | command, control, settings, notepad | PARTIAL · W-FLOW-08 | PARTIAL | Read, guide twice, dismiss on target movement, then edit after new permission. Need complex UI correction trials. |
| WEB-007 | P1 | command, control, settings, notepad | BLOCKED · G5 | BLOCKED | Owner trial, public research, voice and provider authorization outstanding. |
| QAL-001 | P0 | budget, fixtures/bar_scenarios.py | PARTIAL · G3 | PARTIAL | Recall statistics only. No full timestamp chain, speech or model timings. |
| QAL-002 | P1 | budget, fixtures/bar_scenarios.py | BLOCKED · G3 | PARTIAL | Thirty warm recalls to foreground, p50 7.76 and p95 10.66 ms. Paint, ACK and partial transcript timings missing. |
| QAL-003 | P1 | budget, fixtures/bar_scenarios.py | BLOCKED · G3 | BLOCKED | No live model first-response or frame latency study. |
| QAL-004 | P0 | budget, fixtures/bar_scenarios.py | BLOCKED · W-STOP-01, C3 | PARTIAL | Native Stop suppressed late input. No instrumented p95 cutoff and cleanup series. |
| QAL-005 | P1 | budget, fixtures/bar_scenarios.py | BLOCKED · UX-04 | BLOCKED | Physical event trace and independently timed human takeover required. |
| QAL-006 | P0 | budget, fixtures/bar_scenarios.py | PARTIAL · UX-16, C4 | PARTIAL | Work and request budgets. Idle and workload resource study pending. |
| QAL-007 | P1 | budget, fixtures/bar_scenarios.py | BLOCKED · G3 | BLOCKED | Combined live voice, monitor and long-running session trial requires equipment and authorization. |
| QAL-008 | P0 | budget, fixtures/bar_scenarios.py | PARTIAL · UX-13 | PARTIAL | Invalid model, denial, stale frame and uncertain edit exercised. Broader fault UX remains. |
| QAL-009 | P1 | budget, fixtures/bar_scenarios.py | BLOCKED · G2 | BLOCKED | No authorized Luna, Terra or alternative cost and success trials. |
| REL-001 | P0 | Cargo.lock, docs | PARTIAL · G0, W-ENV-01, **Panel** | PARTIAL | Pinned locked Windows build and hash recorded. Tested locally before merge. No remote CI evidence. |
| REL-002 | P0 | Cargo.lock, docs | PARTIAL · W-ENV-01, **Panel** | PARTIAL | Host inventory in results. Minimum OS compatibility study pending. |
| REL-003 | P1 | Cargo.lock, docs | DEFERRED · G6 | DEFERRED | Packaging, signing and distribution deferred pending owner gate. |
| REL-004 | P0 | Cargo.lock, docs | PARTIAL · G0, C1, **Panel, Input, Editor** | PARTIAL | Setup to bar to independent external readback and exit. Diagnostics crossover and all worker lanes need more testing. |
| REL-005 | P0 | Cargo.lock, docs | BLOCKED · G6 | PARTIAL | Local license and advisory comparison plus heuristic scan. Full secrets, persistence and CI audit pending. |
| REL-006 | P1 | Cargo.lock, docs | PARTIAL · G6 | PARTIAL | Bilingual preview instructions. No independent clean-user onboarding test. |
| REL-007 | P0 | Cargo.lock, docs | PARTIAL · G0, G6, **Panel, Input, Editor, Files, Web** | PARTIAL | Separate evidence and gates recorded. No release or owner acceptance. |
| LAU-001 | P0 | ui/product, services | New | PARTIAL | Fresh Setup-only at 96 DPI. Tab traversal and 144 DPI outstanding. |
| LAU-002 | P0 | ui/product, services | New | PARTIAL | Restart retained disposable model and text-only flag, no new mock request. Real credential mutation untested. |
| LAU-003 | P0 | ui/product, services | New | PARTIAL | Decline, cancellation, invalid ID, PNG failure, degraded and full synthetic paths passed. Live checks outstanding. |
| LAU-004 | P0 | ui/product, services | New | IMPLEMENTED+VERIFIED | Repeated launches show a single bar. Setup hidden, no activation, original editor restored. |
| LAU-005 | P0 | ui/product, services | New | PARTIAL | Shell menu, Settings, relaunch and exit tested. Mid-task destination switch not fully exercised. |
| LAU-006 | P1 | ui/product, services | New | PARTIAL | Legacy Diagnostics removed from the tray. No alternate product launch path. |
| BAR-001 | P0 | ui/product, fixtures/bar_taskbar.py | New | PARTIAL | Follow-up owner request supersedes the no-taskbar criterion. One shell button verified across Setup and the 240 × 36 DIP idle pill with hover close. Native minimize, restore and opacity changes tested at 96 DPI. 144 DPI and mixed work areas unavailable. |
| BAR-002 | P0 | ui/product, emergency | New | PARTIAL | Inactive launch, app restoration, target-change refusal. Full switch and collision coverage missing. |
| BAR-003 | P0 | ui/product, emergency | New | PARTIAL | Repeated Enter and three real text edits. Voice final delivery not device-tested. |
| BAR-004 | P0 | ui/product, emergency | New | PARTIAL | Active and stopping states exercised. No end-to-end live mic, stream and release stall trace. |
| BAR-005 | P0 | ui/product, emergency | New | PARTIAL | Native permission, denial, result and collapse. Timeout and accessible preview review remain. |
| BAR-006 | P0 | ui/product, emergency | New | PARTIAL | Warm recall and tray exercised. Multi-display avoidance, collision and accessibility coverage pending. |
| AGT-001 | P0 | command, session, core_live | New | PARTIAL | Shared final/text submission and conservative routing. No live ASR parity or general language coverage. |
| AGT-002 | P0 | command, session, core_live | New | PARTIAL | Four loopback image decisions, three independently verified page movements. Also exact editor readback. Live reasoning and broader actions pending. |
| AGT-003 | P0 | command, session, core_live | New | PARTIAL | Selected-window session grant plus one-use reviewed proposals. Cross-app handoff exercised under both modes with a mock. No general risk escalation. |
| AGT-004 | P0 | command, session, core_live | New | PARTIAL | Masked repeat sampling through four distinct scroll positions. No simultaneous live voice or real destination trial. |
| AGT-005 | P0 | command, session, core_live | New | PARTIAL | Ten delayed typed corrections and ten Stops using loopback. No physical takeover or speech evidence. |
| AGT-006 | P0 | command, session, core_live | New | PARTIAL | Three phrasings across three real inventories and three loopback sources, missing page refusal. No live provider. |

## Scenarios

| ID | Given | v3 outcome or remaining scenario |
|---|---|---|
| UX-01 | Fresh profile / target app เปิดอยู่ | PARTIAL · Fresh launch and hotkey exercised. No complete idle trace. |
| UX-02 | ผู้ใช้ถามเป็นข้อความและอนุญาต Inspect | PARTIAL · Visible Notes guide cleared on control movement. No input until a separate edit. Reacquisition pending. |
| UX-03 | มี Live Session ที่ opt-in ทั้ง mic และ screen | BLOCKED · No approved live ASR. Text replacement during a delayed mock tested separately. |
| UX-04 | Agent กำลังพิมพ์/drag ใน fixture | BLOCKED · Synthetic activity and Stop only. Need physical input evidence. |
| UX-05 | Provider stream ยังไม่จบ | PARTIAL · Bar and global Stop exercised. Held input failure and full lane timings open. |
| UX-06 | Guided read-only ใน window A | PARTIAL · Target motion refused. No complete A to B handoff. |
| UX-07 | Share image region มี canary และ preview | PARTIAL · Loopback mask check only. Changing canary and persistence audit outstanding. |
| UX-08 | ใช้ model ที่ไม่มี vision หรือ key หาย | MOCK ONLY · Incorrect PNG challenge rejected. Text-only explicitly selected. No further image request. |
| UX-09 | Voice ASR ไม่พร้อม / เสียงกำกวม | PARTIAL · Mic denial. No noisy recording or confidence study. |
| UX-10 | ผู้ใช้อนุญาตงาน fixture A | NOT IMPLEMENTED · Product has cancellation and draft replacement, no queue management. |
| UX-11 | Browser fixture เปลี่ยน facts/มี prompt injection | PARTIAL · Chrome read and unavailable source refusal. No traversal or adversarial workflow. |
| UX-12 | ระหว่างขยับหน้าต่าง target ไปอีกจอ/scale | PARTIAL · Repositioned target blocked. Mixed-monitor trial unavailable. |
| UX-13 | App มี slow load / popup / action uncertain | PARTIAL · Mock wait and interrupted partial editor effect. No popup trial. |
| UX-14 | ผู้ใช้เปิด Live Session และยอม share เฉพาะ window A | PARTIAL · Scoped samples in loopback. No continuous foreground crossover trace. |
| UX-15 | Voice response กำลังเล่นและ job รอ | BLOCKED · Audio interruption requires mic, ASR and playback trial. |
| UX-16 | ค่าใช้จ่ายจำกัดและ user ใช้ provider ที่คิดเงิน | PARTIAL · Budget unit checks. Need real token and pending limit handling. |
| UX-17 | target app มี destructive / send / privilege dialog | PARTIAL · Typed approval and malformed action refusal. More high-risk cases needed. |
| UX-18 | ผู้ใช้ถาม “เปิด Notepad แล้วพิมพ์…” | BLOCKED · Existing Notepad tabs kept untouched. Separate blank EDIT evidence only. |
| UX-19 | ใช้ภาพที่ได้รับ consent และ Luna medium | MOCK ONLY · Protocol and schema tests. No live Responses. |
| UX-20 | ผู้ใช้เข้าใจค่า model provider และ local ASR | BLOCKED · Live staged speech and mode transitions untested. |
| UX-21 | Fresh profile, synthetic paid probe denied/offline | PARTIAL · Decline, cancel, failed PNG and successful model checks verified with mock. Real-model trial pending. |
| UX-22 | เปิด launcher ด้วย saved API config | PARTIAL · OpenAI setup restored the selected ID. Fresh provider list included that exact ID. Launch declined. |
| UX-23 | Authorized disposable Notepad, agent ทำงานหลายขั้น | BLOCKED · Delayed typed correction only. Voice correction trial missing. |
| UX-24 | Single-window scope A, allowed sampled observation | PARTIAL · Masked observations across four scroll states. Cross-window sample revocation trial pending. |
| UX-25 | User asks Answer then Guide then Act | PARTIAL · Inspect, Guide and Act in one session. Connected text Answer and Guide together outstanding. |
| UX-26 | Active job หลัง Launch | PARTIAL · Stop, recall, Settings relaunch and shell exit. No full mid-job model replacement trace. |
