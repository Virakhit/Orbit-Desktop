# Orbit Desktop

โครงร่าง Rust สำหรับผู้ช่วย AI บนเดสก์ท็อป Windows เป้าหมายคือเป็นทางเลือกของ Skydive และให้ผู้ใช้เลือกผู้ให้บริการ AI และโมเดลได้เอง รายละเอียดข้อกำหนดผลิตภัณฑ์อยู่ใน [REQUIREMENTS.md](REQUIREMENTS.md) ซึ่งแยกข้อกำหนดที่ยืนยันแล้วออกจากข้อเสนอที่ยังรอการยืนยัน

> **สถานะ scaffold:** Orbit มี runtime แบบ synchronous และ adapter จำลองในหน่วยความจำ ส่วน Windows UI, capture, input, overlay, audio และ provider จริงยังไม่มี implementation ใน crate นี้
>
> ผลชุด Rust offline และขอบเขต snapshot อยู่ใน [แผนทดสอบ](docs/TEST_PLAN.md) หัวข้อ 2.1 สถานะ acceptance ของกรณีในแผนยังเป็น `ยังไม่ทดสอบ`

## ภาพรวมแพ็กเกจ

- [Cargo.toml](Cargo.toml) กำหนด `orbit-desktop` 0.1.0, Rust edition 2021 และ MIT โดยไม่มี dependency ภายนอก [Cargo.lock](Cargo.lock) เป็นไฟล์ที่ Git ติดตามและมีเฉพาะแพ็กเกจนี้ โปรเจกต์ยังไม่ได้ระบุ `rust-version` หรือตรึง toolchain
- [src/main.rs](src/main.rs) เป็น binary ขั้นต่ำที่พิมพ์ `Orbit Desktop` ออกทาง stdout เท่านั้น ยังไม่มีหน้าต่างหลัก แผงลอย ถาดระบบ คีย์ลัด หน้าจอตั้งค่าหรือส่วนติดต่อผู้ใช้
- [src/lib.rs](src/lib.rs) เปิดโมดูลทั้งหมดด้านล่าง ชนิดข้อมูลและตรรกะต่าง ๆ เขียนด้วย standard library และไม่มี async runtime
- จากการอ่านซอร์ส ไม่พบ `unsafe`, FFI, การเรียก Windows API, เครือข่าย หรือการบันทึกไฟล์ของโมดูลเหล่านี้ และไม่มี adapter จริงที่เชื่อมต่อทรัพยากรระบบ

## ตรรกะต้นแบบที่มีในซอร์ส

ตารางนี้อธิบายสิ่งที่โค้ดเขียนไว้และขอบเขตของมัน การมีอยู่ของตรรกะไม่ใช่หลักฐานว่าคอมไพล์ผ่าน ผ่านการทดสอบ หรือทำงานกับเครื่องจริงได้

