# ![Orbit Desktop](docs/images/orbit-hud.webp)

<p align="center">
  <strong>Ask Orbit about the active window by voice or text. Approve edits from the command bar.</strong><br>
  <samp>WINDOWS 11 x64 / RUST / V3 PREVIEW / <a href="LICENSE">MIT</a></samp>
</p>

<p align="center">
  <samp>
    <a href="#try-the-offline-demo">START</a> ·
    <a href="#thai">คู่มือภาษาไทย</a> ·
    <a href="#controls-and-recovery">CONTROLS</a> ·
    <a href="#model-setup">MODELS</a> ·
    <a href="#privacy-and-cost">PRIVACY</a> ·
    <a href="#build-and-launch">BUILD</a>
  </samp>
</p>

> [!IMPORTANT]
> **Use synthetic data only.** Live models and general desktop control remain unverified in this engineering preview. See the [test results](docs/V3_RESULTS.md) and [coverage matrix](docs/V3_MATRIX.md).
>
> **Stop from any window** &nbsp; <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>End</kbd>

Orbit Desktop is a native Windows app for **desktop automation in English and Thai**. Press **Ctrl+Alt+O** to ask how many PDFs are visible in File Explorer, point to a control or type into a blank editor. Orbit shows the target and asks for permission before acting.

Built in Rust with Win32 and Windows UI Automation. The offline demo runs without an API key. Optional AI adapters include Ollama, OpenAI and Anthropic.

<a name="quick-start"></a>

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
| Recall a result | `Last result` | Recall a verified outcome in this session. |
| Repeat a read | `Check again` | Repeat a supported read with fresh permission. |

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
7. คลิกไอคอน Orbit บน Taskbar เพื่อเรียกแถบกลับมา คลิกซ้ำเมื่อแถบมีโฟกัสและไม่มีงานค้างเพื่อย่อ หากต้องการปิดโปรแกรม ให้วางเมาส์ค้างบนแถบแล้วคลิก **×** ที่มุมขวาบน

เลือก **Access → Add window** ขณะหน้าต่างเป้าหมายอยู่ด้านหน้า ทำซ้ำสำหรับแต่ละหน้าต่าง ตรวจรายการแล้วเลือก **Ask Every Time** (ค่าเริ่มต้น) หรือ **Give Full Permission** เฉพาะเซสชันนี้ กด **Revoke** หรือ **Stop** เพื่อถอนสิทธิ์

## Using the preview

Launch as a standard user. Choose **Offline demo** to exercise deterministic local operations without inference. Or choose a provider, model and credential, then **Launch**. A supplied key is stored or replaced in Windows Credential Manager on **Fetch Models** or Launch, even if you later decline checks. **Forget** removes the selected vault entry. The optional probes use generated test content. Decline to avoid requests. No credentials, purchases or model downloads are included.

Use **Fetch Models** to list IDs, then type in the dropdown to filter by name or ID. Refresh replaces the current in-memory list. You can still enter an ID directly. Discovery sends a metadata request only. Launch asks before synthetic inference.

To open a disposable Explorer folder, use an absolute path directly inside the local temporary directory, for example `Count PDFs in folder: C:\Users\Example\AppData\Local\Temp\Demo`. Use a folder you created for testing with visible extensions, a single tab and no private files.

**Access** opens the session scope. Focus a disposable window, choose **Access → Add window**, then **Ask Every Time** to keep it selected. Repeat for up to four windows. After checking the list, choose **Give Full Permission** to authorize routine local actions. The bar shows the grant with **Revoke** and **Stop**. Both cancel work and remove full authority. The tray also offers these actions. Sharing, model usage, microphone and new risks have separate decisions. Work with disposable loopback pages only. A local site can still trigger external effects. A changed app, selection or monitor can invalidate an operation.

## How approval works

For a text edit, Orbit shows the proposed text and target window before typing. In this [test run](docs/V3_RESULTS.md), Orbit checked the editor contents afterward and left the document unsaved.

| Review the request | Check the result |
| :---: | :---: |
| [![Permission card with the proposed text, target editor and Allow or Deny buttons](docs/evidence/v3/permission.png)](docs/evidence/v3/permission.png) | [![Result card confirming the editor text matched exactly and remained unsaved](docs/evidence/v3/result.png)](docs/evidence/v3/result.png) |

Keep restored documents closed. Use a blank multiline editor for test edits. If you use Notepad, use a clean profile with session restore off. Orbit may read the full text, selection and first visible line locally to check for changes. It can refuse a document that exceeds its readback limit.

