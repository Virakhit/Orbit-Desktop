# Orbit Desktop

ผู้ช่วยบน Windows 11 x64 เขียนด้วย Rust รุ่นแรกนี้ทำงานได้หนึ่งอย่าง คือเปิด Windows Settings ไปที่ System > Display แล้วอ่านความละเอียดที่เลือกอยู่จากหน้าจอจริง โดยไม่เปลี่ยนการตั้งค่า

## เริ่มใช้งาน

ใช้บัญชีผู้ใช้ปกติและจอที่ใช้งานอยู่หนึ่งจอ เปิด `orbit-desktop.exe` แล้วทำตามขั้นตอนต่อไปนี้

1. ใช้คำสั่งที่ใส่ไว้ให้ `เปิด Windows Settings ไปที่ Display แล้วบอกความละเอียดหน้าจอปัจจุบัน` หรือพิมพ์ `Display resolution` หรือ `Show display resolution`
2. เว้นช่อง **Use OpenCode Go** ไว้เพื่อทำงานบนเครื่อง กด **Run** เพื่อเปิด Settings ที่หน้า System
3. ตรวจสอบหน้าต่างเป้าหมาย กด **Allow & return** เพื่ออนุญาตให้อ่านตัวควบคุมและจับภาพเฉพาะหน้าต่าง Settings ในหน่วยความจำระหว่างงานนี้
4. ตรวจสอบคำขอเปิด Display แล้วกด **Allow & return** อีกครั้ง แอปจะตรวจสอบเป้าหมายซ้ำ เปิดหน้า Display และรายงานจอพร้อมขนาดเป็นพิกเซล
5. ใช้ **Deny** เพื่อปฏิเสธคำขอ หรือ **Stop / revoke** เพื่อหยุดงานและยกเลิกสิทธิ์ รอการยืนยันว่าเก็บกวาดเสร็จก่อนเริ่มงานใหม่

ให้ Settings อยู่ด้านหน้าและมองเห็นรายการ Display รวมถึงช่องความละเอียด หาก Orbit บังรายการ ให้ย้าย Orbit ไปด้านข้างแล้วเริ่มใหม่ การย้ายหรือย่อหน้าต่าง Settings เปลี่ยนโฟกัส หรือปล่อยให้ภาพหมดอายุอาจทำให้แอปหยุดเพื่อความปลอดภัย

## Build and launch

Use Windows 11 x64, Rustup with the MSVC host, Visual Studio C++ Build Tools and a Windows SDK. Rustup reads [the toolchain pin](rust-toolchain.toml). From the repository root in standard-user PowerShell, run

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'OrbitDesktop\build'
cargo build --release --locked
& "$env:CARGO_TARGET_DIR\release\orbit-desktop.exe" --check-input
```

The optional first-run check asks before exercising two temporary Orbit windows. Leave them visible and wait for the pass message. Then launch the assistant with

```powershell
& "$env:CARGO_TARGET_DIR\release\orbit-desktop.exe"
```

The build directory above avoids inheriting a Low integrity label from the checkout on the test machine. Orbit refuses to automate Settings when running at low or elevated integrity. Leave Windows security settings unchanged.

## Optional OpenCode Go

Select **Use OpenCode Go** only for a task you intend to send to the provider. The app reads `OPENCODE_API_KEY` from the process environment or the current Windows user's environment. Keep the key out of this repository, command history and logs.

- **Test once** authorizes one potentially billable request for a generated color pattern. Orbit requires the correct reading in one structured tool call before offering screen sharing.
- **Send once** authorizes one previewed PNG crop for the named purpose. Use **Hide L**, **Hide mid** or **Hide R** to black out thirds of the image before sending. Inspect the preview yourself. Orbit has no automatic secret detection. Deny if unsure.
- A full online job can make three billable requests including the test, the Display row and the resolution control. Each requires a separate decision. No automatic retry, redirect or fallback to another model. A provider can retain data already sent.
- The destination is `https://opencode.ai/inference/go/openai/v1/chat/completions` with `deepseek-v4.1-flash`. See [Go](https://opencode.ai/docs/console/go/) and [inference API](https://opencode.ai/docs/console/api/inference/). A missing key, failed challenge, unexpected action or disagreement with local evidence stops the job.

## Safety and scope

The [Win32 frontend](src/desktop/ui.rs) keeps Stop available while a worker owns the [Runtime](src/runtime.rs). [Windows adapters](src/desktop/native.rs) check the desktop, foreground window, physical bounds, DPI and monitor paths. The [Settings adapter](src/desktop/settings.rs) pairs in-memory window captures with UI Automation. It can invoke only the verified Display navigation row. Resolution comes from the visible selected item. Screen text and provider output cannot supply arbitrary commands. No screenshot files, global keystrokes, display changes or elevation are required.

Stop closes admission immediately. A Windows call already dispatched may finish, and data already sent cannot be recalled. If cleanup is unconfirmed, new work stays disabled. Settings may stay open.

Only one active, unmirrored monitor is supported. The tested Windows UI language was English. Other languages, layouts or versions may expose different controls. A missing, ambiguous, blank or stale observation stops the run. Voice, overlays, installers and general desktop control are outside this milestone.

## Verification

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Ordinary tests skip interactive Windows and billable provider checks. See the [acceptance report](docs/ACCEPTANCE.md) for separate evidence and opt-in commands, the [test plan](docs/TEST_PLAN.md) for broader coverage and [requirements](REQUIREMENTS.md) for the product goals.

## License

[MIT](LICENSE)
