# ![Orbit Desktop](docs/images/orbit-hud.webp)

<p align="center">
  <strong>Ask Orbit about the active window by voice or text. Approve edits from the command bar.</strong><br>
  <samp>WINDOWS 11 x64 / RUST / V3 PREVIEW / <a href="LICENSE">MIT</a></samp>
</p>

<p align="center">
  <samp>
    <a href="#quick-start">START</a> ·
    <a href="#thai">คู่มือภาษาไทย</a> ·
    <a href="#controls-and-recovery">CONTROLS</a> ·
    <a href="#model-setup">MODELS</a> ·
    <a href="#privacy-and-cost">PRIVACY</a> ·
    <a href="#build-and-launch">BUILD</a>
  </samp>
</p>

> [!IMPORTANT]
> **Use synthetic data only.** Live OpenAI trials verified a limited set of GUI tasks. General desktop control and real voice remain unverified. See the [test results](docs/V3_RESULTS.md) and [coverage matrix](docs/V3_MATRIX.md).
>
> **Stop from any window** &nbsp; <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>End</kbd>

Orbit Desktop is a native Windows app for **desktop automation in English and Thai**. Press **Ctrl+Alt+O** to ask how many PDFs are visible in File Explorer, point to a control or type into a blank editor. Orbit shows the target and asks for permission before acting.

Built in Rust with Win32 and Windows UI Automation. Select OpenAI, Anthropic or an independently running Ollama service. Orbit requires approved checks with the chosen model before opening the command bar.

<a name="quick-start"></a>

## Connect a model

