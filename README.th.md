# MinNix CLI

[English](README.md)

เอเจนต์เขียนโค้ดบนเทอร์มินัลจาก MinNu Cloud — อ่าน/แก้ไฟล์และรันคำสั่งในโฟลเดอร์โปรเจกต์ของคุณ โดยเรียกโมเดลผ่าน `https://ai.minnu.cloud`

## ติดตั้ง

Windows (PowerShell):

```
irm https://raw.githubusercontent.com/Morpic-Design-Development/MinNixIDE/main/install.ps1 | iex
```

macOS / Linux:

```
curl -fsSL https://raw.githubusercontent.com/Morpic-Design-Development/MinNixIDE/main/install.sh | sh
```

สคริปต์จะดาวน์โหลดเวอร์ชันล่าสุดจาก GitHub Releases ตรวจ SHA-256 แล้วติดตั้ง `minnix` ไว้ที่ `%LOCALAPPDATA%Programsminnix` (Windows) หรือ `~/.local/bin` (macOS/Linux) เปลี่ยนโฟลเดอร์ได้ด้วย `MINNIX_INSTALL_DIR`

## อัปเดต

`minnix` เช็คเวอร์ชันใหม่วันละครั้งแล้วแจ้งเตือน พิมพ์ `minnix update` เพื่อดาวน์โหลด ตรวจ SHA-256 แล้วเปลี่ยนไฟล์ให้ ปิดการเช็คได้ด้วย `MINNIX_NO_UPDATE_CHECK=1` หรือรันคำสั่งติดตั้งซ้ำก็อัปเดตได้เหมือนกัน

## ติดตั้งจากซอร์ส