| โมดูล | สิ่งที่โค้ดมีในหน่วยความจำ | ข้อจำกัดสำคัญ |
| --- | --- | --- |
| [src/job.rs](src/job.rs) | ชนิดคำขอ งาน และสถานะ รวมถึง `Job` ที่ตรวจเส้นทางสถานะก่อนเปลี่ยน เช่น `Stopped` ต้องมาจาก `Stopping`, `Completed`/`Failed`/`Cancelled` เป็นสถานะสุดท้าย และในระดับ `Job` นั้น `Stopped` สั่งทำต่อได้ผ่าน `resume` การย้ายไป `WaitingForUser`, `Paused`, `Stopped`, `Completed` หรือ `Failed` ต้องมีการยืนยัน cleanup ก่อน | `mark_cleanup_complete` เป็นเพียงการบันทึกคำยืนยันของผู้เรียก ไม่ได้ยกเลิกงาน ปล่อยอินพุต หรือเก็บกวาดทรัพยากรจริง และไม่มีการเก็บประวัติหรือสรุปผล |
| [src/authorization.rs](src/authorization.rs) | `PermissionLedger` ผูก grant/deny/revoke ของ action กับ job, proposal และ `ActionTargetScope` ที่ตรงกันทุกส่วน หากไม่มี scope คืน `Deny` สำหรับภาพมี API ที่ผูกกับงาน วัตถุประสงค์ พื้นที่และปลายทาง `end_job` ล้างสิทธิ์ของงาน | custom `PermissionPolicy` ต้องบังคับ exact scope และปฏิเสธ scope ที่หายเอง การแชร์ภาพยังไม่มี consent UI, preview/redaction หรือเส้นทาง capture/send ที่บังคับใช้คำตัดสิน |
| [src/input.rs](src/input.rs) | `validate_action` ตรวจรูปแบบ `MovePointer`, `Click`, `PressKey`, `TypeText` (เช่น ชื่อคีย์ ASCII ไม่เกิน 64 ไบต์ modifier ไม่ซ้ำ ข้อความ UTF-8 ไม่เกิน 4096 ไบต์) และ `InputCoordinator` ตรวจก่อนเรียก `InputController` จากนั้น halt และเรียก `release_all` เมื่อมีการเรียก `stop`, `cancel`, `focus_lost` หรือ controller ล้มเหลว หากปล่อยไม่สำเร็จจะคงสถานะ halted และ `release_pending` ไว้จนกว่าจะสำเร็จ | ไม่มี `InputController` จริงหรือการแมปคีย์/ฉีดอินพุตลง Windows การตรวจรูปแบบไม่ตรวจขอบเขตจอ โฟกัส งาน หรือสิทธิ์ `focus_lost` ต้องมีผู้เรียกระบุเอง ไม่มีการตรวจจับโฟกัสจาก OS รายการอินพุตที่อาจค้างเป็นเพียงบันทึก ไม่ใช่การสังเกตปุ่มจริง และ `execute` เป็น synchronous จึงไม่สามารถถูกขัดจังหวะกลางคันได้ |
| [src/screen.rs](src/screen.rs) | ชนิดพิกัด/เป้าหมายการจับภาพ การคำนวณ DIP กับพิกเซล และ `DisplayTopology` ที่ตรวจรูปทรง เช่น จอต้องมี ID ไม่ซ้ำ มี primary เดียว ไม่ทับกัน และ work area อยู่ในขอบจอ รวมถึง `MockDisplayProvider` และ `MockScreenObserver` | ไม่เรียก Windows ไม่ enumerate จอจริง ไม่ query DPI และไม่จับหรือเข้ารหัสภาพ `MockScreenObserver` คืนเฉพาะ metadata ความกว้าง/สูงกับ byte ว่างและ media type จำลอง เป้าหมายแบบ `Window` ยังระบุเรขาคณิตไม่ได้ |
| [src/provider.rs](src/provider.rs) | `ProviderChoices` เก็บแคตตาล็อกและคงคู่ provider/model ที่เลือกเมื่อเลือกผิดหรือ capability ไม่พอ `MockProvider` คืนคำตอบตั้งต้น ส่วน `CheckedMockProvider` ตรวจคู่ที่เลือก, capability และรูปแบบ reply พร้อมฉีดข้อผิดพลาดได้ | สถานะ capability มาจากข้อมูล fixture ยังไม่มีตัวเชื่อม OpenCode Go, OpenAI, Anthropic, endpoint, auth, ที่เก็บความลับ หรือ readiness probe จริง |
| [src/audio.rs](src/audio.rs) | `AudioClip` ตรวจรูปแบบ PCM (sample rate/จำนวนช่องไม่เป็นศูนย์, มีข้อมูลครบเฟรม, ค่า finite อยู่ใน `[-1.0, 1.0]`) และ `SpeechController` ดูแลสถานะ `Idle`/`Listening`/`Transcribing` ตรวจคลิปก่อนเรียก transcriber พยายาม `cancel` cleanup เมื่อ start/stop ล้มเหลวและคง `cleanup_pending` จนกว่าจะยกเลิกสำเร็จ รวมถึง `MockMicrophone`/`MockTranscriber` | ไม่มีอุปกรณ์ไมค์จริง การขออนุญาตไมโครโฟน การบันทึกเสียงจริง ระบบถอดเสียงบนเครื่องหรือบริการภายนอก และไม่มีการสังเคราะห์เสียงตอบ `SpeechTranscriber` มีเพียง `MockTranscriber` ที่คืนข้อความตั้งต้น `stop_listening` เป็น synchronous จึงยกเลิกการถอดเสียงที่กำลังทำอยู่ไม่ได้ และคลิปจาก mock เป็นข้อมูลในหน่วยความจำเท่านั้น |
| [src/overlay.rs](src/overlay.rs) | `Annotation` ชนิดข้อความ ลูกศร กรอบ ไฮไลต์ และเส้น ตรวจความถูกต้องของเนื้อหา/เรขาคณิตและ containment ได้ `OverlayState` เก็บเครื่องหมายในหน่วยความจำแบบแสดง/แทนที่ตาม id/ลบ/ล้างได้ และ `MockOverlay` จำลองความล้มเหลวได้ | `show`/`remove`/`clear` ทำงานกับแผนที่ในหน่วยความจำหรือ mock เท่านั้น ไม่มีหน้าต่าง overlay การเรนเดอร์หรือล้างเครื่องหมายบนจอจริง การจัดตำแหน่งข้ามจอ/DPI การคลิกทะลุ การไม่แย่งโฟกัส หรือ accessibility การแยก overlay จากอินพุตเป็นเพียงขอบเขตของ trait |
| [src/runtime.rs](src/runtime.rs) | `Runtime` ควบคุมคิว FIFO ทีละงาน ก่อนส่งอินพุตจะตรวจ `ActionGuard` ก่อน review และก่อน execute ใช้ ticket ครั้งเดียว และถาม policy ซ้ำด้วย scope ที่ตรงกัน `stop`/`shutdown` ปิดสิทธิ์และยืนยัน cleanup ผ่านพอร์ตก่อนรายงานสถานะที่เกี่ยวข้อง | guard ตรวจจากหลักฐานที่ adapter ส่งมา ส่วน provider และ screen ports ยังไม่ถูกเรียก จึงยังไม่มีวงจรวางแผนและตรวจผลจากภาพ การหยุดเป็นแบบ cooperative และการทำต่อหลัง `Stopped` ต้องส่งคำขอใหม่ |

