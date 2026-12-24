# Orbit Desktop | AI desktop assistant for Windows 11

Orbit Desktop is a native Windows app for **desktop automation in English and Thai**. Press **Ctrl+Alt+O** to ask how many PDFs are visible in File Explorer, point to a control or type into a blank editor. Orbit shows the target and asks for permission before acting.

Built in Rust with Win32 and Windows UI Automation. The offline demo runs without an API key. Optional AI adapters include Ollama, OpenAI and Anthropic.

**Windows 11 x64** · [Build and launch](#build-and-launch) · [Try the offline demo](#try-the-offline-demo) · [คู่มือภาษาไทย](#thai) · [MIT license](LICENSE)

> **v3 engineering preview.** Use disposable test data only. [Windows test results](docs/V3_RESULTS.md) cover specific offline tasks and simulated model responses. Live models and general-purpose computer control remain unverified.

| Review the proposed edit | Check the result |
| --- | --- |
| ![Orbit asks to type a specific sentence in one blank editor, with Deny and Allow buttons](docs/evidence/v3/permission.png) | ![Orbit confirms that the editor text matched after four steps and was left unsaved](docs/evidence/v3/result.png) |

## Try the offline demo

1. [Build and launch Orbit](#build-and-launch) as a standard Windows user. In [Model setup](docs/evidence/v3/setup.png), choose **Offline demo**, enter `offline-v1` and click **Launch**. The microphone starts off.
2. Open a small test folder in File Explorer with three PDFs, a text file and a photo. Show file extensions and keep all five names visible. Leave the window focused, unmaximized and entirely on one monitor.
3. Press **Ctrl+Alt+O**, type `Count PDFs` or `มี PDF กี่ไฟล์` and press Enter once. Check the target and read the full permission card. Allow local observation only if the scope matches the test folder.
4. Expect a count of **3**. Orbit counts visible filenames. It does not open the PDFs or search subfolders. Click **Done** to collapse the bar.

Press **Ctrl+Alt+End** to stop a task from another window. Stopping does not undo changes.

### More offline commands

| Task | Example command | What to expect |
| --- | --- | --- |
| Read display settings | `What is my screen resolution?` or `ดูความละเอียดจอหลัก` | On a single monitor, Orbit asks to navigate to Display and reads the selected resolution without changing it. |
| Find a control | `Read visible controls`, then `Point to Notes` | In a test window with one visible control named Notes, Orbit highlights it. |
| Type and verify text | `Write "A third test with 309"` or `ช่วยพิมพ์: ทดสอบใหม่ Thai 53` | Focus a blank multiline test editor. Review the local read and edit requests. Orbit checks the typed text and leaves it unsaved. |

<a name="thai"></a>

## เริ่มใช้งาน

Orbit Desktop เป็นผู้ช่วยบน Windows 11 ที่รับคำสั่งภาษาไทยและอังกฤษ ลองนับไฟล์ PDF ที่มองเห็นใน File Explorer ชี้ตำแหน่งปุ่ม หรือพิมพ์ข้อความลงในหน้าต่างทดสอบได้ โหมด **Offline demo** ใช้กฎที่กำหนดไว้ในโปรแกรมและไม่ต้องใช้ API key

**ทดลองกับข้อมูลจำลองเท่านั้น** ดู [ผลการทดสอบ](docs/V3_RESULTS.md) และ [สถานะรายข้อ](docs/V3_MATRIX.md) ก่อนใช้งานจริง รุ่นนี้ยังไม่มีการรับรองโมเดลจริงหรือการควบคุมโปรแกรมทั่วไป

1. [บิลด์และเปิดโปรแกรม](#build-and-launch) ด้วยบัญชีผู้ใช้ปกติ ที่ **Model setup** เลือก **Offline demo** กับ `offline-v1` เพื่อทดสอบบนเครื่อง หรือเลือกผู้ให้บริการและใส่รหัสโมเดลจริง ใส่คีย์เฉพาะช่อง API key คีย์ใหม่จะถูกเก็บใน Windows Credential Manager เมื่อกด **Launch** เลือก **Forget** เพื่อลบ
2. การตรวจโมเดลอาจมีค่าใช้จ่าย กด **Decline** เพื่อไม่ส่งคำขอ หากไม่ต้องการใช้ภาพให้เลือก **Text only** ก่อน Launch เมื่อพร้อมแล้วหน้าตั้งค่าจะหายไป เหลือแถบด้านบน ไมค์ปิดอยู่
3. เปิดหน้าต่างทดสอบที่ไม่เต็มจอในจอเดียว ให้ช่องที่ต้องการมีโฟกัส แล้วกด **Ctrl+Alt+O** หรือคลิกแถบ พิมพ์คำสั่งแล้วกด Enter เช่น «จอมีความละเอียดเท่าไร» หรือ «มี PDF กี่ไฟล์» ในโฟลเดอร์ทดสอบที่แสดงนามสกุลไฟล์
4. ตรวจชื่อโปรแกรมและขอบเขตบนการ์ด อนุญาตเฉพาะข้อมูลที่เปิดเผยได้ เลื่อนอ่านรายละเอียดก่อนอนุญาต ลากปิดพื้นที่ลับในภาพตัวอย่าง **Allow** ส่งครั้งเดียว ส่วน **Allow samples** อาจส่งหลายภาพตามขอบเขตเดิม ตำแหน่งข้อมูลอาจเปลี่ยนได้ หากไม่แน่ใจให้กด **Deny**
5. กดไมค์เพื่อขอใช้ whisper.cpp ที่ 127.0.0.1 พอร์ต 8080 ครั้งละไม่เกิน 20 วินาที กดอีกครั้งเพื่อจบคลิป การถอดเสียงขั้นสุดท้ายจะส่งเข้าระบบสั่งงานอัตโนมัติ หากไม่มีบริการให้พิมพ์แทน การพูดแทรกต้องกดไมค์ก่อน ไม่มีการฟังตลอดเวลา
6. หยุดด้วย **Stop**, Esc ใน Orbit หรือ **Ctrl+Alt+End** จากหน้าต่างอื่น ตรวจผลที่อาจเกิดไปแล้วก่อนลองใหม่ กด **Done** เพื่อยุบ คลิกขวาที่ไอคอนในถาดระบบเพื่อเปลี่ยนการตั้งค่า จบเซสชัน หรือออก

## Using the preview

### Models and credentials

To try a model, choose a provider, model and credential, then **Launch**. A supplied key is stored or replaced in Windows Credential Manager on Launch, even if you later decline checks. **Forget** removes the selected vault entry. The optional probes use generated test content. Decline to avoid requests. No credentials, purchases or model downloads are included.

| Setup choice | Transport and scope |
|---|---|
| Offline demo | Local rules and a deterministic step planner. No free-form language model. |
| OpenAI | Responses API with an explicitly selected supported ID. Luna and Terra remain unverified on live accounts. |
| Anthropic | Messages API. Requires an appropriate key and exact model ID. |
| Ollama | Fixed loopback endpoint on port 11434. Verify service identity and any forwarding yourself. |
| OpenCode Go | Metadata only. Desktop inference remains disabled. |

### Permissions and privacy

Keep restored documents closed. Use Notepad only on a clean profile with session restore off. A focused multiline edit may require a local read of its full text, selection and first visible line for freshness checks. Editors over the readback limit can be refused. Read the entire scrollable card before deciding. User intervention can interrupt a task. “Last result” and “check again” can recall a verified outcome or repeat a supported read with fresh permissions.

The endpoint is fixed by adapter. The last connected model choice, offline and streaming preferences, text-only setting, UTC day and reserved task inference count are stored in `%LOCALAPPDATA%\OrbitDesktop`. No persistent conversation history. Check text and image destinations separately. Drag over sensitive areas before approving a preview. One-shot review is the default. Sampling needs a mask and separate approval, with a maximum of six image steps, 48 MiB raw and 180 seconds. Masks stay at fixed coordinates. Secret detection is incomplete. Stop if sensitive content might appear. Providers, Windows and other applications may retain data. OpenAI requests use foreground Responses with storage disabled, which does not guarantee zero retention.

### Request limits and cost

Configure request limits through the tray while in Setup. Task inference defaults to six calls per job, 36 per session and 108 per UTC day. Synthetic checks through the shared usage tracker also count. Metadata, external audio and other apps are outside this counter. There is no guaranteed currency ceiling. Reported tokens and approximate cost may be missing. A pending call may already be billed. Reopen Settings to change models or recover from failed readiness. Choose Text only if you only need text.

### Speech input and output

The microphone requests a bounded, staged clip for an owner-managed multilingual whisper.cpp listener on loopback port 8080. Tap again to finish. Partial text never executes. Final text enters the command pipeline after cleanup. The tray can enable Windows speech output. Clicking the microphone during work requests interruption first. There is no wake word, native duplex or video streaming. Use text if the device or local service is unavailable.

### Stop and recover

Stop with the bar, Esc inside Orbit, or Ctrl+Alt+End globally. If the primary key is busy, check Setup for Ctrl+Alt+Pause. A tray right-click opens Settings, Pause, Resume draft, End Session, Diagnostics or Exit. Resume restores text for review. New permissions are required. If cleanup is unconfirmed, work remains locked. Check microphone, target, held inputs and prior effects before restarting. No automatic undo, resend or crash recovery. Never approve sensitive windows, credentials, submissions, privileged operations or transactions. A model interpretation needs independent confirmation.

## Build and launch

Use Windows 11 x64, Git, Rustup with the MSVC host, Visual Studio C++ Build Tools and a Windows SDK. Rustup reads [the toolchain pin](rust-toolchain.toml). To get the source, open standard-user PowerShell and run

```powershell
git clone https://github.com/Virakhit/Orbit-Desktop.git
Set-Location Orbit-Desktop
```

From the repository root, build the executable and run the optional input check.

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
