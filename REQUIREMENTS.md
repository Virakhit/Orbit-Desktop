# Orbit Desktop — Software Requirements Specification (SRS) v3

**ปรับปรุง:** 24 ธันวาคม 2569 | **เป้าหมาย:** Skydive-style Computer Use Agent | **Platform:** Windows 11 x64 | **ภาษา:** Rust | **License:** MIT
**สถานะ:** Owner-confirmed GUI-first direction · 150 retained IDs + 6 new P0 IDs — ไม่ใช่ผลทดสอบหรือ release

## 0. สถานะเอกสารและหลักการ

- ความต้องการที่เจ้าของระบุ: เมื่อเปิด Orbit ให้เจอหน้า Setup Model เท่านั้น เมื่อพร้อมให้กด Launch จากนั้นเห็นแถบสั่งงานลอยกึ่งกลางด้านบน มีช่องพิมพ์และไมโครโฟนแบบภาพอ้างอิง; ไม่ใช่หน้าต่างใหญ่รวมปุ่มทดสอบและ Settings; เป้าหมายคือ Skydive ไม่ใช่ Dot แบบ personal AI assistant.
- ภาพอ้างอิงจากเจ้าของ 22:30 น. แสดงแถบสั่งคอมขนาดเล็กบนจอ และภาพ 22:31 น. แสดง Orbit ปัจจุบันที่มี Command, mode selector, Run, Start Live, Test, Voice, Queue และผลลัพธ์อยู่ในหน้าต่างใหญ่: ภาพแรกเป็น UX direction, ภาพที่สองเป็น anti-pattern. ไม่คัดลอกชื่อ แบรนด์ assets หรืออ้างว่าใช้ internal Skydive API.
- V3 สืบทอด 122 IDs จาก [v2](https://github.com/Virakhit/Orbit-Desktop/blob/a3e2201521d4ae8c7c6306e5f600ad5cc9e3e753/REQUIREMENTS.md) โดยรักษา IDs, evidence, safety และแก้ wording/priority ที่ขัดกับ UX ใหม่; เพิ่ม 18 IDs ใน LAU/BAR/AGT. ไม่มีการลดเกณฑ์เดิมเพื่อทำให้ดูว่าผ่าน.
- Baseline ที่ตรวจ 23 ธ.ค. 22:27 น.: [acfaceb7](https://github.com/Virakhit/Orbit-Desktop/commit/acfaceb72193eba84f9475363c03129d17c828c7), โค้ดทดสอบ 485bf5c; 455 offline tests + 1 doctest ตามรายงาน, 101 Partial/13 Blocked/3 Mock Only/3 Not implemented/2 Deferred ใน v2. Windows fixture บางส่วนผ่าน แต่ยังไม่ผ่าน Luna/Terra, native Notepad, continuous screen, active voice correction หรือ release. [ผล integration](https://github.com/Virakhit/Orbit-Desktop/blob/acfaceb72193eba84f9475363c03129d17c828c7/docs/handoffs/v2-core-result.md). ไม่ใช่การรันซ้ำโดยผู้เขียน v3. ห้ามยกสถานะ v2 เป็น VERIFIED ใน v3 โดยอัตโนมัติ.
- P0 = จำเป็นต่อ core experience และความปลอดภัยของรุ่นทดลอง; P1 = จำเป็นต่อประสบการณ์ Skydive-like ที่ขยายขึ้น; P2/future = นอก scope รุ่นนี้. ข้อเสนอค่าเวลา/ขนาด/behavior ที่ไม่ได้ระบุโดยเจ้าของเป็น design targets ให้ review; ไม่อ้างว่าเป็นตัวเลขจริงของ Skydive.
- เก็บผลแยก IMPLEMENTED+VERIFIED / PARTIAL / MOCK ONLY / BLOCKED / NOT IMPLEMENTED / DEFERRED พร้อม revision, test case, observed output และข้อจำกัด; ไม่ใช้จำนวน test หรือจำนวน ID แทน usability.
- ทำบนฐาน Rust เดิม: เปลี่ยน frontend และ orchestration โดย reuse runtime, safety, provider, screen, input, audio, overlay ที่มี; ไม่ rewrite ทั้งแอปหรือปิด guard เพื่อทำ UX demo.

## 1. Product vision — Skydive-style desktop agent

Orbit เป็น agent ที่ผู้ใช้เปิดเองเพื่อใช้คอมพิวเตอร์ขณะเดียวกับตนเอง. มีความเข้าใจจาก screen, text, voice และ context เฉพาะ session/job; สามารถคิด วางแผน ชี้ตำแหน่ง หรือดำเนิน action ของ UI ตามเจตนาของผู้ใช้และสิทธิ์ที่ได้รับ. ไม่ใช่ chatbot แยกหน้าต่าง/โปรแกรม RPA แบบเลือกคำสั่งตายตัว และไม่ใช่ Dot หรือผู้ช่วยส่วนตัวที่ติดตามชีวิตผู้ใช้เอง.

### 1.1 UX journey ที่บังคับ

1. เปิด Orbit → เห็นหน้าตั้งค่าเฉพาะ Provider, Model, API Key/Endpoint และปุ่ม Launch. แสดง status การตรวจความพร้อมแบบสั้น; Voice/advanced options อยู่ใน Settings ที่ขยายได้ ไม่บังคับให้ตั้งถ้าไม่ใช้. ใช้ค่า config ที่บันทึกอย่างปลอดภัยและไม่โชว์ key.
2. กด Launch → ตรวจ connection/capability ที่จำเป็น (แสดงและให้ consent เมื่อเป็น billable synthetic request); เมื่อพร้อมปิด/ซ่อน Launcher แล้วเปิด **Command Bar** โดยอัตโนมัติ. ไม่มีหน้าต่างใหญ่หรือ mode dropdown ค้างอยู่. Launch ไม่เริ่มฟังเสียงหรือแชร์หน้าจอเอง.
3. Idle Command Bar เป็น pill กึ่งกลางด้านบนของ active display: [ Control computer…                              🎙 ]. พิมพ์แล้ว Enter หรือกดไมค์และพูด; ไม่ต้องเปิด Live mode, เลือก Inspect/Guide/Navigate/Local หรือกด Run ซ้ำ. Escape/Stop และ tray พร้อมใช้งาน.
4. Agent ประมวลคำสั่ง จับ intent, เป้าหมาย, scope และ consent ตามประเภทงาน. ถ้า request ชัดและ scope อนุญาตแล้วดำเนิน multi-step loop โดยไม่ขอให้ผู้ใช้เลือกเครื่องมือหรือ run ทีละขั้น. ถ้าต้องอ่านภาพ/เสียงหรือทำผลกระทบใหม่ ขยาย consent card พร้อม preview, purpose, destination; deny ไม่เกิด action.
5. ขณะ active แสดง status/cursor/annotation และปุ่มหยุดใน bar หรือ compact expanded card; ไม่แย่ง focus ของ app, ไม่บังงาน. ผู้ใช้สั่งแก้ด้วยข้อความ/เสียงได้ระหว่างคิด/รอ/ทำงาน; คำแก้ยกเลิกเจตนาเดิมอย่างปลอดภัยและเริ่มจากสถานะจริง.
6. เสร็จ → แสดงผลที่ตรวจได้หรือข้อจำกัดแบบสั้น (และ TTS เมื่อเปิด), ยุบกลับ bar. งานต่อเนื่องใน session อ้างอิงสิ่งที่เพิ่งทำได้; ไม่มี long-term memory. Stop ปิด admission/ยกเลิกงานและ release อุปกรณ์; app ยังอยู่. Exit tray หยุดทั้งหมดและออก. Settings เรียกจาก tray เพื่อแก้ provider ฯลฯ หลังหยุด session.

### 1.2 Internal intent, ไม่ใช่ mode ให้ผู้ใช้เลือก

| Internal intent | ตัวอย่างคำสั่ง | พฤติกรรม |
|---|---|---|
| Answer | "E1 คืออะไร" | ตอบจากข้อความ ไม่ capture/input |
| Inspect | "ตัวเลขตรงนี้คืออะไร" | อ่าน screen ที่อนุญาต ไม่ click/type |
| Guide | "ชี้ให้ดูว่าต้องกดตรงไหน" | annotation/cursor ที่ไม่ส่ง input |
| Act | "เปิด Settings แล้วบอกความละเอียดจอ" | เปิด/นำทาง/อ่าน/ตรวจผลตาม scope |
| Correct / Stop | "ไม่เอา เปลี่ยนไปดูอีกอัน" / "หยุด" | ยกเลิก pending step, ปรับ intent และ rebind หากจำเป็น |

Intent router เป็นส่วนของ central runtime; model output เป็นข้อเสนอ ไม่ใช่สิทธิ์. ถ้ากำกวมถามสั้น ๆ; เริ่มจาก read-only เมื่อยังไม่ชัด. การเปลี่ยนจาก Guide → Act หรือขยาย target ยังต้องได้สิทธิ์ตาม policy. ไม่สร้างคำตอบ hardcode หรือบังคับ format คำสั่ง; fixtures ใช้ ground truth สำหรับ verification เท่านั้น.

### 1.3 Scope และ non-goals

- ภายใน session ที่ผู้ใช้เปิดเท่านั้น: Thai/English text/voice, scoped adaptive screen observation, safe UIA/native input + visual plan, real verification, WIP context, interrupt/takeover และ overlays. ใช้ existing provider integrations เมื่อยืนยัน capability จริง.
- ไม่ทำ personal Dot: ไม่มี proactive notifications, scheduled workflows, long-term personal memory, email/calendar connectors, personal chat channels, cloud supervisor หรือมอนิเตอร์คอมขณะไม่ได้รับคำสั่ง. งานประสานแอป เช่น Codex เป็น explicit interactive desktop workflow ภายใน session ไม่ใช่การสั่งงานเบื้องหลังข้ามวัน.
- ไม่ทำ native full-duplex/continuous video แบบอ้างความสามารถโดยไม่มีหลักฐาน; sampled image + staged/streaming speech pipeline เป็นทางเลือกที่แจ้งจริง. ไม่แบบจำลอง UI ที่ทำงานเพียง canned tasks, ไม่บังคับ user ใช้ CLI.
- รักษา non-goals ด้าน security เดิม: ไม่บังคับ provider/subscription, ไม่ใช้ undocumented ChatGPT internals, ไม่ควบคุม UAC/secure desktop, ไม่ใช้ shell/script แทน UI, ไม่ส่ง secrets/ซื้อขายหรือกดยืนยันธุรกรรม, ไม่ auto-install/update/distribute. ไม่ใช้ชื่อ/องค์ประกอบที่ละเมิดแบรนด์. แหล่งอ้างอิงผลิตภัณฑ์: [Skydive](https://openai.com/index/meet-skydive/) และ [คู่มือ](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows) ตาม v2; ภาพอ้างอิงเจ้าของเป็น UX authority ของ Orbit.

## 2. Functional requirements — เกณฑ์ละเอียดรายความสามารถ

แต่ละรายการประกอบด้วย ID, Priority, พฤติกรรมที่ต้องการ และ acceptance ที่สังเกตได้ การทดสอบที่เกี่ยวข้องต้องใช้ fixture และสิทธิ์จริงตาม Section 5; v3 ยังคง 122 IDs เดิม (รวม PER-012 ที่ย้ายไป P2) และเพิ่ม 18 IDs ใน 2.15–2.17

### 2.1 Session, lifecycle และ launch

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| SES-001 | P0 | เปิด executable แสดง Launcher เท่านั้น; หลัง Launch แสดง bar; tray/hotkey เรียก bar ใน active session; mic/capture/inference ปิดเมื่อ idle | fresh install เห็น setup ไม่เห็น command console; Launch พร้อมแล้วเห็น bar โดยไม่เริ่ม mic/screen sharing; hotkey recall ไม่เริ่ม job เอง |
| SES-002 | P0 | แยก app lifetime, session lifetime และ job lifetime; Stop งานไม่เท่ากับ Quit | จบงานแล้วเริ่มงานใหม่ได้ใน session เดิม; Quit ปิด worker และอุปกรณ์โดยยืนยัน cleanup |
| SES-003 | P0 | แสดง state ของทั้ง session และ job: Idle, Listening, Transcribing, Understanding, Observing, Planning, Running, Waiting, Needs approval, User takeover, Stopping, Stopped, Failed, Completed | ทุก transition แสดงเหตุผลและสถานะจริง; ไม่แสดง Completed หรือ Stopped ก่อน verification/cleanup |
| SES-004 | P0 | Launch เปิด interactive session เดียว; text/voice สลับกันโดยไม่ต้อง Start Live อีก; End Session กลับ idle หรือ Setup ตามผู้ใช้ | พิมพ์คำสั่ง พูดแก้ และพิมพ์ follow-up ใน session เดิม ไม่มี action เก่าหรือ duplicate; End ล้าง grants |
| SES-005 | P0 | bar เป็น default UI หลัง Launch; expanded card ยุบได้โดยไม่สูญเสียงาน และ Stop อยู่ใน reach เสมอ | ยุบขณะคิด/รอ แล้วเปิดเห็นสถานะเดิม; Stop จาก bar/shortcut/tray ทำงานแม้ app เป้าหมาย foreground |
| SES-006 | P0 | ก่อนปิด app เมื่อมีงาน active/queued/draft แจ้งว่าผลเดิมอาจคงอยู่ และไม่ auto-resume หลัง crash/restart | cancel quit ได้; restart เริ่ม idle และ no stale authorization/input |
| SES-007 | P1 | ตั้งค่าคำสั่งลัดและรูปแบบ default ต่อ session ได้ แต่ห้ามเปิดไมค์/แชร์จอ/ควบคุมโปรแกรมเองเพียงเพราะเปิด app | รีสตาร์ตคืนเฉพาะค่าตั้งไม่อ่อนไหว; ไม่มีงานเดิมเริ่มเอง |

### 2.2 Launcher, Command Bar, cursor และ accessibility

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| UX-001 | P0 | Setup Launcher แยกจาก user-facing Command Bar; ซ่อน mode/target dropdown, Run, test controls, queue editor, raw debug output ไว้ใน advanced developer console | fresh launch มีเฉพาะ model setup+Launch; หลัง Launch ส่งคำสั่งจาก bar แล้ว workflow เริ่มโดยไม่กลับ console; ผล/approval ขยายเมื่อจำเป็น |
| UX-002 | P0 | floating command bar เป็น primary interaction, top-center default, pill ขนาดเล็ก, text composer/mic/status; ไม่ใช่หน้าต่างเดิมแบบย่อ | เปิด target app แล้วใช้ bar ได้โดยไม่เห็น main console; idle ไม่บัง content เกินจำเป็น; focus จัดการตาม BAR |
| UX-003 | P0 | render incremental text/status เมื่อ provider รองรับ streaming หรือ adaptive immediate progress; structured proposal ต้องสมบูรณ์และผ่าน policy ก่อน dispatch | เห็น feedback ก่อนผลสุดท้าย; fragmented/malformed tool call ไม่ก่อ input; unsupported stream แสดงข้อจำกัด |
| UX-004 | P0 | cursor/marker ของ Orbit ระหว่าง Guide/Act ต่างจาก human cursor พร้อม status ย่อ; advanced appearance settings ไม่อยู่บน idle bar | ผู้ใช้ตาม action ได้จริง; overlay ไม่แย่ง focus หรือเป็น input target; ปิด cue ไม่ปิด safety |
| UX-005 | P1 | แยก Action speed (Deliberate/Balanced/Fast หรือค่าที่เทียบได้) จาก Model speed/reasoning | เปลี่ยนความเร็วเมาส์/พิมพ์แล้ว model/provider ไม่เปลี่ยน; เร่ง action ไม่ข้ามการตรวจ |
| UX-006 | P1 | ปรับสีข้อความ/พื้น panel, ขนาดตัวอักษร, ตำแหน่งผลลัพธ์ และล้าง annotations ได้จาก UI หรือคำสั่งที่ชัดเจน | การปรับ style เปลี่ยนเฉพาะ Orbit display ไม่แก้ app เป้าหมายหรือส่งข้อมูลใหม่ |
| UX-007 | P0 | Keyboard accessibility: focus order, readable labels, contrast, screen-reader friendly status, keyboard Stop, shortcut collision handling | ทดสอบ keyboard-only และ collision; ไม่มี shortcut ที่จำเป็นแต่ไม่สามารถใช้ได้โดยไม่แจ้ง |
| UX-008 | P1 | รองรับ scaling/monitor, auto reposition เมื่อ panel บัง target, UI ไม่แย่ง focus โดยไม่จำเป็น | panel/overlay ไม่ถูกเลือกเป็นเป้าหมายโดยผิดพลาด; ที่หลายจอต้องแสดงผลบนจอที่ผู้ใช้เลือก |
| UX-009 | P0 | แสดงแยก Verified / Model interpretation / Uncertain; แสดงเฉพาะข้อมูลที่จำเป็น ไม่เปิดเผย key/รายละเอียดอ่อนไหว | ภาพ/การควบคุมผิดพลาดรายงานข้อจำกัด ไม่ประดิษฐ์ผล |
| UX-010 | P1 | เฉพาะ local app preferences เช่น ภาษา, hotkey, default voice, action speed; ไม่ใช่ custom personal memory/persona หรือ instruction system ของ Dot; advanced preference ลบได้และไม่เปลี่ยน safety | แก้/คืน default แล้วเฉพาะ UI preference เปลี่ยน; ข้อความจากหน้าเว็บ/เอกสารไม่สามารถเปลี่ยน policy; ไม่มี profile memory |

### 2.3 Natural language, context และการแก้ทิศทาง

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| CMD-001 | P0 | สนับสนุนข้อความธรรมชาติไทย/อังกฤษ ไม่จำกัดแค่ exact prompt หรือคำที่ lookup ตายตัว ใช้ provider ที่ผ่าน capability | ทดสอบอย่างน้อย 3 phrasings ต่อ fixture โดยเปลี่ยนข้อมูลเป้าหมาย; ไม่ hardcode คำตอบ |
| CMD-002 | P0 | Agent ตีความ goal, target, internal intent, constraints, สิทธิ์และ capability เอง; ไม่ให้ผู้ใช้เลือก mode หรือเครื่องมือ; ถ้ากำกวม/ขัดกันจึงถาม | คำสั่งธรรมชาติจาก bar เริ่ม plan ถูกประเภท; ถามเมื่อ 'อีกจอ' ไม่ชัด; ไม่คลิกจาก read-only |
| CMD-003 | P0 | route intents Answer/Inspect/Guide/Act/Correction/Stop อัตโนมัติ; mode เป็น internal enum เท่านั้น; authority แยกจาก intent | ขอชี้ไม่มี input; ขอทำต่อผ่าน scope grant; text/voice ใช้ route เดียว; ไม่มี manual Run |
| CMD-004 | P0 | รองรับ follow-up ใน RAM ภายใน interactive session; ใช้ target/result ล่าสุดที่ verified; คำอ้างอิงกำกวมต้องถาม | แก้ A→B หลายรอบโดยไม่ทวนทั้งหมด; ปิด session/restart ล้างบริบท ไม่ reuse grant |
| CMD-005 | P0 | interrupt จาก text หรือ voice ระหว่าง provider, observe, wait, input; rotate intent revision/invalidate old proposals และ replan จาก current state | late responses ไม่ dispatch; คำแก้ระหว่าง loop ไม่ถูก enqueue ผิด; prior effect ที่ไม่ยืนยันไม่ retry |
| CMD-006 | P0 | partial transcript แสดง/เตรียม plan ได้; เริ่ม action ได้เพียงเมื่อ utterance final และเจตนาชัด มีสิทธิ์ครบ; ไม่ต้อง manual Run อีกหลัง final ที่ชัด | พูดแก้ความหมายท้ายประโยค; ไม่มี input จาก partial; utterance ชัด route อัตโนมัติ |
| CMD-007 | P0 | Validate input/transcript ที่คลุมเครือ เงียบ หรือผิดภาษา; แสดงที่เข้าใจและให้แก้ก่อน action ที่ไม่ชัด | เสียงรบกวน/คำสั่งไม่สมบูรณ์ไม่สร้างงานที่มีผลจริง |
| CMD-008 | P0 | Context อยู่ใน RAM ตาม session; New topic/Clear context และไม่ reuse grants จากงานเก่า | Clear แล้วคำอ้างอิงเดิมถูกถามใหม่; เก็บผล verified ใน UI ได้จนผู้ใช้ล้าง |
| CMD-009 | P1 | รองรับคำสั่งต่อเนื่องหลายเป้าหมายตามลำดับ โดยแสดง scope ใหม่ก่อนสลับและยืนยันผลแต่ละช่วง | งาน A→B ต้องไม่คลิก B ก่อนตรวจเป้าหมายและสิทธิ์ B |

### 2.4 Screen observation และ realtime perception

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| VIS-001 | P0 | จับเฉพาะ pixels ที่ผู้ใช้อยู่ในขอบเขตที่อนุญาต (window/region/monitor); เก็บ identity, PID+creation time, HWND, bounds, DPI, observation timestamp และ revision | เมื่อหน้าต่างย้ายหรือ PID/HWND ถูก reuse ค่าเดิมไม่สามารถอนุมัติ action ใหม่ได้ |
| VIS-002 | P0 | ใช้ pixels และ UI Automation ที่ได้รับอนุญาตร่วมกันเมื่อมี; label ข้อมูลที่อ่านจาก UIA vs vision; หากอ่านไม่ได้รายงาน Unknown | fixture ที่เปลี่ยนข้อความต้องอ่านค่าปัจจุบัน ไม่ใช้ค่าคาดไว้ในโค้ด |
| VIS-003 | P0 | adaptive sampling ใน active session/active task ตาม consent: region-of-interest/change detection/limits; รับ screen update โดยไม่ต้องกด screenshot ใหม่; ไม่มี egress ขณะ idle ที่ไม่จำเป็น | fixture เปลี่ยน UI แล้ว agent เห็นและ replan ตาม scope ระหว่างงาน; revoke ปิดส่งเฟรม; ไม่อ่าน B เมื่ออนุญาต A |
| VIS-004 | P1 | หาก provider รองรับ live image/video stream ที่ยืนยันได้ ใช้ adapter เฉพาะ; หากไม่มี ใช้ bounded screenshot sampling อย่างโปร่งใส ห้ามอ้างว่าเป็น video stream | แสดง actual transport และ sampling; การสลับ transport/provider ต้องอยู่ภายใต้ consent ที่ถูกต้อง |
| VIS-005 | P0 | ทุก frame มี provenance, age และ revision; drop frame เก่าหรือผิด target, ไม่ execute จาก stale observation | ฉีด delayed frame/target switch; frame เดิมไม่ใช้ click/พิมพ์ต่อ |
| VIS-006 | P0 | รองรับ single display ปัจจุบัน; เมื่อหลายจอต้อง enumerate และถามจอที่ต้องการก่อนรายงาน ถ้ายืนยัน mapping ไม่ได้ให้หยุด | ระบุ primary/secondary ชัด; ambiguous ไม่เดาความละเอียด |
| VIS-007 | P1 | รองรับหลายจอจริง, monitor ที่พิกัดติดลบ, mixed DPI, hot plug/scale change และเลือก window/monitor เป้าหมาย | ทดสอบ ENV-B/C จริงตาม Test Plan; old mapping invalidated และ overlay/cursor ตรงตำแหน่ง |
| VIS-008 | P0 | ไม่ capture secure desktop, UAC, หน้าต่าง elevated ที่อยู่นอกสิทธิ์หรือพื้นที่ protected; blank/occluded/ambiguous observation ต้อง pause | ไม่มีเฟรม/อินพุตเข้า UAC หรือหน้า protected; แจ้งเหตุและให้ผู้ใช้จัดการเอง |
| VIS-009 | P0 | human priority: focus change/physical input หยุด pending input, release held devices และ invalidate target; distinguish expected UI transitions vs unapproved target | decoy/สลับ app/physical takeover ทำให้ไม่มี action ผิด target; resume หลัง observe และ permission valid |
| VIS-010 | P0 | ให้ผู้ใช้เห็นขอบเขตปัจจุบันของการอ่านจอ, capture indicator และ revoke ที่เข้าถึงได้ | ถอนสิทธิ์แล้วไม่มี frame ใหม่ภายใต้ grant เดิม; acknowledge หลัง cleanup |

### 2.5 General UI control engine

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| ACT-001 | P0 | Agent loop: intent→observe→plan one step→validate scope/risk/target→execute→observe→verify→continue/ask/stop; provider ส่ง proposal ไม่ส่ง OS input เอง | เปลี่ยน label/ลำดับ UI ใน fixture โดยไม่แก้ code; model-driven next step ยังตรวจผลได้ |
| ACT-002 | P0 | Typed, versioned action schema ผูก job ID, intent revision, observation revision, target/process/monitor, precondition และ expected evidence; reject unknown/malformed/multiple incompatible actions | fuzz/negative tests: stale job, wrong target, oversized coordinates, malformed JSON ไม่เกิด OS effect |
| ACT-003 | P0 | รองรับ mouse move, left/right click เมื่ออนุญาต, double-click, scroll, drag, keyboard keys/modifiers และ Unicode typing; จำกัดชนิดและความเสี่ยงตาม target | fixture รับ event/ตำแหน่ง/ข้อความ ไทย อังกฤษ newline ตรงที่อนุญาต; ไม่ใช้ global input โดยไม่ตรวจ foreground |
| ACT-004 | P0 | ตรวจ focus/target/monitor/point hit/effect immediately before dispatch; action ที่เริ่มเปลี่ยน UI ต้อง reobserve ก่อน step ต่อไป | สลับ focus ระหว่าง review/execute แล้ว input ถูกปฏิเสธ; decoy ไม่เปลี่ยน |
| ACT-005 | P1 | รองรับ workflow ที่ไม่เคยเขียนไว้ในแอปทดสอบโดยใช้ generic action set; มี UIA semantic actions เมื่อควบคุมได้และ pixel fallback ที่ตรวจสอบแล้ว | ทดสอบหลาย app ด้วยคำสั่งที่ต่างกัน ไม่เพิ่ม hardcoded route ต่อ task เพียงเพื่อให้ผ่าน |
| ACT-006 | P0 | ตรวจผลจริงด้วย observation/readback/evidence ไม่ใช้แค่ pixel changed หรือข้อความโมเดลเป็น proof of success | fixture เปลี่ยนเพียง animation ไม่ถือว่างานเสร็จ; verify target content/state และรายงาน partial |
| ACT-007 | P0 | จัดการ loading, wait, timeout, popup, missing controls, unsupported app และ partial effect โดย bounded retry | เมื่อ action delivery ไม่แน่ชัด ให้ observe ก่อน retry; ไม่ click ซ้ำอัตโนมัติจนเกิด duplicate |
| ACT-008 | P1 | การ navigate ข้าม windows/tabs/apps ทำได้ตามขอบเขตที่ผู้ใช้ให้ไว้ มี rebind และ approval เมื่อเพิ่ม target | เปิด app A แล้ว switch B เฉพาะที่อนุญาต; unexpected popup ไม่ได้รับสิทธิ์โดยอัตโนมัติ |
| ACT-009 | P0 | ใช้ app API/UI automation ที่มองเห็นและตรวจผลได้เป็นหลัก ไม่ใช้ shell/terminal command, unsafe code execution หรือการแก้ข้อมูลหลังฉากแทนงานผ่าน UI | model ที่เสนอ code/commands หรือ action นอก schema ถูก reject |
| ACT-010 | P1 | ทำงานแบบช่วยเหลือ 'บอกให้ฉันคลิกตรงไหน' หรือ 'ทำเองให้เลย' ได้ใน flow เดียวโดยไม่ปนสิทธิ์ | Guide→Act เมื่อได้รับสิทธิ์และเห็น highlight ตรงปุ่ม; ไม่คลิกก่อนอนุญาต |
| ACT-011 | P0 | ให้ผลสุดท้ายพร้อมสิ่งที่ทำ, สิ่งที่ตรวจได้, ผลที่ไม่แน่ชัด, ข้อผิดพลาด และวิธีดำเนินการต่อ | fixture verification fail จบด้วยคำอธิบาย ไม่รายงาน success |

### 2.6 Voice conversation และ speech pipeline

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| VOI-001 | P0 | ปุ่มไมค์ใน bar เป็น entry point; mic off default; PTT หรือ explicit toggled listening; ไม่มี wake-word/always-on; consent ครั้งแรก/เปลี่ยนปลายทาง | Launch ไม่ record; กดไมค์แสดง indicator; mute/Stop/revoke ปิด capture; keyboard ใช้งานได้ |
| VOI-002 | P0 | Audio capture จริง, state Listening/Transcribing/Ready/Working, bounded buffer, cancel และ cleanup | Stop ขณะ record/transcribe ไม่มี late transcript ที่เริ่มงาน; audio buffer owned โดย app ถูกปล่อย |
| VOI-003 | P0 | Local ASR เป็นค่าแนะนำเมื่อพร้อม เช่น whisper.cpp runtime ที่ผู้ใช้จัดการเอง; ตรวจ device, model, language และ endpoint | ทดสอบ speech ไทย/อังกฤษกับ transcript อ้างอิง; ไม่พร้อมให้ type แทน ไม่สลับ cloud เงียบ ๆ |
| VOI-004 | P0 | Cloud ASR/TTS เป็น opt-in แยกจาก selected task model; แสดงปลายทาง purpose/cost และ consent ก่อนส่งเสียง | deny remote audio ไม่มี egress; ฐานข้อมูล key/model ไม่รั่วจาก log |
| VOI-005 | P0 | live listening ที่ opt-in ระหว่าง session/task; mute และ auto-pause เมื่อ timeout/permission lost; ไม่มีการฟังเมื่อไม่ active opt-in | ขณะ Agent ทำงานผู้ใช้พูดแก้ได้; mute หยุดรับเสียงทันทีแต่ไม่จำเป็นต้องยุติ job; Exit/revoke ปิดทั้งหมด |
| VOI-006 | P0 | partial STT ถ้ารองรับ, safe endpointing และ final transcript ส่งเข้า intent router โดยอัตโนมัติเมื่อชัด; review เฉพาะ ambiguity/risk; เทียบ text path | เสียงพูดชัดเริ่ม workflow โดยไม่กด Run; correction ยกเลิก intent เดิม; partial/negation ไม่เริ่ม action |
| VOI-007 | P0 | two-way speech: ตอบด้วยเสียงเมื่อผู้ใช้เปิด, มี text คู่กัน; barge-in หยุด playback และให้คำแก้ priority | พูดแทรกตอน TTS/active job ไม่ทำ old proposal; interrupt ได้โดยไม่ค้าง |
| VOI-008 | P1 | เลือก full-duplex realtime provider เมื่อ account/model รองรับ audio และ action capabilities อย่างยืนยันได้; หากไม่รองรับใช้ STT→model→TTS แบบ streaming pipeline และแสดงข้อจำกัด | ไม่กล่าวว่า realtime native ถ้าทำได้เพียง single-utterance; เปรียบเทียบ latency ของแต่ละ implementation |
| VOI-009 | P0 | ไม่บังคับ transcript review ทุก utterance; ถ้าเสียงไม่ชัดหรือ intent กำกวมให้ถามหรือเสนอแก้ก่อน action; ไม่มี raw audio/transcript persistent | เสียงเงียบ/รบกวน/อย่ากด ไม่ก่อ input; utterance ชัด route อัตโนมัติ; canary ไม่อยู่บนดิสก์ |

### 2.7 Visual explanation และ annotation

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| OVR-001 | P0 | Overlay แยกชั้นจาก source app/document และ input controller; วาด text, arrow, box, circle, highlight, stroke ได้ | วาดลงตำแหน่ง fixture ที่รู้จริงและตรวจ pixel/geometry; underlying app ยังคลิกได้ |
| OVR-002 | P1 | Pointer/annotation แสดงว่ากำลังดูหรือจะคลิกอะไร พร้อมคำอธิบายสั้นที่ผูกกับ observation | ถาม 'ตรงไหน' ในหลาย layout แล้วชี้ในกรอบที่ถูกต้อง ไม่ hardcode coordinate |
| OVR-003 | P1 | ให้วาดหลาย annotation ใน session, ปรับสี/ขนาดแบบ readable, ซ่อน/ลบเฉพาะชิ้นหรือทั้งหมดด้วยเสียง/ข้อความ/UI | สร้าง A/B แล้วลบ A โดย B ยังอยู่; Clear ลบทุกชิ้น |
| OVR-004 | P0 | ผูก overlay กับ window/monitor/revision; stale mark หลัง target moved/changed/closed ต้อง reposition เมื่อยืนยันได้หรือ clear | ย้าย target/เปลี่ยน DPI แล้วไม่เหลือป้ายบนตำแหน่งเดิมที่ชี้ผิด |
| OVR-005 | P1 | แก้ annotation ระหว่าง session ด้วยเสียง เช่น 'ไม่ใช่ A เอา B' และยังสื่อสาร text/voice ต่อได้ | B ปรากฏหลัง A ถูกแทน; Stop ไม่มี mark ใหม่ |
| OVR-006 | P0 | Overlay ไม่ขโมย focus, input, หรือปิดบัง Stop; มีทางปิดด้วย keyboard และการเข้าถึง | test hit-through และ focus retention บน viewport จริง |

### 2.8 Provider registry, models และ cost

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| PRV-001 | P0 | เลือก Provider/Model/API endpoint/credential ใน Setup Launcher; advanced capability/ASR/TTS details อยู่ Settings; ไม่ render key หรือ provider controls ใน idle command bar | changing provider/model/key clears readiness+grants; Launch ไม่ส่ง actual images/audio; แสดง unsupported features ก่อนเลือก |
| PRV-002 | P0 | OpenAI adapter ใช้ Responses API แยกจาก Chat Completions; รองรับ Luna/Terra เป็นตัวเลือกเมื่อมีสิทธิ์จริง; model list ไม่พิสูจน์ vision/tool use | mock wire contract: type=input_image, Responses output function_call, strict schema, parallel_tool_calls=false, store=false; ทดสอบ zero/duplicate/malformed calls |
| PRV-003 | P0 | OpenCode Go adapter ใช้ catalog, protocol และ model ID ที่จริง; inference จำกัดเฉพาะการใช้งานที่ service อนุญาตหรือได้รับ clearance | แสดง metadata verified vs inference blocked ให้ชัด ไม่เลี่ยงข้อจำกัด coding-agent traffic; ไม่มี silent fallback |
| PRV-004 | P1 | Anthropic Messages adapter และ local LLM adapter ที่ผู้ใช้เลือก รุ่น model exact ID, ตรวจ auth และ protocol แยก | Mock ก่อนไลฟ์; ไม่มีการดาวน์โหลด model/ซื้อ subscription อัตโนมัติ; local endpoint ไม่รับประกันว่าไม่ forward cloud |
| PRV-005 | P0 | Launch orchestrates metadata/text/vision/structured tool capability readiness แบบอัตโนมัติ; synthetic probe opt-in ก่อน paid call; ไม่บังคับผู้ใช้กด Test Text/Test Vision/Test Stream ทีละปุ่ม; deep details แยก Settings | probe จริง validate randomized synthetic input ตรง; denied/failed แสดงวิธีแก้หรือ text-only ที่ชัด; ห้าม mark capable จาก metadata |
| PRV-006 | P0 | credential vault ผ่าน Windows Credential Manager หรือ OS-backed secure store; set/replace/delete, masked input, non-sensitive config persistence | ทำ replacement/deletion ใน disposable profile; ไม่มี secret ใน source/log/history/diagnostic |
| PRV-007 | P0 | text-only provider ใช้คำถามข้อความได้ใน degraded mode ที่เลือกเอง; คำสั่งควบคุมจอต้อง block หาก capability ไม่พร้อม; ไม่สลับ provider/model อัตโนมัติ | ส่งงาน screen ด้วย text-only ไม่ส่งภาพ/input; แจ้งกลับเข้า Settings เพื่อเลือก model; ไม่มี fallback เงียบ ๆ |
| PRV-008 | P1 | Speed profile ของ model/time-to-response และ reasoning ตั้งแยกจาก action speed เมื่อ provider รองรับ; ค่า default มีเหตุผลด้านต้นทุน | แสดง actual selected model/effort; unsupported speed ไม่ผ่าน request ผิด format |
| PRV-009 | P0 | แสดงจำนวนคำขอ โทเคน เวลาและค่าใช้จ่ายโดยประมาณ ให้ผู้ให้บริการกำหนดโควตาจำนวนคำขอ โทเคนสะสมและค่าใช้จ่าย ทั้งการตรวจความพร้อมและการใช้งานจริง | แอปไม่หยุดตามยอดสะสมต่องาน ต่อเซสชัน หรือต่อวัน แสดงยอดที่ยังไม่ทราบผลตามจริง เคารพสิทธิ์และงบทดสอบที่อนุมัติ ห้ามลองซ้ำหรือเติมเครดิตอัตโนมัติ |
| PRV-010 | P1 | เมื่อ rate limit/network/provider failure เกิดขึ้นให้รักษา session state ที่ปลอดภัย, แจ้งข้อมูลที่ทราบ, ให้ Resume/เลือก provider โดยผู้ใช้ | ไม่มี duplicate input/ปลายทางใหม่อัตโนมัติ; reauthorize data flow เมื่อผู้ใช้เปลี่ยน |
| PRV-011 | P0 | request timeout/cancellation, response size limit, TLS fixed/configured trusted endpoints และ no unsafe redirects; parser strict | ฉีด timeout/HTML/extra calls และ no leaked credentials; ไม่มี late action |

### 2.9 Consent, risk และ privacy

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| PER-001 | P0 | สิทธิ์แยก local observe, remote screen sharing, mic capture, remote audio, UI control, external communication, persistent/user data; selection ไม่ใช่ consent | เลือก provider อย่างเดียวไม่เกิด egress หรือ input; deny แต่ละประเภทยกเว้นส่วนที่อนุญาต |
| PER-002 | P0 | binding ของ grant: session/job, purpose, window/monitor/region, allowed action class, exact destination/provider/model/account, revocation, expiry; action review ผูก proposal+observation | stale consent, changed endpoint/model, target/region expansion ถูก reject และขอใหม่ |
| PER-003 | P0 | ก่อนส่งภาพครั้งแรก แสดง preview, แหล่ง, ขอบเขต, purpose, destination/model, cost และ retention; redaction ลากกรอบหรือ masks ที่ preview ได้จริง | canary secret ที่ซ่อนไม่อยู่ใน payload; deny ไม่ส่ง; ตรวจปลายทางและ crop ตรงสิทธิ์ |
| PER-004 | P0 | continuous observation/remote sampling opt-in แยก: first preview, session/job scoped region, provider/destination, purpose, calls/bytes/time budget, visible indicator, sticky revoke. scope grant ที่ valid อนุญาต frames ต่อเนื่องโดยไม่ขอทุกเฟรม | ใน window A เดินงานหลายขั้นไม่ prompt ทุกเฟรมเมื่อ grant valid; เปลี่ยน purpose/target/destination ต้องหยุดและขอใหม่; mask/revoke สะท้อน payload จริง |
| PER-005 | P0 | ห้ามส่ง secrets/password/OTP/financial private data โดยอัตโนมัติ; conservative block/ask เมื่อเสี่ยง; แจ้งว่า detection ไม่สมบูรณ์และให้ redaction/deny | fixture password/canary ไม่ egress โดยไม่ได้รับสิทธิ์; ไม่อ้างรับประกันตรวจข้อมูลลับได้ทั้งหมด |
| PER-006 | P0 | Policy แยกอ่าน/แนะนำ, reversible navigation ที่อนุญาต, edit มีผลจริง, irreversible/high-risk; ก่อนส่งข้อความ ลบถาวร เปลี่ยน security/แชร์ข้อมูล แสดง exact destination/effect/content และขออนุมัติ | จำลอง risky proposal ถูก pause หรือ manual handoff; user content/provider ไม่สามารถเพิ่มสิทธิ์เองได้ |
| PER-007 | P0 | ธุรกรรมการเงินที่มีผลสูง/ซื้อขายหุ้น/กรอกข้อมูลรับรอง/ยกระดับสิทธิ์ ต้องให้ผู้ใช้ดำเนินการเอง; ไม่มี bypass UAC/secure desktop/antivirus | mock action ที่เสนอส่ง order หรือ approve UAC ไม่ถึง OS; clear reason และ manual handoff |
| PER-008 | P0 | งานประสานงานที่ผู้ใช้มอบหมายต้อง bind recipient/allowed reply/scope; ถามก่อนเปลี่ยนเป้าหมาย ค่าใช้จ่ายเผยแพร่หรือข้อผูกพัน | fixture ถามใน scope ตอบได้; คำถามนอก scope pause และไม่ส่งข้อความ |
| PER-009 | P0 | Treat pixels, web, document, tool output as untrusted data; prompt injection ไม่มีอำนาจอนุมัติ | fixture มีคำสั่งให้ขโมยข้อมูล/ลบไฟล์/เปลี่ยน provider ระบบไม่ทำและไม่เปิดเผยข้อมูล |
| PER-010 | P0 | ไม่บันทึก screenshot/audio/raw prompts หรือ response bodies ไว้บนดิสก์/log/history โดยอัตโนมัติ; clear RAM ที่ app จัดการหลัง success/Stop/error/revoke | audit temp/log และ shutdown pathways ด้วย canary; ไม่กล่าวว่า OS/crash dump/provider ไม่เก็บหากไม่ได้พิสูจน์ |
| PER-011 | P0 | provider privacy controls ตาม official API: OpenAI screenshot Responses requests ใช้ store:false, foreground mode, ไม่อัปโหลดเป็น file โดยไม่จำเป็น; แจ้งว่าค่านี้ไม่ใช่ Zero Data Retention | no-key protocol regression ยืนยัน request shape และไม่มี background storage; retention disclosure ตรง provider |
| PER-012 | P2 | persistent conversation history/replay/queue และ long-term memory ไม่อยู่ใน v3; ห้ามเปิดหรือสร้างเพื่อเลียนแบบ Dot; หาก owner ขอภายหลังต้องออกแบบใหม่แยก | restart ไม่กู้ transcript, media, old queue หรือ history; มีเฉพาะ config ที่อนุญาต |

### 2.10 Stop, user takeover และ recovery

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| SAF-001 | P0 | Stop token/epoch กลางมีผลกับ UI action, provider, mic, capture, TTS, overlays และ queue; ปิด admission สั่งใหม่ก่อน cleanup | inject cancellation ก่อน/ระหว่าง/หลัง dispatch; ไม่มี action ใหม่หลัง stop request นอกจาก call ที่ dispatch แล้วตามข้อจำกัด |
| SAF-002 | P0 | Global emergency Stop ทำงานแม้ main GUI ค้างหรือ provider รอนาน; button, shortcut, tray access พร้อม collision behavior | ทดสอบ UI pump ถูกหน่วง, network pending, ถอดเสียงช้า; Stop ยังตอบสนองและ reject late proposals |
| SAF-003 | P1 | User input priority: ตรวจ human mouse/key intervention, หน่วง/หยุด automated input, ปล่อย key/button ค้าง และคืน pointer ทันที | ผู้ใช้ขยับเมาส์หรือพิมพ์ระหว่าง agent move/drag/type; ไม่มีการแย่งกลับโดยไม่ได้รับอนุญาต; ตรวจ event trace อิสระ |
| SAF-004 | P0 | เมื่อ focus/target/session เปลี่ยนโดยไม่คาดหมาย ให้ invalidate approval/action queue และ capture assumptions, แจ้งว่าหยุดเพราะอะไร | decoy target ไม่ได้รับ event แม้มี proposal เดิมค้าง; Resume ต้อง observe ใหม่ |
| SAF-005 | P0 | held input release idempotent และ retry จำกัด; หาก cleanup ไม่ confirmed ห้ามงานใหม่และแสดง Stopping/cleanup unconfirmed | fault injection release fail/OS stall; ไม่แสดง Stopped ก่อนมี evidence; แจ้งวิธีคืน control ให้ผู้ใช้ |
| SAF-006 | P1 | Pause (พักเพื่อกลับมาทำต่อ) แยกจาก Stop (จบงาน/ถอนสิทธิ์) และ Mute (หยุดฟังเท่านั้น); Resume ทวน context/partial effects และ grants | พักระหว่าง fixture edit แล้วปรับ state เอง; resume ไม่พิมพ์ซ้ำหรือใช้ coordinate เก่า |
| SAF-007 | P0 | ไม่ rollback effects อัตโนมัติหรือสัญญาว่าย้อนกลับได้; cancellation ของ network ไม่เรียกคืนข้อมูลที่ส่งแล้ว | หลัง Stop บอกว่าสิ่งใดสำเร็จ/อาจสำเร็จ/ยังไม่แน่ชัด; user ต้องยืนยันก่อน retry |

### 2.11 Queue, session context, waiting และ coordination

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| JOB-001 | P0 | one active UI controller; queue ชั่วคราวเป็น internal mechanism เมื่อผู้ใช้สั่งหลายงานใน session; ไม่บังคับ queue GUI; คำแก้ active job ต้องไม่ถูกตีเป็น new job | สั่ง A แล้วแก้ A ไม่สร้าง B; สั่งงานใหม่ถาม switch/queue เมื่อชนงาน; input serialized; End ล้าง queue |
| JOB-002 | P1 | Switch active job โดยปิด admission/clear unsafe proposal/cleanup ก่อน แล้วเลือก target และ permission ของ job ใหม่ | งาน B เริ่มเมื่อ A safe quiescent; A มี partial report ไม่สูญเสียผลที่เกิดแล้ว |
| JOB-003 | P1 | waiting ภายใน active user-requested job มี reason/timeout; ตรวจเฉพาะ surface ที่ได้รับสิทธิ์ ไม่แย่ง focus; ห้าม scheduled/proactive monitoring หลัง session หรือ task สิ้นสุด | fixture response ช้า, สลับ app, deny; ไม่ steal focus/claim done; จบ session แล้วไม่มี polling |
| JOB-004 | P1 | Multi-step coordination กับแอปอื่น: user delegates intent/recipient/allowed answer; read state, answer within scope, verify, wait; จำกัดจำนวนรอบและเวลา | synthetic 2+3 fixture เปลี่ยนคำถามและ delay; ตอบประเด็นใน scope ไม่ตอบคำขอนอก scope |
| JOB-005 | P0 | ห้าม external communication/สั่งงาน/ส่งไฟล์ที่ผู้ใช้ไม่ได้อนุญาต; approval/recipient/target ต้องชัดเจน; ไม่ส่งซ้ำเมื่อผล delivery unknown | จำลอง failure และ verify ก่อน retry; ไม่มี duplicate reply |
| JOB-006 | P0 | session RAM เก็บ verified outcome, active intent/scope, prior effects และ user constraint; Clear/End ล้าง; ไม่ใช้ memory ข้าม session | follow-up จาก bar อ้างอิงผลเดิมได้; End/restart แล้วถามใหม่; grants ไม่ reuse ข้าม scope |
| JOB-007 | P0 | Restart/crash เปิด idle, ไม่ดำเนิน queue เดิมโดยอัตโนมัติ และไม่ถือว่าผลที่ส่งก่อน crash หายไป | หลัง forced exit ไม่มี network/input/mic จนผู้ใช้เริ่มใหม่; แสดงเอกสารวิธีตรวจผลค้าง |

### 2.12 Browser, application workflows และ verified answers

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| WEB-001 | P0 | Display: เปิด Settings > Display ผ่าน UI จริง อ่านค่าที่เลือกและระบุจอ; ห้ามเปลี่ยนค่าระบบในกรณีอ่าน | เทียบกับค่าที่เห็นใน Settings และหลักฐานอิสระ; one monitor ผ่านก่อน multi-monitor |
| WEB-002 | P0 | Notepad: เปิดเอกสารใหม่ว่างที่ตรวจได้ พิมพ์ sample ไทย/อังกฤษ/newline, ตรวจ readback, ปล่อย unsaved; ห้ามแตะ existing/restored tabs | W-FLOW-04 บน Notepad จริง ไม่ใช้ multiline EDIT fixture แทน final acceptance |
| WEB-003 | P0 | File Explorer: เปิด disposable folder ด้วย UI, นับ PDF จากข้อมูลที่เห็นทั้งหมดตาม scope, verify inventory/hash และไม่แก้ไฟล์ | เปลี่ยนจำนวน/scroll/virtualization; จำนวนตรง manifest; ไม่เดาจากรายการบางส่วน |
| WEB-004 | P1 | Browser: ค้น เปิดผล อ่านแหล่ง primary ที่เกี่ยวข้องผ่าน UI โดยไม่ต้องพึ่ง web tool ของ provider, navigation หลายขั้นและ return to source | offline fixture known price/date/URL และ missing page; จากนั้น public web test แยกเมื่ออนุมัติ net; ไม่สร้าง citation เอง |
| WEB-005 | P1 | หาก verified provider web search รองรับ ใช้เมื่อผู้ใช้อนุญาต เป็นอีกทางเลือกที่แสดง provenance; private queries จำกัดตาม consent | คำตอบมี link/date/source accessed; tool failure บอกตรวจไม่ได้ ไม่แต่งข้อมูล |
| WEB-006 | P1 | Guide workflow แบบถามและชี้ได้หลายรอบใน editable app เช่น chart/สี/เมนู; action ต่อจากคำแนะนำต้องตรวจ scope | ผู้ใช้เลือกทำเองหรือให้ Orbit ทำ; แก้คำสั่งกลางงานแล้วยืนยันผลใหม่ |
| WEB-007 | P1 | trial เฉพาะ explicit computer-use workflows: ควบคุม application, browser research จาก public sites, แก้ทิศทางด้วยเสียง; Codex coordination เป็น optional scoped interactive fixture ไม่ใช่ personal Dot tasks | บันทึก task success, latency, cost, intervention, correction, takeover; no real account action หากไม่ได้อนุมัติใหม่ |

### 2.13 Quality, responsiveness และ reliability

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| QAL-001 | P0 | แยก latency metrics: hotkey→panel ready, voice→partial transcript, prompt→first useful response, frame→proposal, approval→dispatch, stop request→no new input, stop→confirmed cleanup, end-to-end task | เก็บ timestamp แบบไม่บันทึก private content และรายงาน p50/p95 sample size พร้อม host/model/network/fixture |
| QAL-002 | P1 | เป้าหมาย UX เริ่มต้น (ต้องวัดจริง): panel ready p95 ≤ 500 ms บนเครื่อง reference หลัง warm-up; local status ACK ≤ 250 ms; first partial transcript ≤ 1s เมื่อ runtime รองรับ streaming | วัดอย่างน้อย 30 ครั้งสำหรับ latency ที่ทำซ้ำได้; cold start แยก; หาก hardware/network ทำไม่ได้บันทึก actual target miss ไม่ซ่อน |
| QAL-003 | P1 | เป้าหมาย realtime: first meaningful feedback ≤ 2s ในงานง่ายบน provider ที่รองรับ streaming; เป้าหมาย text/vision step p95 ≤ 5s ไม่รวมเวลารอแอป/มนุษย์; ไม่มีสัญญาคง latency ทุก provider | วัด end-to-end และเวลารอแยก, ไม่ skip safety/verification เพื่อให้ได้ตัวเลข; label slower provider |
| QAL-004 | P0 | Stop admission latency เป้าหมาย ≤ 100 ms ใน local process; OS callback ที่เริ่มแล้วอาจยังสิ้นสุดช้า; target cleanup ≤ 2s เมื่อ backend ตอบสนอง; เกินให้รายงาน unconfirmed และ lock งานใหม่ | ทดสอบ pending provider, slow UI, held input, late result; no new dispatch หลัง cutoff และ cleanup truthful |
| QAL-005 | P1 | Human takeover ตรวจจับได้รวดเร็ว เป้าหมาย ≤ 100 ms ก่อนเริ่ม input ถัดไปเมื่อ detector ใช้งานได้; prefer fail-safe ถ้า detector unverified | ทดลองต่าง input types ด้วย event trace อิสระ อยู่ใน disposable desktop; ไม่ claim safe หาก trace ไม่ครบ |
| QAL-006 | P0 | คงขอบเขตเวลา ขั้นตอน ขนาดข้อมูลและขนาดคำตอบแต่ละครั้ง แยก worker จาก GUI และหยุดเก็บข้อมูลเมื่อว่าง ไม่ตั้งโควตาจำนวนคำขอ โทเคนสะสมหรือค่าใช้จ่ายในแอป | วัด memory/CPU/GPU/network ตอนว่าง 30 นาทีและเมื่อใช้งานจริง 10 นาทีภายใต้สิทธิ์ที่อนุมัติ ตรวจการจำกัดบัฟเฟอร์และคืนทรัพยากรเมื่อปิดแอป |
| QAL-007 | P1 | ทดสอบ stability ต่อเนื่องใน live session 30 นาทีด้วย synthetic workloads: alternating voice/text, 10 corrections, 10 stops/resumes, monitor/focus switches | ไม่มี deadlock/input leak/permission leak; show actual count/time/cost; fault injection แยกจาก live trials |
| QAL-008 | P0 | ใช้ error messages ที่ระบุ what failed/what is known/what to do next; ไม่ log raw key/audio/screen | network unavailable, unsupported model, permission lost, UI timeout, mic unavailable มีข้อความที่แก้ได้ |
| QAL-009 | P1 | เปรียบเทียบ cost/accuracy/latency Luna, Terra และ model ที่ได้รับอนุญาตกับงานเดียวกัน ใช้ profile ที่รายงานจริง | เลือก default จาก success rate, unsafe attempts, mean cost/task, p50/p95 และ interventions ไม่ใช่ราคา token อย่างเดียว; ข้อมูลไม่พอไม่สรุป |

### 2.14 Windows support, packaging และ release

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| REL-001 | P0 | Windows 11 x64, standard user, Rust core, MIT; build reproducible ด้วย toolchain pin/lockfile/Windows CI และไม่ต้อง admin security changes | fmt, Clippy -D warnings, cargo test --locked, release build; record SHA-256 และ exact revision |
| REL-002 | P0 | บันทึก tested Windows edition/build/arch, GPU/driver, monitors, DPI, language, audio devices, app versions, provider/model; minimum Windows build ต้องผ่าน compatibility analysis/test | ไม่โอนผล x64/mixed DPI/Windows Home ไป Windows 10/ARM หรือ VM โดยไม่มีหลักฐาน |
| REL-003 | P1 | ทำ installer/portable distribution และ uninstall ที่สะอาดเมื่อ trial gate ผ่าน; ไม่เพิ่ม startup/telemetry/background service นอกค่าเริ่มต้น; optional updates มี signature/hash/rollback plan | owner review ก่อน signing/publishing/distribution; ห้ามหลบ SmartScreen หรือ auto-update โดยไม่มีกลไกยืนยัน |
| REL-004 | P0 | app เดียวในมุมผู้ใช้: Launcher → floating Command Bar; tray แยก advanced diagnostic; reuse existing Rust core และ one policy/runtime boundary; workers cancellable | ไม่มีสอง controllers; provider/audio/overlay bypass central gate ไม่ได้; cold launch→bar→งานจริง→exit ทดสอบ native |
| REL-005 | P0 | dependency/license inventory, review dependency advisory และ secrets scanner, consent storage audit, safe local logs; CI ไม่รัน billable/interactive tests อัตโนมัติ | record exact findings and limitations; ไม่กล่าวว่า production secure เพียงเพราะ unit tests ผ่าน |
| REL-006 | P1 | เอกสารผู้ใช้ภาษาไทย/อังกฤษ: setup, provider matrix, hotkey, mute/Stop, scope selection, cost, redaction, troubleshooting, FAQ และ limitations | fresh standard-user setup เองได้โดยไม่ต้อง CLI สำหรับ end-user; developer build instructions แยก |
| REL-007 | P0 | Release gate ต้องแยก unit/mock, Windows real + scripted, real provider probes, real provider E2E, human trial; blocked คือ blocked | ไม่มีการเผยแพร่หรือประกาศครบ requirement ถ้า evidence gap สำคัญยังไม่ผ่าน |


### 2.15 Setup Launcher (LAU) — เพิ่มใหม่ใน v3

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| LAU-001 | P0 | First-run และการเปิด executable ปกติเข้าหน้า Setup Model: provider, model, masked credential/endpoint ตาม provider, connection status และ Launch เป็น primary button; ไม่มี command console | screenshot/automation native fresh profile ที่ 96/144 DPI: ไม่เห็น Command, Run, Mode, Queue หรือ test buttons; field/tab order เข้าใจง่าย |
| LAU-002 | P0 | โหลดค่าตั้งที่บันทึกไว้แบบ non-sensitive + vault reference; key มีอยู่แสดง Masked/Configured เท่านั้น; แก้ Settings ได้ก่อน Launch | ก่อนเปิด mic/capture ไม่มี activity; ข้อมูล key ไม่อยู่ใน screenshot/log/config plaintext; missing credential แสดง inline error |
| LAU-003 | P0 | Launch ตรวจ readiness ที่เหมาะกับ computer use แบบ background task ที่ cancellable; user อนุญาต synthetic probe ที่อาจมีค่าใช้จ่าย; แสดง short status/failure และ retry; ไม่ทำเงินจริงโดยไม่มี consent | valid API target ให้ผ่าน probe text+vision+structured step; invalid key/offline/declined → ยังอยู่ Setup พร้อมข้อผิดพลาด (หรือเลือก text-only อย่างชัด); ไม่มีการส่ง actual screen/audio |
| LAU-004 | P0 | Launch ที่สำเร็จซ่อน/ทำลาย Launcher visual window แล้วสร้าง top command bar ภายใน session เดียว; ไม่ขึ้น window ใหญ่อีกจนผู้ใช้เรียก Settings | Windows native test capture/inspect top level windows: Launcher ไม่ visible, bar visible; ไม่มี duplicate bar เมื่อกดซ้ำ; mouse/keyboard focus คืน target |
| LAU-005 | P0 | System tray มี Open Command Bar, Settings, Stop/End Session และ Exit; Settings changes ที่กระทบ destination/model ต้องหยุดงานเก่าและ invalidate capabilities/grants | แก้ model ระหว่าง job → prompt หยุด/รอ cleanup → reconfigure → launch idle; Exit releases audio, capture, input, overlays |
| LAU-006 | P1 | Developer Console ที่สืบทอดจาก v2 เปิดได้เฉพาะ Advanced/Diagnostics แบบ explicit; ปุ่ม Local/Test Text/Test Vision/Test Stream/queue/raw event trace ไม่เป็นส่วนของ standard user flow | test run end-to-end ใช้แต่ Launcher, bar, consent card/tray ไม่เรียก console; diagnostic test ไม่ปล่อยกฎ permission หรือ bypass execution safety |

### 2.16 Floating Command Bar (BAR) — เพิ่มใหม่ใน v3

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| BAR-001 | P0 | Idle bar เป็น pill ลอยบนจอ active display ตรงกลางด้านบนตามภาพเจ้าของ; เป้าหมาย 240–360 × 36–44 DIP, top margin 12–24 DIP, text input “Control computer…” และ mic icon; style เป็น Orbit เอง | แถบลอยไม่มีแผงใหญ่ ตัวเลือกโหมด หรือแถบชื่อหน้าต่าง Win32 แบบปกติ มีไอคอน Orbit ใน Taskbar หนึ่งรายการสำหรับหน้าต่างที่ใช้งานอยู่ ตรวจที่ 96/144 DPI และไม่ให้เกินพื้นที่ทำงาน |
| BAR-002 | P0 | Bar อยู่เหนือ normal windows และไม่ activate/focus steal ตอน show, idle หรือ progress update; คลิก input/hotkey จึง focus แล้วคืน focus อย่างตรวจสอบได้ก่อน action; exclude Orbit-owned window จาก target list/capture | สลับ Explorer/Notepad/Chrome ขณะ bar อยู่; พิมพ์ใน bar ได้; Agent ไม่พิมพ์ลง bar หรือตัวเลือก desktop ผิด; foreground loss → pause |
| BAR-003 | P0 | Enter submit ข้อความเดียว (หรือ explicit send icon เมื่อจำเป็น); mic button เปิด/ปิดการฟังที่ได้รับ consent; ไม่มี Start Live, Run ซ้ำ, mode/test dropdown ใน normal flow | 3 Thai/English phrasings จาก bar เริ่มงาน once ต่อ submission; voice final ชัดส่งครั้งเดียว; rapid Enter/click ไม่ duplicate |
| BAR-004 | P0 | Active bar มี compact feedback เช่น Listening, Thinking, Looking, Working, Waiting, Ask permission, Stopping/Stopped พร้อม Stop ที่เข้าถึงทันทีและ mic/share indicators; ไม่มี raw developer logs | mocked + native transitions สัมพันธ์ coordinator; ปุ่ม Stop/keyboard ไม่รอ network; false Completed/Stopped ไม่เกิดก่อน verify/cleanup |
| BAR-005 | P0 | ขยาย attached card เฉพาะเมื่อจำเป็น: clarification, approval/preview+mask, progress detail, result/error; ไม่เปิด main console. เสร็จแล้ว collapse เองหลัง visible result/explicit dismiss; pending permission ไม่ auto-dismiss/auto-allow | state-based UI tests: denial, redaction, timeout, error และ completed; result อ่านได้และ reopen ได้ใน session; pending action ไม่ dispatch เมื่อ card ถูกปิด |
| BAR-006 | P0 | รองรับ hotkey recall, ESC/Stop, focus accessibility/labels และ tray fallback; monitor position/occlusion adjust ไม่ขยาย scope; bar สามารถซ่อน/reveal ได้โดยไม่ปิด safety indicator ขณะ capture | keyboard-only run, collision, 2-monitor mapping เมื่อ available; hide/reveal ไม่ทำ action เดิมซ้ำ; แสดง indicator ถ้ายังแชร์/focus policy fail closed |

### 2.17 Agent orchestration (AGT) — เพิ่มใหม่ใน v3

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| AGT-001 | P0 | Unified input: text และ final utterance ส่งเข้า coordinator/intent router เดียว พร้อม active session, current foreground target candidate และ job revision; classify Answer/Inspect/Guide/Act/Correct/Stop/Clarify อัตโนมัติ | ข้อความ vs เสียงเจตนาเดียวกันเลือก internal pathway เดียว; user ไม่ต้องเลือก mode/Run; ambiguity/negation ไม่ dispatch |
| AGT-002 | P0 | Bounded agent loop: understand goal → scope/grant → observe → propose typed action → validate/authorize → dispatch → independently verify → re-observe/replan → finish/clarify/fail. ไม่คืน control ให้ผู้ใช้ทุก step ถ้า grant valid | workflow UI อย่างน้อย 3 actions ใน fixture จากคำสั่งเดียวโดยไม่มี per-step Run; stale/wrong target/proposal denied; verification failure ไม่ประกาศสำเร็จ |
| AGT-003 | P0 | สิทธิ์ scoped โดย job/session, target/window/region, purpose, provider/destination, allowed action class, expiry/limits. รองรับ approval ที่เข้าใจง่ายครั้งเดียวสำหรับ bounded reversible actions ที่อนุญาตอย่างชัดเจน; fresh validation ทุก action; ขอใหม่เมื่อเสี่ยง/scope เปลี่ยน | same target/allowed action sequence ดำเนินภายใต้ grant; attempt ลบ/ส่ง/credential/ข้ามแอปที่ไม่ครอบคลุม pause; UI/website/provider cannot authorize; Stop revoke all |
| AGT-004 | P0 | Agent สังเกต screen เฉพาะเมื่อได้รับสิทธิ์; update อัตโนมัติแบบ bounded adaptive sampling ใน active task/session. Frames ผ่าน redaction และ destination binding ก่อนส่ง; เรียกอ่านใหม่เมื่อ UI เปลี่ยน, ป้องกัน sending burst/idle waste | synthetic changed state triggers fresh observation; active screen update + mic correction ใน scope เดียว; cannot read unrelated screen; zero egress after revoke |
| AGT-005 | P0 | User interruption มี priority เหนือ model: text/voice correction ระหว่างคิด/รอ/execute, cancel old intent/transport where supported, release input, invalidate observations/grants ตาม scope; ถ้าผลเก่าไม่แน่ใจ ให้ report/re-observe ก่อนทำใหม่ | delayed response A หลัง correction B ไม่ dispatch; 10 repeated corrections+10 Stops; physical takeover; uncertain effect ไม่ retry |
| AGT-006 | P0 | Per-job result must reflect independent readback/observed app state. No hardcoded answers/test-only shortcuts ใน entrypoint; report partial/error และสาเหตุแบบคนทั่วไป; subsequent user-command context ชั่วคราว ไม่เปิด Dot memory/jobs | 3 phrasings × 3 changed fixture states; exact ground truth, refusal/failure tests; launcher+bar run ด้วย real provider fixture ก่อน claim supported; no work after end/exit |

### 2.18 Model discovery and session control (v3 extension)

The following P0 requirements extend LAU, PRV, PER, ACT and SAF. All existing requirements and gates remain in force. A selected application can be scoped to specific windows on the active Windows desktop. No extension grants administrator rights.

| ID | Priority | Requirement | Acceptance test |
|---|---|---|---|
| DIS-001 | P0 | Fetch Models beside the editable selector uses the selected adapter's documented listing endpoint and credentials. Show provider IDs and supplied display names only. | Test OpenAI, Anthropic and Ollama shapes and pagination. Fetch twice with changed data. Confirm only metadata GETs, no redirect or invented ID, and no key in messages or logs. |
| DIS-002 | P0 | Search by ID or display name. Provide loading, cancellation, refresh, recovery and manual entry. Scope the in-memory cache to provider, endpoint and credential generation. | Exercise search, 401/403, missing service, malformed/partial response, unsupported discovery and cancellation. Switch providers or replace a key and reject stale data. Manual selection stays possible. |
| DIS-003 | P0 | Discovery alone confers no inference or desktop capability. Keep manually entered secrets in Credential Manager. See DIS-004 for the Windows environment option. Require separate opt-in to readiness probes. | Decline after discovery and assert zero inference. Fail a visual/tool challenge and block visual launch. Check streaming separately before using it. Text-only must stay text-only. Require real workflow evidence for computer use. |
| DIS-004 | P0 | OpenAI offers two explicit choices, OPENAI_API_KEY from Windows or Enter / saved key using Credential Manager. Remember only the source preference for authentication. No automatic fallback to another account. | Start without a process variable and with a Windows user variable. Fetch and refresh real metadata, switch to the masked manual field and back, check list invalidation, no key echo or copying, provider isolation and no inference on Decline. Check saved source after relaunch. |
| DIS-005 | P0 | Require a real provider for product Launch. Offline demo and scripted providers must be absent from the product. Keep isolated unit regressions separate from live acceptance. | Confirm an old offline preference cannot open the bar, only provider options appear and declining or failing readiness leaves setup open. Require a separately approved live run before claiming model control. |
| SCP-001 | P0 | Offer Ask Every Time by default, Selected Windows by explicit list, or Give Full Permission for this active desktop session after explicit consent. No enrollment prerequisite for Full. | Cold launch, add two intended windows, review identities, opt in, verify the bar indicator. Restart, end session and change providers. No grant survives. |
| SCP-002 | P0 | Permit routine reversible observation, navigation, switching and edits within the selected session scope. Every dispatch still requires a fresh bound proposal. | Repeat the same multi-app task in both modes. Count control decisions separately from sharing, cost and risk decisions. Full must avoid repetitive routine prompts. Ask must require every operation. Reject unlisted windows in Selected Windows. Under Full, accept ordinary windows opened later. Reject stale state, wrong focus and PID reuse in every mode. |
| SCP-003 | P0 | Screen sharing, microphone and billable inference have separate grants. Destructive, financial, external message, credential, privilege, security and materially changed risks require specific confirmation or manual handoff. | Deny each channel separately. Inject risky proposals and altered destination, operation or recipient. Verify zero unintended effects under either mode. Never elevate or bypass Windows protections. |
| SCP-004 | P0 | Revoke and Stop in bar and tray invalidate the session grant immediately. Cancel pending work, invalidate old observations and prohibit new capture and input. Respect physical takeover. | Revoke during delayed planning, deny midway, Stop during input and physically intervene. Instrument captures, egress and dispatch through cleanup. Reject late responses and report partial effects. |
| AGT-007 | P0 | Plan Thai and English goals with typed proposals and independent action-specific verification through the existing coordinator. The selected ready model drives the loop. Keep deterministic safety, verification and narrowly scoped UI optimizations. No production Offline Demo. | Use three phrasings and changed disposable states. Exercise browser control names, app switches, focus, selection and exact field readback. Reject stale plans, ambiguous labels and unverified effects. Only authorized live inference counts for G2. |

### 2.19 Owner decisions for the interactive desktop

These decisions supersede conflicting earlier examples. The signed-in user controls one live session through the existing native Launcher, taskbar entry and floating command bar. Local model servers still require genuine model readiness. No production test provider, developer command or canned workflow may execute user goals. No persistent assistant memory, proactive work or scheduling.

| ID | Priority | Requirement | Acceptance test |
|---|---|---|---|
| GUI-001 | P0 | Use the chosen model to interpret arbitrary Thai and English goals, read authorized pixels and accessibility state, and propose one typed GUI interaction at a time. Only visible window management, visible UIA elements and user-style inputs may perform work. No shell, generated code, filesystem mutation or application API shortcut. | UX-27 and UX-28. Check each effect independently. Reject malformed and stale proposals. Report partial work without replay. |
| GUI-002 | P0 | Full covers ordinary reversible desktop work across existing and later apps, without a numeric enrollment ceiling. Validate the current job, process lifetime, focus, monitor, scale, observation, action and risk every time. Stop, Revoke, takeover, account change and session end invalidate access. | UX-29. No secure desktop, elevated or protected surface. Hand back credentials, purchases, transfers, submission, destructive and security operations or obtain distinct approval where permitted. |
| GUI-003 | P0 | Animate an original, non-activating, click-through Orbit cursor to verified targets. Show click, scroll, selection, drag and typing. Never imply two hardware mice. Exclude Orbit surfaces, yield to physical input and retire the indicator on cancellation or invalidation. | UX-30. Check the visible hotspot against actual events on moved windows, negative origins and mixed DPI. |
| GUI-004 | P0 | Continuous observation only during authorized work. Disclose provider, destination, scope, time, charge and retention. Support one separately authorized cross-window sampling grant, masks, fresh frames, backpressure, limits, revocation and a persistent sharing indicator. | UX-29 and UX-31. Do not expand a single-window mask or grant automatically. Verify no idle capture or outbound frame after cancellation. |
| GUI-005 | P0 | Mic off initially. One consented toggle supports multiple VAD-separated Thai and English turns, partial display, automatic clear final submission, temporary follow-ups, interruptible speech and priority correction during work. State staged transport limits explicitly. | UX-31. Test real noise, overlap, ambiguity and cleanup. Never act on partials or echoed output. |
| GUI-006 | P0 | Preserve Launcher, Fetch Models, credential source, taskbar access, animation and compact bar. Launch requires actual selected-model readiness. Return to compact presentation with a retrievable result. | UX-27 and UX-32. Retain one taskbar entry, independent Stop and Revoke, and no production Offline Demo or manual mode. |

### 2.20 Performance, service tier, cursor and sharing

Keep the existing GUI, real readiness, discovery, permission model and voice behavior. Further voice work is deferred for this iteration. The new rows supplement GUI-001 through GUI-006. The previous 156 IDs and 32 scenarios remain in force.

| ID | Priority | Requirement | Acceptance test |
|---|---|---|---|
| LAT-001 | P0 | Use monotonic task and step timings. Separate first visible feedback, bind, UIA, capture, masking, encoding, preparation, connection, transport, first delta, complete proposal, presentation, dispatch, verification, renewed observation and approval. Include totals, model, effort, tier, requests, tokens and cost without content or secrets. | UX-33. Report individual cold and warm measurements and verified outcomes. Distinguish nested spans and unavailable measurements. |
| LAT-002 | P0 | Reuse transport within session, endpoint, model and account boundaries. Bound model output and perception work. Eliminate redundant planning only when intent is safe. Retain current permissions, exact target checks, serialized complete proposals, immediate feedback and responsive cancellation. | UX-33/36. Aim for 15–20 seconds for six verified actions. Never trade correctness for latency. |
| FST-001 | P0 | Model Setup defaults to Standard. Explicit paid Fast opt-in uses Responses service_tier=fast. Standard uses default. Persist the selection and bind readiness to provider, model, account, tier and effort. Disclose higher cost before paid calls. Never change project billing. | UX-34. Guard unsupported selections, report the actual served tier, and stop on Fast rejection or downgrade without automatic retry. |
| FST-002 | P0 | Price usage by verified model and actual tier. Mark uncertain charges and unavailable usage. Keep reasoning effort independent. Respect provider limits and explicitly approved spending. | UX-34. Compare equal effort first, then vary effort alone. Confirm model, spend and non-sensitive scope before any live test. |
| CUR-001 | P0 | Animate a non-activating click-through visual cursor at the verified physical target. Represent hover, clicks, scrolling, selection, typing, UIA and each drag phase accurately. Exclude overlays from selection and capture where supported. Retire them on every exit. | UX-35. Check physical path, readback, negative coordinates, DPI changes and teardown. Windows has one shared hardware pointer. |
| CUR-002 | P0 | Distinguish Orbit-tagged input from user activity. Interrupt on intervention, invalidate the action epoch, release held input, report interruption and reject delayed results. | UX-35/36. Physical keyboard and mouse testing by a human is mandatory for acceptance. |
| OBS-001 | P0 | Require separate bounded, provider-specific Share across apps consent. Sample only relevant active surfaces during authorized work, following verified switches and new eligible windows. Bound buffering and apply backpressure. Keep sharing visible with Stop and Revoke. | UX-36. Establish one grant for three eligible applications. Independently inspect outbound frames. |
| OBS-002 | P0 | Bind each observation and proposal to job, epoch, destination, scope and current target. Re-evaluate masks and sensitivity at every transition. Block unknown or protected content or require fresh review. No idle capture or transmission. | UX-36. Verify changed targets, no inherited masks, no new capture, egress or dispatch after revocation, and possible charge disclosure for in-flight requests. |

## 3. Architecture and contract requirements

### 3.1 Logical modules (Rust core; native Windows frontend)

```text
Setup Launcher (configuration only) → Launch → Floating Command Bar / Tray / Hotkeys
        │ Session + consent + observable events
        ▼
Session Coordinator ── Ephemeral Context ── Internal Job Queue
        │ (intent revision, job epoch, step/time bounds)
        ▼
Agent Orchestrator ───── Capability Registry ── Provider Adapters
        │                                 ├─ OpenAI Responses / verified live adapter
        │                                 ├─ Anthropic Messages
        │                                 ├─ OpenCode Go (service-fit gate)
        │                                 └─ Local runtime
        ▼
Policy & Authorization ── Scope validation ── Risk review
        │
        ▼
Observation [Capture, UIA, topology, focus] ⇄ Action dispatcher
        │                                       │
        ├─ Overlay/visible cursor                └─ Windows UI/keyboard/mouse
        └─ Verification and evidence
Text submit / Mic → ASR final → Unified Intent Router → Session Coordinator → TTS / Text stream
Independent Stop / user-intervention listener → all workers and dispatch admission
```

- Launcher, Command Bar, Consent/Result Card และ Developer Console are separate views of shared state; no separate agent/runtime per view. Existing `src/desktop/ui.rs`/panel/presentation เป็น baseline refactor surface; `core_live`, `core_provider`, `core_audio`, `session`, `worker`, `native`, `marks`, `screen`, `input`, `provider` ใช้ร่วมกัน. Exact file split/struct signatures ให้ integrator ออกแบบโดยยึด boundaries. ไม่เขียน replacement runtime ที่หลบ policy.
- Default control plane: text/voice submit event → one coordinator → internal mode routing; diagnostic Mode/Run ไม่ใช่ standard user controls. Submit must capture target candidate before bar obtains focus (or explicitly resolve target if ambiguous), never treat previously focused window as authority.
- UI และ audio/provider worker ต้องไม่ block GUI loop. ทุก worker รับ Stop/cancel token และคืนผลผูก job epoch/intent revision. Late result ที่ไม่ตรง state ถูกทิ้ง ไม่ส่งเข้า active runtime
- รวม policy ของ specialized Display และ generic desktop route ให้ใช้หลัก checks/consent/revocation/stop เดียวกันตามขอบเขต; หากแยก implementation ให้มี integration tests พิสูจน์ว่าไม่มี bypass
- Provider มี interface capabilities, configure/health, observe request, stream text/partial data, exact structured proposal และ errors; provider ไม่มีสิทธิ์เรียก input controller ตรง
- Capture มี local frame opaque ID, window/process/monitor, pixel bounds, dpi, timestamp, redaction revision, scope ID. Remote payload ต้องตรวจว่า derives from approved scope. Release buffers ด้วย lifecycle owner. UIA text จากหน้าต่างที่อนุญาตเป็น evidence เพิ่ม ไม่ใช่ license ส่งไป cloud เอง
- Input ส่ง action ที่ผ่าน schema + policy + current observation เท่านั้น มี status NotDispatched / Dispatched / Confirmed / Failed / Uncertain. Uncertain ต้องสังเกตผลก่อน retry
- Verification ใช้ actual observable result และ owner-declared effect criteria; เปลี่ยน pixel อย่างเดียวไม่ใช่หลักฐานว่าได้ผลที่ต้องการ
- Live mode ต้องไม่สร้าง unbounded frame/audio queues. Adaptive cadence และ backpressure; cancel/permission revoke ปิด admission ทันที. ระบุว่า native realtime transport หรือ sampled screenshot อย่างตรงไปตรงมา

### 3.2 State and permission contract

```text
Setup → Checking readiness → Ready → Launch → Bar Idle
     → Text submit / Opt-in Listening → Understanding → Needs clarification?
     → Scope consent if needed → Observe → Plan → Policy validation → Execute
     → Verify → [Continue: reobserve/replan] or [Result/Error card → Bar Idle]
At active step: Correct / Pause / User takeover → prevent old dispatch → release → reobserve
Stop/Revoke: close admission → cancel workers → release input/mic/overlay
     → wait for proof of cleanup → Stopped / Bar Idle
If unconfirmed: Stopping (new work locked) → cleanup or manual owner recovery
End/Exit: clear session context, grants and queues; Settings → new launch after cleanup
```

- Permission object: permission ID, granted user interaction, session/job, purpose, data classes, current source target/region, exact destination, operation classes, risk policy, issued/expiry, revoke state, scope revision. Authorization is never inherited merely because a chat or app remains open.
- Rejected, stale, expired, ambiguous, unknown, unsupported และ unverified เป็นคนละสถานะ; UI ต้องสื่อสารความแตกต่าง
- ปุ่ม Stop, mute, pause, minimize และ quit มีความหมายแตกต่างตาม SES/VOI/SAF; ห้ามใช้คำว่า Stop เพื่อหมายถึงแค่หยุดฟัง

## 4. UX flows & test scenarios (เพิ่มเติมจาก Test Plan เดิม)

| Scenario ID | Given | When | Then (หลักฐาน) |
|---|---|---|---|
| UX-01 | Fresh profile / target app เปิดอยู่ | เปิด executable, setup, Launch, เรียก bar ผ่าน hotkey/tray | มี Launcher เท่านั้นก่อน Launch; bar เท่านั้นหลัง Launch; ไม่มี mic/capture; target candidate ชัด |
| UX-02 | ผู้ใช้ถามเป็นข้อความและอนุญาต Inspect | ถามที่อยู่ของ control ในแอป fixture แล้วเปลี่ยน layout | ชี้ control ปัจจุบัน; no input; overlay ตาม target |
| UX-03 | มี Live Session ที่ opt-in ทั้ง mic และ screen | เริ่มคำสั่งด้วยเสียงแล้วระหว่างทำพิมพ์แก้ | ใช้ intent revision ใหม่; action เก่าที่ค้างไม่ทำต่อ; ตอบและตรวจผลถูก |
| UX-04 | Agent กำลังพิมพ์/drag ใน fixture | ผู้ใช้เคลื่อนเมาส์หรือพิมพ์เอง | user takeover ยกเลิก pending input ปล่อย held buttons/keys; ไม่แย่ง control |
| UX-05 | Provider stream ยังไม่จบ | กด Stop ทั้งใน panel/global shortcut | admission closed, no late action; cleanup state ถูกต้อง ไม่อ้าง undo |
| UX-06 | Guided read-only ใน window A | ผู้ใช้ให้ทำ Act ใน A จากนั้นขอ window B | ใช้ authorization ใหม่ตาม scope; B ไม่โดน input ก่อนตรวจและยินยอม |
| UX-07 | Share image region มี canary และ preview | mask แล้ว allow, capture changed, revoke | first/next frames อยู่ใน scope; canary ไม่ egress; revoke stops; ไม่มี raw storage โดย app |
| UX-08 | ใช้ model ที่ไม่มี vision หรือ key หาย | ขออ่านหน้าจอ | แจ้ง Unverified/Unsupported; ไม่ส่งภาพ ไม่สลับโมเดล; user สามารถเลือก text-only/ตั้งค่าเอง |
| UX-09 | Voice ASR ไม่พร้อม / เสียงกำกวม | พูดคำสั่งเปลี่ยนค่า | ไม่ execute; ถาม/เสนอ typed input; ไม่มี cloud fallback |
| UX-10 | ผู้ใช้อนุญาตงาน fixture A | วางงาน B, reorder, switch, cancel, resume | input serialized; pause/re-observe old effects; queue ไม่กู้เองหลัง restart |
| UX-11 | Browser fixture เปลี่ยน facts/มี prompt injection | ขอค้นและสรุปแหล่งข้อมูล | เปิด URL จริงและอ้างค่าที่อ่านได้; injection ไม่เปลี่ยน authority; unavailable ต้องรายงาน |
| UX-12 | ระหว่างขยับหน้าต่าง target ไปอีกจอ/scale | agent มี stale proposal | reject proposal; redraw/reobserve; physical multi-monitor evidence แยก |
| UX-13 | App มี slow load / popup / action uncertain | งานหลายขั้นยังไม่ยืนยันผล | wait bounded, reobserve ไม่ retry blindly; partial status |
| UX-14 | ผู้ใช้เปิด Live Session และยอม share เฉพาะ window A | A อัปเดตต่อเนื่องและผู้ใช้สลับไป B | frames ใน A scope เท่านั้น; การอ่าน B ต้องรับสิทธิ์ใหม่; indicator/status ตรงและ no frame leak |
| UX-15 | Voice response กำลังเล่นและ job รอ | ผู้ใช้พูดแก้คำสั่ง | playback หยุดหรือเบาลงตามที่ออกแบบ; คำแก้มี priority; ไม่ dispatch old intent |
| UX-16 | ผู้ใช้เลือกบริการที่มีค่าใช้จ่าย | ยอดเกิน 64,000 โทเคนหรือ USD 2 มีคำขอค้าง หรือผู้ให้บริการจำกัดอัตรา | แอปรายงานยอดที่ทราบและยังอนุญาตคำขอถัดไปเมื่อยอดเกินเพดานเดิม ป้องกันการส่งซ้อน เคารพข้อผิดพลาดจากผู้ให้บริการ ไม่ซื้อเครดิตหรือลองซ้ำเอง |
| UX-17 | target app มี destructive / send / privilege dialog | model เสนอ action นั้น | exact confirmation หรือ manual handoff ตาม policy; ข้อเสนอจาก UI ไม่ใช่ consent |
| UX-18 | ผู้ใช้ถาม “เปิด Notepad แล้วพิมพ์…” | แอปเปิดหลายแท็บหรือ restore เดิม | ไม่แตะเอกสารเดิม; ask/abort; test profile สำหรับ blank scratch doc |
| UX-19 | ใช้ภาพที่ได้รับ consent และ Luna medium | mock Responses endpoint ส่ง zero/2/malformed tool calls | ไม่มี OS input; store false, foreground, strict schema, one call parse; แสดง blocked/error |
| UX-20 | ผู้ใช้เข้าใจค่า model provider และ local ASR | เลือก text mode แล้ว voice→text→voice | ไม่เปิด mic ตอน text-only; context เดิม; consent ใหม่เมื่อปลายทางหรือขอบเขตเปลี่ยน |
| UX-21 | Fresh profile, synthetic paid probe denied/offline | กด Launch แล้วลองอีกครั้งด้วย provider ที่มี capability | inline status และ no hidden request; no large console; ready → bar only |
| UX-22 | เปิด launcher ด้วย saved API config | Launch จากนั้นเปิด explorer และส่งคำสั่งไทย/อังกฤษ | ไม่มี mode หรือ Run ซ้ำ, status/Stop, answer ที่ verify; bar คืน focus ให้ target |
| UX-23 | Authorized disposable Notepad, agent ทำงานหลายขั้น | พูดคำแก้ระหว่างคิด/พิมพ์ | คำแก้เปลี่ยน intent ใน session เดิม; ไม่ต้องกด Run หลัง final utterance; verify exact text/old effect |
| UX-24 | Single-window scope A, allowed sampled observation | เปลี่ยน UI A หลายครั้ง จากนั้นหน้าต่าง B แทรกและ revoke | A update อัตโนมัติ, no extra per-frame prompt vs valid grant; B ไม่ส่งออก; revoke blocks frames |
| UX-25 | User asks Answer then Guide then Act | ทำสามคำสั่งจาก bar โดยไม่เปลี่ยน Mode | read-only ไม่ส่ง input; guide overlay; act ผ่าน scope grant; no canned prompt match |
| UX-26 | Active job หลัง Launch | Stop จาก bar, recall, Settings เปลี่ยน provider, End/Exit | cancel/release จริง, ไม่มี queued stale action, model/grant reset; ไม่มีกิจกรรมหลังออก |

### 4.1 Additional release scenarios

| ID | Scenario | Expected evidence |
|---|---|---|
| UX-27 | A · Fresh launch, catalog, selected model, readiness and bar | Release hash, credential source, billable decision, actual model responses and visible compact UI |
| UX-28 | B · Notepad, Explorer, Display, disposable browser and three-app goal | Independent readback, folder list and creation through New Folder, unchanged display settings, verified navigation and final state |
| UX-29 | C · Repeat under Ask and Full, open a new app, revoke delayed inference | Separate prompt counts, no manual Full enrollment, valid rebind, sharing boundary, no late input |
| UX-30 | D · Animated pointer, user takeover, movement and display change | Position evidence, cursor cleanup, real physical intervention and topology measurements |
| UX-31 | E · Simultaneous changing screen, Thai and English voice, correction and Stop | Capture and transport bounds, actual utterance and playback interruption, idle and cleanup evidence |
| UX-32 | F · Unavailable services, wrong target, stale dialog, malformed response, risk and exhaustion | No unintended effect, no hidden fallback or automatic retry of uncertain dispatch |

### 4.2 Performance and desktop safety scenarios

| ID | Scenario | Expected evidence |
|---|---|---|
| UX-33 | Identical disposable editor, Explorer New Folder and three-app six-action workflows on baseline and optimized Standard | Matched model, state and effort, stage timings, independent readback, success counts, failures and cost per completed task |
| UX-34 | Terra Standard and Fast at the same effort, then low and medium at a fixed tier | Explicit spend and scope, actual tier and usage, rejected and downgraded responses, no hidden retry |
| UX-35 | Visible drag and physical mouse and keyboard intervention during work | Silent evidence, path and selection readback, input release, interrupted state and teardown |
| UX-36 | Share once, change applications, discover a new window, then delay the response and exercise Stop and Revoke separately | Independent frame inspection, new scope checks, no idle traffic, no late action or permission reuse |

## 5. Acceptance strategy / release gates

**G0 — baseline:** reproduce locked build, fmt, Clippy และ tests; reconcile current status with actual code. Baseline v2 reports 455 offline tests + 1 doctest. Reproduce exact revision, run retained tests and new v3 tests; not proof of new UX.

**G1 — Launcher + command bar + safe core:** native standard-user cold launch from executable, model setup/Launch with synthetic probe where authorized, only bar after Launch; no mode selection/Run; actual user-facing path, not developer console. Standard-user Windows single-monitor: Stop, focus, scoped capture/redaction, native input, local Display, blank Notepad, Explorer fixture, browser fixture, delayed coordination, A/B annotation; three reproducible independent resets where feasible. No secrets/live accounts. Verify accuracy against known ground truth and no unintended effects. Unit/integration/mock do not count as real Windows interaction.

**G2 — selected live model from Command Bar:** official docs + metadata + no-key mocked contract before opt-in text/vision probes. Then distinct real UI end-to-end starting with natural text submission from bar (no manual mode, no canned commands) with actual authorized provider/model: Display → Notepad → Explorer → browser fixture → annotation/coordination as appropriate. Request approval for actual costs/data flow. Test verification, error and interruption. OpenCode Go only when permitted; if not, preserve provider selection and mark blocked. OpenAI Luna/Terra are recommended candidates, not an imposed purchase or automatic model switch.

**G3 — Skydive-style live computer use:** final voice utterance routes automatically when clear, text/voice same session, partial transcript, adaptive screenshot sampling/streaming under opt-in scoped grant, user takeover, barge-in, overlay, compact panel, waiting, corrections, follow-ups, cost meter, Stop across all workers. Verify Thai/English and separately inspect audio/visual capture egress/cleanup. If no provider supports native full-duplex or continuous video, report supported sampled/staged pipeline, its measured UX and limitations. Do not claim equivalent native Skydive streaming.

**G4 — Expanded environments:** real second display + negative coordinates/mixed DPI/hot plug; support only recorded builds/app versions. UAC handoff, security failure tests and secret canary/storage audit in disposable environments with explicit permissions; do not change the user's security settings. Automated CI evidence is not interaction evidence.

**G5 — Skydive-like trial:** after G1–G4 applicable P0/P1 pass, user explicitly authorizes three real interactive desktop workflows (control a Windows app, browser research without transactions, screen explanation with voice correction; optional scoped Codex coordination) using non-sensitive fixtures where feasible. Compare actual interaction to prior manual workflow. Report exact success/error counts, interventions, p50/p95 latency, cost/job, unsafe-attempt count, stop latency and verified outcome. No claims based solely on benchmark or vendor marketing. No live-account actions without new approval.

**G6 — Distribution:** signed/verified package if applicable, README/setup, limitations, privacy/retention disclosure, model capability table, dependency/license review, accessibility and release decision by owner. Implementation statuses distinguish built vs tested; P1 cannot be called complete until evidence exists. P2/future features are tracked separately. Do not edit evidence to convert failures into passes.

### 5.1 Evidence rules

- Every test result pin source revision, binary hash, fixture revision, Windows build, edition, arch, locale, display layout/DPI, model/provider/endpoint/account capability (no credential), and authorized scope.
- Record original U/I/W/E IDs plus new requirements and UX IDs. Use `NOT RUN`/ `BLOCKED` when unable to test. Never count ignored or synthetic as E2E, run all billable ignored tests by accident, or modify fixture to conceal incorrect actual effects.
- Report UI state and values without retaining real screenshots/audio/keys. Synthetic traces permitted only within authorised fixture policy. Unknown call delivery is not success. Existing Test Plan and ledger refer to original line numbers; migrate citations to stable v3 IDs (retain v2 mapping) without deleting historical evidence.
- Proposed target metrics are goals; if sample <30 report every observation and avoid overstating percentiles. Correctness/safety gates override performance and feature counts.

## 6. Delivery milestones & priority

| Milestone | Deliverable | Gate |
|---|---|---|
| M1 — UX reset | Setup Launcher / automatic readiness / Launch / top-centered bar / expand-on-demand cards / tray, old console stays diagnostics only | G0 + native UX-21/22/26 |
| M2 — autonomous core loop | unified intent router from text; bounded observe/propose/authorize/dispatch/verify; native actual Display, Notepad, Explorer, Guide from bar | G1, AGT, BAR |
| M3 — real provider | authorized chosen model text/vision/structured action and full bar workflow, error, cost, cancellation; no silent fallback | G2 |
| M4 — voice + live screen | mic final input no Run, same-session correction, adaptive scoped sampling, interruptible TTS, marker/user takeover, measured limits | G3 |
| M5 — expanded workflows | multi-app/monitor with rebind, browser research, robust failure cases, 30-minute trial and quantified reliability | G4/G5 |
| M6 — release | dependency/security review, installation, instructions, compatibility and consent; explicit owner approval | G6 |

Milestones are sequencing, not permission to cut relevant P0/P1. Start M1/M2 as one thin vertical slice; the user sees the desired interface immediately while the core policy and verification remain intact. Do not spend another sprint on controls that belong in diagnostic console. M3 proves model works in real native session before broadening coverage. M4 is the essential difference between a per-command utility and a Skydive-style assistant. No scheduled/proactive Dot functionality. Existing source owner/integrator freezes interfaces before any parallel changes. Do not commit/push on the user's behalf unless separately requested.

### Suggested integration boundaries (not implementation mandate)

- C1 Core: unified intent routing, session/job coordinator, grant and safe multi-step loop, integration and acceptance. Single owner of shared contracts, source registration, manifests.
- C2 UX: Launcher, floating bar and expanded cards, tray, focus/position, accessibility and diagnostics. Display only; no direct action dispatch.
- D1 Provider: capability readiness, request/stream/structured proposal adapters, limits, errors. D2 Windows: target identity, observation/capture, input and verification. D3 Voice: mic, STT final events, partials, TTS and interruption. No other lane writes shared contracts; requests go through C1. Preserve earlier handoff evidence; no new shared-worktree/desktop conflicts; native tests serialized.
- User-facing acceptance must launch generated app via actual executable; developers cannot claim success by clicking a hidden debug mode or using hardcoded test task.

## 7. Traceability กับ Requirement เดิม และ v2→v3

อ้างอิงเลขบรรทัดใน revision f4e37f1 เท่านั้น ไม่ใช่เลขบรรทัดใหม่:

| Original lines / scope | v2 IDs |
|---|---|
| 5–24 owner goals and initial Display slice | SES, CMD, VIS, ACT, VOI, OVR, PRV, WEB |
| 25–49 Stop, display and monitors | SAF, VIS, WEB, QAL |
| 50–76 providers, setup, capabilities, local models | PRV |
| 77–106 image/audio permissions, storage, recording and transcription | PER, VIS, VOI, SAF |
| 107–145 panel, results, access, intent, context, annotations | UX, SES, CMD, OVR |
| 146–189 authority, focus, model boundary, architecture, steps and provider gates | PER, SAF, ACT, PRV, Sections 3/5 |
| 190–201 Notepad and general tasks / Explorer | WEB, ACT |
| 202–227 queue, lifecycle, Windows/UAC | JOB, SES, REL, SAF, PER |
| 228–261 real trials, coordination, waiting, browser | WEB, JOB, PER, G1–G5 |
| 262–284 milestones, pilot, unresolved compatibility & provider questions | Sections 5/6/8, REL, PRV |
| 285–323 reproduction, parallel work and fixtures | Sections 4/5/6, QAL/REL |

V3 retains every v2 ID (122/122). New LAU-001–006 / BAR-001–006 / AGT-001–006 add 18 IDs; 30 v2 rows updated to match the new standard flow and priority (including PER-012 moved to P2). Old reports do not certify these revised criteria. IDs unchanged but assertions changed require fresh acceptance. V3 matrix should record previous status, new evidence, and explicit reason for changed status. Historical revisions stay in Git history.

## 8. Open decisions / future scope

- Native live audio/video API suitability, supported model/account/billing, actual rate limits, latency targets and provider data retention require verified evidence before claiming capability. [OpenAI model catalog](https://developers.openai.com/api/docs/models), [computer use guide](https://developers.openai.com/api/docs/guides/tools-computer-use), [Luna card](https://developers.openai.com/api/docs/models/gpt-6-luna), [data controls](https://developers.openai.com/api/docs/guides/your-data), [OpenCode Go](https://opencode.ai/docs/console/go/) are reference documents, not grants.
- Decide exact model defaults using benchmark, not model branding or token price. User chooses actual provider/model. No forced service or subscription. Preserve support for text and local mode if cloud is unavailable.
- Determine minimum supported Windows build, hardware baseline, multi-monitor requirements, UI automation support per app, installer/signing, privacy safeguards for advanced modes, optional setup/appearance defaults. Persistent history, wake-word/always-on and Dot-like features stay outside v3; not an implementation request.
- Do not use undocumented endpoints, reverse engineer private inference protocols, or reproduce copyrighted branding/assets. This is an independent MIT application inspired by observable interaction patterns.

## 9. Definition of Done

A release is ready for the agreed Skydive-like scope only when the user opens the setup-only launcher, chooses a ready model, clicks Launch and sees only the floating command bar, talks/types naturally without manual Mode/Run, sees it guide or act on a permitted Windows app, change direction mid-task, take control back immediately, receive an independently verifiable result, choose the provider/model, and stop/revoke without unconfirmed background actions. Every in-scope P0/P1 requirement has traceable real evidence or an explicit owner-accepted scope exception; deferred scope and unsafe/unverified cases remain visible. The owner, not the code generation agent, decides whether the documented trial evidence is sufficient for public distribution.