## Mock และข้อมูลทดสอบ

สิ่งที่พบในซอร์สเป็น test double หรือสถานะต้นแบบทั้งหมดดังนี้:

- `MockDisplayProvider`, `MockScreenObserver`, `MockProvider`, `CheckedMockProvider`, `MockMicrophone`, `MockTranscriber`, `MockOverlay` และ `MockController` ใช้ข้อมูลสมมติและสถานะในหน่วยความจำ
- `PermissionLedger`, `OverlayState`, `ProviderChoices`, `InputCoordinator`, `SpeechController` และ `Runtime` เป็นตรรกะในหน่วยความจำหรือประสานผ่าน port โดย implementation ที่มีใน crate นี้เป็นสถานะในหน่วยความจำ/test double เท่านั้น ไม่มี adapter จริง และไม่ใช่หลักฐานของ backend จริง
- มี unit tests ฝังในแปดโมดูลและ Cargo integration targets เก้าไฟล์ใน [tests/](tests/) ซึ่งใช้พอร์ตจำลองหรือแบบจำลองสถานะ `quiescence_model_contract.rs` ทดสอบแบบจำลองแยกจาก `Runtime`
- ข้อมูลโมเดล ความสามารถ ข้อความถอดเสียง พิกัดจอ และข้อผิดพลาดที่ฉีดใน test เป็นข้อมูลสมมติ ไม่ใช่หลักฐานความสามารถของผู้ให้บริการหรือฮาร์ดแวร์
- [docs/TEST_PLAN.md](docs/TEST_PLAN.md), [fixtures/](fixtures/) และ test ต่าง ๆ เป็นงานทดสอบแยกจากเอกสารนี้ แผนหรือ fixture ไม่ใช่ผลการรัน และไม่ได้พิสูจน์ว่าโค้ดผ่าน

