# Orbit Desktop

Windows 11 x64 · Rust · MIT · v3 engineering preview

**ทดลองกับข้อมูลจำลองเท่านั้น** ดู [ผลการทดสอบ](docs/V3_RESULTS.md) และ [สถานะรายข้อ](docs/V3_MATRIX.md) ก่อนใช้งานจริง รุ่นนี้ยังไม่มีการรับรองโมเดลจริงหรือการควบคุมโปรแกรมทั่วไป

## เริ่มใช้งาน

1. เปิด `orbit-desktop.exe` ด้วยบัญชีปกติ ที่ **Model setup** เลือก **Offline demo** กับ `offline-v1` เพื่อทดสอบบนเครื่อง หรือเลือกผู้ให้บริการและกด **Fetch Models** แล้วพิมพ์เพื่อค้นหาหรือใส่รหัสเอง ใส่คีย์เฉพาะช่อง API key คีย์ใหม่จะถูกเก็บใน Windows Credential Manager เมื่อกด **Fetch Models** หรือ **Launch** เลือก **Forget** เพื่อลบ
2. การตรวจโมเดลอาจมีค่าใช้จ่าย กด **Decline** เพื่อไม่ส่งคำขอ หากไม่ต้องการใช้ภาพให้เลือก **Text only** ก่อน Launch เมื่อพร้อมแล้วหน้าตั้งค่าจะหายไป เหลือแถบด้านบน ไมค์ปิดอยู่
3. เปิดหน้าต่างทดสอบที่ไม่เต็มจอในจอเดียว ให้ช่องที่ต้องการมีโฟกัส แล้วกด **Ctrl+Alt+O** หรือคลิกแถบ พิมพ์คำสั่งแล้วกด Enter เช่น «จอมีความละเอียดเท่าไร» หรือ «มี PDF กี่ไฟล์» ในโฟลเดอร์ทดสอบที่แสดงนามสกุลไฟล์
4. ตรวจชื่อโปรแกรมและขอบเขตบนการ์ด อนุญาตเฉพาะข้อมูลที่เปิดเผยได้ เลื่อนอ่านรายละเอียดก่อนอนุญาต ลากปิดพื้นที่ลับในภาพตัวอย่าง **Allow** ส่งครั้งเดียว ส่วน **Allow samples** อาจส่งหลายภาพตามขอบเขตเดิม ตำแหน่งข้อมูลอาจเปลี่ยนได้ หากไม่แน่ใจให้กด **Deny**
5. กดไมค์เพื่อขอใช้ whisper.cpp ที่ 127.0.0.1 พอร์ต 8080 ครั้งละไม่เกิน 20 วินาที กดอีกครั้งเพื่อจบคลิป การถอดเสียงขั้นสุดท้ายจะส่งเข้าระบบสั่งงานอัตโนมัติ หากไม่มีบริการให้พิมพ์แทน การพูดแทรกต้องกดไมค์ก่อน ไม่มีการฟังตลอดเวลา
6. หยุดด้วย **Stop**, Esc ใน Orbit หรือ **Ctrl+Alt+End** จากหน้าต่างอื่น ตรวจผลที่อาจเกิดไปแล้วก่อนลองใหม่ กด **Done** เพื่อยุบ คลิกขวาที่ไอคอนในถาดระบบเพื่อเปลี่ยนการตั้งค่า จบเซสชัน หรือออก

เลือก **Access → Add window** ขณะหน้าต่างเป้าหมายอยู่ด้านหน้า ทำซ้ำสำหรับแต่ละหน้าต่าง ตรวจรายการแล้วเลือก **Ask Every Time** (ค่าเริ่มต้น) หรือ **Give Full Permission** เฉพาะเซสชันนี้ กด **Revoke** หรือ **Stop** เพื่อถอนสิทธิ์

## Using the preview

Launch as a standard user. Choose **Offline demo** to exercise deterministic local operations without inference. Or choose a provider, model and credential, then **Launch**. A supplied key is stored or replaced in Windows Credential Manager on **Fetch Models** or Launch, even if you later decline checks. **Forget** removes the selected vault entry. The optional probes use generated test content. Decline to avoid requests. No credentials, purchases or model downloads are included.

