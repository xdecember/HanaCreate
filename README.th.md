<p align="left">
  <img src="assets/app-icon/hanacreate-1024.png" alt="ไอคอนแอป HanaCreate" width="256">
</p>

# HanaCreate

[English](README.md) | [ภาษาไทย](README.th.md) | [简体中文](README.zh-CN.md)

HanaCreate แอปวาดภาพดิจิทัลฟรีและโอเพนซอร์สสำหรับแท็บเล็ต Android, Windows และ Linux โดยมีแท็บเล็ต Android เป็นเป้าหมายหลัก ปัจจุบันแอปใช้เอ็นจินวาดภาพ Rust และตัวเรนเดอร์ GPU ที่สืบทอดจาก ProCraft ภายใต้ UI แบบ Kotlin และ Jetpack Compose บน Android และ egui บนเดสก์ท็อป ขณะเดียวกันกำลังสร้าง crate ใหม่ของ HanaCreate เองสำหรับเอกสาร การแก้ไข การจัดเก็บ และการเรนเดอร์ เพื่อมาแทนที่เอ็นจินเดิมโดยคงขั้นตอนการวาดที่คุ้นเคยไว้

repository นี้เก็บประวัติ commit ของ ProCraft ไว้เพื่อการอ้างอิงที่มา แต่พัฒนา HanaCreate แยกเป็นผลิตภัณฑ์ของตัวเองและไม่ได้ merge branch จากต้นทางเป็นประจำ การเปลี่ยนแปลงที่เป็นประโยชน์จากต้นทางจะถูกดึงมาเป็นราย commit หรืออ้างอิง pull request เพื่อตรวจสอบ แล้วนำมาเขียนใหม่หรือพอร์ตเฉพาะส่วน ชื่อ crate, namespace ของ Android, ชื่อไฟล์ binary และ build property เดิมยังอยู่ระหว่างการทยอยเปลี่ยนชื่อ

## สถานะโครงการ

แอปยังอยู่ระหว่างการพัฒนาอย่างต่อเนื่อง แอป Android มีเครื่องมือวาดและแก้ไขที่ใช้งานได้แล้ว แต่การวาดและการบันทึกไฟล์งานยังคงทำงานผ่านเอ็นจินเดิมที่มาจาก ProCraft

crate ชุดใหม่ของ HanaCreate ผ่านการทดสอบฝั่ง host ในปัจจุบันแล้ว บน Android มีเซสชัน Standard Paint แบบ native ทำงานคู่กับแคนวาสเดิม โดยรับเส้นปากกาที่วาดเสร็จแล้วและบันทึก revision ลง `native.session.sqlite` เมื่อแอปย้ายไปทำงานเบื้องหลังหรือปิดหน้างาน บนเดสก์ท็อป แอปสามารถบันทึกและเปิดไฟล์ `.hanacreate` ผ่าน bridge ได้ ส่วน kernel ของตัวเรนเดอร์ GPU แบบ tile ยังไม่ได้ผูกเข้ากับแคนวาสหลักของแอป งานทดสอบความเข้ากันได้ข้ามแพลตฟอร์มและระบบปล่อยเวอร์ชันแยกอิสระยังอยู่ระหว่างดำเนินการ

## ลิงก์และไฟล์ติดตั้ง

ลิงก์ต่อไปนี้ชี้ไปยังซอร์สโค้ด สัญญาอนุญาต และไฟล์ปล่อยเวอร์ชัน