You can also ask Orbit to point to a unique label or type a quoted sentence in a blank editor. Independently verify any model interpretation. Never approve access to sensitive windows or credentials, form submissions, privileged operations or transactions.

## Controls and recovery

**Speech.** Use **Speech language** in the tray to cycle auto, Thai and English. The microphone requests a bounded, staged clip for an owner-managed multilingual whisper.cpp listener on loopback port 8080. Tap again to finish. Partial text never executes. Final text enters the command pipeline after cleanup. The tray can enable Windows speech output. Clicking the microphone during work requests interruption first. There is no wake word, native duplex or video streaming. Use text if the device or local service is unavailable.

| Action | Control |
| --- | --- |
| Open the bar | Click the bar or press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>O</kbd>. |
| Stop a task | Click **Stop** or press <kbd>Esc</kbd> inside Orbit. The bar stays open. |
| Stop from another window | Press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>End</kbd>. If that shortcut is busy, check Setup for <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Pause</kbd>. |
| Exit Orbit | Hover over the bar briefly and click **×** at the upper right, or choose **Exit** in the tray. If work or a draft is pending, choose **Cancel** to stay in Orbit. |

Click the Orbit taskbar icon to recall the bar. Click again while the bar is focused and idle to minimize it. The slide and fade effects respect the Windows animation setting.

Right-click the tray icon for **Settings**, **Pause**, **Resume draft**, **End Session**, **Diagnostics** or **Exit**. Resuming restores text for review and requires new permissions.

**After an interruption**, check the microphone, target window, held keys or buttons and any changes already made. Your input can interrupt a task. Orbit keeps work locked if it cannot confirm cleanup. It does not automatically undo changes, resend commands or recover after a crash.

## Model setup

Start with the [offline setup](docs/evidence/v3/setup.png) or select a provider and enter its exact model ID. For a hosted provider, enter your key only in **API key**. Choose **Text only** before launch to skip images.

**Launch** saves or replaces a supplied key in Windows Credential Manager. **Forget** removes the selected entry. Optional model checks use generated test content and may incur charges. **Decline** skips the requests but leaves the saved key in place. Reopen **Settings** to change models or retry setup. No credentials, purchases or model downloads are included.

| Setup choice | How it works |
| --- | --- |
| Offline demo | Local rules and a deterministic planner handle supported commands without a language model. |
| OpenAI | Uses the Responses API with a supported model ID. Luna and Terra remain unverified on live accounts. |
| Anthropic | Uses the Messages API with an API key and exact model ID. |
| Ollama | Connects to the fixed loopback endpoint on port `11434`. Verify the local service and any forwarding. |
| OpenCode Go | Metadata only. Desktop inference is disabled. |

## Privacy and cost

- **Screen sharing.** Check the text and image destinations separately. Drag over sensitive areas to mask them. **Allow** approves a single image by default. **Allow samples** requires a mask and separate approval for up to six image steps, 48 MiB of raw data and 180 seconds. Masks stay fixed when content moves. Secret detection can miss information. Stop if sensitive content might appear.
- **Local storage.** Orbit saves the last connected model, your offline, streaming and text-only preferences, the UTC day and the reserved request count in `%LOCALAPPDATA%\OrbitDesktop`. Orbit keeps no persistent conversation history.
- **Provider retention.** Each adapter uses a fixed endpoint. Providers, Windows and other apps may retain data. Orbit sends foreground OpenAI Responses requests with storage disabled. This does not guarantee zero retention.
- **Request limits.** Open the tray menu during setup to adjust the defaults of 6 calls per job, 36 per session and 108 per UTC day. Synthetic checks using the shared tracker count toward these limits. Metadata, external audio and other apps fall outside them.
- **Billing.** Request limits do not cap spending. Token counts and cost estimates may be unavailable. A pending call may already have incurred charges when you stop it.

### Voice input

Click the microphone to request permission to record one clip of up to 20 seconds. Run your own multilingual whisper.cpp listener at `127.0.0.1:8080` or use typed commands. Tap the microphone again to finish early. Orbit automatically submits the final transcript as a command after cleanup. Partial transcripts never run.

During a task, clicking the microphone requests an interruption first. The tray menu can enable Windows speech output. Orbit has no wake word, continuous listening, full-duplex audio or video streaming.

## Build and launch

Use Windows 11 x64, Git, Rustup with the MSVC host, Visual Studio C++ Build Tools and the Windows SDK with `rc.exe` for the app icon. Rustup reads [the toolchain pin](rust-toolchain.toml). To get the source, open standard-user PowerShell and run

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
