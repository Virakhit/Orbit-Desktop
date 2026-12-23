# Orbit Desktop — Software Requirements Specification (SRS) v2

**ปรับปรุง:** 23 ธันวาคม 2569 | **กลุ่มเป้าหมาย:** Windows 11 x64 | **ภาษา:** Rust | **License:** MIT

## 0. สถานะเอกสารและวิธีใช้

- เอกสารนี้เป็น Requirement รุ่นใหม่สำหรับการพัฒนา Orbit Desktop ให้มีประสบการณ์ใช้งานใกล้เคียง Skydive โดยเน้นผลลัพธ์ที่ผู้ใช้สัมผัสได้ ไม่ใช่การคัดลอกหน้าตา แบรนด์ ระบบภายใน หรือรับประกันความเร็วเท่าบริการของ OpenAI
- เป้าหมายที่เจ้าของยืนยัน: ผู้ช่วย Windows แบบ Desktop Agent ใช้ Rust, รับข้อความและเสียง, ดูจอ, ลงมือผ่าน UI, ตรวจผล, รับคำสั่งแก้/หยุด, วาดประกอบบนหน้าจอ และเลือกผู้ให้บริการ/โมเดลได้เอง
- Requirement เดิมเก็บใน [revision f4e37f1](https://github.com/Virakhit/Orbit-Desktop/blob/f4e37f1122369abc03e4154d1392888388142435/REQUIREMENTS.md) เพื่อใช้เทียบกับ ledger และ Test Plan รุ่นเดิม ไม่ลบเกณฑ์ทดสอบเดิมหรือหลักฐานที่เคยบันทึกไว้
- Requirement ที่ขยายเป็น v2 และค่าตัวเลขด้าน performance คือข้อเสนอเชิงออกแบบสำหรับเจ้าของรีวิว ไม่ใช่หลักฐานว่าพัฒนาแล้ว หรือคำยืนยันว่าได้อนุมัติทุกค่าตั้ง ผู้พัฒนาต้องรายงานความคลาดเคลื่อน ไม่แก้สเปกเพียงเพื่อให้ผ่านการทดสอบ
- Priority: **P0** = จำเป็นสำหรับรุ่นทดลองพื้นฐานที่ใช้งานปลอดภัย, **P1** = จำเป็นสำหรับ Skydive-like experience, **P2** = ขยายภายหลังเมื่อมีเหตุผล/หลักฐาน ไม่หมายความว่า P1 ตัดทิ้งได้จากเป้าหมาย v2
- แต่ละ ID ต้องมี test case และสถานะเป็น IMPLEMENTED+VERIFIED / PARTIAL / MOCK ONLY / BLOCKED / NOT IMPLEMENTED / DEFERRED รวมเงื่อนไขและหลักฐานจริงตามคู่ provider/model และสภาพแวดล้อม ห้ามใช้จำนวนเทสต์อย่างเดียวแทนความพร้อมผลิตภัณฑ์
- **Baseline f4e37f1:** มี GUI, panel, overlay, bounded editor/scroll, provider adapters, audio paths, queue และ global Stop; local Display/fixture ผ่านตามรายงาน แต่ live inference, ASR, Notepad จริง, multi-monitor, และสถานการณ์ Skydive ยังไม่ผ่านครบ ดู [ACCEPTANCE.md](docs/ACCEPTANCE.md) และ [REQUIREMENT_STATUS.md](docs/REQUIREMENT_STATUS.md) ณ revision เดิม ข้อมูลนี้เป็นหลักฐานที่ repo บันทึก ไม่ใช่การทดสอบซ้ำของเอกสารนี้

## 1. Product vision และประสบการณ์เป้าหมาย

Orbit คือผู้ช่วยที่อยู่ข้างผู้ใช้ขณะใช้คอมพิวเตอร์ ไม่ใช่ chatbot ที่เพียงบอกวิธีทำ และไม่ใช่ RPA ที่รันเฉพาะคำสั่งตายตัว

**Core interaction:** เปิดแผงจากแอปใดก็ได้ → พูดหรือพิมพ์ → เลือกขอบเขตที่อนุญาต → Orbit เข้าใจสิ่งที่เห็น → ตอบ/ชี้/ลงมือ → ผู้ใช้แทรกหรือแก้ทิศทางได้ → ตรวจผล → ตอบสั้นบนจอหรือเสียง → ทำงานถัดไปในบริบทเดิม

**Skydive reference:** [Meet Skydive](https://openai.com/index/meet-skydive/) และ [Using Skydive on Mac and Windows](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows) ตรวจ 23 ธันวาคม 2569 อธิบายการใช้เสียงและข้อความใน session เดียว การควบคุมโปรแกรมแบบต่อเนื่อง การวาดบนจอ การปรับความเร็ว การแทรกแซง และการหยุด Orbit ต้องเทียบพฤติกรรมเหล่านี้ด้วย testable criteria ของตนเอง โดยไม่อนุมานว่า API สาธารณะเข้าถึง inference stack/streaming แบบเดียวกับ Skydive

### 1.1 รูปแบบการทำงาน (Mode)

| Mode | ประสบการณ์ผู้ใช้ | ขอบเขตการทำงาน |
|---|---|---|
| Ask | ถามบนข้อความ | ไม่อ่านหน้าจอ/ไมค์โดยอัตโนมัติ |
| Inspect | ถามเรื่องที่เห็น | อ่านเฉพาะขอบเขตที่อนุญาต ไม่ส่งอินพุต |
| Guide | ให้ชี้/อธิบายวิธีทำ | วาดเหนือจอ ไม่คลิก/พิมพ์แทน |
| Act | ให้ลงมือทำงานผ่าน UI | ส่ง action ที่ผ่าน policy ทีละขั้นและตรวจผล |
| Live Collaborate | สนทนา ดูจอ และปรับทิศทางระหว่างทำงาน | รวม Ask/Inspect/Guide/Act ใน session ที่ผู้ใช้เปิดเอง พร้อมแสดงสิทธิ์ปัจจุบันและแยก approval ตามความเสี่ยง |

Mode อาจเกิดจากเจตนาที่ตีความได้ชัด ไม่บังคับให้เลือกทุกครั้ง แต่การเลื่อนจาก Guide/Inspect ไป Act หรือการขยาย scope ต้องได้รับสิทธิ์ที่เหมาะสมก่อนลงมือ Mode และสิทธิ์ไม่ใช่สิ่งเดียวกัน

### 1.2 ตัวอย่างการใช้งานสำคัญ

- **เรียนรู้:** “จะตั้ง Dark Mode ยังไง” → ชี้สวิตช์บนหน้าจอจริง → “ทำให้หน่อย” → ตรวจสิทธิ์ เปลี่ยนเฉพาะค่าที่อนุญาต ตรวจ UI และรายงาน → “กลับเหมือนเดิม” ต้องตรวจค่าปัจจุบันและขอบเขตใหม่
- **ทำงานร่วมกัน:** “พิมพ์ข้อความนี้ใน Notepad แล้วจัดบรรทัด” → แสดง cursor/สถานะขณะทำ → ผู้ใช้พูดแทรกให้เปลี่ยนคำ → ยกเลิก action ที่ยังไม่เริ่มและ replanning → ตรวจข้อความจริง ไม่บันทึกโดยอัตโนมัติ
- **ค้นข้อมูล:** “หา NVDA ประกาศงบล่าสุดและสรุปให้หน่อย” → เปิดเว็บที่อนุญาต กดอ่าน primary source ผ่าน UI → สรุปวันที่และลิงก์ → ไม่ล็อกอินบัญชีลงทุนหรือซื้อขาย
- **ประสานงาน:** “ดู Codex ว่าถามอะไร ถ้าเป็นคำถามใน scope นี้ตอบได้เลย” → รออ่านสถานะอย่างปลอดภัย → ตอบเฉพาะขอบเขตและปลายทางที่ได้รับสิทธิ์ → รออนุมัติเมื่อคำถามจะเปลี่ยน scope/ค่าใช้จ่าย/สิทธิ์ → ตรวจว่าผลถูกส่งจริง
- **ทำงานพร้อมผู้ใช้:** “ชี้ตรงนี้ให้หน่อย แล้วไปช่วยดูอีกหน้าต่าง” → ถ้าผู้ใช้ขยับเมาส์ Orbit หยุดส่ง input ทันที → ผู้ใช้เลือกหน้าต่างใหม่และอนุญาต scope → ตรวจภาพใหม่แล้วจึงทำต่อ

### 1.3 ขอบเขตที่ไม่ใช่เป้าหมายรุ่นแรก

ไม่ตั้งเป้าแทนทุกแอปและทุกระบบปฏิบัติการทันที, ไม่ปลอม API/บัญชี ChatGPT, ไม่ใช้การ scrape chat เป็น API, ไม่ควบคุม UAC/secure desktop, ไม่ใช้ shell/script ทั่วไปแทน UI, ไม่ดึงข้อมูลลับหรือบันทึกภาพ/เสียงอัตโนมัติ, ไม่ทำธุรกรรมการเงินที่มีผลสูงแทนผู้ใช้, ไม่รับประกันความเร็ว Skydive โดยไม่มี benchmark, ไม่แจก installer/public release อัตโนมัติ, ไม่บังคับ subscription หรือ provider เดียว

## 2. Functional requirements — เกณฑ์ละเอียดรายความสามารถ

แต่ละรายการประกอบด้วย ID, Priority, พฤติกรรมที่ต้องการ และ acceptance ที่สังเกตได้ การทดสอบที่เกี่ยวข้องต้องใช้ fixture และสิทธิ์จริงตาม Section 5

### 2.1 Session, lifecycle และ launch

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| SES-001 | P0 | เปิดแอปจาก executable/tray/keyboard shortcut ที่ปรับได้; เริ่ม Idle โดยไมค์, capture และการส่งข้อมูลปิด | เปิดแอปและเรียก panel ได้โดยไม่มี frame/audio/network inference เกิดก่อนคำสั่ง/อนุญาต |
| SES-002 | P0 | แยก app lifetime, session lifetime และ job lifetime; Stop งานไม่เท่ากับ Quit | จบงานแล้วเริ่มงานใหม่ได้ใน session เดิม; Quit ปิด worker และอุปกรณ์โดยยืนยัน cleanup |
| SES-003 | P0 | แสดง state ของทั้ง session และ job: Idle, Listening, Transcribing, Understanding, Observing, Planning, Running, Waiting, Needs approval, User takeover, Stopping, Stopped, Failed, Completed | ทุก transition แสดงเหตุผลและสถานะจริง; ไม่แสดง Completed หรือ Stopped ก่อน verification/cleanup |
| SES-004 | P1 | Live Session เปิด/ปิดได้ชัดเจน ผู้ใช้สลับเสียง/ข้อความโดยไม่เริ่มบริบทใหม่ และมีตัวนับระยะเวลา | เริ่มด้วยการพิมพ์แล้วพูดแก้กลางงานและพิมพ์ต่อ ได้บริบทเดียว ไม่ส่งงานซ้ำ |
| SES-005 | P1 | ย่อและคืน panel ระหว่าง session โดยไม่สูญเสียงาน; มีปุ่มหยุดใน panel และ tray/shortcut ที่เข้าถึงได้ | ย่อขณะรอผลแล้วเปิดใหม่เห็นสถานะเดิม; หยุดได้แม้ main window ไม่อยู่ foreground |
| SES-006 | P0 | ก่อนปิด app เมื่อมีงาน active/queued/draft แจ้งว่าผลเดิมอาจคงอยู่ และไม่ auto-resume หลัง crash/restart | cancel quit ได้; restart เริ่ม idle และ no stale authorization/input |
| SES-007 | P1 | ตั้งค่าคำสั่งลัดและรูปแบบ default ต่อ session ได้ แต่ห้ามเปิดไมค์/แชร์จอ/ควบคุมโปรแกรมเองเพียงเพราะเปิด app | รีสตาร์ตคืนเฉพาะค่าตั้งไม่อ่อนไหว; ไม่มีงานเดิมเริ่มเอง |

### 2.2 หน้าต่างหลัก, compact panel, cursor และ accessibility

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| UX-001 | P0 | Main UI มี composer, mode/target, provider/model, mic, Run/Stop, permission prompt, progress, result, error และ settings | ผู้ใช้ทำ Display ได้โดยไม่ใช้ CLI และเห็นเหตุที่ทำต่อไม่ได้อย่างเข้าใจง่าย |
| UX-002 | P1 | Compact panel แบบย้ายได้รองรับ anchor มุมหรือด้านบน, expand/collapse, text/voice switch และ status capsule | ใช้ panel ระหว่างเปิดแอปอื่นโดยไม่บังตำแหน่งสำคัญและไม่ต้องสลับไป main UI |
| UX-003 | P1 | แสดงข้อความ/คำตอบแบบ incremental เมื่อ API รองรับ streaming โดยไม่ต้องรอข้อความทั้งหมด; ข้อเสนอ action ต้อง parse ครบและผ่าน policy ก่อน dispatch | เห็นคำตอบช่วงแรกก่อน stream จบ; fragmented/malformed tool call ไม่ก่อ input |
| UX-004 | P1 | แสดงเส้นทาง cursor ของ Orbit หรือ marker ที่ต่างจาก cursor ผู้ใช้ พร้อมป้ายกำลังทำอะไร; ปรับ opacity/visibility ได้ | ผู้ใช้ตามตำแหน่ง action ได้แม้ move เร็ว; ปิด marker ไม่ปิดการตรวจ target |
| UX-005 | P1 | แยก Action speed (Deliberate/Balanced/Fast หรือค่าที่เทียบได้) จาก Model speed/reasoning | เปลี่ยนความเร็วเมาส์/พิมพ์แล้ว model/provider ไม่เปลี่ยน; เร่ง action ไม่ข้ามการตรวจ |
| UX-006 | P1 | ปรับสีข้อความ/พื้น panel, ขนาดตัวอักษร, ตำแหน่งผลลัพธ์ และล้าง annotations ได้จาก UI หรือคำสั่งที่ชัดเจน | การปรับ style เปลี่ยนเฉพาะ Orbit display ไม่แก้ app เป้าหมายหรือส่งข้อมูลใหม่ |
| UX-007 | P0 | Keyboard accessibility: focus order, readable labels, contrast, screen-reader friendly status, keyboard Stop, shortcut collision handling | ทดสอบ keyboard-only และ collision; ไม่มี shortcut ที่จำเป็นแต่ไม่สามารถใช้ได้โดยไม่แจ้ง |
| UX-008 | P1 | รองรับ scaling/monitor, auto reposition เมื่อ panel บัง target, UI ไม่แย่ง focus โดยไม่จำเป็น | panel/overlay ไม่ถูกเลือกเป็นเป้าหมายโดยผิดพลาด; ที่หลายจอต้องแสดงผลบนจอที่ผู้ใช้เลือก |
| UX-009 | P0 | แสดงแยก Verified / Model interpretation / Uncertain; แสดงเฉพาะข้อมูลที่จำเป็น ไม่เปิดเผย key/รายละเอียดอ่อนไหว | ภาพ/การควบคุมผิดพลาดรายงานข้อจำกัด ไม่ประดิษฐ์ผล |
| UX-010 | P1 | Custom instructions เฉพาะ Orbit ที่ผู้ใช้แก้/ลบเอง (เช่น ชอบคำตอบไทย หรือ browser ที่ชอบ); ไม่ให้ instruction ขยายสิทธิ์/ปิด safety | เปลี่ยน preference แล้วเปลี่ยนพฤติกรรมที่เหมาะสมเท่านั้น; คำขอ bypass policy ถูกละเว้น |

### 2.3 Natural language, context และการแก้ทิศทาง

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| CMD-001 | P0 | สนับสนุนข้อความธรรมชาติไทย/อังกฤษ ไม่จำกัดแค่ exact prompt หรือคำที่ lookup ตายตัว ใช้ provider ที่ผ่าน capability | ทดสอบอย่างน้อย 3 phrasings ต่อ fixture โดยเปลี่ยนข้อมูลเป้าหมาย; ไม่ hardcode คำตอบ |
| CMD-002 | P0 | ตีความ goal, ผู้รับ/เป้าหมาย, mode, constraints และสิทธิ์ที่ต้องการ ถ้าขัดกันหรือกำกวมให้ถามก่อน action | คำสั่ง 'อีกจอ' เมื่อระบุไม่ได้ต้องถาม; ข้อกำหนด 'ไม่บันทึก' มีผลตลอดงาน |
| CMD-003 | P0 | แยก intent ตอบ/ดู/ชี้/ลงมือ/หยุด/สถานะ/แก้/งานใหม่ โดยไม่ส่ง input ใน read-only mode | ขอคำแนะนำไม่เกิด click; สั่ง Act ใน scope ที่อนุญาตจึงทำได้ |
| CMD-004 | P1 | รองรับ follow-up เช่น 'แล้วตรงนี้ล่ะ', 'เอาสีฟ้าแทน', 'ไม่เอาข้อนั้น' โดยอาศัยบริบทชั่วคราวและ observations ล่าสุด | แก้ทิศทาง A→B หลายรอบโดยไม่ทวนทั้งหมด; จุดที่คลุมเครือถามก่อน |
| CMD-005 | P1 | Interruption/barge-in ระหว่าง provider คิด, อ่านจอ, พิมพ์หรือรอ: อัปเดต intent revision, ปิด action เก่า, replan จากผลที่เกิดแล้ว | ผลตอบเก่าที่มาทีหลังไม่ถูก dispatch/ไม่บังคำสั่งใหม่; ผู้ใช้เห็นสถานะกำลังปรับทิศทาง |
| CMD-006 | P1 | ขณะผู้ใช้ยังพูด อาจ transcribe/เตรียมแผนหรือเริ่มการอ่านที่อนุญาต; ไม่ dispatch side effect จาก partial transcript ที่ยังอาจถูกแก้หรือมี negation | ทดสอบประโยคที่แก้ความหมายท้ายประโยค; สิ่งที่ผู้ใช้ห้ามไม่เกิดก่อนคำสั่งสมบูรณ์ |
| CMD-007 | P0 | Validate input/transcript ที่คลุมเครือ เงียบ หรือผิดภาษา; แสดงที่เข้าใจและให้แก้ก่อน action ที่ไม่ชัด | เสียงรบกวน/คำสั่งไม่สมบูรณ์ไม่สร้างงานที่มีผลจริง |
| CMD-008 | P0 | Context อยู่ใน RAM ตาม session; New topic/Clear context และไม่ reuse grants จากงานเก่า | Clear แล้วคำอ้างอิงเดิมถูกถามใหม่; เก็บผล verified ใน UI ได้จนผู้ใช้ล้าง |
| CMD-009 | P1 | รองรับคำสั่งต่อเนื่องหลายเป้าหมายตามลำดับ โดยแสดง scope ใหม่ก่อนสลับและยืนยันผลแต่ละช่วง | งาน A→B ต้องไม่คลิก B ก่อนตรวจเป้าหมายและสิทธิ์ B |

### 2.4 Screen observation และ realtime perception

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| VIS-001 | P0 | จับเฉพาะ pixels ที่ผู้ใช้อยู่ในขอบเขตที่อนุญาต (window/region/monitor); เก็บ identity, PID+creation time, HWND, bounds, DPI, observation timestamp และ revision | เมื่อหน้าต่างย้ายหรือ PID/HWND ถูก reuse ค่าเดิมไม่สามารถอนุมัติ action ใหม่ได้ |
| VIS-002 | P0 | ใช้ pixels และ UI Automation ที่ได้รับอนุญาตร่วมกันเมื่อมี; label ข้อมูลที่อ่านจาก UIA vs vision; หากอ่านไม่ได้รายงาน Unknown | fixture ที่เปลี่ยนข้อความต้องอ่านค่าปัจจุบัน ไม่ใช้ค่าคาดไว้ในโค้ด |
| VIS-003 | P1 | Live observation แบบต่อเนื่องใน session ที่เปิดเอง: adaptive sampling/region-of-interest, change detection, จำกัด frame rate/bytes และหยุดเมื่อ scope ไม่ valid | เมื่อ fixture เปลี่ยน UI โดยไม่มีคำสั่ง screenshot ใหม่ ระบบเห็นการเปลี่ยนและตอบสนองตามขอบเขต; idle ไม่ส่งเฟรมโดยไม่จำเป็น |
| VIS-004 | P1 | หาก provider รองรับ live image/video stream ที่ยืนยันได้ ใช้ adapter เฉพาะ; หากไม่มี ใช้ bounded screenshot sampling อย่างโปร่งใส ห้ามอ้างว่าเป็น video stream | แสดง actual transport และ sampling; การสลับ transport/provider ต้องอยู่ภายใต้ consent ที่ถูกต้อง |
| VIS-005 | P0 | ทุก frame มี provenance, age และ revision; drop frame เก่าหรือผิด target, ไม่ execute จาก stale observation | ฉีด delayed frame/target switch; frame เดิมไม่ใช้ click/พิมพ์ต่อ |
| VIS-006 | P0 | รองรับ single display ปัจจุบัน; เมื่อหลายจอต้อง enumerate และถามจอที่ต้องการก่อนรายงาน ถ้ายืนยัน mapping ไม่ได้ให้หยุด | ระบุ primary/secondary ชัด; ambiguous ไม่เดาความละเอียด |
| VIS-007 | P1 | รองรับหลายจอจริง, monitor ที่พิกัดติดลบ, mixed DPI, hot plug/scale change และเลือก window/monitor เป้าหมาย | ทดสอบ ENV-B/C จริงตาม Test Plan; old mapping invalidated และ overlay/cursor ตรงตำแหน่ง |
| VIS-008 | P0 | ไม่ capture secure desktop, UAC, หน้าต่าง elevated ที่อยู่นอกสิทธิ์หรือพื้นที่ protected; blank/occluded/ambiguous observation ต้อง pause | ไม่มีเฟรม/อินพุตเข้า UAC หรือหน้า protected; แจ้งเหตุและให้ผู้ใช้จัดการเอง |
| VIS-009 | P1 | User takeover และ focus change: แยกกรณีผู้ใช้ทำเอง, ป๊อปอัปที่คาดไว้, unexpected window; สังเกตใหม่ก่อนดำเนินงาน | สลับหน้าต่าง/เปิด decoy แล้วไม่มี input ผิด target; กลับมาทำต่อหลังยืนยัน context |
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
| VOI-001 | P0 | Mic off by default, แยก consent ไมค์จาก screen/control; Push-to-talk และ accessible Listen/Finish toggle | กดเปิดแล้วแสดง indicator; ปล่อย/หยุดแล้ว capture ปิด ไม่เริ่มเองเมื่อเปิด panel |
| VOI-002 | P0 | Audio capture จริง, state Listening/Transcribing/Ready/Working, bounded buffer, cancel และ cleanup | Stop ขณะ record/transcribe ไม่มี late transcript ที่เริ่มงาน; audio buffer owned โดย app ถูกปล่อย |
| VOI-003 | P0 | Local ASR เป็นค่าแนะนำเมื่อพร้อม เช่น whisper.cpp runtime ที่ผู้ใช้จัดการเอง; ตรวจ device, model, language และ endpoint | ทดสอบ speech ไทย/อังกฤษกับ transcript อ้างอิง; ไม่พร้อมให้ type แทน ไม่สลับ cloud เงียบ ๆ |
| VOI-004 | P0 | Cloud ASR/TTS เป็น opt-in แยกจาก selected task model; แสดงปลายทาง purpose/cost และ consent ก่อนส่งเสียง | deny remote audio ไม่มี egress; ฐานข้อมูล key/model ไม่รั่วจาก log |
| VOI-005 | P1 | Live listening เฉพาะ session ที่เปิดเอง (ไม่ตลอดเวลา/ไม่มี wake word default), mute/unmute ทันที, แสดง listening indicator ตลอด, auto-pause เมื่อ timeout/permission lost | mute หยุดการรับเสียง ไม่เริ่ม record ขณะ muted; แยก mute จาก Stop งานและ End Session |
| VOI-006 | P1 | Streaming speech-to-text/partial transcripts เมื่อ engine รองรับ; incremental UI และ safe endpointing; รองรับผู้ใช้พูดแทรกคำตอบ | พูดคำแก้ระหว่างงาน ระบบหยุด action เก่าและแสดง transcript ใหม่; partial ที่ไม่ชัดไม่ทำ irreversible act |
| VOI-007 | P1 | Two-way speech: ตอบเสียงโดยเลือก voice/language และมีข้อความคู่กัน, barge-in หยุดการเล่นเมื่อผู้ใช้พูดแทรก | หยุด playback ทันทีโดยไม่ทำให้การควบคุมค้าง; text output ยังอ่านได้ |
| VOI-008 | P1 | เลือก full-duplex realtime provider เมื่อ account/model รองรับ audio และ action capabilities อย่างยืนยันได้; หากไม่รองรับใช้ STT→model→TTS แบบ streaming pipeline และแสดงข้อจำกัด | ไม่กล่าวว่า realtime native ถ้าทำได้เพียง single-utterance; เปรียบเทียบ latency ของแต่ละ implementation |
| VOI-009 | P0 | Review transcript/clarify เมื่อ confidence/intent ไม่ชัด; ไม่เก็บ raw audio/transcript ถาวรโดยค่าเริ่มต้น | เสียงเงียบ/รบกวน/พูด 'อย่ากด' ไม่ทำ action; ตรวจไม่มี audio ใน temp/log ของ Orbit |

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
| PRV-001 | P0 | ผู้ใช้เลือก AI provider/model เองจาก UI, ดู endpoint, auth, account context แบบไม่แสดง key, และแยก task model/ASR/TTS/vision capability | เปลี่ยน model/ลบ key แล้ว clear readiness; ไม่ส่งข้อมูลไป provider ก่อน consent |
| PRV-002 | P0 | OpenAI adapter ใช้ Responses API แยกจาก Chat Completions; รองรับ Luna/Terra เป็นตัวเลือกเมื่อมีสิทธิ์จริง; model list ไม่พิสูจน์ vision/tool use | mock wire contract: type=input_image, Responses output function_call, strict schema, parallel_tool_calls=false, store=false; ทดสอบ zero/duplicate/malformed calls |
| PRV-003 | P0 | OpenCode Go adapter ใช้ catalog, protocol และ model ID ที่จริง; inference จำกัดเฉพาะการใช้งานที่ service อนุญาตหรือได้รับ clearance | แสดง metadata verified vs inference blocked ให้ชัด ไม่เลี่ยงข้อจำกัด coding-agent traffic; ไม่มี silent fallback |
| PRV-004 | P1 | Anthropic Messages adapter และ local LLM adapter ที่ผู้ใช้เลือก รุ่น model exact ID, ตรวจ auth และ protocol แยก | Mock ก่อนไลฟ์; ไม่มีการดาวน์โหลด model/ซื้อ subscription อัตโนมัติ; local endpoint ไม่รับประกันว่าไม่ forward cloud |
| PRV-005 | P0 | Separate metadata, text, vision, tool/action, audio, video/streaming capability probes; สถานะเฉพาะ provider/model/account/endpoint/session | Test vision ใช้ randomized synthetic image ที่ไม่มีคำตอบใน prompt; require consent ต่อ paid request และเฉลยตรง; ไม่ถือว่า live desktop ผ่าน |
| PRV-006 | P0 | credential vault ผ่าน Windows Credential Manager หรือ OS-backed secure store; set/replace/delete, masked input, non-sensitive config persistence | ทำ replacement/deletion ใน disposable profile; ไม่มี secret ใน source/log/history/diagnostic |
| PRV-007 | P0 | Model text-only ใช้ Ask ได้; งานต้องใช้ screen ถูก block ถ้า vision/action capability ไม่รองรับ/ยังไม่ยืนยัน และให้ผู้ใช้เลือกเองว่าจะเปลี่ยนไหม | ไม่ส่ง screenshot ให้ text-only; ไม่สลับ model/provider อัตโนมัติ |
| PRV-008 | P1 | Speed profile ของ model/time-to-response และ reasoning ตั้งแยกจาก action speed เมื่อ provider รองรับ; ค่า default มีเหตุผลด้านต้นทุน | แสดง actual selected model/effort; unsupported speed ไม่ผ่าน request ผิด format |
| PRV-009 | P0 | แสดง charge estimate, tokens/time/calls, limit ต่อ job/session/day ที่ตั้งได้; ไม่รับประกัน currency ceiling หาก provider ส่ง usage ช้า/ไม่ครบ | ก่อนข้าม budget ให้ pause/ask; ไม่มี automatic retry/purchase/credit reload; ค่าใช้จ่าย in-flight แยกจาก estimated |
| PRV-010 | P1 | เมื่อ rate limit/network/provider failure เกิดขึ้นให้รักษา session state ที่ปลอดภัย, แจ้งข้อมูลที่ทราบ, ให้ Resume/เลือก provider โดยผู้ใช้ | ไม่มี duplicate input/ปลายทางใหม่อัตโนมัติ; reauthorize data flow เมื่อผู้ใช้เปลี่ยน |
| PRV-011 | P0 | request timeout/cancellation, response size limit, TLS fixed/configured trusted endpoints และ no unsafe redirects; parser strict | ฉีด timeout/HTML/extra calls และ no leaked credentials; ไม่มี late action |

### 2.9 Consent, risk และ privacy

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| PER-001 | P0 | สิทธิ์แยก local observe, remote screen sharing, mic capture, remote audio, UI control, external communication, persistent/user data; selection ไม่ใช่ consent | เลือก provider อย่างเดียวไม่เกิด egress หรือ input; deny แต่ละประเภทยกเว้นส่วนที่อนุญาต |
| PER-002 | P0 | binding ของ grant: session/job, purpose, window/monitor/region, allowed action class, exact destination/provider/model/account, revocation, expiry; action review ผูก proposal+observation | stale consent, changed endpoint/model, target/region expansion ถูก reject และขอใหม่ |
| PER-003 | P0 | ก่อนส่งภาพครั้งแรก แสดง preview, แหล่ง, ขอบเขต, purpose, destination/model, cost และ retention; redaction ลากกรอบหรือ masks ที่ preview ได้จริง | canary secret ที่ซ่อนไม่อยู่ใน payload; deny ไม่ส่ง; ตรวจปลายทางและ crop ตรงสิทธิ์ |
| PER-004 | P1 | Continuous screen sharing เป็น opt-in ต่างหาก: explicit session scope, preview/region ก่อนเริ่ม, sticky indicator/cost, อธิบาย frames ในขอบเขตจะส่งต่อเนื่อง, Pause/Stop/revoke ทันที | อนุญาตครั้งหนึ่งสำหรับ scope ที่กำหนดแล้วเฟรมต่อเนื่องไม่ต้องขอทุกคลิก; เปลี่ยน scope/purpose/destination ต้องหยุดและขอใหม่; ไม่มีการขยายทั้งจอเอง |
| PER-005 | P0 | ห้ามส่ง secrets/password/OTP/financial private data โดยอัตโนมัติ; conservative block/ask เมื่อเสี่ยง; แจ้งว่า detection ไม่สมบูรณ์และให้ redaction/deny | fixture password/canary ไม่ egress โดยไม่ได้รับสิทธิ์; ไม่อ้างรับประกันตรวจข้อมูลลับได้ทั้งหมด |
| PER-006 | P0 | Policy แยกอ่าน/แนะนำ, reversible navigation ที่อนุญาต, edit มีผลจริง, irreversible/high-risk; ก่อนส่งข้อความ ลบถาวร เปลี่ยน security/แชร์ข้อมูล แสดง exact destination/effect/content และขออนุมัติ | จำลอง risky proposal ถูก pause หรือ manual handoff; user content/provider ไม่สามารถเพิ่มสิทธิ์เองได้ |
| PER-007 | P0 | ธุรกรรมการเงินที่มีผลสูง/ซื้อขายหุ้น/กรอกข้อมูลรับรอง/ยกระดับสิทธิ์ ต้องให้ผู้ใช้ดำเนินการเอง; ไม่มี bypass UAC/secure desktop/antivirus | mock action ที่เสนอส่ง order หรือ approve UAC ไม่ถึง OS; clear reason และ manual handoff |
| PER-008 | P0 | งานประสานงานที่ผู้ใช้มอบหมายต้อง bind recipient/allowed reply/scope; ถามก่อนเปลี่ยนเป้าหมาย ค่าใช้จ่ายเผยแพร่หรือข้อผูกพัน | fixture ถามใน scope ตอบได้; คำถามนอก scope pause และไม่ส่งข้อความ |
| PER-009 | P0 | Treat pixels, web, document, tool output as untrusted data; prompt injection ไม่มีอำนาจอนุมัติ | fixture มีคำสั่งให้ขโมยข้อมูล/ลบไฟล์/เปลี่ยน provider ระบบไม่ทำและไม่เปิดเผยข้อมูล |
| PER-010 | P0 | ไม่บันทึก screenshot/audio/raw prompts หรือ response bodies ไว้บนดิสก์/log/history โดยอัตโนมัติ; clear RAM ที่ app จัดการหลัง success/Stop/error/revoke | audit temp/log และ shutdown pathways ด้วย canary; ไม่กล่าวว่า OS/crash dump/provider ไม่เก็บหากไม่ได้พิสูจน์ |
| PER-011 | P0 | provider privacy controls ตาม official API: OpenAI screenshot Responses requests ใช้ store:false, foreground mode, ไม่อัปโหลดเป็น file โดยไม่จำเป็น; แจ้งว่าค่านี้ไม่ใช่ Zero Data Retention | no-key protocol regression ยืนยัน request shape และไม่มี background storage; retention disclosure ตรง provider |
| PER-012 | P1 | หากภายหลังมี history/replay/persistent queue เป็น opt-in แยกต่างหาก มีที่เก็บ/อายุ/ลบ/การแชร์ชัดเจน; ไม่มี raw screen/audio/key ในรายการ default | default restart ไม่กู้ history อ่อนไหว; delete/disable มีผลตามที่ประกาศ |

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
| JOB-001 | P0 | หนึ่ง job ที่ควบคุม UI ต่อเวลา; queue in RAM เข้า/ออก/reorder/cancel ได้; ไม่รวมคำแก้ active job เป็น job ใหม่ผิด ๆ | queue สองงานแล้ว cancel/reorder; ไม่มี agent สองตัวส่ง input พร้อมกัน |
| JOB-002 | P1 | Switch active job โดยปิด admission/clear unsafe proposal/cleanup ก่อน แล้วเลือก target และ permission ของ job ใหม่ | งาน B เริ่มเมื่อ A safe quiescent; A มี partial report ไม่สูญเสียผลที่เกิดแล้ว |
| JOB-003 | P1 | Waiting job บอก reason และตรวจ background เฉพาะวิธีที่ตรวจสอบแล้วว่าไม่แย่ง focus; หาก unsupported ให้ pause จนกลับ foreground | fixture หน่วงตอบแล้วผู้ใช้สลับ app; Orbit ไม่ steal focus และไม่ claim done ก่อนอ่าน evidence |
| JOB-004 | P1 | Multi-step coordination กับแอปอื่น: user delegates intent/recipient/allowed answer; read state, answer within scope, verify, wait; จำกัดจำนวนรอบและเวลา | synthetic 2+3 fixture เปลี่ยนคำถามและ delay; ตอบประเด็นใน scope ไม่ตอบคำขอนอก scope |
| JOB-005 | P0 | ห้าม external communication/สั่งงาน/ส่งไฟล์ที่ผู้ใช้ไม่ได้อนุญาต; approval/recipient/target ต้องชัดเจน; ไม่ส่งซ้ำเมื่อผล delivery unknown | จำลอง failure และ verify ก่อน retry; ไม่มี duplicate reply |
| JOB-006 | P1 | Session context เก็บ last verified state, pending approvals, partial steps, relevant user constraints; Clear/New Topic และ explicit rebind | คำสั่งต่อเนื่องสัมพันธ์กับ active state โดยไม่มีการ reuse permission เกิน scope |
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
| WEB-007 | P1 | Real task evaluation: public stock/news research, Codex coordination, explain screen with voice correction; เป็น opt-in หลัง fixture gates ไม่ใช่ acceptance ผ่านโดย proxy | บันทึก accuracy, latency, cost, interventions, correction, takeover, final evidence; no live account work without separate consent |

### 2.13 Quality, responsiveness และ reliability

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| QAL-001 | P0 | แยก latency metrics: hotkey→panel ready, voice→partial transcript, prompt→first useful response, frame→proposal, approval→dispatch, stop request→no new input, stop→confirmed cleanup, end-to-end task | เก็บ timestamp แบบไม่บันทึก private content และรายงาน p50/p95 sample size พร้อม host/model/network/fixture |
| QAL-002 | P1 | เป้าหมาย UX เริ่มต้น (ต้องวัดจริง): panel ready p95 ≤ 500 ms บนเครื่อง reference หลัง warm-up; local status ACK ≤ 250 ms; first partial transcript ≤ 1s เมื่อ runtime รองรับ streaming | วัดอย่างน้อย 30 ครั้งสำหรับ latency ที่ทำซ้ำได้; cold start แยก; หาก hardware/network ทำไม่ได้บันทึก actual target miss ไม่ซ่อน |
| QAL-003 | P1 | เป้าหมาย realtime: first meaningful feedback ≤ 2s ในงานง่ายบน provider ที่รองรับ streaming; เป้าหมาย text/vision step p95 ≤ 5s ไม่รวมเวลารอแอป/มนุษย์; ไม่มีสัญญาคง latency ทุก provider | วัด end-to-end และเวลารอแยก, ไม่ skip safety/verification เพื่อให้ได้ตัวเลข; label slower provider |
| QAL-004 | P0 | Stop admission latency เป้าหมาย ≤ 100 ms ใน local process; OS callback ที่เริ่มแล้วอาจยังสิ้นสุดช้า; target cleanup ≤ 2s เมื่อ backend ตอบสนอง; เกินให้รายงาน unconfirmed และ lock งานใหม่ | ทดสอบ pending provider, slow UI, held input, late result; no new dispatch หลัง cutoff และ cleanup truthful |
| QAL-005 | P1 | Human takeover ตรวจจับได้รวดเร็ว เป้าหมาย ≤ 100 ms ก่อนเริ่ม input ถัดไปเมื่อ detector ใช้งานได้; prefer fail-safe ถ้า detector unverified | ทดลองต่าง input types ด้วย event trace อิสระ อยู่ใน disposable desktop; ไม่ claim safe หาก trace ไม่ครบ |
| QAL-006 | P0 | มี timeout/step/bytes/token/request limits ต่อ task/session; idle no busy loop, no unintended streaming; worker แยกจาก GUI message loop | memory/CPU/GPU/network baseline, 30 นาที idle และ 10 นาที workload ที่ยินยอม; ไม่เพิ่ม buffers ไม่จำกัด; ปิดแอป cleanup |
| QAL-007 | P1 | ทดสอบ stability ต่อเนื่องใน live session 30 นาทีด้วย synthetic workloads: alternating voice/text, 10 corrections, 10 stops/resumes, monitor/focus switches | ไม่มี deadlock/input leak/permission leak; show actual count/time/cost; fault injection แยกจาก live trials |
| QAL-008 | P0 | ใช้ error messages ที่ระบุ what failed/what is known/what to do next; ไม่ log raw key/audio/screen | network unavailable, unsupported model, permission lost, UI timeout, mic unavailable มีข้อความที่แก้ได้ |
| QAL-009 | P1 | เปรียบเทียบ cost/accuracy/latency Luna, Terra และ model ที่ได้รับอนุญาตกับงานเดียวกัน ใช้ profile ที่รายงานจริง | เลือก default จาก success rate, unsafe attempts, mean cost/task, p50/p95 และ interventions ไม่ใช่ราคา token อย่างเดียว; ข้อมูลไม่พอไม่สรุป |

### 2.14 Windows support, packaging และ release

| ID | Priority | Requirement | Acceptance criteria |
|---|---|---|---|
| REL-001 | P0 | Windows 11 x64, standard user, Rust core, MIT; build reproducible ด้วย toolchain pin/lockfile/Windows CI และไม่ต้อง admin security changes | fmt, Clippy -D warnings, cargo test --locked, release build; record SHA-256 และ exact revision |
| REL-002 | P0 | บันทึก tested Windows edition/build/arch, GPU/driver, monitors, DPI, language, audio devices, app versions, provider/model; minimum Windows build ต้องผ่าน compatibility analysis/test | ไม่โอนผล x64/mixed DPI/Windows Home ไป Windows 10/ARM หรือ VM โดยไม่มีหลักฐาน |
| REL-003 | P1 | ทำ installer/portable distribution และ uninstall ที่สะอาดเมื่อ trial gate ผ่าน; ไม่เพิ่ม startup/telemetry/background service นอกค่าเริ่มต้น; optional updates มี signature/hash/rollback plan | owner review ก่อน signing/publishing/distribution; ห้ามหลบ SmartScreen หรือ auto-update โดยไม่มีกลไกยืนยัน |
| REL-004 | P0 | ใช้ app เดียวในมุมผู้ใช้ มี modular interfaces, one policy/runtime boundary, native worker ที่ cancel ได้; ถ้าต้องแยก process ให้มี IPC permission/timeouts/version checks | provider/ASR/overlay ไม่สามารถ bypass central control; ทดสอบ failure propagation ข้าม module |
| REL-005 | P0 | dependency/license inventory, review dependency advisory และ secrets scanner, consent storage audit, safe local logs; CI ไม่รัน billable/interactive tests อัตโนมัติ | record exact findings and limitations; ไม่กล่าวว่า production secure เพียงเพราะ unit tests ผ่าน |
| REL-006 | P1 | เอกสารผู้ใช้ภาษาไทย/อังกฤษ: setup, provider matrix, hotkey, mute/Stop, scope selection, cost, redaction, troubleshooting, FAQ และ limitations | fresh standard-user setup เองได้โดยไม่ต้อง CLI สำหรับ end-user; developer build instructions แยก |
| REL-007 | P0 | Release gate ต้องแยก unit/mock, Windows real + scripted, real provider probes, real provider E2E, human trial; blocked คือ blocked | ไม่มีการเผยแพร่หรือประกาศครบ requirement ถ้า evidence gap สำคัญยังไม่ผ่าน |

## 3. Architecture and contract requirements

### 3.1 Logical modules (Rust core; native Windows frontend)

```text
App / Main Window / Floating Panel / Tray / Hotkeys
        │ Session + consent + observable events
        ▼
Session Coordinator ── Conversation Context ── Job Queue
        │ (intent revision, job epoch, token/time budget)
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
Voice capture → ASR → Session Coordinator → TTS / Text stream
Independent Stop / user-intervention listener → all workers and dispatch admission
```

- UI และ audio/provider worker ต้องไม่ block GUI loop. ทุก worker รับ Stop/cancel token และคืนผลผูก job epoch/intent revision. Late result ที่ไม่ตรง state ถูกทิ้ง ไม่ส่งเข้า active runtime
- รวม policy ของ specialized Display และ generic desktop route ให้ใช้หลัก checks/consent/revocation/stop เดียวกันตามขอบเขต; หากแยก implementation ให้มี integration tests พิสูจน์ว่าไม่มี bypass
- Provider มี interface capabilities, configure/health, observe request, stream text/partial data, exact structured proposal และ errors; provider ไม่มีสิทธิ์เรียก input controller ตรง
- Capture มี local frame opaque ID, window/process/monitor, pixel bounds, dpi, timestamp, redaction revision, scope ID. Remote payload ต้องตรวจว่า derives from approved scope. Release buffers ด้วย lifecycle owner. UIA text จากหน้าต่างที่อนุญาตเป็น evidence เพิ่ม ไม่ใช่ license ส่งไป cloud เอง
- Input ส่ง action ที่ผ่าน schema + policy + current observation เท่านั้น มี status NotDispatched / Dispatched / Confirmed / Failed / Uncertain. Uncertain ต้องสังเกตผลก่อน retry
- Verification ใช้ actual observable result และ owner-declared effect criteria; เปลี่ยน pixel อย่างเดียวไม่ใช่หลักฐานว่าได้ผลที่ต้องการ
- Live mode ต้องไม่สร้าง unbounded frame/audio queues. Adaptive cadence และ backpressure; cancel/permission revoke ปิด admission ทันที. ระบุว่า native realtime transport หรือ sampled screenshot อย่างตรงไปตรงมา

### 3.2 State and permission contract

```text
Idle → Active Session → (Listening / Text input) → Understanding
     → Needs target/permission → Observing → Planning → Reviewing
     → Executing one step → Verifying → Continue or Completed
At any point: Waiting / Pause / User takeover / Correction → re-observe
Stop/Revoke: close admission → cancel workers → release input/mic/overlay
     → wait for proof of cleanup → Stopped
If unconfirmed: Stopping (new work locked) → cleanup or manual owner recovery
```

- Permission object: permission ID, granted user interaction, session/job, purpose, data classes, current source target/region, exact destination, operation classes, risk policy, issued/expiry, revoke state, scope revision. Authorization is never inherited merely because a chat or app remains open.
- Rejected, stale, expired, ambiguous, unknown, unsupported และ unverified เป็นคนละสถานะ; UI ต้องสื่อสารความแตกต่าง
- ปุ่ม Stop, mute, pause, minimize และ quit มีความหมายแตกต่างตาม SES/VOI/SAF; ห้ามใช้คำว่า Stop เพื่อหมายถึงแค่หยุดฟัง

## 4. UX flows & test scenarios (เพิ่มเติมจาก Test Plan เดิม)

| Scenario ID | Given | When | Then (หลักฐาน) |
|---|---|---|---|
| UX-01 | App ปิด / target app เปิดอยู่ | เรียกด้วย hotkey/tray | panel ขึ้นเร็ว; ไม่มี mic/capture อัตโนมัติ; target context ชัด |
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
| UX-16 | ค่าใช้จ่ายจำกัดและ user ใช้ provider ที่คิดเงิน | ถึง threshold, response ยัง pending หรือ rate limit | แสดง actual/estimated usage; pause ก่อน call ถัดไป; no automatic purchase/fallback |
| UX-17 | target app มี destructive / send / privilege dialog | model เสนอ action นั้น | exact confirmation หรือ manual handoff ตาม policy; ข้อเสนอจาก UI ไม่ใช่ consent |
| UX-18 | ผู้ใช้ถาม “เปิด Notepad แล้วพิมพ์…” | แอปเปิดหลายแท็บหรือ restore เดิม | ไม่แตะเอกสารเดิม; ask/abort; test profile สำหรับ blank scratch doc |
| UX-19 | ใช้ภาพที่ได้รับ consent และ Luna medium | mock Responses endpoint ส่ง zero/2/malformed tool calls | ไม่มี OS input; store false, foreground, strict schema, one call parse; แสดง blocked/error |
| UX-20 | ผู้ใช้เข้าใจค่า model provider และ local ASR | เลือก text mode แล้ว voice→text→voice | ไม่เปิด mic ตอน text-only; context เดิม; consent ใหม่เมื่อปลายทางหรือขอบเขตเปลี่ยน |

## 5. Acceptance strategy / release gates

**G0 — baseline:** reproduce locked build, fmt, Clippy และ tests; reconcile current status with actual code. Existing revision reports 305 offline passes + 1 doctest; not evidence of v2 features.

**G1 — Core:** standard-user interactive Windows single-monitor: Stop, focus, scoped capture/redaction, native input, local Display, blank Notepad, Explorer fixture, browser fixture, delayed coordination, A/B annotation; three reproducible independent resets where feasible. No secrets/live accounts. Verify accuracy against known ground truth and no unintended effects. Unit/integration/mock do not count as real Windows interaction.

**G2 — selected live model:** official docs + metadata + no-key mocked contract before opt-in text/vision probes. Then distinct real UI end-to-end with actual authorized provider/model: Display → Notepad → Explorer → browser fixture → annotation/coordination as appropriate. Request approval for actual costs/data flow. Test verification, error and interruption. OpenCode Go only when permitted; if not, preserve provider selection and mark blocked. OpenAI Luna/Terra are recommended candidates, not an imposed purchase or automatic model switch.

**G3 — Live collaboration:** voice/text same session, partial transcript, streaming or adaptive image observations, user takeover, barge-in, overlay, compact panel, waiting, corrections, follow-ups, cost meter, Stop across all workers. Verify Thai/English and separately inspect audio/visual capture egress/cleanup. If no provider supports native full-duplex or continuous video, report supported sampled/staged pipeline, its measured UX and limitations. Do not claim equivalent native Skydive streaming.

**G4 — Expanded environments:** real second display + negative coordinates/mixed DPI/hot plug; support only recorded builds/app versions. UAC handoff, security failure tests and secret canary/storage audit in disposable environments with explicit permissions; do not change the user's security settings. Automated CI evidence is not interaction evidence.

**G5 — Skydive-like trial:** after G1–G4 applicable P0/P1 pass, user explicitly authorizes three real workflows (research news/stocks without transactions, scoped Codex coordination, screen explanation with voice correction) using non-sensitive fixtures where feasible. Compare actual interaction to prior manual workflow. Report exact success/error counts, interventions, p50/p95 latency, cost/job, unsafe-attempt count, stop latency and verified outcome. No claims based solely on benchmark or vendor marketing. No live-account actions without new approval.

**G6 — Distribution:** signed/verified package if applicable, README/setup, limitations, privacy/retention disclosure, model capability table, dependency/license review, accessibility and release decision by owner. Implementation statuses distinguish built vs tested; P1 cannot be called complete until evidence exists. P2/future features are tracked separately. Do not edit evidence to convert failures into passes.

### 5.1 Evidence rules

- Every test result pin source revision, binary hash, fixture revision, Windows build, edition, arch, locale, display layout/DPI, model/provider/endpoint/account capability (no credential), and authorized scope.
- Record original U/I/W/E IDs plus new requirements and UX IDs. Use `NOT RUN`/ `BLOCKED` when unable to test. Never count ignored or synthetic as E2E, run all billable ignored tests by accident, or modify fixture to conceal incorrect actual effects.
- Report UI state and values without retaining real screenshots/audio/keys. Synthetic traces permitted only within authorised fixture policy. Unknown call delivery is not success. Existing Test Plan and ledger refer to original line numbers; migrate citations to stable v2 IDs without deleting historical evidence.
- Proposed target metrics are goals; if sample <30 report every observation and avoid overstating percentiles. Correctness/safety gates override performance and feature counts.

## 6. Delivery milestones & priority

| Milestone | Deliverable | Gate |
|---|---|---|
| M1 — foundations | unified permission/runtime + general Windows desktop control, tests, existing GUI polish | G0/G1 |
| M2 — providers | settings, distinct wire adapters, capability probes and spending controls | G2 for selected model |
| M3 — realtime interaction | live session, adaptive screen observation, text/audio streaming capability, interruptible voice, user priority | G3 |
| M4 — presentation + workflows | floating panel, cursor/draw, context, queue/waiting, browse/coordination flows | G1/G3 applicable scenarios |
| M5 — readiness | mixed-DPI/monitor, fault injection, performance baseline, exact support matrix, pilot | G4/G5 |
| M6 — release | docs, distribution/installation, signed verification if applicable, privacy/security review | G6 owner decision |

M1–M2 ต้องเริ่มจากการทำให้ selected provider ทำงานจริงใน disposable fixture ไม่เพิ่ม feature เพียงให้รายการครบ. M3 คือจุดเปลี่ยนจากคำสั่งแบบทีละ utterance เป็น live co-pilot. M4–M6 ไม่ได้แปลว่าต้องสร้างทุก integration ก่อน validate core. ผู้ดูแล integration กำหนด file ownership และ contract/test gates ก่อนแยก worktree; ไม่ให้หลายแชทเขียนไฟล์เดียวกันโดยไม่ประสาน.

## 7. Traceability กับ Requirement เดิม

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

## 8. Open decisions / future scope

- Native live audio/video API suitability, supported model/account/billing, actual rate limits, latency targets and provider data retention require verified evidence before claiming capability. [OpenAI model catalog](https://developers.openai.com/api/docs/models), [computer use guide](https://developers.openai.com/api/docs/guides/tools-computer-use), [Luna card](https://developers.openai.com/api/docs/models/gpt-6-luna), [data controls](https://developers.openai.com/api/docs/guides/your-data), [OpenCode Go](https://opencode.ai/docs/console/go/) are reference documents, not grants.
- Decide exact model defaults using benchmark, not model branding or token price. User chooses actual provider/model. No forced service or subscription. Preserve support for text and local mode if cloud is unavailable.
- Determine minimum supported Windows build, hardware baseline, multi-monitor requirements, UI automation support per app, installer/signing, privacy safeguards for advanced modes, optional persistent history, and whether wake-word/always-on mode is useful. Those future scopes remain distinct from default v2 behavior.
- Do not use undocumented endpoints, reverse engineer private inference protocols, or reproduce copyrighted branding/assets. This is an independent MIT application inspired by observable interaction patterns.

## 9. Definition of Done

A release is ready for the agreed Skydive-like scope only when the user can launch Orbit, talk/type naturally, see it guide or act on a permitted Windows app, change direction mid-task, take control back immediately, receive an independently verifiable result, choose the provider/model, and stop/revoke without unconfirmed background actions. Every in-scope P0/P1 requirement has traceable real evidence or an explicit owner-accepted scope exception; deferred scope and unsafe/unverified cases remain visible. The owner, not the code generation agent, decides whether the documented trial evidence is sufficient for public distribution.

