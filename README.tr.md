[![CI](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml)
[![Sürüm](https://img.shields.io/github/v/release/Jixoid/Nimbus)](https://github.com/Jixoid/Nimbus/releases/latest)
[![Lisans](https://img.shields.io/github/license/Jixoid/Nimbus)](LICENSE)
![Rust](https://img.shields.io/badge/rust-stable-orange?logo=rust)

Rust ile geliştirilen bir kullanıcı arayüzü (UI) iskeleti ve 2D motoru. Bildirimsel bir arayüz dili (**QDL**), Vulkan tabanlı 2D çizim motoru, dinamik Material 3 / Monet tema sistemi ve yay animasyonlarını masaüstü ile Android için bir araya getirir.

Diğer diller: [en](README.md)

---

## Özellikler

- **2D Çizim Motoru:** Masaüstü ve Android için Vulkan 1.1+ desteği, HiDPI ölçekleme ve font atlası ile metin çizimi. Yeni Vulkan özellikleri cihazda varsa kullanılır, hiçbiri zorunlu değildir. Başka bir GPU cihazının görüntülerini gösteren programlar (oyun motoru gibi) `external_memory` özelliğini açar. `FontManager::load_from_bytes("ad", bytes)`, metni olan her bileşenin aldığı `FontId`'yi verir; yerine sığmayan etiketler üç noktayla biter.
- **Bildirimsel Arayüz (QDL):** Yerleşim, stil ve olay bağlamalarını tanımlamak için sade bir işaretleme dili.
- **Dinamik Tema:** Açık ve koyu mod destekli Material 3 / Monet renk paletleri.
- **Animasyon & Girdi:** Yay ve geçiş eğrisi animasyonları, esneyen overscroll ile dokunmatik kaydırma, sürükle-bırak ve işletim sistemi imleç desteği.
- **Klavye & Metin:** Bütün metin ve sayı alanlarında seçim, pano, geri alma ve kelime kelime gezinme; Tab ile gezinme; liste, sekme ve menülerde ok tuşları; diyalogları kapatan Escape. Menü öğesinin `shortcut` değeri kendiliğinden çalışır; bir metin alanı odaktayken seçilen öğe önce o alana sunulur, yani Düzen menüsüne yalnızca ad ve kısayol yazmak yeter; `UiTree::register_shortcut_str("Ctrl+K", |tree: &mut UiTree| ...)` başka kısayollar ekler, `register_shortcut_in` ise kısayolu pencerenin bir bölümüyle sınırlar.
- **Bileşenler (`nimbus_ui`):**
  - **Girdi & Kontroller:** `Button`, `Check`, `Radio`, `Switch`, `Slider`, `Interval`, `SpinBox`, `FloatSpinBox`, `Edit`, `TextArea`, `CodeEditor`, `ComboBox`, `DragSource`, `DropZone`.
  - **Gezinme & Veri:** `Tabs`, `Choice`, `MenuBar`, `Popup`, `TreeView`, `Collapsible`.
  - **Geribildirim & Gösterim:** `Text`, `ProgressBar`, `MultiProgressBar`, `Spinner`, `Tooltip`, `Dialog`, `Toast`.
  - **Düzen & Konteynerler:** `HBox`, `VBox`, `Flow`, `Stack`, `Card`, `ScrollView`, `SafeArea`, `Spacer`, `Viewport`. Telefonlarda içerik sistem çubuklarının, kamera deliğinin ve klavyenin altında kalmaz; `WindowBuilder::edge_to_edge(true)` içeriğe tüm ekranı verir, görünür kalması gereken yerler için `SafeArea` vardır.
- **Eklentiler:** Yerleşim pencereleri (`nimbus_ui_dock`), renk, dosya ve vektör alanlarıyla özellik denetçisi (`nimbus_ui_inspector`), kod editörü (`nimbus_ui_code`), zaman çizelgesi (`nimbus_ui_timeline`), 3D gizmo (`nimbus_ui_gizmo`) ve düğüm grafiği (`nimbus_ui_purple_print`) için isteğe bağlı paketler.

---

## Demoyu Çalıştırma

Masaüstü, bütün bileşenler ve küçük bir not uygulaması:

```bash
cargo run --example demo
cargo run --example notes
```

Android (Android SDK/NDK ve `cargo-ndk` gerektirir):

```bash
cd examples/demo_android && ./build_apk.sh
```

---

## Geliştirme

`cargo self-test` bütün çalışma alanında Clippy'yi ve testleri çalıştırır.

---

## Görseller

![Genel arayüz demosu](/images/test.png)
*Genel arayüz demosu.*

![PurplePrint düğüm grafiği](/images/test_pp.png)
*PurplePrint düğüm grafiği.*

![3D gizmo](/images/test_gizmo.png)
*3D gizmo.*

### Android üzerinde test

![Android demosu](/images/test_on_android.png)
*Android demosu.*

---

## Lisans

Bu proje Mozilla Public License Version 2.0 (MPL-2.0) altında lisanslanmıştır.

Telif Hakkı (c) 2025-2026 Kadir Aydın.

---

Açık kaynak topluluğu tarafından ❤️ ile geliştirilmiştir.
