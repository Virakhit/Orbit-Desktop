# v2 integration contract 1 · local freeze

Common parent `a3e2201521d4ae8c7c6306e5f600ad5cc9e3e753`, implementation `f4e37f1122369abc03e4154d1392888388142435`. Read with `git show orbit/v2-c1-core:docs/handoffs/v2-core-contract.md`. Do not merge or depend on files absent from your branch. This is an additive contract, not evidence of implementation. Keep baseline callers compiling independently. Send the exact new adapter signatures, module paths, features, offline test names and limitations in your local handoff. Only C1 registers modules, reconciles callers, dependencies and exhaustive matches.

## Baseline seams retained

In the Windows binary, `Fallible<T> = Result<T, &'static str>`. Existing imports and visibility stay as in the common parent.

```rust
// desktop::agent, serde wire v1, exactly one complete Step
pub struct Step { pub version:u32, pub job:u64, pub observation:u32, pub target:String,
    pub operation:Op, pub x:i32, pub y:i32, pub end_x:i32, pub end_y:i32,
    pub text:String, pub precondition:String, pub evidence:String }
pub struct Scope { pub job:u64, pub revision:u32, pub target:String,
    pub width:i32, pub height:i32, pub mode:Mode }
// Scope::schema(&self) -> serde_json::Value
// Scope::validate(&self, p:&Step) -> Fallible<Effect>
pub enum Effect { Read, Draw, Input }
// desktop::session
pub struct Ready { pub text:Option<Choice>, pub visual:Option<Choice> }
pub struct Request { pub mode:Mode, pub choice:Choice, pub ready:Ready, pub previous:Option<usize> }
// desktop::worker
pub struct JobUi { pub orbit:WindowId, pub stop:StopToken, pub out:Sender<Message>,
    pub number:u64, pub request:Request }
pub enum Message { Verified(Mode), Status(String), Target(String),
    Ask { prompt:String, preview:Option<ScreenFrame>, reply:Sender<Decision> } }
pub enum Decision { Allow(Option<ScreenFrame>), Deny }
pub struct Outcome { pub text:String, pub safe:bool }
pub fn work(ui:JobUi, command:String) -> Outcome
// desktop::services::Usage
pub fn call(&mut self, c:&Choice, stop:&StopToken, prompt:&str,
    image:Option<&ScreenFrame>, scope:Option<&Scope>) -> Fallible<String>
pub fn call_png(&mut self, c:&Choice, stop:&StopToken, prompt:&str,
    png:Option<&[u8]>, scope:Option<&Scope>) -> Fallible<String>
// desktop::control::Window
pub fn current(&self, stop:&StopToken) -> Fallible<()>
pub fn capture(&self, stop:&StopToken) -> Fallible<ScreenFrame>
// desktop::control::Driver
pub fn input(&mut self, p:&Step, goal:&str) -> Fallible<()>
pub fn release(&mut self) -> Fallible<()>
// desktop::voice
pub fn listen(ui:&JobUi, finish:Receiver<()>, remote:bool) -> Fallible<String>
pub fn speak(text:&str, stop:&StopToken) -> Fallible<()>
```

Keep all v1 enum variants and struct literals unchanged. `orbit_desktop::runtime::StopToken` remains Clone + Default with `request_stop(&self)`, `cancelled(&self) -> bool`, `check(&self) -> Fallible<()>`. A token is one-way and never recycled. Existing runtime, approval, Display guard, queue and audio APIs remain. `Outcome.safe` reports resource cleanup only, never proof that an effect succeeded.

## Additive C1 types in desktop::core_live

```rust
pub struct SessionId(pub u64);
pub struct Stamp { pub session:SessionId, pub job:JobId, pub intent:u64,
    pub observation:u64, pub epoch:u64 }
pub struct TargetIdentity { pub root:WindowId, pub focus:WindowId, pub pid:u32,
    pub born:u64, pub monitor:DisplayId, pub rect:Rect, pub layout:DisplayTopology }
pub enum Capability { Microphone, LocalCapture, RemoteAudio, RemoteImage, Text,
    Annotate, Control, Consequential }
pub enum Action { Display(InputAction), Desktop(Step) }
pub struct StepProposal { pub stamp:Stamp, pub target:TargetIdentity, pub action:Action }
pub enum State { Idle, Listening, Transcribing, Understanding, Observing, Planning,
    Approval, Executing, Verifying, Waiting, Paused, UserTakeover, Stopping,
    Stopped, Failed, Completed }
pub enum Event { State(State), PartialTranscript(String), FinalTranscript(String),
    TextDelta(String), ObservationReady, ProposalReady(StepProposal),
    ApprovalNeeded(Capability), UserTakeover, StopRequested, CleanupResult(bool) }
pub struct Envelope { pub stamp:Stamp, pub event:Event }
pub enum Lane { Mic, Asr, Observation, Provider }
// Clonable UI handle. C1 owns construction and dispatch.
pub fn coordinator() -> &'static SessionCoordinator
// SessionCoordinator methods
pub fn snapshot(&self) -> (Option<Stamp>, State)
pub fn poll(&self) -> Option<Envelope>
pub fn stop(&self)
pub fn takeover(&self)
pub fn pause(&self)
pub fn mute(&self)
pub fn correct(&self, stamp:Stamp, text:String) -> Fallible<()>
```