- ซอร์สโค้ดอยู่ที่ [xdecember/HanaCreate](https://github.com/xdecember/HanaCreate)
- โปรเจกต์ต้นทาง ProCraft อยู่ที่ [bearcraft-studios/procraft](https://github.com/bearcraft-studios/procraft)
- สัญญาอนุญาต [MIT](LICENSE-MIT) หรือ [Apache-2.0](LICENSE-APACHE) ตามที่คุณเลือก
- Download เวอร์ชันที่ปล่อยได้ที่ [หน้า Releases ของ HanaCreate](https://github.com/xdecember/HanaCreate/releases)

การ push tag Git รูปแบบ `v*` จะสั่งรัน workflow ใน `.github/workflows/release.yml` ซึ่งต้องใช้ secret สำหรับลงนามแอป Android จากนั้นจะ build แพ็กเกจสำหรับแต่ละแพลตฟอร์มและสร้าง draft release บน GitHub พร้อมไฟล์ `SHA256SUMS.txt` ผู้ดูแลต้องเพิ่ม release notes และกดเผยแพร่ draft ก่อนไฟล์จึงจะนับเป็นการปล่อยเวอร์ชันสาธารณะ การรัน workflow หรือการสร้าง tag ในเครื่องยังไม่ถือว่าปล่อยเวอร์ชันแล้ว

ชื่อไฟล์ในระบบ release ยังใช้คำนำหน้า `procraft-` ที่สืบทอดมาจนกว่าจะเปลี่ยนชื่อเสร็จ

- แท็บเล็ต Android ใช้ `procraft-<version>-android-arm64.apk` ส่วนแท็บเล็ตรุ่นเก่าพวก ARM 32 bit ใช้ `procraft-<version>-android-legacy-armeabi-v7a.apk`
- เครื่อง Windows x64 ใช้ตัวติดตั้ง `.msi` หรือไฟล์พกพา `.zip` ส่วนแพ็กเกจ `windows-arm64` ใช้ได้เฉพาะเครื่อง PC แบบ ARM เช่นแล็ปท็อป Snapdragon
- Linux มีไฟล์ `.AppImage`, `.deb` และ `.tar.gz` สำหรับ `x86_64` และ `aarch64` โดยการจัดการวิดีโอและ PDF บน Linux ใช้แพ็กเกจ `ffmpeg` และ `poppler-utils` ของระบบ
- Build สำหรับ macOS universal `.dmg`, iPadOS unsigned `.ipa`, Windows ARM และ Linux ARM ขึ้นอยู่กับการตั้งค่า repository สาธารณะ, secret และตัวแปร `RELEASE_MAC` กับ `RELEASE_IPAD`

## สิ่งที่ใช้งานได้แล้ว

ความสามารถต่อไปนี้ทำงานผ่านเอ็นจินเดิมที่มาจาก ProCraft

- วาดเส้นด้วย brush ที่รองรับแรงกดปากกา พร้อมตัวปรับขนาดและความทึบ
- คลังแปรง, ชุดแปรง และ **Brush Studio** สำหรับปรับ stabilization, streamline, taper, tilt และ dynamics
- เลเยอร์, กลุ่ม, ความทึบ, การซ่อนและแสดง, alpha lock, clipping mask และ layer mask
- โหมดผสมสี (blend mode) ทั้งในเอ็นจินวาดภาพและตัวเรนเดอร์ GPU
- ตัวเลือกสี, ชุดสี (palette), ประวัติสี และหลอดดูดสี
- เครื่องมือเลือกพื้นที่, transform, crop และเส้นไกด์ช่วยวาด
- การปรับแต่งสีและฟิลเตอร์ เช่น curves, color balance, blur, sharpen, bloom, noise, liquify และ clone
- ข้อความ, รูปทรง, การไล่สี และภาพอ้างอิง
- ย้อนกลับและทำซ้ำ (undo/redo), กองงานในแกลเลอรี, การนำเข้าไฟล์งาน และการส่งออกรูปภาพ
- นำเข้าและส่งออก PNG และ JPEG, นำเข้า PSD และส่งออกเป็น PDF, TIFF, GIF และ MP4
- ปลั๊กอินเสริม `.procraft-plugin` ที่นำเข้าได้จากเมนู **Actions** แล้วเลือก **Plugins** ฟิลเตอร์ WGSL จะแสดงใน **Adjustments** และโมดูล WebAssembly แบบ sandbox ใช้ปรับพฤติกรรมแอป ปลั๊กอินทั้งหมดจะปิดไว้จนกว่าผู้ใช้จะเปิดเอง โดยปลั๊กอินที่มากับแอปอยู่ใน `plugins/` เช่น `krita-brushes` และ `vector-layers`

## ตัวอย่างการใช้งาน

ภาพและวิดีโอด้านล่างนำมาจากโปรเจกต์ต้นทาง ProCraft (`docs/images/`) เพื่อแสดงหน้าตาอินเทอร์เฟซที่สืบทอดมาระหว่างที่ HanaCreate กำลังย้ายไปใช้เอ็นจินและอัตลักษณ์ของตัวเอง

<p align="center">
  <img src="docs/images/demo.webp" alt="ตัวอย่างการวาดภาพจาก ProCraft แสดงการเลือกแปรง เลือกสี เลเยอร์ รูปทรง และ bloom" width="100%">
  <br>
  <sub>ภาพ <b>Dusk</b> วาดใน ProCraft ต้นทาง ดูวิดีโอเต็มได้ที่ <a href="docs/images/demo.mp4">docs/images/demo.mp4</a></sub>
</p>

<p align="center">
  <img src="docs/images/canvas.jpg" alt="ภาพที่วาดเสร็จบนแคนวาส พร้อมแถบเครื่องมือด้านบนและแถบปรับขนาดกับความทึบด้านข้าง" width="100%">
  <br>
  <sub>เลย์เอาต์แคนวาสวางเครื่องมือไว้แถบด้านบน และวางตัวปรับขนาด ความทึบ undo กับ redo ไว้แถบด้านข้าง</sub>
</p>

<table>
<tr>
<td width="50%"><img src="docs/images/brushes.jpg" alt="หน้าต่างคลังแปรงแสดงชุดแปรงและตัวอย่างเส้น"><br><sub>คลังแปรงพร้อมชุดแปรงและตัวอย่างเส้น</sub></td>
<td width="50%"><img src="docs/images/studio.jpg" alt="หน้าต่าง Brush Studio แสดงการตั้งค่ารูปร่างหัวแปรงและพื้นที่ลองวาด"><br><sub>Brush Studio สำหรับตั้งค่า stroke path, stabilization, taper, shape, grain, rendering, wet mix และ color dynamics</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/layers.jpg" alt="หน้าต่างเลเยอร์แสดงเจ็ดเลเยอร์พร้อมภาพย่อ โหมดผสมสี และปุ่มเปิดปิดการมองเห็น"><br><sub>หน้าต่างเลเยอร์พร้อมภาพย่อ โหมดผสมสี ปุ่มเปิดปิดการมองเห็น และสีพื้นหลัง</sub></td>
<td width="50%"><img src="docs/images/colour.jpg" alt="หน้าต่างเลือกสีแสดงวงแหวนสี วงกลมความอิ่มตัวและความสว่าง และแท็บชุดสี"><br><sub>หน้าต่างเลือกสีที่มีแท็บ Disc, Classic, Harmony, Value และ Palettes</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/adjust.jpg" alt="การปรับ Hue, Saturation และ Brightness แบบเรียลไทม์บนเลเยอร์ท้องฟ้า"><br><sub>การปรับแต่งภาพแบบเรียลไทม์พร้อมแถบเลื่อนแยกตามเครื่องมือ</sub></td>
<td width="50%"><img src="docs/images/transform.jpg" alt="เครื่องมือ Transform โหมด Warp แสดงตะแกรงดัดภาพบนเลเยอร์ดวงอาทิตย์"><br><sub>โหมด Transform ได้แก่ freeform, uniform, distort และ warp</sub></td>
</tr>
</table>

<p align="center">
  <img src="docs/images/actions.jpg" alt="หน้าต่าง Actions แท็บ Canvas แสดงคำสั่ง crop, เส้นไกด์, animation assist, page assist และภาพอ้างอิง" width="100%">
  <br>
  <sub>หน้าต่าง Actions สำหรับเพิ่มไฟล์และข้อความ ตั้งค่าเส้นไกด์และตัวช่วยแคนวาส ส่งออกงาน วิดีโอไทม์แลปส์ และการตั้งค่าแอป</sub>
</p>

## ไฟล์แปรงที่รองรับ

นำเข้าไฟล์แปรงได้จากตัวจัดการไฟล์ หรือในคลังแปรงโดยกด **+** แล้วเลือก **Add from File**

| ชนิดไฟล์ | วิธีที่ HanaCreate อ่านไฟล์ | การรองรับปลั๊กอินเอ็นจิน |
|---|---|---|
| `.brush`, `.brushset`, `.brushlibrary` | อ่านไฟล์ได้โดยตรง เก็บค่าตั้งทั้งหมด และแก้ไขต่อใน **Brush Studio** ได้ | ไม่จำเป็น |
| `.abr` (Photoshop) | แปลงหัวแปรง เท็กซ์เจอร์ และ dynamics ให้เป็นโมเดลแปรงของ HanaCreate | ยังไม่มี |
| `.gbr`, `.gih`, `.vbr` (GIMP) | แปลงหัวแปรง, pipe image และแปรงที่สร้างจากพารามิเตอร์เข้าโมเดลแปรงของ HanaCreate | ยังไม่มี |
| `.kpp`, `.bundle` (Krita) | แปลง preset และ bundle เข้าโมเดลแปรงของ HanaCreate | ปลั๊กอิน `krita-brushes` ที่มากับแอปวาดแบบ pixel, color smudge และ MyPaint ตามแนวทางของ Krita |
| `.sut`, `.sutg` (Clip Studio Paint) | อ่าน sub tool จาก SQLite และแปลงค่าตั้งเข้าโมเดลแปรงของ HanaCreate ส่วนวัสดุที่อยู่ใน container เข้ารหัสจะใช้ภาพ preview แทน | ยังไม่มี |

แปรงที่แปลงมาจากแอปอื่นจะรักษาหน้าตาให้ใกล้เคียงเท่าที่เอ็นจินเดิมทำได้ หากต้องการใช้ตัวเรนเดอร์ของปลั๊กอิน ให้เปิดใช้งานปลั๊กอินที่เมนู **Actions** แล้วเลือก **Plugins**

## แพลตฟอร์มที่มีใน repository

| แพลตฟอร์ม | สถานะปัจจุบัน |
|---|---|
| แท็บเล็ต Android | เป้าหมายหลัก ใช้ application ID เป็น `com.hanacreate` รองรับตั้งแต่ Android 8.0 (API 26) และตั้ง `targetSdk` เป็น 36 |
| Windows | มีแอปเดสก์ท็อปและสคริปต์แพ็กเกจอยู่ใน `desktop/` และ `packaging/windows/` |
| Linux | มีแอปเดสก์ท็อปและสคริปต์แพ็กเกจอยู่ใน `desktop/` และ `packaging/linux/` |
| iPad | มีโปรเจกต์ SwiftUI และสคริปต์สร้าง IPA แบบไม่ลงนามอยู่ใน `ios/` การแจกจ่ายและการทดสอบบนเครื่องจริงยังมีจำกัด |
| macOS เดสก์ท็อป | มีสคริปต์แพ็กเกจและงาน release เสริม แต่ยังไม่ใช่เป้าหมายสาธารณะที่ผ่านการตรวจสอบแล้ว |
| โทรศัพท์ | ไม่มีแอปแยกสำหรับโทรศัพท์หรืออินเทอร์เฟซ Pocket ใน repository นี้ |

## ความเข้ากันได้กับไฟล์ `.clip` ของ Clip Studio Paint

ตัวนำเข้าไฟล์ `.clip` สามารถอ่าน metadata ของเอกสาร, โครงสร้างเลเยอร์, ข้อมูล raster, ข้อมูลต้นฉบับเวกเตอร์ และ snapshot ไทม์แลปส์แบบ V2 ที่รองรับ ปัจจุบันทดสอบกับไฟล์ตัวอย่างเพียงสองไฟล์ ผลลัพธ์จึงอธิบายเฉพาะสองไฟล์นั้นและไม่ได้ยืนยันความเข้ากันได้กับไฟล์ `.clip` ทั้งหมด

| ส่วนงาน | พฤติกรรมปัจจุบัน | สิ่งที่ยังต้องทำต่อ |
|---|---|---|
| เลเยอร์ raster | อ่านลำดับชั้นเลเยอร์, ข้อมูล raster และภาพ preview ได้ | ทดสอบไฟล์รูปแบบอื่นและกรณีขอบเพิ่มเติม |
| เลเยอร์เวกเตอร์ | เก็บข้อมูลเวกเตอร์ต้นฉบับคู่กับภาพ raster ที่ฉายออกมาเพื่อแสดงผลและวาดทับ | ทำเส้นเวกเตอร์ที่แก้ไขได้และการเล่นซ้ำสไตล์แปรงแบบ native |
| Brush style | ไลบรารี `clipfile-rs` เปิดให้เข้าถึงข้อมูล BrushStyle และ effector graph ได้แล้ว | เชื่อมข้อมูลต้นฉบับเข้ากับโมเดลแปรงของ HanaCreate และเทียบผลกับ Clip Studio Paint |
| Stroke dynamics | เอ็นจินเดิมรองรับแรงกด, ความเร็ว, มุมเอียง, smoothing และ stabilization | map และตรวจสอบ flag ของ input source และ dynamics ของแปรงที่นำเข้าจาก `.clip` |
| ไทม์แลปส์ V2 | นำเข้า snapshot PNG ทั้ง 12 ภาพของไฟล์ตัวอย่างเก็บเป็นเฟรม JPEG ในพื้นที่เก็บไทม์แลปส์ | เก็บจังหวะเวลาการบันทึกและการเข้ารหัสเฟรมต้นฉบับไว้ |
| ไทม์แลปส์ V1 | เก็บ archive ต้นฉบับไว้ รายการที่ทดสอบมีค่า sequence 15,869 กระจายอยู่ใน blob บีบอัด 11 ก้อน | ถอดรหัส payload `Offscreen` และสร้างเฟรม `GMIK` กับ `GMID` ขึ้นมาใหม่ |
| โหมดผสมสี | เอ็นจินและตัวเรนเดอร์รองรับโหมดผสมสีหลายแบบ | ทดสอบโหมดที่ไม่ใช่ Normal เพราะไฟล์ตัวอย่างทั้งสองใช้ Normal ทุกเลเยอร์ |
| Mask และแอนิเมชัน | แอปมีเครื่องมือ mask และแอนิเมชัน | ทดสอบไฟล์ `.clip` ที่มี mask และแทร็กแอนิเมชันจริง |

archive ไทม์แลปส์ V1 ที่ทดสอบมีขนาด 473,780,469 ไบต์ ตัวนำเข้าอ่านแบบ stream และตรวจสอบ blob บีบอัดทั้ง 11 ก้อน ซึ่งถอดรหัสได้ 565,314,008 ไบต์ ข้อมูลที่ถอดรหัสขึ้นต้นด้วย marker `20CE` และมี record `GMIK` กับ `GMID` ที่บรรจุ payload `Offscreen` พร้อมลายเซ็นไฟล์ JPEG โครงสร้างนี้ไม่ใช่รูปแบบ WebP ที่ตัวทำดัชนี V2 ใช้ ดังนั้น HanaCreate จึงยังไม่สามารถสร้างเฟรม V1 ขึ้นมาเล่นได้

เมื่อไฟล์ `.clip` มีขนาดไม่เกินขีดจำกัดการเก็บ 512 MiB ตัวนำเข้าจะเก็บไฟล์ archive ต้นฉบับไว้ใช้งานต่อในอนาคต การเก็บไฟล์ต้นฉบับไม่ได้หมายความว่า HanaCreate แก้ไขหรือเล่นข้อมูลที่ยังไม่รองรับได้แล้ว

## งานที่กำลังพัฒนา

- รูปแบบแพ็กเกจ native `.hanacreate` (`HNCREAT1`) เดสก์ท็อปบันทึกและเปิดกลับได้ และ Android ส่งออกได้ ขณะที่เอ็นจินเดิมยังดูแลการวาดและการบันทึกไฟล์งานหลัก ตัวเขียนข้อมูลเขียนแบบ stream ทีละ object และไฟล์ SQLite sidecar เก็บ journal การแก้ไขพร้อมรายงานการกู้คืน ยังเหลือการทดสอบแคนวาสขนาดใหญ่บน Android
- crate ชุดใหม่ของ HanaCreate สำหรับเอกสาร, การแก้ไข และนโยบายตัวเรนเดอร์ การสลับออกจากเอ็นจินเดิมยังรอให้ตัวเรนเดอร์แบบ native และ adapter ของ UI ผ่านเกณฑ์การย้ายระบบ
- ขั้นตอนการทำงาน 3D painting และการตรวจสอบไฟล์ OBJ กับ USDZ
- การแก้ไขเวกเตอร์แบบไม่สูญเสียข้อมูล และเลเยอร์ผสมระหว่าง raster กับเวกเตอร์
- การเชื่อมข้อมูล BrushStyle, effector graph, แรงกด, ความเร็ว และ stabilization จาก Clip Studio Paint
- การสร้างเฟรมไทม์แลปส์ V1 ของ `.clip` ขึ้นมาใหม่ และการทดสอบไฟล์ตัวอย่าง `.clip` เพิ่มเติมสำหรับโหมดผสมสี, mask และแอนิเมชัน
- การทดสอบประสิทธิภาพและหน่วยความจำข้ามอุปกรณ์
- การเปลี่ยนชื่อและอัตลักษณ์ผลิตภัณฑ์ออกจากชื่อ crate, ชื่อ binary และ metadata ที่สืบทอดจาก ProCraft

## สิ่งที่ยังไม่มีใน repository นี้

- การเผยแพร่หรือหน้ารายการบนแอปสโตร์ทางการ
- เซิร์ฟเวอร์ Discord, ลิงก์เชิญ หรือช่องทางสนับสนุนชุมชนอย่างเป็นทางการของ HanaCreate
- กำหนดการปล่อยเวอร์ชันหรือการรับประกันการสนับสนุน
- ความเข้ากันได้สมบูรณ์ของเอกสาร, แปรง หรือไทม์แลปส์จาก Clip Studio Paint
- เส้นเวกเตอร์ที่แก้ไขได้จากการนำเข้า `.clip` และตัวเล่นไทม์แลปส์ V1 ของ `.clip`
- การยืนยันการนำเข้า mask, แทร็กแอนิเมชัน และโหมดผสมสีที่ไม่ใช่ Normal จาก `.clip`
- แอปแยกสำหรับโทรศัพท์

## การติดตั้งบน iPad

หากมีไฟล์ `procraft-<version>-ipados-unsigned.ipa` สามารถติดตั้งด้วยเครื่องมือ sideload ที่ลงนามไฟล์ด้วย Apple ID ของคุณเอง

- **AltStore** (Windows หรือ macOS) ติดตั้ง AltServer บนคอมพิวเตอร์และ AltStore บน iPad จากนั้นเปิด **My Apps** ใน AltStore แตะ **+** แล้วเลือกไฟล์ `.ipa`
- **SideStore** (ไม่ต้องใช้คอมพิวเตอร์หลังตั้งค่าเสร็จ) ตั้งค่า SideStore ตามคู่มือของเครื่องมือนั้น จากนั้นเปิด **My Apps** แตะ **+** แล้วเลือกไฟล์ `.ipa`
- **Sideloadly** (Windows หรือ macOS) เสียบ iPad เข้าคอมพิวเตอร์ ลากไฟล์ `.ipa` ใส่ Sideloadly กรอก Apple ID แล้วกด **Start**

เมื่อเปิดใช้งานครั้งแรก iPadOS จะให้คุณกดเชื่อถือ Apple ID ที่ **Settings**, **General** และ **VPN & Device Management** สำหรับ iPadOS 16 ขึ้นไปต้องเปิด **Developer Mode** ที่ **Settings** และ **Privacy & Security** แอปที่ลงนามด้วย Apple ID ฟรีจะใช้งานได้ 7 วันก่อนต้องต่ออายุ และติดตั้งได้พร้อมกันสูงสุด 3 แอป

## การ build จากซอร์สโค้ด

### Android

Gradle จะคอมไพล์เอ็นจิน Rust ด้วย `cargo-ndk`, สร้าง binding ของ Kotlin และแพ็กเป็นแอป Android

เครื่องมือที่ต้องใช้ตาม `android/app/build.gradle.kts` มีดังนี้

- `rustup` พร้อม target `aarch64-linux-android` และ `x86_64-linux-android`
- `cargo-ndk` (ติดตั้งด้วย `cargo install cargo-ndk --version "^4" --locked`)
- Android SDK ที่มี `compileSdk` 37 และ NDK `30.0.16248370`
- JDK 17 หรือใหม่กว่า

สร้างไฟล์ debug APK สำหรับ ABI ค่าเริ่มต้น (`arm64-v8a` และ `x86_64`)

```sh
cd android
./gradlew assembleDebug
```

สร้างไฟล์ release APK สำหรับแท็บเล็ต ARM 64 บิต

```sh
cd android
./gradlew assembleRelease -Pprocraft.abis=arm64-v8a
```

เมื่อกำหนดคีย์ลงนามสำหรับ release Gradle จะใช้คีย์นั้นลงนาม APK หากไม่ได้กำหนดไว้ Gradle จะใช้คีย์ debug แทน เว้นแต่จะสั่ง build แบบไม่ลงนาม

### เดสก์ท็อป

รันแอปเดสก์ท็อปจากโฟลเดอร์รากของ repository

```sh
cargo run --release -p procraft-desktop
```

สร้างตัวติดตั้ง Windows ด้วย `packaging/windows/package.ps1` (ต้องมี WiX) และสร้างแพ็กเกจ Linux หรือ AppImage ด้วย `packaging/linux/package.sh` (ต้องมี `nfpm` และ `appimagetool`)

### iPad

แอป iPad ใช้ SwiftUI ครอบ core ฝั่ง Rust สร้างไฟล์ `.ipa` แบบไม่ลงนามบนเครื่อง Mac ที่มี Xcode และ XcodeGen

```sh
ios/build-ipa.sh
```

### การทดสอบ

รันชุดทดสอบของ Rust workspace จากโฟลเดอร์ราก

```sh
cargo test --workspace
```

การทดสอบ GPU บางรายการต้องใช้การ์ดจอหรืออุปกรณ์กราฟิกที่รองรับ ส่วนพฤติกรรมบน Android และ iPad ยังต้องทดสอบบนอุปกรณ์จริง

## โครงสร้าง repository

| พาธ | เนื้อหา |
|---|---|
| `crates/hanacreate-document` | โครงสร้างกราฟเอกสาร, ขอบเขตแคนวาส, เนื้อหาเลเยอร์ และรหัสโหมดผสมสีของ HanaCreate |
| `crates/hanacreate-engine` | ธุรกรรมการแก้ไขและระบบ undo กับ redo ของ HanaCreate |
| `crates/hanacreate-renderer` | ตัวเรนเดอร์อ้างอิงฝั่ง CPU, kernel สำหรับ stamp และ composite ฝั่ง GPU, งบประมาณ tile แยกส่วน, การเชื่อม cache ของ tile ที่ถอดรหัสแล้ว และการจัดสรร buffer ของ `wgpu` |
| `crates/hanacreate-storage` | การบันทึกและเปิดแพ็กเกจ `HNCREAT1`, การเผยแพร่ไฟล์แบบ atomic, การตัดประวัติเก่า และ SQLite revision store |
| `crates/hanacreate-session` | เซสชัน native แบบ headless ที่รวม document engine, renderer และ storage เข้าด้วยกัน |
| `crates/hanacreate-bridge` | adapter ระหว่างกองเลเยอร์แบบแบนเดิมกับโครงสร้าง tile tree ของเอกสาร native |
| `crates/engine` | โค้ดเดิมจาก ProCraft สำหรับเอกสาร, แปรง, เส้นวาด, การนำเข้าส่งออก และเรขาคณิต |
| `crates/gpu` | โค้ดเดิมจาก ProCraft สำหรับตัวเรนเดอร์ `wgpu`, การรวมภาพ และฉาก 3D |
| `crates/core` | พฤติกรรมแอปร่วมเดิม, แกลเลอรี, เครื่องมือแก้ไข, การส่งออก, ปลั๊กอิน, UniFFI binding และที่เก็บไทม์แลปส์ |
| `android` | แอป Android และไฟล์ build ของ Gradle |
| `desktop` | แอปเดสก์ท็อปสำหรับ Windows และ Linux (`procraft-desktop`) |
| `ios` | แอป iPad แบบ SwiftUI และสคริปต์ build |
| `packaging` | สคริปต์สร้างแพ็กเกจสำหรับ Windows, Linux และ macOS |
| `plugins` | ปลั๊กอินเสริม เช่น `krita-brushes` และ `vector-layers` |
| `tools` | สคริปต์ช่วยเหลือ เช่น การสร้างไอคอน (`tools/icons/draw_icons.py` และ `tools/app-icon/`) |
| `docs` | เอกสารสถาปัตยกรรม, บันทึกการตรวจสอบต้นทาง, บันทึกหลักฐาน และคู่มือ |

## เอกสารเพิ่มเติม

- [สถาปัตยกรรมและสถานะการพัฒนา](docs/HANACREATE_ARCHITECTURE.md)
- [แผนเขียนเอ็นจิน native ใหม่](docs/HANACREATE_ENGINE_REWRITE_PLAN.md)
- [รูปแบบแพ็กเกจ `.hanacreate`](docs/HANACREATE_FORMAT.md)
- [ชุดไฟล์ทดสอบความเข้ากันได้](docs/COMPATIBILITY_CORPUS.md)
- [บันทึกหลักฐาน Procreate 5.4.8](docs/PROCREATE_548_EVIDENCE.md)
- [คู่มือพัฒนาปลั๊กอิน](docs/plugins.md)
- [แปรงที่มากับแอป](docs/stock-brushes.md)
- [การเตรียมทรัพยากรตอนเปิดแอป](docs/STARTUP_RESOURCE_ADMISSION_AND_PRELOAD.md)
- [บันทึกการตรวจสอบต้นทาง (2026-12-22)](docs/UPSTREAM_REVIEW_2026-12-22.md)
- [ไฟล์ไอคอนแอป](assets/app-icon/README.md)
- [คู่มือสไตล์ไอคอน](docs/icons/STYLE_GUIDE.md)
- [ประกาศซอฟต์แวร์บุคคลที่สาม](NOTICE)
- [เครดิตและที่มาของ asset](ATTRIBUTION.md)

## สัญญาอนุญาต

HanaCreate เผยแพร่ภายใต้ [MIT License](LICENSE-MIT) หรือ [Apache License 2.0](LICENSE-APACHE) ตามที่คุณเลือก ดูรายละเอียดไลบรารี ฟอนต์ ไอคอน และ asset ของบุคคลที่สามได้ที่ [NOTICE](NOTICE) และ [ATTRIBUTION.md](ATTRIBUTION.md)
