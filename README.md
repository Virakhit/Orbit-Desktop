# Orbit Desktop

ผู้ช่วย Windows 11 x64 เขียนด้วย Rust และใช้ MIT License รุ่นทดลองนี้มีโหมด Local สำหรับอ่านค่า Display และงานตัวอย่างในหน้าต่างที่อนุญาต ผู้ใช้เลือกโมเดลเองได้เมื่อต้องการถามจากข้อความ ดูภาพ ชี้ตำแหน่ง หรือนำทางแบบจำกัด โปรดดู [สถานะการทดสอบ](docs/ACCEPTANCE.md) ก่อนใช้งาน ไม่มีการรับรองให้ใช้กับข้อมูลส่วนตัว งานการเงิน หรือบัญชีจริง

## เริ่มใช้งาน

1. เปิดแอปด้วยบัญชีผู้ใช้ปกติ เลือก **Local** แล้วกด **Run** สำหรับคำสั่งตัวอย่าง หรือพิมพ์ «ความละเอียดหน้าจอเท่าไร» หรือ «What is my screen resolution?»
2. ตรวจชื่อหน้าต่าง Settings กด **Allow & return** เพื่ออนุญาตให้อ่านและจับภาพเฉพาะหน้าต่างนี้ในหน่วยความจำ จากนั้นตรวจและอนุญาตการเปิด Display แยกต่างหาก โปรแกรมจะอ่านค่าที่เลือกอยู่โดยไม่เปลี่ยนการตั้งค่า
3. กด **Deny** เพื่อปฏิเสธคำขอ หรือ **Stop / revoke** เพื่อหยุดและถอนสิทธิ์ การกดหยุดไม่ย้อนผลที่เกิดขึ้นแล้ว หากยังขึ้น Stopping ให้รอการยืนยันก่อนเริ่มใหม่
4. ใช้ **Panel** เพื่อย่อเป็นแผงลอย กด **Details** เพื่อกลับมา การเปิดแผงไม่เปิดไมค์หรือจับภาพเอง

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

## Walkthrough and safe setup

Use disposable windows on a test desktop. This is an engineering build. The [test plan](docs/TEST_PLAN.md) contains stricter prerequisites for formal acceptance. There is no background installation, login trigger, model download, automatic paid failover or automatic task continuation.

| Mode | How to try it | What to expect |
| --- | --- | --- |
| Local | Run the Display example on a single screen, keep the Display row and resolution control visible. Move Orbit aside before starting. | Two approvals. Read-only Settings navigation. No AI account. |
| Local | Run `Count visible PDF files` and switch within 15 seconds to the fixture Explorer window, or `Report the price and date` and switch to the loopback source. | Review the named foreground target. Counts visible extension-bearing list items only. Price verification requires the fixture line and matching browser document URL. |
| Local | Run `Point to A` with a unique visible UIA label or button. Try `ชี้ B` after stopping. | Temporary outline clears after eight seconds or if the screen changes. Some apps cannot be observed reliably. |
| Local | In an isolated test profile with restore off, no existing Notepad process and no saved tabs, try `New Notepad: Orbit Test 123`. For a disposable blank classic multiline EDIT use `Type: ทดสอบ Orbit ไทย 123`. | Confirm the new blank target and exact text. No save or submit. Stop and inspect partial edits if verification fails. Modern Notepad remains unverified. |
| Ask · text | Test text first. Type a question, Run, review destination, then allow or deny. | Sends only the current draft and protocol instructions. Follow up inserts prior content for editing. Review it before sending. |
| Inspect / Guide / Navigate | Test vision first. Run, switch to a non-sensitive window, review target and each PNG. Guide can draw, Navigate can request one bounded action at a time. Navigate also supports the Display route with cropped images. | Results are model interpretations unless independently checked. No universal clicks or arbitrary keyboard shortcuts. |

Use an **unmaximized** target inside one monitor. Unknown, protected or moved targets may cause a pause. Do not use password fields, security dialogs, elevated apps, financial workflows, private chat or real submissions. Orbit cannot detect every secret or identify every consequential UI. Keep approvals visible. Use two clicks on opposite corners of a preview to mask a rectangle, or hide a third. Redaction is per image. A scaled preview may hide fine detail. **Deny if unsure**. The command text can itself contain sensitive data.

**Stop** is available from the panel, main window, **Ctrl+Alt+End** or Esc inside Orbit. Check the registered shortcuts in the main window. Click either shortcut to change it. **Ctrl+Alt+O** toggles the panel. A tray click also toggles the panel while Orbit is running. The global Stop listener runs independently of the UI. If a shortcut is busy, choose its alternate. Either Ctrl+Alt+End or Ctrl+Alt+Pause must register before a job starts. Close other copies of Orbit if both keys are in use. Stop closes admission, discards queued proposals for the active worker and waits for cleanup. In-flight Windows operations may finish. Already sent data cannot be recalled. Never assume that effects were undone.

**Queue** saves a draft, mode and destination in memory. Select a pending item and choose Up, Remove or Switch. Pause places the active command back into the list. Correct uses the edited composer as a replacement command. Switch and Correct wait for cleanup. Resume starts afresh, so check for existing effects first. Review all new permissions. Clear resets the current topic, not pending jobs. Quit discards drafts and queue. Restart is idle.

## Providers and voice

Choose the provider and type the exact model ID. **Save model** writes only that choice to `%LOCALAPPDATA%\OrbitDesktop\model.json`. Enter a provider key only in the masked API key field, then **Set key** to store or replace a Windows Credential Manager entry. **Delete** removes that provider's saved key. Never paste keys into the composer. Local mode requires no credential. The [provider matrix](docs/PROVIDERS.md) explains the endpoints, protocols, probes and Go restriction.

**Test connection** requests metadata with no generation. **Test text** and **Test vision** are separate, potentially billable single requests. They use synthetic content only, require consent, and never purchase credits. No probe proves desktop performance. Readiness is session-only. No live provider was certified in this integration.

For voice, run your own trusted multilingual whisper.cpp service on 127.0.0.1 port 8080, or explicitly select **OpenAI audio** for a potentially billable transcription using the stored OpenAI key. With no service, type instead. Check the destination in Details before recording. **Allow mic once**, then **Hold to talk** or **Listen / Finish**. Each recording is limited to 20 seconds. Check the audio destination again and allow or discard. Review the transcript, edit and Run. **Read aloud** uses Windows speech on demand. Stop cancels playback or listening. Orbit does not write media or conversation history by default. The OS, target apps, speech server and external providers have their own storage policies.

## Verification

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Ordinary tests skip interactive Windows, transport and billable checks. See the [requirements ledger](docs/REQUIREMENT_STATUS.md) and [Windows dependency inventory](docs/DEPENDENCIES.md). See the [acceptance report](docs/ACCEPTANCE.md) for separate evidence and opt-in commands, the [test plan](docs/TEST_PLAN.md) for broader coverage and [requirements](REQUIREMENTS.md) for the product goals.

## License

[MIT](LICENSE)