## สิ่งที่ยังไม่มีหรือยังไม่ยืนยัน

ข้อจำกัดด้านล่างเป็นสิ่งที่ตรวจพบจากซอร์สและสัญญาใน snapshot นี้ ไม่ใช่ผลทดสอบความปลอดภัยบน Windows หรือ acceptance

- **Windows backend และความปลอดภัย:** ไม่มี implementation สำหรับตรวจรายการจอ ตรวจ DPI/สถานะหน้าต่าง ตรวจโฟกัส จับภาพหน้าจอ ฉีดเมาส์/คีย์บอร์ด ปล่อยปุ่มหรือคีย์ที่ระบบถืออยู่จริง หรือวาด overlay จึงยังไม่มีหลักฐานรองรับ Windows เวอร์ชันใด และไม่มีหลักฐานว่าผ่านข้อกำหนดด้านความปลอดภัยบน Windows
- **Capture และการสังเกต** `Runtime` เรียก `ActionGuard` สองครั้งเพื่อตรวจ job/proposal, revision, focus และความตรงกันของ target/topology/state จาก adapter ส่วน `ScreenObserver::observe` ยังไม่ได้เชื่อมเข้าวงจรงาน และ `MockScreenObserver` คืน metadata กับ byte ว่าง
- **Input และโฟกัส** ยังไม่มี Windows input controller หรือ guard ที่ตรวจ OS จริง `focus_lost` ต้องถูกเรียกจากภายนอก และโฟกัสหรือเป้าหมายอาจเปลี่ยนหลังการตรวจครั้งสุดท้ายก่อน OS รับอินพุต ผล release ในชุด Rust ปัจจุบันยืนยันถึงพอร์ตจำลอง
- **Consent และ confirmation** `NeedsConfirmation` จาก runtime ยังไม่มี scope ที่ UI ใช้ผูกกับคำขอยืนยัน ก่อนต่อ UI ต้องแสดงและบันทึก approval สำหรับ job, proposal และ scope เดียวกับที่ policy ตรวจ แล้วขอยืนยันใหม่หากจับคู่ scope เดิมไม่ได้หรือ scope เปลี่ยน การเลือก provider/model ยังต้องผ่าน consent สำหรับภาพแยกตามงาน วัตถุประสงค์ พื้นที่ และปลายทาง
- **Overlay render และ clear:** `OverlayState` และ `MockOverlay` เก็บหรือล้างรายการเครื่องหมายในหน่วยความจำเท่านั้น ไม่มีหน้าต่าง overlay เครื่องมือเรนเดอร์ พิกัดข้ามจอ/DPI การคลิกทะลุ การไม่แย่งโฟกัส หรือ accessibility ให้ตรวจ `Runtime` เรียก `overlay.clear()` ระหว่าง cleanup เช่นตอนหยุด/ปิด/จบงานและอาจลองขั้นที่ยังไม่ยืนยันใหม่ แต่ใน repo นี้ปลายทางเป็นเพียงในหน่วยความจำหรือ mock จึงยังอ้างไม่ได้ว่าเครื่องหมายบนหน้าจอจริงถูกลบแล้ว หรือผลข้างเคียงต่อจอหมดไป
- **Stop และ cancel ระหว่างงาน synchronous:** `Runtime::stop`, `Runtime::shutdown`, `InputCoordinator::stop`/`cancel`/`focus_lost` และ `SpeechController::cancel_listening` เป็นการเปลี่ยนสถานะแบบ cooperative เมื่อผู้เรียกได้ควบคุมกลับมาแล้วเท่านั้น การเรียก `InputController::execute`, `SpeechTranscriber::transcribe`, `ScreenObserver::observe` หรือ `Provider::complete` ที่กำลังทำงานอยู่เป็น synchronous และถูกขัดจังหวะไม่ได้ `Runtime` ใช้ `&mut self` จึงไม่สามารถรับคำสั่งหยุดระหว่าง adapter call ที่ยังไม่คืนได้ `stop_listening` บล็อกจนการถอดเสียงจบ และการยกเลิกระหว่าง `Transcribing` ถูกปฏิเสธ ไม่มีเธรดเบื้องหลัง ตัวจัดคิวแบบ async แฟล็กยกเลิกร่วม ปุ่มหยุดหรือคีย์ลัดจริง; `Stopped` หรือ `Ok` จาก `shutdown` เกิดได้หลังการเรียกกลับมาและ cleanup ยืนยันครบเท่านั้น
- **Audio และการถอดเสียง:** ไม่มีการใช้ไมค์จริง การขออนุญาตไมโครโฟน การบันทึกเสียงจริง หรือการถอดเสียงไทย/อังกฤษทั้งบนเครื่องและบริการภายนอก `SpeechTranscriber` เป็นเพียงพอร์ตและมี `MockTranscriber` ที่คืนข้อความตั้งต้น ไม่มีการตรวจเจตนา/ความมั่นใจจากเสียงหรือสังเคราะห์เสียงตอบ `Runtime::finish_listening` คืน `Transcription` จาก adapter ที่ฉีดเข้าไปแต่ไม่ส่งเข้าคิวงานอัตโนมัติ และไม่มีการบันทึกเสียงลงดิสก์จากโค้ดใน crate นี้; mock เก็บคลิปในหน่วยความจำเพื่อทดสอบ
- **UI และวงจรงาน:** ไม่มีหน้าต่างหลัก แผงลอย ถาดระบบ คีย์ลัด หน้าจอตั้งค่า การขออนุญาต/ยืนยันจากผู้ใช้ การตรวจผลหลังการกระทำ การแก้คำสั่ง/สลับงานผ่าน UI การเก็บคิวถาวร หรือการกู้คืนหลังปิดโปรแกรม คิวในโค้ดมีเพียงรายการ FIFO ในหน่วยความจำของ `Runtime` และไม่มีงานทำงานเบื้องหลัง
- **End-to-end และ acceptance:** กรณี Display, Notepad, File Explorer หรือการทดสอบกับผู้ให้บริการจริงยังไม่มีหลักฐานจากซอร์สหรือผลทดสอบในเอกสารนี้ให้อ้างว่าผ่าน และเอกสารนี้ไม่อ้างว่าผ่าน acceptance หรืองานทดสอบใด

