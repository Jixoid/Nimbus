# Nimbus

[![CI](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Jixoid/Nimbus/actions/workflows/ci.yml)
[![Sürüm](https://img.shields.io/github/v/release/Jixoid/Nimbus)](https://github.com/Jixoid/Nimbus/releases/latest)
[![Lisans](https://img.shields.io/github/license/Jixoid/Nimbus)](LICENSE)
![Rust](https://img.shields.io/badge/rust-stable-orange?logo=rust)

Masaüstü (Linux, Windows), Android ve tarayıcılar için Rust ile geliştirilen bir kullanıcı arayüzü (UI) iskeleti ve 2D motoru. Bildirimsel bir arayüz dilini (**QDL**), Vulkan 1.1+ veya WebGPU ile çalışan 2D çizim motorunu, dinamik Material 3 / Monet tema sistemini ve yay animasyonlarını bir araya getirir.

Diğer diller: [English](README.md)

---

## Özellikler

- **2D Çizim Motoru:** HiDPI ölçekleme, font atlası ile metin çizimi ve pipeline önbellekleme sunan Vulkan 1.1+, tarayıcılarda ise WebGPU altyapısı. Başka bir GPU cihazından (ör. oyun motoru) gelen görüntüleri gömmek için isteğe bağlı `external_memory` desteği sunar.
- **Bildirimsel Arayüz (QDL):** Rust builder API'sinin yanında yerleşim, stil ve olay bağlamalarını tanımlamak için hafif bir işaretleme dili.
- **Dinamik Tema:** Açık ve koyu mod destekli Material 3 / Monet renk paletleri.
- **Girdi & Animasyon:** Yay ve geçiş eğrisi animasyonları, esneyen overscroll ile dokunmatik kaydırma, sürükle-bırak, tam klavye gezinme/kısayol desteği ve kalem (stylus) desteği (hover, basınç, avuç içi reddi, Android el yazısı/karalama).
- **Mobil Uyumluluk:** Sistem çubukları, kamera deliği ve ekran klavyesi için safe-area / edge-to-edge yerleşim yönetimi; dokunmatik metin seçim tutamaçları ve yerel Android metin eylem paneli.

---

## Kurulum

Nimbus crates.io üzerinde değildir. winit'in bir çatalını kullanır; Cargo bir bağımlılığın `[patch]` bölümünü dikkate almadığından kendi `Cargo.toml` dosyanızda ikisi de bulunmalıdır:

```toml
[dependencies]
nimbus = { git = "https://github.com/Jixoid/Nimbus" }

[patch.crates-io]
winit = { git = "https://github.com/Jixoid/winit", branch = "nimbus-csd" }
```

| Özellik | Varsayılan | |
| --- | --- | --- |
| `log` | açık | Günlük iletileri |
| `gamepad` | kapalı | Arayüzde oyun kumandasıyla gezinme; Linux (`libudev` gerekir) ve Windows |
| `accessibility` | kapalı | Arayüzü ekran okuyuculara anlatma; Linux ve Windows |
| `i18n` | kapalı | Fluent dosyalarından, kullanıcının dilinde metinler |
| `external_memory` | kapalı | Başka bir Vulkan veya D3D12 cihazının görüntülerini gösterme |

Kumandada yön tuşları ve sol çubuk odağı taşır; odaktaki bileşen o oku kullanıyorsa onu değiştirir. A etkinleştirir, B geri gider, LB ve RB önceki ve sonraki bileşene geçer, sağ çubuk kaydırır.

`accessibility` açıkken, yalnızca simgesi olan bir düğme ipucundaki yazıyla ya da QDL'de `accessible_name`, kodda `UiTree::set_accessible_name` ile verilen adla okunur. Android eksik: AccessKit orada yalnızca `GameActivity` ile çalışır. Metin alanlarında yalnızca metnin tamamı bildirilir, imlecin yeri bildirilmez.

Bir yazı tipinde olmayan karakterler Linux, Windows ve Android'de sistemin yazı tiplerinden gelir. Tarayıcıda bunun için `FontManager::add_fallback` ile bir yazı tipi verilir. Yazı her zaman soldan sağa dizilir; bu yüzden Arapça ve İbranice henüz doğru yazılmaz.

Masaüstünde ve Android'de GPU sıfırlanır ya da ayrılırsa pencereler yeni bir aygıtla devam eder. Kendi dokuları veya pipeline'ları olan uygulama, bunları `Application::set_on_device_restored` içinde yeniden oluşturur.

Arayüz dili [docs/qdl.md](docs/qdl.md), çeviriler [docs/i18n.md](docs/i18n.md) belgesinde; bildirim, medya, konum ve diğer hizmetler [docs/platform_services.md](docs/platform_services.md) belgesinde anlatılır (İngilizce).

---

## Eklentiler

| Paket | Açıklama |
| --- | --- |
| `nimbus_ui_dock` | Yerleşim panelleri ve bölünmüş düzenler |
| `nimbus_ui_inspector` | Özellik denetçisi bileşenleri (renk, dosya, vektör, arama seçici, sayfa listesi, istem penceresi, görsel görünümü) |
| `nimbus_ui_code` | İşaret aralıkları ve otomatik tamamlama destekli kod editörü |
| `nimbus_ui_timeline` | Çoklu seçim destekli anahtar kare zaman çizelgesi ve eğri editörü |
| `nimbus_ui_gizmo` | 3D dönüşüm ve yönlendirme gizmo'ları |
| `nimbus_ui_purple_print` | Görsel düğüm grafiği editörü |

---

## Örnekler & Geliştirme

Masaüstü demoları:

```bash
cargo run --example demo
cargo run --example notes
```

Android demosu (Android SDK/NDK ve `cargo-ndk` gerektirir):

```bash
cd examples/demo_android && ./build_apk.sh
```

Web demosu (Rust'ın `wasm32-unknown-unknown` hedefini ve `wasm-bindgen-cli` aracını gerektirir; sürümü betik söyler):

```bash
./examples/demo_web/build_web.sh --serve
```

Masaüstündeki `demo` örneğinin aynısıdır; diğer uygulamalar da tarayıcı için aynı şekilde derlenir. İlk pencere, id'si `nimbus` olan canvas'ı, yoksa bütün sayfayı kaplar.

Tarayıcıda farklı olanlar:

- WebGPU gerekir; sayfalar onu yalnızca `localhost` üzerinden veya HTTPS ile alır.
- Sayfa bekleyemediği için diyaloglar yalnızca `_async` işlevleriyle çalışır. Kaydedilen dosya indirilir, klasör seçilemez.
- İş parçacığı ve dosya sistemi yoktur: zamanlayıcı için `nimbus::platform::run_later`, `std`'deki yerine `nimbus::core::Instant`, dosyalar için `PickedFile::read` ve `write` kullanılır.
- Giriş yöntemleri (IME), ölü tuşlar, telefonların ekran klavyesi ve sayfaya bırakılan dosyalar henüz çalışmaz.
- F5, F11, F12 ile yenileme ve geliştirici araçları kısayolları tarayıcıda kalır.

Çalışma alanı kontrolü (tüm çalışma alanında Clippy ve testleri çalıştırır):

```bash
cargo self-test
```

---

## Görseller

| | |
| :---: | :---: |
| ![Genel arayüz demosu](/images/test.png)<br>*Genel arayüz demosu* | ![PurplePrint düğüm grafiği](/images/test_pp.png)<br>*PurplePrint düğüm grafiği* |
| ![Yerleştirilebilir paneller](/images/test_dock.png)<br>*Yerleştirilebilir paneller* | ![Zaman çizelgesi ve eğriler](/images/test_timeline.png)<br>*Zaman çizelgesi ve eğriler* |
| ![Özellik denetçisi](/images/test_inspector.png)<br>*Özellik denetçisi* | ![3D gizmo](/images/test_gizmo.png)<br>*3D gizmo* |

### Android

![Kalemle el yazısı: çizginin kalınlığı basınca göre değişir](/images/test_on_android.png)
*Kalemle el yazısı: çizginin kalınlığı basınca göre değişir*

### Web

![Aynı demo tarayıcıda, WebGPU ile çiziliyor](/images/test_on_web.png)
*Aynı demo tarayıcıda, WebGPU ile çiziliyor*

---

## Lisans

Bu proje Mozilla Public License Version 2.0 (MPL-2.0) altında lisanslanmıştır.

Telif Hakkı (c) 2025-2026 Kadir Aydın.

---

## QAOS

Açık kaynak topluluğu tarafından ❤️ ile geliştirilmiştir.