ต้องมี [Rust](https://rustup.rs) (cargo)

```
git clone <repo> MinNixIDE
cd MinNixIDE
cargo build --release
```

ได้ไฟล์ `target/release/minnix` (Windows: `minnix.exe`) คัดลอกไปไว้ใน PATH หรือใช้ `cargo install --path .`

## ล็อกอิน

```
minnix login
```

คำสั่งจะแสดงลิงก์และรหัสยืนยัน แล้วเปิดเบราว์เซอร์ให้ พิมพ์รหัสในหน้าเว็บแล้วกดอนุมัติ (ต้องล็อกอินเว็บ MinNu และได้รับอนุมัติ trial MinNix) CLI จะเก็บ token ไว้ที่ `<config>/minnix/credentials.json` (Windows: `%APPDATA%\minnix`, Linux: `~/.config/minnix`) สิทธิ์ไฟล์เฉพาะผู้ใช้ และไม่แสดง token ออกหน้าจอ

- `minnix whoami` ดูบัญชีที่ล็อกอินอยู่
- `minnix logout` เพิกถอน token บนเซิร์ฟเวอร์และลบไฟล์ในเครื่อง
- เปลี่ยนเซิร์ฟเวอร์ด้วย env `MINNIX_BASE_URL` (เช่น `http://localhost:4327`)

## ใช้งาน

```
cd โปรเจกต์ของคุณ
minnix                      # โหมดโต้ตอบ โฟลเดอร์ปัจจุบันคือ workspace
minnix -p "สรุปโครงสร้างโปรเจกต์นี้"   # ถามครั้งเดียวแล้วออก
```

ตั้งระดับการคิดด้วย `--effort low|medium|high`

ในเทอร์มินัล `minnix` เปิดหน้าจอเต็ม (หัว, แชตเลื่อนได้, ช่องพิมพ์มีกรอบ, ท้ายจอแสดงโฟลเดอร์งาน) คำขออนุญาตแก้ไฟล์/รันคำสั่งขึ้นเป็นกล่องแสดง diff หรือคำสั่ง

| ปุ่ม | ทำอะไร |
|------|--------|
| Enter | ส่งข้อความ |
| Shift+Enter, Alt+Enter, Ctrl+J | ขึ้นบรรทัดใหม่ (เทอร์มินัลหลายตัวแยก Shift+Enter ออกจาก Enter ไม่ได้ ให้ใช้ Alt+Enter หรือ Ctrl+J) |
| PageUp / PageDown, ล้อเมาส์ | เลื่อนแชต (เลื่อนลงสุดแล้วจะตามข้อความใหม่อัตโนมัติ) |
| Esc หรือ Ctrl+C ตอนกำลังทำงาน | ยกเลิกรอบปัจจุบัน |
| Ctrl+C ตอนช่องพิมพ์ว่าง, Ctrl+D | ออก (Ctrl+C ตอนมีข้อความ = ล้างช่องพิมพ์) |
| y / n / a | อนุญาตครั้งนี้ / ไม่อนุญาต / อนุญาตตลอด session ในกล่องขออนุญาต |
| Ctrl+A / Ctrl+E / Ctrl+U | ต้นบรรทัด / ท้ายบรรทัด / ล้างช่องพิมพ์ |

เมาส์วีลเลื่อนแชตได้เพราะโปรแกรมจับเมาส์ ถ้าจะลากเลือกข้อความให้กด Shift ค้าง หรือตั้ง `MINNIX_NO_MOUSE=1`

ใช้ `minnix --plain` หรือ `MINNIX_PLAIN=1` เพื่อใช้โหมดบรรทัดคำสั่งแบบเดิม โหมดนี้ถูกใช้อัตโนมัติเมื่อ stdin/stdout ไม่ใช่เทอร์มินัล และตอนใช้ `-p`

คำสั่ง: `/context` `/compact` `/clear` `/history` `/delete` `/help` `/exit` — ในโหมด plain Ctrl+C ยกเลิกรอบที่กำลังทำ (ไม่ออกจากโปรแกรม)

`minnix` จะไม่เริ่มทำงานในโฟลเดอร์ระบบ (Windows, Program Files, ProgramData, รากไดรฟ์, โฟลเดอร์ home, `/usr`, `/etc` ฯลฯ) และออกด้วยรหัส 2 ให้ `cd` เข้าโฟลเดอร์โปรเจกต์ก่อน หรือใช้ `--allow-any-dir` (หรือตั้ง `MINNIX_ALLOW_ANY_DIR=1`)

ถ้ามีไฟล์ `MINNIX.md` (หรือ `AGENTS.md`) ที่รากโปรเจกต์ เนื้อหาจะถูกเพิ่มเข้า system prompt เป็นคำสั่งประจำโปรเจกต์

## เครื่องมือและสิทธิ์

| เครื่องมือ | สิทธิ์ |
|---|---|
| `read_file`, `list_dir`, `glob`, `grep` | รันได้เลย (grep/glob เคารพ `.gitignore`) |
| `edit_file`, `write_file` | ถามก่อน พร้อมตัวอย่าง diff |
| `run_shell` | ถามก่อนทุกคำสั่ง แสดงคำสั่งเต็ม |

ตอบ `y` (ครั้งนี้), `n` (ไม่), `a` (อนุญาตตลอด session — สำหรับ shell ใช้กับคำสั่งนั้นเป๊ะๆ, สำหรับแก้ไฟล์ใช้กับการเขียนไฟล์ทั้งหมด)

ทุก path ต้องอยู่ในโฟลเดอร์งาน (กัน `..` และ symlink ที่ชี้ออกนอก) ผลของ tool ถูกตัดที่ประมาณ 30,000 ตัวอักษร

โหมด `-p` ไม่ถามและปฏิเสธการแก้ไฟล์/รันคำสั่ง เว้นแต่ใส่ `--allow-edits` หรือ `--allow-shell`

## ประวัติแชต

ทุกแชตถูกบันทึกหลังตอบแต่ละรอบ เป็นไฟล์ JSON หนึ่งไฟล์ต่อหนึ่งแชต:

- Windows: `%APPDATA%\minnix\sessions\<project>\<id>.json`
- Linux: `~/.local/share/minnix/sessions/<project>/<id>.json`
- macOS: `~/Library/Application Support/minnix/sessions/<project>/<id>.json`

`<project>` คือแฮชของพาธโฟลเดอร์ ทุกโฟลเดอร์จึงมีรายการของตัวเอง ไม่เก็บ token หรือรหัสผ่านไว้ในไฟล์เหล่านี้ และโหมด `-p` ไม่บันทึกอะไร

- `minnix --resume` ต่อแชตล่าสุดของโฟลเดอร์ปัจจุบัน; `minnix --resume <id>` ต่อแชตที่ระบุ
- `/history` ดูรายการแชตของโฟลเดอร์นี้; `/delete <id>` หรือ `/delete all` ลบหลังยืนยัน y/N; `/clear` เริ่มแชตใหม่และเก็บแชตเก่าไว้
- `minnix history` ดูรายการของโฟลเดอร์นี้, `minnix history --all` ทุกโปรเจกต์, `minnix history --clear` ลบแชตที่บันทึกทั้งหมดของทุกโปรเจกต์หลังพิมพ์ y ยืนยัน
- ตั้ง `MINNIX_NO_HISTORY=1` เพื่อปิดการบันทึกทั้งหมด

## หน้าต่างบริบท

หลังทุกคำตอบจะแสดง `บริบท 12% · 7.9k / 65.5k` (ใช้ `usage.total_tokens` เทียบ `contextLimit` จากเซิร์ฟเวอร์) เมื่อใช้ถึง 80% หรือเซิร์ฟเวอร์ตอบ `context_length` CLI จะสรุปประวัติครึ่งเก่าเป็นข้อความสั้นแล้วทำต่ออัตโนมัติ โดยไม่แยกคู่ tool call กับผลลัพธ์ และเก็บคำสั่งล่าสุดของคุณไว้ สั่งเองได้ด้วย `/compact`

## License

Apache License 2.0 ตั้งแต่ v0.2.0 ดู [LICENSE](LICENSE) และ [NOTICE](NOTICE) ส่วน v0.1.0 และก่อนหน้าปล่อยแบบ CC0 1.0 ชื่อและโลโก้ MinNix เป็นเครื่องหมายการค้า ดู [TRADEMARKS.md](TRADEMARKS.md)