1. [Start Orbit](#build-and-launch) as a standard Windows user. Choose OpenAI in [Model setup](docs/evidence/v3-openai/openai-env.png).
2. Choose **OPENAI_API_KEY** to read the Windows environment variable, or [**Enter / saved key**](docs/evidence/v3-openai/openai-manual.png) to enter a key or reuse one saved in Windows Credential Manager. If a saved key exists, leave the field blank to reuse it.
3. Select **Fetch Models** and type to filter the returned IDs. You can also enter an exact ID. Changing key sources clears the list and any unsaved key.
4. Choose **Launch** and review the cost and test scope. Approve only if you want real model calls. **Decline** leaves you in setup. The microphone starts off.

Press **Ctrl+Alt+End** to stop a task from another window. Stopping does not undo changes.

### Commands to try with disposable windows

| Task | Example command | What to expect |
| --- | --- | --- |
| Read display settings | `What is my screen resolution?` or `ดูความละเอียดจอหลัก` | On a single monitor, Orbit asks to navigate to Display and reads the selected resolution without changing it. |
| Find a control | `Read visible controls`, then `Point to Notes` | In a test window with one visible control named Notes, Orbit highlights it. |
| Type and verify text | `Write "A third test with 309"` or `ช่วยพิมพ์: ทดสอบใหม่ Thai 53` | Focus a blank multiline test editor. Review the local read and edit requests. Orbit checks the typed text and leaves it unsaved. |
| Recall a result | `Last result` | Recall a verified outcome in this session. |
| Repeat a read | `Check again` | Repeat a supported read with fresh permission. |

<a name="thai"></a>

## เริ่มใช้งาน

Orbit Desktop เป็นผู้ช่วยบน Windows 11 ที่รับคำสั่งภาษาไทยและอังกฤษ ลองนับไฟล์ PDF ที่มองเห็นใน File Explorer ชี้ตำแหน่งปุ่ม หรือพิมพ์ข้อความลงในหน้าต่างทดสอบได้

**ทดลองกับข้อมูลจำลองเท่านั้น** ดู [ผลการทดสอบ](docs/V3_RESULTS.md) และ [สถานะรายข้อ](docs/V3_MATRIX.md) ก่อนใช้งานจริง ทดสอบโมเดลจริงกับหน้าต่างที่สร้างเพื่อทดสอบแล้ว การใช้งานทั่วไปยังอยู่ระหว่างพัฒนา

1. เปิด Orbit แล้วเลือก **OpenAI** ที่หน้า **Model setup** เลือก **OPENAI_API_KEY** เพื่อใช้คีย์จาก Windows หรือ **Enter / saved key** เพื่อกรอกเอง ถ้ามีคีย์ที่บันทึกไว้แล้ว ให้เว้นช่องว่างเพื่อใช้คีย์นั้น กด **Fetch Models** เพื่อค้นหาโมเดล แล้วกด **Launch** หากกรอกคีย์ใหม่ ระบบจะบันทึกใน Windows Credential Manager เมื่อกด Fetch Models หรือ Launch ปุ่ม **Forget** ลบเฉพาะคีย์ที่บันทึกไว้ในโปรแกรม
2. การตรวจโมเดลอาจมีค่าใช้จ่าย กด **Decline** เพื่อไม่ส่งคำขอ หากไม่ต้องการใช้ภาพให้เลือก **Text only** ก่อน Launch เมื่อพร้อมแล้วหน้าตั้งค่าจะหายไป เหลือแถบด้านบน ไมค์ปิดอยู่
3. เปิดหน้าต่างทดสอบที่ไม่เต็มจอในจอเดียว ให้ช่องที่ต้องการมีโฟกัส แล้วกด **Ctrl+Alt+O** หรือคลิกแถบ พิมพ์คำสั่งแล้วกด Enter เช่น «จอมีความละเอียดเท่าไร» หรือ «มี PDF กี่ไฟล์» ในโฟลเดอร์ทดสอบที่แสดงนามสกุลไฟล์
4. ตรวจชื่อโปรแกรมและขอบเขตบนการ์ด อนุญาตเฉพาะข้อมูลที่เปิดเผยได้ เลื่อนอ่านรายละเอียดก่อนอนุญาต ลากปิดพื้นที่ลับในภาพตัวอย่าง **This window** ส่งหลายภาพเฉพาะหน้าต่างนี้ ส่วน **Share across apps** อาจส่งภาพหน้าต่างใหม่ที่เข้าถึงระหว่างงานโดยไม่มีหน้ากากเดิม ตำแหน่งข้อมูลอาจเปลี่ยนได้ หากไม่แน่ใจให้กด **Deny**
5. กดไมค์ครั้งเดียวแล้วอนุญาตเพื่อสนทนาผ่าน whisper.cpp ที่ 127.0.0.1 พอร์ต 8080 ใช้หูฟังและตรวจบริการก่อนเปิด ระบบแบ่งช่วงเสียงและส่งคำพูดที่จบชัดเจนเป็นคำสั่ง ปิดด้วยไมค์หรือ Stop หรือเมื่อเงียบสองนาที ยังไม่ได้ทดสอบเสียงจริง
6. หยุดด้วย **Stop**, Esc ใน Orbit หรือ **Ctrl+Alt+End** จากหน้าต่างอื่น ตรวจผลที่อาจเกิดไปแล้วก่อนลองใหม่ กด **Done** เพื่อยุบ คลิกขวาที่ไอคอนในถาดระบบเพื่อเปลี่ยนการตั้งค่า จบเซสชัน หรือออก
7. คลิกไอคอน Orbit บน Taskbar เพื่อเรียกแถบกลับมา คลิกซ้ำเมื่อแถบมีโฟกัสและไม่มีงานค้างเพื่อย่อ หากต้องการปิดโปรแกรม ให้วางเมาส์ค้างบนแถบแล้วคลิก **×** ที่มุมขวาบน
8. ลากช่องพิมพ์ที่ว่างหรือขอบแถบไปทางซ้ายหรือขวา แถบจะอยู่ด้านบนและจำตำแหน่งจนกว่าจะปิดโปรแกรม ถ้ามีข้อความในช่องพิมพ์ ให้ลากที่ขอบแถบเพื่อย้าย หรือลากบนข้อความเพื่อเลือกข้อความ

**Access** เริ่มที่ **Ask Every Time** เลือก **Selected Windows** เพื่อจำกัดหน้าต่าง หรือ **Give Full Permission** เพื่อให้ทำงานทั่วไปข้ามแอปในเซสชันนี้ รวมหน้าต่างที่เพิ่งเปิด การส่งภาพและค่าใช้จ่ายขอสิทธิ์แยก ใช้ **Revoke** หรือ **Stop** เพื่อถอนสิทธิ์

## Using the preview

Launch as a standard user. Choose a provider, model and credential, then **Launch**. A supplied key is stored or replaced in Windows Credential Manager on **Fetch Models** or Launch, even if you later decline checks. **Forget** removes the selected vault entry. Readiness probes send generated test content to the provider. Decline to avoid these requests. No credentials, purchases or model downloads are included.

Use **Fetch Models** to list IDs, then type in the dropdown to filter by name or ID. Refresh replaces the current in-memory list. You can still enter an ID directly. Discovery sends a metadata request only. Launch asks before synthetic inference.

Open a clean, single-tab Explorer window yourself for folder tests. Keep file extensions visible. Review the image and mask personal locations. Check for partial changes before retrying.

**Access** defaults to **Ask Every Time**. Use **Add window** for a specific list and **Selected Windows** to restrict access. **Give Full Permission** authorizes routine local work across ordinary windows on the active desktop, including new ones for this session. It needs no enrollment. **Revoke** and **Stop** cancel work and clear full authority. Use an isolated desktop. Approve sharing, paid calls, microphone and disposable site access separately. Browser interaction is restricted to disposable loopback pages. Even a local site can have external effects.

## How approval works

For a text edit, Orbit shows the proposed text and target window before typing. In an [earlier scripted test run](docs/V3_RESULTS.md), Orbit checked the editor contents afterward and left the document unsaved.

| Review the request | Check the result |
| :---: | :---: |
| [![Permission card with the proposed text, target editor and Allow or Deny buttons](docs/evidence/v3/permission.png)](docs/evidence/v3/permission.png) | [![Result card confirming the editor text matched exactly and remained unsaved](docs/evidence/v3/result.png)](docs/evidence/v3/result.png) |

Keep restored documents closed. Use a blank multiline editor for test edits. If you use Notepad, use a clean profile with session restore off. Orbit may read the full text, selection and first visible line locally to check for changes. It can refuse a document that exceeds its readback limit.

You can also ask Orbit to point to a unique label or type a quoted sentence in a blank editor. Independently verify any model interpretation. Never approve access to sensitive windows or credentials, form submissions, privileged operations or transactions.

## Controls and recovery

**Speech.** Choose auto, Thai or English in the tray. See [voice input](#voice-input) for local setup and interruption limits.

| Action | Control |
| --- | --- |
| Open the bar | Click the bar or press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>O</kbd>. |
| Move the bar | Drag the empty input or the edge of the bar left or right. It stays at the top and remembers its position until you quit. Dragging over a draft selects text. |
| Stop a task | Click **Stop** or press <kbd>Esc</kbd> inside Orbit. The bar stays open. |
| Stop from another window | Press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>End</kbd>. If that shortcut is busy, check Setup for <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Pause</kbd>. |
| Exit Orbit | Hover over the bar briefly and click **×** at the upper right, or choose **Exit** in the tray. If work or a draft is pending, choose **Cancel** to stay in Orbit. |

Click the Orbit taskbar icon to recall the bar. Click again while the bar is focused and idle to minimize it. The slide and fade effects respect the Windows animation setting.

Right-click the tray icon for **Settings**, **Pause**, **Resume draft**, **End Session** or **Exit**. Resuming restores text for review and requires new permissions.

**After an interruption**, check the microphone, target window, held keys or buttons and any changes already made. Your input can interrupt a task. Orbit keeps work locked if it cannot confirm cleanup. It does not automatically undo changes, resend commands or recover after a crash.

## Model setup

**OpenAI key source** is remembered after a successful Launch. For a new setup, Orbit picks the environment option if the variable exists. Windows user settings take priority over the launching process. To set the variable, open **Edit environment variables for your account** in Windows, add `OPENAI_API_KEY` under **User variables** and reopen Orbit. Other programs under your account may read that variable. Orbit never writes it into Credential Manager or the settings file.

**Enter / saved key** uses the separate Windows vault entry. **Forget** removes only that entry. Orbit never retries with the other credential source. After a credential change, fetch again and repeat checks. **Text only** skips the image and action checks and limits desktop tasks.

| Setup choice | How it works |
| --- | --- |
| OpenAI | Fetch Models queries the live [Models API](https://developers.openai.com/api/reference/resources/models/methods/list). See [live Responses API results](docs/V3_RESULTS.md) for gpt-6.1-terra. |
| Anthropic | Uses the Messages API with an API key and exact model ID. |
| Ollama | Connects to the fixed loopback endpoint on port `11434`. Verify the local service and any forwarding. |
| OpenCode Go | Metadata only. Desktop inference is disabled. |

## Privacy and cost

- **Screen sharing.** Check the text and image destinations separately. Drag over sensitive areas to mask them. Use a single image, **This window** for repeated samples, or **Share across apps** during Full Permission for additional foreground windows reached by verified actions. The latter can include newly opened windows and app names. Masks remain fixed and apply only to the current window. The task allows up to 15 image steps, 48 MiB raw and 180 seconds. Stop before private information appears.
- **Local storage.** Orbit saves the last connected model, key source, processing and reasoning choices, streaming and text-only preferences in `%LOCALAPPDATA%\OrbitDesktop`. Orbit keeps no persistent conversation history. Older installations may have a `daily.json` counter. This version leaves it untouched and ignores it.
- **Provider retention.** Each adapter uses a fixed endpoint. Providers, Windows and other apps may retain data. Orbit sends foreground OpenAI Responses requests with storage disabled. This does not guarantee zero retention.
- **API usage.** Orbit reports calls, token totals and estimated costs without imposing cumulative request, token or spending quotas. The selected provider enforces its own limits. Screen-sharing consent, task duration, action steps, payload sizes and per-response output bounds remain in effect.
- **Billing.** Standard is the default. Terra Fast Mode increases the cost of both readiness checks and tasks. Charges can exceed USD 2 per task. Missing usage data can leave the estimate unknown. Stopping an in-flight request may still incur charges.

### Voice input

With headphones and a trusted multilingual whisper.cpp listener on `127.0.0.1:8080`, enable the microphone and approve the session once. Local voice activity detection splits turns. Only clear final transcripts go to the coordinator. Speech onset can interrupt work or Windows speech. Check any ambiguous draft. Turn the microphone off or press Stop. Silence ends listening after two minutes. Audio may be retained by the local service.

This is staged recognition with sampled images. Real speech, echo handling and physical takeover still need attended validation. Use typed input if unavailable.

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