Use **Fetch Models** to list IDs, then type in the dropdown to filter by name or ID. Refresh replaces the current in-memory list. You can still enter an ID directly. Discovery sends a metadata request only. Launch asks before synthetic inference.

To open a disposable Explorer folder, use an absolute path directly inside the local temporary directory, for example `Count PDFs in folder: C:\Users\Example\AppData\Local\Temp\Demo`. Use a folder you created for testing with visible extensions, a single tab and no private files.

**Access** opens the session scope. Focus a disposable window, choose **Access → Add window**, then **Ask Every Time** to keep it selected. Repeat for up to four windows. After checking the list, choose **Give Full Permission** to authorize routine local actions. The bar shows the grant with **Revoke** and **Stop**. Both cancel work and remove full authority. The tray also offers these actions. Sharing, model usage, microphone and new risks have separate decisions. Work with disposable loopback pages only. A local site can still trigger external effects. A changed app, selection or monitor can invalidate an operation.

Focus a disposable app wholly inside one monitor, then click the bar or press **Ctrl+Alt+O**. Press Enter once. Try reading your display resolution, counting PDF names in a files-only Explorer window with extensions visible, asking to see visible controls, pointing to a unique label, or asking to type a quoted sentence in a blank multiline editor. Keep restored documents closed. Use Notepad only on a clean profile with session restore off. A focused multiline edit may require a local read of its full text, selection and first visible line for freshness checks. Editors over the readback limit can be refused. Read the entire scrollable card before deciding. User intervention can interrupt a task. **Done** collapses the result. “Last result” and “check again” can recall a verified outcome or repeat a supported read with fresh permissions.

| Setup choice | Transport and scope |
|---|---|
| Offline demo | Local rules and a deterministic step planner. No free-form language model. |
| OpenAI | Responses API with an explicitly selected supported ID. Luna and Terra remain unverified on live accounts. |
| Anthropic | Messages API. Requires an appropriate key and exact model ID. |
| Ollama | Fixed loopback endpoint on port 11434. Verify service identity and any forwarding yourself. |
| OpenCode Go | Metadata only. Desktop inference remains disabled. |

**Privacy and cost.** The endpoint is fixed by adapter. The last connected model choice, offline and streaming preferences, text-only setting, UTC day and reserved task inference count are stored in `%LOCALAPPDATA%\OrbitDesktop`. No persistent conversation history. Check text and image destinations separately. Drag over sensitive areas before approving a preview. One-shot review is the default. Sampling needs a mask and separate approval, with a maximum of six image steps, 48 MiB raw and 180 seconds. Masks stay at fixed coordinates. Secret detection is incomplete. Stop if sensitive content might appear. Providers, Windows and other applications may retain data. OpenAI requests use foreground Responses with storage disabled, which does not guarantee zero retention.

Configure request limits through the tray while in Setup. Task inference defaults to six calls per job, 36 per session and 108 per UTC day. Synthetic checks through the shared usage tracker also count. Metadata, external audio and other apps are outside this counter. There is no guaranteed currency ceiling. Reported tokens and approximate cost may be missing. A pending call may already be billed. Reopen Settings to change models or recover from failed readiness. Choose Text only if you only need text.

**Speech.** Use **Speech language** in the tray to cycle auto, Thai and English. The microphone requests a bounded, staged clip for an owner-managed multilingual whisper.cpp listener on loopback port 8080. Tap again to finish. Partial text never executes. Final text enters the command pipeline after cleanup. The tray can enable Windows speech output. Clicking the microphone during work requests interruption first. There is no wake word, native duplex or video streaming. Use text if the device or local service is unavailable.

**Recovery.** Stop with the bar, Esc inside Orbit, or Ctrl+Alt+End globally. If the primary key is busy, check Setup for Ctrl+Alt+Pause. A tray right-click opens Settings, Pause, Resume draft, End Session, Diagnostics or Exit. Resume restores text for review. New permissions are required. If cleanup is unconfirmed, work remains locked. Check microphone, target, held inputs and prior effects before restarting. No automatic undo, resend or crash recovery. Never approve sensitive windows, credentials, submissions, privileged operations or transactions. A model interpretation needs independent confirmation.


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