## แนวทาง build และ test

ใช้ Rust toolchain ที่รองรับ edition 2021 แล้วรันคำสั่งจากรากโปรเจกต์

```sh
cargo check --all-targets
cargo test --lib
cargo test --doc
cargo test --all-targets --offline
cargo run
```

- `cargo check --all-targets` ตรวจการคอมไพล์ library, binary และ target การทดสอบ โดยยังไม่ถือว่าผ่านการทดสอบ
- `cargo test --lib` รัน unit tests, `cargo test --doc` รันตัวอย่างที่เป็น doctest และ `cargo test --all-targets --offline` รันชุด unit และ integration ที่อยู่ใน Cargo targets ปัจจุบันแบบ offline
- `cargo run` มีไว้ตรวจว่า binary เริ่มได้และพิมพ์ชื่อโปรเจกต์เท่านั้น ไม่ได้เปิดแอป GUI

ผลชุด Rust ใช้ยืนยันตรรกะและสัญญาที่ทดสอบด้วยข้อมูลและ adapter จำลอง การยืนยัน Windows และ provider ต้องใช้ backend จริง พร้อมหลักฐานจากสภาพแวดล้อมและคู่ provider/model ที่ระบุ

## License

ตั้งใจใช้ [MIT License](LICENSE) โดยข้อความสัญญาอนุญาตและผู้ถือลิขสิทธิ์เป็นไปตามไฟล์ [LICENSE](LICENSE)