`JobId`, `WindowId`, `DisplayId`, `Rect`, `DisplayTopology`, `InputAction` come from the existing library job, screen and input modules. Stamps are Copy + Eq. A scoped grant is opaque and coordinator-owned. It binds the stamp, target (including process creation), purpose, exact destination including model, capability, expiry and, for input, the exact action. Only explicit owner interaction grants permission. Review the redacted scope before any continuous opt-in. No default continuous sharing, consequential dispatch, privilege escalation, automatic retry or fallback. Stop/revoke, intervention, correction and switching invalidate pending authority. Cancellation wins even if the event channel is full. Partial speech and deltas are display-only. Final speech needs review. Uncertain effects survive cancellation in the report. Cleanup must cover all started workers, held input, mic, and overlay before replacement. A pending or failed release locks admission.

## Adapter responsibilities and order

1. Provider returns data or a fully assembled v1 step, never calls OS input. Preserve exact destination and capability checks for text, vision plus structured step, audio, streaming, usage and cancellation. Unknown capabilities stay unavailable. An optional delta callback should take `&mut dyn FnMut(&str) -> Fallible<()>`.
2. Windows rechecks target, focus, identity, topology, DPI, protected UI, physical intervention and stop at point of use. Retain full Window equality and Display guard. Return independent semantic evidence and explicit release status. No raw shell or arbitrary keystrokes.
3. Audio keeps mic, ASR and playback independently cancellable. For optional partial/final adapters use `&mut dyn FnMut(&str, bool) -> Fallible<()>` (true only for final). Separate mic permission from clip destination permission. Report release failures even on errors.
4. C1 reviews these three branches first, then reconciles typed boundaries. UX keeps the baseline JobUi route, one prompt at a time, one-shot replies, emergency token and cleanup lock. Use local stand-ins for the additive events until merge. Keep correction, takeover, pause, mute and Stop distinct. C1 reviews UX last. No concurrent desktop tests. Only authorized serialized fixtures after integration and separate consent before any real provider probe.

## Audit inventory

All inclusive ranges are against the pinned v2, 122 distinct IDs. Prior U/I/W/E records remain historical. Display has Runtime + PermissionLedger and UIA verification. General jobs use a separate direct driver, per-frame prompts and one GUI Pending slot. Voice currently occupies that slot too. These are gaps to reconcile. No existing test count proves live readiness.

| Group | IDs | Count |
|---|---|---:|
| SES | SES-001, SES-002, SES-003, SES-004, SES-005, SES-006, SES-007 | 7 |
| UX | UX-001, UX-002, UX-003, UX-004, UX-005, UX-006, UX-007, UX-008, UX-009, UX-010 | 10 |
| CMD | CMD-001, CMD-002, CMD-003, CMD-004, CMD-005, CMD-006, CMD-007, CMD-008, CMD-009 | 9 |
| PER | PER-001, PER-002, PER-003, PER-004, PER-005, PER-006, PER-007, PER-008, PER-009, PER-010, PER-011, PER-012 | 12 |
| VIS | VIS-001, VIS-002, VIS-003, VIS-004, VIS-005, VIS-006, VIS-007, VIS-008, VIS-009, VIS-010 | 10 |
| ACT | ACT-001, ACT-002, ACT-003, ACT-004, ACT-005, ACT-006, ACT-007, ACT-008, ACT-009, ACT-010, ACT-011 | 11 |
| VOI | VOI-001, VOI-002, VOI-003, VOI-004, VOI-005, VOI-006, VOI-007, VOI-008, VOI-009 | 9 |
| OVR | OVR-001, OVR-002, OVR-003, OVR-004, OVR-005, OVR-006 | 6 |
| PRV | PRV-001, PRV-002, PRV-003, PRV-004, PRV-005, PRV-006, PRV-007, PRV-008, PRV-009, PRV-010, PRV-011 | 11 |
| JOB | JOB-001, JOB-002, JOB-003, JOB-004, JOB-005, JOB-006, JOB-007 | 7 |
| SAF | SAF-001, SAF-002, SAF-003, SAF-004, SAF-005, SAF-006, SAF-007 | 7 |
| WEB | WEB-001, WEB-002, WEB-003, WEB-004, WEB-005, WEB-006, WEB-007 | 7 |
| QAL | QAL-001, QAL-002, QAL-003, QAL-004, QAL-005, QAL-006, QAL-007, QAL-008, QAL-009 | 9 |
| REL | REL-001, REL-002, REL-003, REL-004, REL-005, REL-006, REL-007 | 7 |
