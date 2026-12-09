# MERGEN3D — Geliştirme Planı

> **MERGEN3D** (Molecular & Electronic Rendering Graphics Engine): kristal yapılar, moleküller, hacimsel veriler
> (elektron/nükleer yoğunluk, orbitaller) ve kristal morfolojileri için yüksek performanslı 3D görselleştirme ve
> modelleme programı. Adını Türk mitolojisindeki bilgelik ve akıl tanrısı Mergen'den alır.
>
> **Durum (2026-12-09):** Faz 0–5 tamamlandı ve onaylandı (5c ile Faz 5 kapandı; 413 test). v0.2.0 (Faz 4–5) 2026-12-08'de yayımlandı. v0.2 sağlamlaştırma turu onaylandı ve GitHub'a gönderildi (`f2c1584`, 418 test). **Faz 6a — Kırınım** onaylandı (2026-12-08, 447 test) ve lokalde commit edildi (`f14d2db`), GitHub'a gönderilmedi; ardından kapatma tuşları düzeltildi (`28f5ec6`, `f306b10`, 452 test). **Faz 6b — Yapı analizi ve Wulff** onaylandı (2026-12-09, 489 test; §5 "Faz 6b sonuçları") ve lokalde commit edildi, GitHub'a gönderilmedi; sıradaki **Faz 6c — Bader, simetri paneli ve sağlamlık**. Faz 6'nın tasarımı 2026-12-08'de kararlaştırıldı (§5 "Faz 6 kararları", §9 madde 8). Sürümler her fazda değil, kullanıcı istediğinde yayımlanıyor. · **Son güncelleme:** 2026-12-09
>
> Genel durum, yapılanlar, yapılacaklar ve ertelenenler §0'da.

---

## 0. İlerleme özeti

Tamamlanan işlerin üstü çizili (~~iş~~ ✔); ölçümler ve ayrıntılar §5'teki faz sonuçlarında. §0.1 genel durumu, §0.2 faz faz yapılanları, §0.3 yapılacakları, §0.4 bütün fazlardan ertelenenleri ve bilinen sınırları tek listede veriyor. Son gözden geçirme: 2026-12-09 (Faz 6b bitince).

### 0.1 Genel durum

| Faz | Kapsam | Onay | Commit | Test | GitHub |
|---|---|---|---|---|---|
| 0 | İskelet ve altyapı | 2026-12-05 | `1c6dbc1` | 31 | ✔ |
| — | Görsel kimlik (C · Enstrüman) | 2026-12-05 | `1c6dbc1` | — | ✔ |
| 1 | Veri modeli ve temel formatlar | 2026-12-05 | `1c6dbc1` | 127 | ✔ |
| 2 | Yapı renderer'ı | 2026-12-05 | `1c6dbc1` | 184 | ✔ |
| 3a | Sahnedeki gösterimler | 2026-12-05 | `1c6dbc1` | 228 | ✔ |
| 3b | Paneller ve dosyalar → **v0.1.0** (etiket ve sürüm) | 2026-12-06 | `1c6dbc1` | 258 | ✔ |
| 4a | Hacimsel biçimler ve izoyüzeyler | 2026-12-06 | `90ac549` | 285 | ✔ |
| 4b | Kesitler ve 2D harita | 2026-12-06 | `606dc5c` | 300 | ✔ |
| 4c | Aritmetik, integraller, hacim render | 2026-12-06 | `fc5b643` | 318 | ✔ |
| 5a | Düzenleme temeli | 2026-12-07 | `7ff3639` | 354 | ✔ |
| 5b | Hücre işlemleri ve katkılama | 2026-12-07 | `4767734` | 381 | ✔ |
| 5c | Yüzeyler → **v0.2.0** (etiket ve sürüm) | 2026-12-08 | `1da62f7` | 413 | ✔ |
| — | v0.2 sağlamlaştırma turu | 2026-12-08 | `f2c1584` | 418 | ✔ |
| 6a | Kırınım | 2026-12-08 | `f14d2db` | 447 | — |
| — | Kapatma tuşları | 2026-12-08 | `f306b10` | 452 | — |
| 6b | Yapı analizi ve Wulff | 2026-12-09 | lokal | 489 | — |

- **Kod:** 7 crate (`core`, `geometry`, `io`, `render`, `symmetry`, `analysis`, `app`; ikili `mergen3d`), yaklaşık 74.000 satır Rust ve WGSL (üretilmiş tablolar dahil). 489 test geçiyor, 12 test `--ignored` ile (zamanlamalar ve referans yardımcıları); clippy (`-D warnings`), rustfmt ve cargo-deny temiz.
- **CI (GitHub Actions):** rustfmt; Windows (WARP) ve Linux (lavapipe) üzerinde clippy, bütün testler (GPU testleri dahil) ve ekran dışı kısa bir benchmark (`--supercell 8 --offscreen 640x360 --benchmark 30`); cargo-deny (lisans, yasak, kaynak). `f2c1584`'te yeşil (2026-12-08); ayrı `Advisories` işi RustSec ilanlarını her push'ta ve haftada bir denetliyor.
- **Sürümler:** v0.1.0 (Faz 0–3, 2026-12-06) ve v0.2.0 (Faz 4–5, 2026-12-08) yayımlandı; ikisi de yalnız kaynak ve sürüm notlarıyla (hazır ikili yok). Sürüm ve push kullanıcı isteyince.
- **Belgeler:** README (özellikler, komut satırı, ölçüm tabloları), CHANGELOG (v0.2.0 altında faz faz 4–5c; "Unreleased" altında sağlamlaştırma turu, 6a ve 6b), `docs/images/` (README görüntüleri), bu plan.
- **Arayüzde arkası henüz olmayan öğeler** (pasif, ipucu hangi fazda geleceğini söylüyor): Utilities menüsünde *Symmetry…* (Faz 6c); *CTRL K* komut paleti (Faz 10); *Render* düğmesi (Faz 9); çok kareli dosyada yalnız ilk kare (Faz 8).
- **§3.3 performans hedefleri** (referans makine):

  | İşlem | Hedef | Ölçülen | |
  |---|---|---|---|
  | 1M atomlu sahnede gezinme, 1440p | ≥ 60 FPS | 69,9 FPS (3a; 1M atom + 3,7M bağ) | ✔ |
  | 1M atom bağ arama | < 200 ms | 120 ms | ✔ |
  | 1M atomlu extXYZ açma | < 2 s | 182 ms okuma, uygulamada ≈ 0,2 s | ✔ |
  | 300³ CHGCAR açma | < 2 s | 0,40 s | ✔ |
  | 256³ ızgarada izoyüzey | < 30 ms | 12,4 ms | ✔ |
  | 8K ekran görüntüsü (PBR) | < 3 s | 5,3 s (PNG 8 bit, 3b) | ✗ |

  8K hedefi tutmadı. 3b'de not edilmemişti; §0.4'te.

### 0.2 Yapılanlar

**Faz 0 — İskelet ve altyapı** (onay 2026-12-05)
- ~~Geliştirme ortamı: Rust 1.100.1, Git, VS Build Tools 2022 + Windows SDK~~ ✔
- ~~Cargo workspace (`core`, `render`, `app`), rustfmt/clippy kuralları, CI (Windows + Linux: derleme, test, clippy, cargo-deny)~~ ✔
- ~~winit + wgpu + egui entegrasyonu; egui_dock yerleşimi: menü, araç çubuğu, araç şeridi, Style & Objects, 3D görünüm, Output, durum çubuğu~~ ✔
- ~~Kamera: orbit/pan/zoom, ortografik/perspektif, a/b/c boyunca bakış, yumuşak geçişler~~ ✔
- ~~`tracing` ile loglama, hata yönetimi, criterion iskeleti, headless GPU testleri (WARP / lavapipe)~~ ✔
- ~~1M impostor küre: 2560×1440'ta 421 FPS~~ ✔

**Görsel kimlik** (onay 2026-12-05)
- ~~C · Enstrüman stili: grafit yüzeyler, camgöbeği vurgu, mono başlıklar, segmentli düğmeler, vektörel araç ikonları, Å cetvelleri ve HUD~~ ✔

**Faz 1 — Veri modeli ve temel formatlar** (onay 2026-12-05)
- ~~`core`: Lattice, Site (SoA), Structure, element veritabanı, komut/undo altyapısı~~ ✔
- ~~`io`: CIF, POSCAR/CONTCAR, XYZ/extXYZ, PDB, MOL/SDF okuma ve yazma; format algılama; gzip/xz/bzip2/zstd; atomik yazma~~ ✔
- ~~`symmetry`: moyo ile uzay grubu, CIF simetri işlemlerinden asimetrik birimi genişletme, Wyckoff, site simetrisi~~ ✔
- ~~Korpus: COD'dan 300 CIF; spglib ile 300/300 uzay grubu eşleşmesi; proptest ile 128 rastgele kristal~~ ✔
- ~~Uygulama: File › Open, sürükle-bırak, Save Structure As; arka planda okuma/yazma; Output paneli ve site tablosu gerçek veriyle~~ ✔
- ~~Demo süperhücresi eksen başına ayrı sayıyla (`--supercell 2x4x3`)~~ ✔

**Faz 2 — Yüksek performanslı yapı renderer'ı** (onay 2026-12-05)
- ~~Deferred renderer: ışın izlenen küre ve silindir impostor'ları, G-buffer, iki aşamalı GPU Hi-Z ayıklama ve indirect draw~~ ✔
- ~~Üç aydınlatma modu: Gerçekçi (PBR, üretilen ortam ışığı, GTAO, PCF gölgeler, AgX), Klasik (Phong), Stilize (toon + kontur); TAA~~ ✔
- ~~Kısmi doluluk: pasta dilimli küreler (Faz 3 listesindeki "kısmi doluluk gösterimi" de böylece bitti)~~ ✔
- ~~Stiller: top-çubuk, uzay doldurma, çubuk, tel kafes; birim hücre~~ ✔
- ~~Bağ arama: cell list, periyodik sınırlar, rayon; element çifti tablosu (Allen 1987, Brese & O'Keeffe 1991) ve kovalent yarıçap yedeği~~ ✔
- ~~Boundary: kesirli koordinat aralığı ve sınır dışı tamamlama (bağlı komşular, bütün moleküller); arka planda yeniden kurma~~ ✔
- ~~GPU picking, seçim (tıklama, Shift/Ctrl, kutu, Ctrl+A, Ctrl+I), gizleme, üzerine gelince bilgi kartı, çift tıklamayla döndürme merkezi~~ ✔
- ~~SDF etiketler (OFF / SELECTED / ALL), eksen pusulası~~ ✔
- ~~Pencereler: Properties (General, Atoms, Bonds), Boundary, Bonds; Jmol ve RasMol renk şemaları; element başına renk ve yarıçap~~ ✔
- ~~DPI'a duyarlı çizgiler; komut satırı seçenekleri (`--lighting`, `--style`, `--boundary`, `--colors`, `--show`, `--window-shot` vb.)~~ ✔
- ~~1M atom + 3,7M bağ: 1440p'de 71 FPS; 184 test; referans görüntüler, README~~ ✔

**Faz 3a — Sahnedeki gösterimler** (onay 2026-12-05)
- ~~Sırasız şeffaflık: ağırlıklı karışımlı OIT, TAA'dan önce birleştiriliyor; tıklama saydam yüzlerin arkasına ulaşıyor~~ ✔
- ~~Polihedra: konveks gövde, gerçek yüz kenarları, element başına merkez seçimi, opaklık; üzerine gelme kartında CN, şekil, hacim, ⟨d⟩, bozulma indeksi, ⟨λ⟩~~ ✔
- ~~Termal elipsoitler: U_aniso/B'den, her kopyada simetri işlemiyle döndürülmüş; olasılık ayarlanabilir (%50 varsayılan)~~ ✔
- ~~Vektörler: extXYZ `forces`, manyetik CIF momentleri (manyetik işlemler ve zaman tersinmesiyle), elle tanımlama (XYZ ya da a, b, c); Vectors penceresi~~ ✔
- ~~Kafes düzlemleri (hkl), d aralığı; Orientation penceresinde [uvw] ve (hkl) yönünde bakış~~ ✔
- ~~Sahnede kalıcı mesafe, açı, dihedral ölçümleri; Distance/Angle/Dihedral araçları (D, A, E) ve MEASURE göstergesi çalışıyor; Measurements penceresi~~ ✔
- ~~Hidrojen bağları (D–H···A, kesikli çizgi)~~ ✔
- ~~Kement seçimi (Alt + sürükleme); Edit › Select: element, site, Wyckoff konumu, simetri eşdeğeri~~ ✔
- ~~1M atomda hız korunuyor (1080p 77,6 FPS, 1440p 69,9 FPS); 228 test; referans görüntüler, README~~ ✔

**Faz 3b — Paneller ve dosyalar** (onay 2026-12-06) → **v0.1**
- ~~Atoms paneli: tüm atomlar tek tabloda, sanal kaydırma (1M satır), her sütuna göre sıralama, filtre (`Ti O1`, `#1-100`, `z>0.5`, `occ<1`), seçim eşlemesi, panoya kopyalama~~ ✔
- ~~Summary ve Symmetry panelleri: formül, Z, hücre, hacim, yoğunluk; uzay grubu sembolleri, Wyckoff konumları, her işlemin uzaydaki anlamı~~ ✔
- ~~Çoklu sekme: her dosya ya da CIF bloğu kendi sekmesinde; görünüm, seçim ve gizlemeler sekmeye ait; yalnızca etkin sekme GPU'da (1M atomluk sekmeye geçiş ≈ 26 ms yükleme)~~ ✔
- ~~Faz bindirme: öteleme ve eksen eşlemesiyle yerleştirme; her fazın kendi görünürlüğü, stili ve sınırı; Phase penceresi ve Objects › Phases listesi~~ ✔
- ~~`.mergen` proje dosyası: tek ZIP, yapı dosyaları bayt bayt gömülü; fazlar, görünüm, kamera ve ölçümler geri geliyor; Ctrl+S~~ ✔
- ~~Görüntü dışa aktarma: PNG 8/16 bit, TIFF 16 bit, EXR; karo karo 16K'ya kadar; şeffaf zemin, DPI~~ ✔
- ~~1M atomda Atoms tablosu açıkken hız korunuyor (84,2 FPS); 258 test; referans görüntüler, README~~ ✔

**Faz 4a — Biçimler ve izoyüzeyler** (onay 2026-12-06; v0.2.0'da yayımlandı)
- ~~CHGCAR ailesi (CHGCAR, CHG, PARCHG, AECCAR, LOCPOT, ELFCAR; spin ve kolineer olmayan bloklar), Gaussian cube, XSF okuma/yazma; paralel ayrıştırma (300³ CHGCAR 0,40 s)~~ ✔
- ~~GPU marching cubes: çoklu seviye, ± loblar, periyodik döşeme ve sınırda kesme, başka alanla ya da başka dosyayla renklendirme; şeffaf izoyüzeyler OIT ile, opaklar AO ve gölgelerde~~ ✔
- ~~256³ ızgarada yeniden hesaplama 12,4 ms; GPU'ya sığmayan ızgaralar f16'ya, sonra seyreltmeye iniyor, durum çubuğunda yazıyor~~ ✔
- ~~Isosurfaces penceresi, File › Save Volumetric Data As, komut satırı seçenekleri; ekran dışı render ve `--image` izoyüzeyleri çiziyor~~ ✔
- ~~Hacim projeye kaynak dosyasıyla gömülüyor; izoyüzey ayarları ve renklendirme dosyası da projede~~ ✔
- ~~285 test; referans görüntüler, README, CHANGELOG~~ ✔

**Faz 4b — Kesitler ve 2D harita** (onay 2026-12-06; v0.2.0'da yayımlandı)
- ~~Kesit düzlemi (hkl) ve uzaklıkla ya da seçili üç atomdan geçen düzlem olarak; sahnede ışıksız renkli çokgen, sınır kutusuyla kesilmiş~~ ✔
- ~~Doğrusal ya da logaritmik renk skalası, Fit ile otomatik skala; ekranda sabit kalınlıkta konturlar; şeffaf kesitler OIT ile~~ ✔
- ~~Alt paneldeki 2D MAP sekmesi: Å eksenleri, renk çubuğu, yakınlaştırma ve kaydırma, değer okuma, çizgi profilleri, PNG ve metin dışa aktarma~~ ✔
- ~~Slices penceresi, projede kesitler, komut satırı (`--slice`, `--slice-atoms`, `--map-image` …), ekran dışı render~~ ✔
- ~~300³ ızgarada üç kesit (2,66 milyon örnek) 42 ms; 300 test; referans görüntüler, README, CHANGELOG~~ ✔

**Faz 4c — Aritmetik, integraller ve hacim render** (onay 2026-12-06; v0.2.0'da yayımlandı)
- ~~Formül alanıyla hacim aritmetiği (A, B, C… harfleri; sayılar, + − × ÷ ^, parantez, abs, sqrt, exp, log, log10, min, max); aynı kutudaki farklı ızgaralar üç doğrusal enterpolasyonla; sonuç aynı sekmede yeni alan; 300³'te 28 ms~~ ✔
- ~~Hücredeki ya da seçili atomlar ya da bir nokta etrafında küre integrali; her alan için bir sütun, spinli veride yukarı ve aşağı spin; 300³'te beş küre 60–75 ms~~ ✔
- ~~GPU'da ışın yürütmeyle doğrudan hacim render (ışıksız emisyon-soğurma); opak yüzeylerde duruyor, şeffaf yüzeylerle OIT ile karışıyor; histogramlı transfer fonksiyonu düzenleyicisi; 300³ ızgara 2×2×2 hücrede 1600×900'de 5,2 ms/kare~~ ✔
- ~~Projede formüller (kaynak dosyalarıyla, açılışta yeniden hesaplanıyor), integral ve hacim render ayarları; komut satırı; Viridis renk skalası~~ ✔
- ~~318 test; referans görüntüler, README, CHANGELOG~~ ✔

**Faz 5a — Düzenleme temeli** (onay 2026-12-07; GitHub'a gönderildi, sürüm yok)
- ~~Düzenleme modu (Tab ya da EDIT DATA): gizmo (eksen okları, serbest kare, halkalar), Blender kısayolları (G, R, X/Y/Z ya da a/b/c kilidi, sayı yazma, Ctrl ile yapışma), sayısal giriş paneli~~ ✔
- ~~Atom ekle (periyodik tablo, tıklanan atoma bağlı ya da düzlemde), sil, çoğalt, element değiştir; Simetriyi koru anahtarı (site düzeyinde ya da P1'de)~~ ✔
- ~~Geri al/yinele (200 adım, 1 GiB); Structure Data penceresi (hücre, uzay grubu, site tablosu); File › New ile boş kristal ya da molekül~~ ✔
- ~~Selective dynamics düzenleyicisi: 3D işaretler, Atoms tablosunda Fixed sütunu, POSCAR'a yazma~~ ✔
- ~~Düzenlenen yapı projede kayıpsız yerel kayıtla (proje sürümü 4); hücreyle birlikte giden hacim ızgarası~~ ✔
- ~~1M atomda 1000 atom sürüklenirken kare 6,5–7,3 ms; bırakınca yeniden kurulum 0,50 s'den 0,31–0,33 s'ye indi; 354 test; README, CHANGELOG~~ ✔

**Faz 5b — Hücre işlemleri ve katkılama** (onay 2026-12-07; v0.2.0'da yayımlandı)
- ~~Edit › Transform… penceresi: Cell, Strain, Doping sekmeleri; 3D'de kesik çizgili yeni hücre kutusu; her işlem geri alınabilir ya da yeni sekmede~~ ✔
- ~~Süperhücre ve dönüşüm matrisi (kesirler, köken kayması, hazır ayarlar); Niggli, standart konvansiyonel ve primitif hücre; 1M atomluk süperhücre 35 ms~~ ✔
- ~~Gerinim: eksen başına yüzde ya da Voigt tensörü; simetri uyuyorsa kalıyor, ızgara hücreyle gidiyor~~ ✔
- ~~Katkılama ve boşluk: seçim, element ya da site arasından; sayı ya da yüzde; Random (tohumlu) ve Spread (en uzak yayılım; 1M atomda 1000 katkı 0,22 s); önizleme; atomları elemente göre sıralama~~ ✔
- ~~Süperhücrelerde Wyckoff katlılığı standart hücreye göre; süperhücrelerin simetrisi ilkel hücreden (18.432 atom 4,6 s → 10 ms); neredeyse tekrarlanan büyük hücreler aranmıyor~~ ✔
- ~~381 test; README, CHANGELOG~~ ✔

**Faz 5c — Yüzeyler** (onay 2026-12-08; v0.2.0'da yayımlandı)
- ~~Transform › Slab: (hkl) ya da (hkil), yönelimli birim hücre (Bezout), katman ya da en az Å, vakum, sonlanma listesi (üst | alt, yüzler eşleşiyor mu), Same faces, ortada ya da altta, a′ × b′ kopya, alttaki N katmanı sabitleme; stokiyometri ve dipol uyarıları; 1M atomluk slab ≈ 14 ms~~ ✔
- ~~Transform › Interface: film başka sekmeden, ZSL eşleşme tablosu (atom, alan, εa′, εb′, Δγ, dönme, hücre sayıları; bir eşleşmenin süperhücreleri ayıklanıyor), alttaş hücresinin 3D çerçevesi; gerinim film, alttaş ya da ikisi; ara mesafe ve vakum; arama 1–2 ms~~ ✔
- ~~Adsorb aracı: top, bridge, fcc, hcp ve dörtlü hollow siteleri 3D'de sınıf renkleriyle; üzerine gelince sınıf adı, tıklayınca molekül (26 hazır tür ya da başka sekmeden); eklenenler `adsorbate` sütunuyla işaretli, siteler çıplak yüzeyinki kalıyor; 960 yüzey atomunda site araması ≈ 15 ms~~ ✔
- ~~Select › Below Height; 5b'den kalan üç iş (Reduce önizleme kutusu, Apply'dan sonra sıfırlanan alanlar, standart hücrede etiket, sütun ve U_aniso)~~ ✔
- ~~Komut satırı (`--slab`, `--interface`, `--adsorb`, `--select-below` ve yardımcıları); TiO₂(110) iş akışı baştan sona; 413 test; README, CHANGELOG, galeri görüntüsü~~ ✔

**v0.2 sağlamlaştırma turu** (onay 2026-12-08; GitHub'a gönderildi `f2c1584`, sürüm yok)
- ~~Elle denenmemiş arayüz öğeleri bilgisayar kullanımıyla denendi; bulunanlar düzeltildi: Windows dosya pencerelerinde uzantısız VASP dosyaları ve uzantısız kaydetme; vakumsuz yoğunlukta izoyüzey kaydırıcısı ve hacim görüntülemenin log ölçeği en düşük değerden; kaydırıcıda pencerenin genişlemesi; transfer fonksiyonu ve profil sürüklemeleri basılan yerden; 2D harita eksen etiketleri, "d Å" yazısı, çizerken boyutun korunması; görüntüleriyle seçilmiş 3 atomda *Through 3 atoms*; seçim durum satırında küre ve atom sayısı; Below Height menüsünün tıklayınca kapanması~~ ✔ Alt panel büyüyünce tepkisiz görünen 2D MAP düğmeleri hata değildi (ekranın sağ üstündeki görünmez bir Claude penceresi). Denenemeyenler §0.4'te.
- ~~cargo-deny güvenlik ilanları ayrı `Advisories` iş akışında (her push'ta ve pazartesi 06:00 UTC); serde_json 1.0.157 (RUSTSEC-2026-0649, -0650)~~ ✔
- ~~`--offscreen` komut satırı düzenlemelerini uyguluyor: yeni `command` modülü, pencere (`Running`) ve ekran dışı (`Headless`) aynı `Editable` arayüzüyle aynı fonksiyonları çağırıyor; TiO₂(110)+CO iki yolda da 146 atom, 72 sabit~~ ✔
- ~~418 test (v0.2.0'dan 5 fazla); CHANGELOG "Unreleased — v0.2 hardening"~~ ✔

**Faz 6a — Kırınım** (onay 2026-12-08; lokalde commit edildi `f14d2db`, GitHub'a gönderilmedi)
- ~~Yeni `mergen3d-analysis` crate'i: toz XRD (Cu, Mo, Co, Fe, Cr, Ag anotları ya da serbest λ; Kα2 yarı şiddetle kendi LP'siyle), nötron, kısmi doluluk, dosyadaki U_iso/B_iso/U_aniso'dan termal faktör, Laue dönmeleriyle aileler ve çokluk, hegzagonal eksenlerde (h k i l); pseudo-Voigt (sabit ya da Caglioti); kinematik SAED (sıfırıncı Laue bölgesi, göreli λ, kamera sabiti); xy/xye/csv okuyucu~~ ✔
- ~~Ortak grafik modülü (`plot`): aynı model ekrana, SVG'ye, PDF'e (kendi yazıcımız, base-14 fontlar) ve PNG'ye (kendi kenar yumuşatmalı rasterleştiricimiz, Hack fontu) çiziyor; 2D MAP'in eksen kodu `plot::axis`'e taşındı~~ ✔
- ~~Alt panelde DIFFRACTION sekmesi (POWDER, TABLE, ELECTRON); Analysis › *Powder Diffraction Pattern…* ve yeni *Electron Diffraction…*; arka plan iş parçacığında hesap, düzenlemeden sonra yeniden; yakınlaştırma, kaydırma, üzerine gelince tepe/nokta, tıklayınca işaret; ölçülen desen bindirme; Plot…, Peaks CSV…, Curve CSV…, CSV…~~ ✔
- ~~Komut satırı: `--peaks`, `--pattern`, `--powder-plot`, `--spots`, `--saed-plot` ve ayarları; pencerede ve `--offscreen`'de düzenlenmiş yapıdan~~ ✔
- ~~Bitiş kriteri: 31 yapının 67 referans deseninde 11.384 tepe pymatgen'le 10⁻⁵° ve şiddetin 10⁻⁶'sı içinde eşleşiyor; referanslar repoda, testler pymatgen'siz~~ ✔
- ~~447 test (sağlamlaştırma turundan 29 fazla); README (Diffraction bölümü, komut satırı, üç görüntü), CHANGELOG~~ ✔

**Kapatma tuşları** (kullanıcının isteği, 2026-12-08; lokalde `28f5ec6` ve `f306b10`)
- ~~Bütün pencerelerin X'i üzerine gelince kırmızı kare ve beyaz X; hata penceresine X; dışarı sürüklenen dock sekmelerinin yüzen pencerelerine sekmeleri ana pencereye geri koyan X; 3D görünümdeki düzenleme paneline düzenleme kipinden çıkaran X; 452 test~~ ✔

**Faz 6b — Yapı analizi ve Wulff** (2026-12-09; onaylandı, lokalde commit edildi)
- ~~`mergen3d-analysis`'e `bond_valence` (Brese–O'Keeffe element parametrelerinden çift başına R₀, 4 Å içindeki katyon–anyon çiftleri; pymatgen'in BVAnalyzer'ı gibi yük nötr yükseltgenme tahmini, ICSD istatistikleri, GGA ölçeği 1,015), `rdf` (kısmi ve toplam g(r), dolulukla ağırlık, Gauss yumuşatma, n(r); molekül ve slabda Å başına çift) ve `wulff` (Laue genişletmesi, dual nokta gövdesiyle yarım uzay kesişimi, pymatgen'in ölçüleri, enerji dosyası okuma/yazma); `geometry::Polyhedron`'a bağ açısı varyansı ve ECoN~~ ✔
- ~~Grafik modeline dolu çokgen (`Mark::Polygon`, ekran, SVG, PDF, PNG), eksensiz eşit ölçekli çizim, kare dosya boyutu~~ ✔
- ~~Alt panelde ANALYSIS sekmesi (SITES, RDF, WULFF); Utilities menüsünde *Coordination & Bond Valence…*, *Radial Distribution…* ve artık etkin *Crystal Shape (Wulff)…*; hesaplar arka planda ve yalnız görünen görünüm için; site tablosu (standart hücre Wyckoff katlılığıyla), elle yükseltgenme, GII; RDF yakınlaştırma ve okuma; döndürülen, gölgeli, etiketli Wulff çizimi ve aile tablosu; CSV, SVG, PDF, PNG~~ ✔
- ~~Komut satırı: `--sites`, `--gga`, `--rdf`, `--rdf-plot`, `--rdf-max`, `--rdf-step`, `--rdf-sigma`, `--rdf-pairs`, `--rdf-n`, `--wulff`, `--wulff-unit`, `--wulff-plot`, `--wulff-table`; `--tab analysis`; pencerede ve `--offscreen`'de, süreleriyle~~ ✔
- ~~Bitiş kriteri: BVS ve yükseltgenme basamakları 60 COD yapısında pymatgen'le (toplamlar 10⁻⁶ içinde; 48 yapıda 1.250 atomun basamağı aynı, 12 yapıyı ikisi de reddediyor), Wulff ölçüleri 9 kristalde 10⁻⁸ içinde; RDF fcc ve kaya tuzu kabuklarıyla~~ ✔
- ~~489 test (kapatma tuşlarından 37 fazla); README (Structure analysis bölümü, komut satırı, üç görüntü), CHANGELOG~~ ✔

### 0.3 Yapılacaklar

**Şu an: sıradaki Faz 6c** (aşağıda); başlamadan önce kararlar sorulacak. Faz 6b onaylandı (yapılanlar §0.2'de, ayrıntılar §5 "Faz 6b sonuçları").

**Faz 4'ten açık kalan**
- Gerçek VASP çıktılarıyla deneme ve görsel karşılaştırma (CHGCAR, LOCPOT, ELFCAR, PARCHG; spinli ve kolineer olmayan). 4a–4c sentetik verilerle yapıldı. Dosya kullanıcıdan gelebilir ya da açık bir veri kümesinden indirilebilir (indirme için izin istenir).

**Faz 6c — Bader, simetri paneli ve sağlamlık**
- *Bader analizi* (Faz 4c'den taşındı): yük yoğunluğunda atom bölgeleri ve yükleri.
- *Simetri paneli* (Analysis › *Symmetry…*): uzunluk ve açı toleransı, yeniden arama; standartlaştırma panelden de (5b'de Transform › Reduce'da var); eşdeğer atomların listesi (seçimi 3a'da var). `TooSlow` ve 20.000 atom sınırındaki yapılar için arka planda, iptal edilebilir "yine de ara"; büyük P1 yapıda uzay grubu atamanın O(n²)'si; manyetik momentin site simetrisiyle uyumu.
- *Ertelenenlerden:* sınır ya da bağ kuralı değişince seçim ve gizlemelerin korunması; çok büyük sınırlarda donmaya karşı bellek koruması.

**Faz 7 — DFT çıktıları ve kuantum kimya**
- vasprun.xml, OUTCAR (son yapı, kuvvetler, manyetik momentler), Quantum ESPRESSO (pw.x girdi/çıktı), CASTEP (.cell/.castep), FHI-aims geometry.in
- Gaussian (.log/.fchk/.gjf), ORCA (.out/.inp), Molden; MO ve elektron yoğunluğunun GPU'da hesabı; IR/Raman spektrumları
- Molekül oluşturucu (Faz 5'ten taşındı): parça kütüphanesi, hidrojen ekleme, bağ dereceleri, UFF ile geometri düzeltme
- mmCIF, SHELX .res/.ins, VESTA `.vesta` içe aktarma
- Gerçek çıktı dosyalarından bir test korpusu (COD korpusu gibi; kaynak ve indirme izni sorulacak)
- *Bitiş:* her format için örnek korpus ve testler; MO ızgaraları referans cube dosyalarıyla sayısal olarak eşleşiyor

**Faz 8 — Animasyon ve zaman serileri**
- Diskten akan yörüngeler: XDATCAR, LAMMPS (data/dump), çok kareli extXYZ; kare indeksi ve bellek eşleme; PBC unwrap, iz gösterimi
- Zaman çizelgesi, oynatma, enterpolasyon, NEB
- Fonon/titreşim modları (phonopy, OUTCAR, Gaussian/ORCA): genlik/faz animasyonu, yer değiştirme okları
- Kamera anahtar kareleri; video (PNG dizisi, GIF, AV1; ffmpeg varsa H.264/H.265)
- Projede yörüngeler: ZIP64 gerekiyor (bkz. §0.4)
- *Bitiş:* 1M atomlu, binlerce karelik yörünge akıcı oynatılıp videoya aktarılıyor

**Faz 9 — Path tracer ve ileri stilize render**
- BVH (SAH, paralel kurulum), compute-shader path tracer, malzemeler (cam, metal, mat), HDRI, alan derinliği
- İlerlemeli viewport önizlemesi, karo karo nihai render, OIDN gürültü giderici (araç çubuğundaki *Render*)
- İllüstrasyon ve eskiz stilleri; 3D sahnenin SVG/PDF dışa aktarımı
- *Bitiş:* makale/kapak kalitesinde görüntüler; süre hedefleri fazın başında

**Faz 10 — Cilalama → v1.0**
- Tracy ile profil, bellek optimizasyonu; §0.4'te "Faz 10" diye işaretlenen ertelenenler
- Komut paleti (*CTRL K*), kısayol düzenleyici, tercihler
- Kullanıcı kılavuzu, örnek galeri, kurulum paketleri (Windows MSI, Linux AppImage)
- Elle denenmemiş fare etkileşimlerinin toplu denemesi (§0.4)
- *Bitiş:* v1.0 yayını

### 0.4 Ertelenenler ve bilinen sınırlar

Bütün fazların notlarından toplandı. Köşeli parantezde çıktığı faz, okun sağında önerilen yer. "Bilinçli" diye işaretlenenler kararla böyle kaldı.

**Simetri**
- [1, 5b] 20.000 atomun üstünde simetri aranmıyor (`ANALYSIS_LIMIT`); neredeyse tekrarlanan büyük hücreler (birkaç kusurlu süperhücre; tek boşluklu rutilde ≈ 2.500 atomdan itibaren) maliyet tahminiyle atlanıyor (`TooSlow`) → Faz 6 (isteğe bağlı arka plan araması)
- [5a] Büyük bir P1 yapıda uzay grubu atamak O(n²) (yörüngeler birleştirilirken) → Faz 6
- [3a] Manyetik momentin site simetrisiyle uyumu denetlenmiyor → Faz 6
- [5a] Hücre parametreleri kristal sistemine zorlanmıyor, yalnız uyarılıyor (bilinçli)

**Düzenleme ve hücre işlemleri**
- [5a] Bırakınca yeniden kurulum 1M atomda 0,31–0,33 s (hedef 0,3 s); düzenlenen atomların çevresinde bağları yerel yenilemek 5b'de yapılmadı → Faz 10
- [5a] Sürüklerken: hücre sınırını geçen atom öbür yüzdeki görüntüsüyle görünüyor; büyük yapıda bağlar uzayarak çiziliyor ve sabitleme işaretleri atomları izlemiyor (bırakınca düzeliyor) → Faz 10
- [5a] P1'e inişte U_aniso'lu siteler kopya başına `etiket_k` olarak bölünüyor; serbest biçimde element değiştirmek U_iso'yu düşürüyor → Faz 10
- [5a] Metin alanı odaktayken Tab düzenleme modunu değiştirmiyor (egui odağı taşıyor; bilinçli)
- ~~[5b] Standart hücrelerde sütunlar, U_aniso ve etiketler; Reduce önizleme kutusu; Apply'dan sonra alanların sıfırlanması~~ ✔ 5c'de yapıldı
- [5c] Adsorpsiyon yalnız üst yüzde ve tek tek: kaplama (bütün eşdeğer sitelere birden, ½ ML…) ve alt yüz yok; site araması en çok 1.000 yüzey atomunda → Faz 10 (ya da istenirse önce)
- [5c] Dipol yalnız her sitede yükseltgenme basamağı varsa hesaplanıyor; yoksa pencere bunu söylüyor. BVS ile tahmin 6b'de geldi (ANALYSIS › SITES) ama Slab penceresi henüz kullanmıyor → Faz 6c ya da istenirse
- [5c] Heteroyapıda iki taraf da önceden slab olmalı (a–b yüzü alınıyor; bilinçli); film ile alttaş arasında kayma (yanal öteleme) taraması yok → istenirse
- ~~[5c] Komut satırında düzenlemeler yalnız pencerede uygulanıyor; `--offscreen` dosyayı okunduğu gibi çiziyor~~ ✔ v0.2 sağlamlaştırma turunda ortak düzenleme yoluyla çözüldü
- [5b] Spread çok katkıda O(k · hücre) (205.379 Ti arasında 6.161 boşluk ≈ 0,9 s); çok eğik hücrede en yakın görüntü yaklaşık → Faz 10
- [5b] Kısmi doluluk (SQS, sanal kristal) ve konfigürasyon sayımı yok (bilinçli; ileride istenirse)

**Analiz**
- [6b] Gösterilen BVS pymatgen'in çift kuralıyla: elektronegatif listesindeki Si, B, C, P gibi elementler komşu katyonlara da değerlik veriyor (faujasitte Si 4,29; yalnız Si–O ile 4,97). Bilinçli (pymatgen'le eşleşme); istenirse gösterilen toplam yalnız anyon oluşturucu komşulardan yapılır
- [6b] R₀ yalnız element parametrelerinden, tablolu çift değerleri kullanılmıyor (Si–O 1,700 Å, tabloda 1,624 Å; bilinçli, pymatgen gibi)
- [6b] Kısmi dolulukların tamsayı yük nötr atamaya izin vermediği yapılarda basamak tahmini yok (faujasit-Na; testte 12 yapı, pymatgen de reddediyor); basamaklar elle verilebiliyor
- [6b] Wulff yalnız kristalde ve yalnız alt panelde (3D'de nesne yok, kararla); yüzey enerjisi veri tabanı yok; kapanmayan aile kümeleri hata veriyor

**Gösterim ve sahne**
- [3b] Fazlar arasında bağ aranmıyor → Faz 10 (5c'deki heteroyapı tek yapı ürettiği için orada gerekmiyor)
- [3b] Atom başına sütunlar (kuvvetler, momentler) yalnız ilk fazdan geliyor → Faz 10
- [3b] Çok büyük sınırlarda bellek sınırı yok (6M atomda kurulum sürerken pencere "yanıt vermiyor" oldu; Faz 4'te ele alınacaktı, alınmadı) → Faz 6 (2026-12-08 öncelik sırasıyla öne alındı; önceki hedef Faz 10)
- [3a] Elipsoit kipinde yalnız U_iso'lu H atomları için küçük, sabit yarıçaplı küre seçeneği → Faz 10
- [2] Sınır ya da bağ kuralı değişince seçim ve gizlemeler sıfırlanıyor → Faz 6 (2026-12-08 öncelik sırasıyla öne alındı)
- [2] Seçim küreleri sayıyor, atomları değil (kullanıcı kararıyla kalıyor); birim hücre çerçevesi yalnız 0–1 hücresinde; RasMol şeması 28 element (bilinçli)

**Dosyalar ve dışa aktarma**
- [3b] 8K görüntü dışa aktarma 5,3 s (§3.3 hedefi < 3 s; 16K 18,4 s) → Faz 9 (karo render path tracer'la yeniden ele alınırken)
- [4a] Proje ZIP'i ZIP64 kullanmıyor; tek gömülü dosya en çok 4 GiB (≈ 470³ spinli CHGCAR) → Faz 8
- [1] `.bz2` için `deny.toml`'da `libbz2-rs-sys` lisans istisnası (bilinçli; istenirse `.bz2` çıkarılır)
- [1] POSCAR kısmi doluluğu yazmayı reddediyor (bilinçli)

**Doğrulanmamış ya da elle denenmemiş**
- [4a–4c] Gerçek VASP dosyalarıyla deneme ve görsel karşılaştırma (bkz. §0.3) → Faz 7'nin başı (indirme için izin sorulacak)
- [4a] 268 milyon noktayı aşan ızgarayla uygulamada deneme (böyle bir metin dosyası 5 GB'ı geçiyor)
- ~~[3a–5c] Elle denenmemiş arayüz öğeleri (Select menüleri, Phase penceresi, ADD PHASE…, Save Project, Other file…, Save Volumetric Data As, kaydırıcılar, 2D MAP, transfer fonksiyonu, Below Height, Interface Apply, Same faces / At bottom)~~ ✔ v0.2 sağlamlaştırma turunda denendi, bulunan hatalar düzeltildi (§0.3)
- [3a–4b] Bilgisayar kullanımıyla denenemeyenler: Alt ile kement ve Shift ile seçime ekleme (3a), 2D haritada sağ ya da orta tuşla kaydırma ve Copy profile'ın panoya yazdığı (4b). Kullanıcı denerse kapanır → istenirse, yoksa Faz 10

**Altyapı**
- [0] criterion benchmark'ları var (`core`: bonds, demo_scene; `io`: formats) ama CI'da gerileme izlenmiyor; CI yalnız ekran dışı kısa bir benchmark koşuyor → Faz 10
- [2] GPU testleri pikselleri denetliyor, `docs/images/` görüntüleri otomatik karşılaştırılmıyor → Faz 10
- ~~[1] cargo-deny'ın güvenlik ilanı (advisories) kontrolü ne yerelde ne CI'da çalışıyor~~ ✔ v0.2 sağlamlaştırma turunda ayrı iş akışı olarak eklendi

---

## 1. Hedef: VESTA'ya göre farklar

| Alan | VESTA | Bu program |
|---|---|---|
| Ölçek | Binlerce atomda yavaşlar | **~1 milyon atom @ 60 FPS** (GPU impostor + GPU-tabanlı culling) |
| Görsel kalite | Klasik OpenGL gölgelendirme | PBR + ortam kapatması + gölgeler, **path tracer** (Blender Cycles benzeri), stilize modlar |
| Modelleme | Tablo üzerinden sınırlı düzenleme | **Tam yapı oluşturucu**: gizmo, slab, heteroyapı, adsorpsiyon, molekül oluşturucu, geri al/yinele |
| Zaman serileri | Yok | MD yörüngeleri, fonon/titreşim modları, NEB, video çıktısı |
| Kuantum kimya | Yalnızca cube dosyaları | Gaussian/ORCA/Molden okuma, **MO'ların GPU'da hesaplanması**, IR/Raman spektrumları |
| Analiz | Temel | Simetri, toz XRD/nötron/SAED kırınımı, Wulff morfolojisi, BVS/distorsiyon/RDF |

---

## 2. Kesinleşen kararlar

| Konu | Karar |
|---|---|
| Dil | Rust (stable, edition 2024) |
| Render altyapısı | **wgpu** (Vulkan + DX12); renderer'ı kendimiz yazıyoruz |
| Arayüz | **egui** (+ egui_dock); winit üzerinde doğrudan entegrasyon (render döngüsü tam kontrolümüzde). Grafikler kendi çizim modülümüzle (egui painter üzerinde; Faz 6 kararı, §5) |
| Platformlar | Windows, Linux |
| Ölçek hedefi | ~1 milyon atom @ 60 FPS |
| Kullanım alanı | Kristal/malzeme + moleküler kimya |
| Düzenleme | Tam yapı oluşturucu |
| Analiz | Simetri, kırınım simülasyonu, morfoloji (Wulff), geometri/koordinasyon |
| Hacimsel veri *(benim kararım)* | GPU izoyüzey, kesit ve 2D haritalar, hacim aritmetiği, doğrudan hacim render |
| Render modları | Gerçek zamanlı PBR, path tracer, stilize modlar |
| Animasyon | Tam destek |
| Dışa aktarma | Yüksek çözünürlüklü görüntü, vektör (SVG/PDF), video |
| Formatlar | Temel kristal/molekül, DFT/hacimsel, kuantum kimya, MD + uyumluluk (hepsi) |
| Betik desteği | Şimdilik yok; mimari ileride Python/CLI eklemeye hazır kurulacak |
| Lisans | MIT OR Apache-2.0 (çift lisans) |
| Arayüz dili | İngilizce |
| Geliştirici profili | İleri seviye Rust: ileri kalıplar serbest, açıklamalar kısa |

### 2.1 Benim belirlediğim teknik kararlar (itiraz edebilirsiniz)

- **Minimum donanım:** Vulkan 1.2 veya DX12 destekleyen GPU (~2016 sonrası, Intel/AMD tümleşik dahil). OpenGL yedeği yok, çünkü compute shader'lara dayanıyoruz. Donanım ışın izleme (RT çekirdekleri) ileride isteğe bağlı hızlandırıcı olarak eklenebilir.
- **Sayısal hassasiyet:** Kristalografi ve geometri hesapları `f64`, GPU tarafı `f32`. Büyük kutularda titremeyi önlemek için GPU'ya kamera-göreli koordinat gönderilir.
- **Headless çekirdek:** Hesap ve veri kütüphaneleri arayüzden tamamen bağımsız. İleride Python/CLI eklemek yalnızca ince bir katman olur.
- **Undo/redo baştan:** Veri modelindeki her değişiklik komut nesneleri üzerinden geçer. Altyapı Faz 1'de kurulur, Faz 5'te kullanıcıya açılır.
- **Proje dosyası:** Kendi formatımız `.mergen`: standart ZIP (deflate) kapsayıcı; JSON manifesto (`project.json`) ve gömülü yapı dosyaları (Faz 3b'de uygulandı). Hacimler kaynak dosyalarıyla (Faz 4a), düzenlenen yapılar kayıpsız JSON kaydıyla (Faz 5a, proje sürümü 4) eklendi; yörüngeler (Faz 8) aynı kapsayıcıya eklenecek. VESTA `.vesta` dosyaları içe aktarılır (Faz 7).
- **Varsayılan görünüm:** VESTA kullanıcılarına tanıdık gelecek varsayılanlar (CPK/Jmol renkleri; Shannon iyonik, Cordero kovalent, Alvarez vdW yarıçapları). Hepsi kullanıcı tarafından düzenlenebilir.
- **Video:** Patent sorunu olmasın diye telifsiz AV1 (rav1e) ve GIF yerleşik gelir. Sistemde ffmpeg varsa H.264/H.265 seçeneği de açılır.

### 2.2 Sistem gereksinimleri

**Asgari:** Vulkan 1.2 veya DirectX 12 destekleyen GPU ve güncel sürücü; 8 GB RAM (büyük hacimler ve yörüngeler için 16 GB+ önerilir); 64-bit Windows 10/11 veya Linux.

| Üretici | Desteklenen GPU'lar | Donanım ışın izleme (ileride, isteğe bağlı) |
|---|---|---|
| NVIDIA | GeForce GTX 900 (Maxwell, 2014) ve sonrası: GTX 10/16, RTX 20/30/40/50 | RTX 20 serisi ve sonrası |
| AMD | Radeon RX 400/500 (Polaris, 2016), Vega, RX 5000 ve sonrası; Ryzen tümleşik grafikleri | RX 6000 (RDNA 2) ve sonrası |
| Intel | 6. nesil Core (Skylake, 2015) ve sonrası tümleşik grafikler; Arc A/B serisi | Arc serisi |

- Daha eski kartlar (NVIDIA GTX 600/700, AMD HD 7000 / R9 200-300) teknik olarak Vulkan/DX12 destekler ama sürücüleri eskidir; çalışabilirler, garanti verilmez.
- Linux'ta aynı donanım güncel Mesa (AMD/Intel) veya NVIDIA'nın kendi sürücüsüyle desteklenir.
- GPU'suz sanal makinelerde program yazılımsal render ile açılır ama yavaş çalışır.

---

## 3. Mimari

### 3.1 Cargo workspace

```
crates/
  core/        Veri modeli: Lattice, Site (SoA), Structure, Volume; element veritabanı; bağ arama (bonds) ve gösterim
               modeli (display); düzenleme ve geri alma (edit, build), hücre işlemleri (cell), katkılama (doping),
               hacim formülleri (formula), demo süperhücresi
  symmetry/    moyo sarmalayıcısı: uzay grubu, Wyckoff, site simetrisi, uzay grubu tabloları, standart hücreler ve Niggli,
               süperhücrelerde saf öteleme ön adımı (translations)
  io/          Format okuyucu/yazıcıları (CIF, POSCAR, XYZ, PDB, MOL/SDF, CHGCAR ailesi, cube, XSF), format algılama,
               sıkıştırma, ZIP
  geometry/    Konveks gövde, polihedra, termal elipsoitler, hidrojen bağları, ölçümler, düzlemler ve kesitler,
               CPU izoyüzey (GPU'nunkinin referansı)
  render/      wgpu renderer: impostorlar, deferred PBR, OIT, Hi-Z ayıklama, picking, izoyüzey, kesit, hacim render,
               SDF etiketler, ekran dışı ve karo render
  app/         egui uygulaması (ikili `mergen3d`): paneller, pencereler, gizmo, proje dosyası, görüntü dışa aktarma,
               komut satırı

Planlı:
  analysis/    (Faz 6) Kırınım (XRD/nötron/SAED), BVS, distorsiyon, ECoN, RDF, Wulff, Bader
  qchem/       (Faz 7) Gauss baz fonksiyonları, MO/yoğunluk ızgarası, titreşim modları, spektrumlar
  pathtracer/  (Faz 9) BVH, compute-shader path tracer, gürültü giderici
```

Crate'ler ilgili faz başlarken eklenir; paket adları `mergen3d-*`. İlk planda olup açılmayanlar: `volume` (hacim veri modeli ve formüller `core`'da, izoyüzey ve kesit geometrisi `geometry`'de, okuma/yazma `io`'da) ve `export` (görüntü dışa aktarma `app::export`'ta; video ve vektör çıktı gelince ayrı crate'e alınabilir). Bağ arama da `geometry` yerine gösterim modeliyle birlikte `core`'da.

Veri akışı: `dosya → io → core::Structure → geometry (bağlar, polihedra) → render sahnesi (GPU tamponları) → egui görünümü`

### 3.2 Performans tasarımı

- **Impostor render:** Her atom tek bir kayıttır (konum, yarıçap, renk, bayraklar: 20 bayt; vertex shader depolama tamponundan okuyor, instance tamponu yok). Ekrana dönük bir dörtgen çizilir, fragment shader'da ışın-küre kesişimi hesaplanır ve doğru derinlik yazılır. Bağlar ışın-silindir impostorlarıdır. 1M atom için üçgen ağı gerekmez.
- **GPU-tabanlı culling:** Compute shader ile görüş alanı dışını ayıklama ve indirect draw kullanılır. Büyük kutularda uzaysal bloklar halinde ayıklama yapılır.
- **Deferred shading:** G-buffer (normal, albedo, pürüzlülük/metaliklik, nesne ID) üretilir; aydınlatma, GTAO, gölge ve kenar çizgileri ekran uzayında hesaplanır. Böylece maliyet atom sayısından bağımsız olur.
- **Paralel CPU:** rayon ile dosya ayrıştırma, O(N) cell-list bağ arama, konveks gövdeler ve analizler paralel çalışır.
- **Bellek eşleme:** Yörüngeler (Faz 8) diskten kare kare okunacak, `memmap2` o zaman sorulacak. Şimdilik dosyalar bir kerede okunup rayon ile paralel ayrıştırılıyor (300³ CHGCAR 0,40 s).
- **Talep üzerine render:** Sahne değişmiyorsa GPU çalışmaz. Boşta kalınca ilerlemeli efektler (path tracer birikimi) devreye girer.

### 3.3 Performans hedefleri

| İşlem | Hedef |
|---|---|
| 1M atomlu sahnede gezinme | ≥ 60 FPS @ 1440p |
| 1M atom bağ arama | < 200 ms |
| 1M atomlu extXYZ açma | < 2 s |
| 300³ CHGCAR açma (~500 MB metin) | < 2 s |
| 256³ ızgarada izoyüzey yeniden hesaplama | < 30 ms (kaydırıcıyla canlı) |
| 8K ekran görüntüsü (PBR) | < 3 s |

**Referans (ölçüm) makinesi:** NVIDIA GeForce RTX 3050 8 GB (Vulkan 1.4, DX12 özellik seviyesi 12_2), Intel Core i3-12100F (4 çekirdek / 8 iş parçacığı), 16 GB RAM, NVMe SSD, 1080p @ 144 Hz ekran. GPU orta sınıfta; 4 çekirdekli CPU orta sınıfın biraz altında. Bu yüzden CPU hedefleri bu makinede tutarsa çoğu makinede rahatça tutar. 1440p hedefi ekran dışı (offscreen) render ile ölçülür.

### 3.4 Ana bağımlılıklar

Kullanılanlar (`Cargo.toml`, 2026-12-07):

| Alan | Crate'ler |
|---|---|
| GPU / pencere | `wgpu` 30, `winit` 0.30; `naga` (yalnız testlerde, shader doğrulama) |
| Arayüz | `egui` 0.38, `egui-wgpu`, `egui-winit`, `egui_dock`, `rfd`; etiketler için `ab_glyph`, `epaint_default_fonts` |
| Matematik / paralellik | `glam` (f32 + f64), `rayon`, `bytemuck`, `half` |
| Simetri | `moyo` (saf Rust, spglib eşdeğeri), `nalgebra` (moyo ile veri alışverişi) |
| Dosya | `flate2`, `bzip2` (saf Rust `libbz2-rs-sys`), `lzma-rust2`, `ruzstd`, `crc32fast` (ZIP), `serde_json` |
| Dışa aktarma | `png`, `tiff`, `exr`; `image` (yalnız `--screenshot` ve `--window-shot`) |
| Altyapı | `anyhow`, `thiserror`, `tracing`, `tracing-subscriber`, `pollster` |
| Test / ölçüm | `criterion`, `proptest`, `cargo-deny` (CI) |

Planlananlar (her biri eklenmeden önce sorulacak):

| Alan | Aday | Faz |
|---|---|---|
| Grafikler | `egui_plot` (ya da 2D MAP gibi kendi çizimimiz) | 6 |
| Vektör çıktı | `krilla` (PDF), SVG için kendi yazıcımız | 6, 9 |
| Yörüngeler | `memmap2` | 8 |
| Video | `rav1e`, `gif` | 8 |
| Gürültü giderici | `oidn` (Intel Open Image Denoise) | 9 |

İlk planda olup gerekmeyenler: `transform-gizmo-egui` (gizmo egui ile kendimiz çizdik, 5a), `egui_extras`, `memchr`, `fast-float2` (ayrıştırıcılar kendi yazıldı), `zstd`/`xz2` (saf Rust `ruzstd`/`lzma-rust2` seçildi), `serde` (yalnız `serde_json`), `insta`.

Sürümler ve lisans uyumu CI'da `cargo-deny` ile doğrulanıyor. Yalnızca MIT/Apache-2.0 ile uyumlu, serbest lisanslı bağımlılıklar kullanılıyor (tek istisna `libbz2-rs-sys`, bkz. Faz 1 notları).

---

## 4. Özellik kapsamı (v1.0 hedefi)

### 4.1 Yapı görselleştirme
- Stiller: top-çubuk, uzay doldurma, çubuk, tel kafes, polihedral, termal elipsoit (ADP), kısmi doluluk (VESTA'daki gibi pasta dilimli küreler)
- Birim hücre, kesirli koordinat aralığı ile sınır ayarı, süperhücre gösterimi, kafes düzlemleri (hkl), [uvw] boyunca ve (hkl) normali yönünde görünümler
- Bağ arama kuralları (element çifti, min/maks uzunluk), hidrojen bağları, sınırda bağ ve polihedra tamamlama
- Manyetik moment ve kuvvet vektörleri (oklar), etiketler, eksen pusulası
- Çoklu sekme, aynı sahnede birden fazla faz
- Seçim: tıklama, kutu, kement; elemente, Wyckoff konumuna ve simetri eşdeğerine göre seçme

### 4.2 Render ve görsel kalite
- **Gerçek zamanlı:** PBR malzemeler, HDRI ortam ışığı, GTAO, yumuşak gölgeler, kenar çizgileri, alan derinliği, AgX ton eşleme (Blender'ın varsayılanı), TAA/SMAA, şeffaf izoyüzey ve polihedralar için sırasız şeffaflık (OIT)
- **Path tracer:** BVH (analitik küre/silindir + üçgen ağları), ilerlemeli viewport önizlemesi, cam/metal/mat malzemeler, OIDN gürültü giderici, karo karo yüksek çözünürlük render
- **Stilize:** toon/cel, sadece kontur, illüstrasyon (Goodsell tarzı), eskiz

### 4.3 Hacimsel veri
- GPU marching cubes: çoklu seviye, ± loblar, periyodik döşeme, başka bir hacimle renklendirme (ör. yoğunluk yüzeyinde ESP)
- Kesitler: (hkl) veya serbest düzlem, algısal olarak düzgün renk haritaları (viridis vb.), konturlar, çizgi profilleri
- Aritmetik: A − B − C, ölçekleme, yeniden örnekleme, küre ve bölge integrali; spin yoğunluğu (toplam/fark blokları)
- Doğrudan hacim render: ray-marching + transfer fonksiyonu düzenleyicisi

### 4.4 Yapı oluşturucu
- Dönüşüm gizmo'ları (taşı/döndür, eksen kilidi, yapışma), geri al/yinele (sekme başına 200 adım ve 1 GiB)
- Atom ekle/sil/değiştir, periyodik tablo seçici, boşluk, sübstitüsyon (rastgele veya sıralı katkılama)
- Hücre işlemleri: süperhücre/dönüşüm matrisi, primitif/konvansiyonel/Niggli, gerinim
- Slab oluşturucu ((hkl), katman sayısı, vakum, sonlanma), heteroyapı (ZSL kafes eşleme), adsorpsiyon siteleri (top/bridge/hollow) ve molekül yerleştirme
- Molekül oluşturucu: parça kütüphanesi, hidrojen ekleme, bağ dereceleri, UFF ile hızlı geometri düzeltme
- Selective dynamics / atom sabitleme düzenleyicisi

### 4.5 Bilimsel analiz
- **Simetri:** uzay grubu tespiti (ayarlanabilir tolerans), standartlaştırma, Wyckoff konumları, eşdeğer atomlar
- **Kırınım:** toz XRD (form faktörleri, Lorentz-polarizasyon, çokluk, pseudo-Voigt profil, termal faktör), nötron, yapı faktörü tablosu, deneysel desen içe aktarma ve bindirme, kinematik SAED desenleri
- **Morfoloji:** (hkl) + mesafe veya yüzey enerjisinden Wulff şekli, nokta grubuyla yüz ailesi üretimi, yüz etiketleri
- **Geometri/koordinasyon:** mesafe, açı, dihedral, koordinasyon sayısı, BVS, polihedral distorsiyon indisleri, ECoN, kısmi RDF

### 4.6 Moleküler kimya
- Gaussian/ORCA/Molden çıktılarından geometri, enerji, frekans ve orbitallerin okunması
- MO ve elektron yoğunluğunun GPU compute ile ızgarada hesaplanması (HOMO/LUMO izoyüzeyleri)
- Titreşim modu animasyonu, IR/Raman spektrum grafikleri (şiddet verisi varsa)

### 4.7 Animasyon
- Diskten akan yörüngeler (GB'larca veri, RAM sınırı olmadan), PBC unwrap, iz (trail) gösterimi
- Zaman çizelgesi, oynatma, kareler arası enterpolasyon; NEB görüntüleri
- Fonon/titreşim modları: genlik/faz animasyonu, yer değiştirme okları
- Kamera anahtar kareleri (dönen sahne vb.)

### 4.8 Dosya formatları

| Format | Okuma | Yazma | Faz |
|---|:-:|:-:|:-:|
| CIF 1.1 / 2.0 | ✔ | ✔ | 1 |
| POSCAR / CONTCAR (VASP 4/5, selective dynamics) | ✔ | ✔ | 1 |
| XYZ / extXYZ | ✔ | ✔ | 1 |
| PDB | ✔ | ✔ | 1 |
| MOL / SDF | ✔ | ✔ | 1 |
| Sıkıştırılmış dosyalar (.gz .xz .bz2 .zst) | ✔ | ✔ | 1 |
| Manyetik CIF (.mcif, momentler) | ✔ | — | 3 |
| Proje dosyası | ✔ | ✔ | 3 |
| CHGCAR / CHG / LOCPOT / ELFCAR / PARCHG / AECCAR | ✔ | ✔ | 4 |
| Gaussian cube | ✔ | ✔ | 4 |
| XSF (yapı + 2D/3D ızgara) | ✔ | ✔ | 4 |
| vasprun.xml, OUTCAR | ✔ | — | 7 |
| Quantum ESPRESSO (pw.x girdi/çıktı) | ✔ | ✔ (girdi) | 7 |
| CASTEP (.cell / .castep) | ✔ | ✔ (.cell) | 7 |
| FHI-aims geometry.in | ✔ | ✔ | 7 |
| Gaussian .log / .fchk / .gjf | ✔ | ✔ (.gjf) | 7 |
| ORCA .out / .inp | ✔ | ✔ (.inp) | 7 |
| Molden | ✔ | — | 7 |
| mmCIF | ✔ | ✔ | 7 |
| SHELX .res / .ins | ✔ | ✔ | 7 |
| VESTA .vesta | ✔ (içe aktarma) | — | 7 |
| XDATCAR | ✔ | ✔ | 8 |
| LAMMPS data / dump | ✔ | ✔ (data) | 8 |
| phonopy (band.yaml, mesh.yaml, qpoints.yaml) | ✔ | — | 8 |

Programların ürettiği çıktı dosyaları (OUTCAR, .log, dump vb.) yalnızca okunur; içlerindeki yapılar eşdeğer girdi formatlarına yazılır.

### 4.9 Dışa aktarma
- **Görüntü:** PNG/TIFF (16 bit), EXR (HDR); karo render ile 16K'ya kadar; şeffaf arka plan, DPI ayarı
- **Vektör (SVG/PDF):** 2D grafikler (kırınım, RDF, kesit konturları, spektrumlar) tamamen vektör. 3D sahnede top-çubuk, polihedra ve tel kafes ressam algoritmasıyla vektöre çevrilir; izoyüzeyler raster olarak gömülür.
- **Video:** PNG dizisi, GIF, AV1 (MP4/WebM); sistemde ffmpeg varsa H.264/H.265

---

## 5. Aşamalar

Her faz bir demo, test ve benchmark raporuyla kapanır. Sizin onayınızdan sonra bir sonraki faza geçilir. Faz sırası ihtiyaca göre değiştirilebilir.

### Faz 0 — İskelet ve altyapı
- Geliştirme ortamı ✔ kuruldu (2026-12-05): Rust 1.100.1 (stable, MSVC hedefi), Git 2.56.1, VS Build Tools 2022 17.14 + Windows SDK 10.0.26100. Build Tools 2026 yerine 2022 seçildi, çünkü cmake/cc kullanan `-sys` crate'leriyle uyumu daha oturmuş.
- **Ön koşul:** Windows'ta Akıllı Uygulama Denetimi (Smart App Control) kapalı olmalı. Açıkken yerelde derlenen imzasız programları (uygulamanın kendisi, testler, `build.rs` betikleri) çalıştırmıyor.
- `git init`, Cargo workspace, crate iskeletleri, rustfmt + clippy kuralları, CI (GitHub Actions: Windows + Linux; derleme, test, clippy, cargo-deny)
- winit + wgpu + egui entegrasyonu; egui_dock ile VESTA benzeri yerleşim (menü, araç çubuğu, sol araç şeridi, Style & Objects paneli, 3D görünüm, Output/Log paneli, durum çubuğu), koyu tema
- Kamera: orbit/pan/zoom, ortografik/perspektif, a/b/c eksenleri boyunca bakış, yumuşak geçişler
- Altyapı: `tracing` ile loglama, hata yönetimi, criterion benchmark iskeleti, pencere açmadan (headless) render testi altyapısı. CI makinelerinde GPU olmadığından headless testler yazılımsal sürücülerle çalışır (Windows: WARP, Linux: lavapipe).
- **Bitiş kriteri:** Pencere açılıyor ve 1M test küresi impostor ile çiziliyor, FPS ölçülüyor. En büyük teknik risk ilk haftada doğrulanmış oluyor.

**Faz 0 sonuçları (2026-12-05, referans makine, Vulkan, 1.026.895 atomluk SrTiO₃ 59×59×59 süperhücresi):**

| Ölçüm | Sonuç | Hedef |
|---|---|---|
| Ekran dışı 2560×1440 | 421 FPS (2,38 ms/kare) | ≥ 60 FPS |
| Ekran dışı 1920×1080 | 425 FPS | — |
| Pencere 1600×900, arayüz dahil, vsync kapalı | 498 FPS (p99 2,6 ms) | — |
| Pencere, vsync açık | 144 FPS (ekran tazeleme hızı) | — |
| 1M atomu üretip GPU'ya yükleme | 20,5 MB, yükleme 5 ms | — |

- Küre başına 20 bayt; veriler vertex shader'da depolama tamponundan okunuyor (instance tamponu yok). Işın-küre kesişimi sayısal olarak kararlı biçimde hesaplanıyor ve gerçek derinlik yazılıyor (reversed-Z, Depth32Float).
- 31 test geçiyor: 26 birim testi ve 5 GPU piksel testi (derinlik sırası, kesişen küreler, perspektif/ortografik). GPU testleri hem RTX 3050'de hem WARP yazılım sürücüsünde geçiyor. Shader ayrıca GPU olmadan naga ile doğrulanıyor.
- Gözlemler (Faz 2'ye girdi): FPS çözünürlükten neredeyse bağımsız, yani darboğaz vertex tarafında; GPU culling ve LOD bu tavanı yükseltir. Atomlar 1–2 piksele inince moiré oluşuyor; MSAA/TAA ile giderilecek.
- egui 0.38'e özgü iki ayrıntı: fontlar `default_fonts` özelliğiyle açılıyor; egui yerel dokuları gamma uzayında (`Rgba8Unorm`) bekliyor, bu yüzden 3D görünüm aynı dokunun sRGB çözümlemesiz ikinci bir görünümüyle gösteriliyor. Araç ikonları emoji fontuna bağlı kalmamak için vektörel çiziliyor.
- **Onay (2026-12-05):** Faz 0 onaylandı. Geri bildirim: arayüz VESTA'ya fazla benziyor. Yerleşim kalıyor, ama kutular, düğmeler ve üstteki sekmeler özgün bir görsel kimlikle yeniden tasarlanacak. Bu iş Faz 1'den önce yapılıyor (bkz. §9 madde 5).

### Faz 1 — Veri modeli ve temel formatlar
- `core`: Lattice, Site (SoA), Structure (periyodik/molekül), element veritabanı; komut/undo altyapısı
- `symmetry`: moyo ile uzay grubu tespiti, CIF simetri işlemlerinden (symop/Hall) asimetrik birimi genişletme, Wyckoff
- `io`: CIF, POSCAR/CONTCAR, XYZ/extXYZ, PDB, MOL/SDF okuma/yazma; format algılama; sıkıştırılmış dosyalar
- Test korpusu: COD'dan (Crystallography Open Database, kamu malı) yüzlerce CIF; okuma→yazma→okuma testleri; proptest
- **Bitiş kriteri:** Korpus hatasız okunup yazılıyor; simetri sonuçları referansla (spglib) eşleşiyor.
- **Kararlar (2026-12-05):**
  - Dosyalar uygulamada açılır: File › Open (yerel dosya diyaloğu, `rfd`) ve pencereye sürükle-bırak. Atomlar mevcut küre renderer'ıyla çizilir; Output paneli ve site tablosu gerçek veriyle dolar. Bağlar ve birim hücre Faz 2'de.
  - Korpus: COD'dan ~300 CIF (~10 MB), `tests/corpus/cod/` altına. Kristal sistemleri, uzay grupları, kısmi doluluk/düzensizlik ve CIF lehçeleri kapsanacak şekilde seçilir.
  - Simetri referansı: spglib. Python'a `pip` ile kurulur; bir betik her korpus dosyası için spglib sonucunu (uzay grubu numarası, Wyckoff harfleri) JSON'a yazar, Rust testleri moyo sonucunu bununla karşılaştırır. CIF'te beyan edilen grup ek kontrol olarak tutulur.
  - Proje dosyası uzantısı: `.mergen` (dosyanın kendisi Faz 3'te).
  - *Benim kararlarım:* Yapıda her satır bir atom (element + doluluk), karışık siteler aynı konumda birden çok satırdır (CIF'teki gibi). Konumlar `f64` Kartezyen (Å) tutulur, kesirli koordinatlar örgüden hesaplanır. Yeni crate'ler: `mergen3d-io`, `mergen3d-symmetry`.

**Faz 1 sonuçları (2026-12-05):**

- **Formatlar:** CIF 1.1 (CIF 2.0 sözdizimi dahil), POSCAR/CONTCAR, XYZ/extXYZ, PDB ve MOL/SDF okunup yazılıyor.
  - gzip, xz, bzip2 ve zstd ile sıkıştırılmış dosyalar okunup yazılabiliyor.
  - Format önce dosya adından, ad bir şey söylemiyorsa içerikten anlaşılıyor.
  - Yazma atomik: önce geçici dosyaya yazılıyor, sonra yeniden adlandırılıyor. Yarım kalan yazma eski dosyayı bozmaz.
- **Korpus:** COD'dan 300 CIF (3,7 MB).
  - Kapsam: 71 farklı uzay grubu, yedi kristal sisteminin hepsi, kısmi dolulukları olan 123 yapı; en büyüğü 2.700 atom.
  - Hepsi hatasız okunuyor ve beş formatın her birine yazılıp geri okunuyor. POSCAR kısmi doluluğu yazmayı reddediyor; bu beklenen davranış.
- **spglib karşılaştırması (spglib 2.8.0):**
  - Uzay grubu numarası, simetri yörüngeleri ve site simetrisi 300 yapının 300'ünde eşleşiyor.
  - Wyckoff harfleri 287 yapıda birebir aynı. Kalan 13'te iki program orijini farklı yere koyuyor: spinel birinde 8a/16d/32e, ötekinde 8b/16c/32e. İkisi de aynı yapının doğru tarifi; test bu tutarlı yeniden adlandırmayı kabul ediyor.
  - Dosyalarda beyan edilen grupla uyum 299/300. İstisna `9016568.cif` (amonyum klorit, beyan P4bm): dosyada O ve H atomları eksik, kalan N ve Cl gerçekten P4mm simetrisinde. spglib de P4mm buluyor.
- **Özellik testi (proptest):** rastgele üretilen 128 kristal beş formatın her birinden geçiyor.
- **Testler:** toplam 127 test geçiyor (Faz 0 sonunda 31). Testler GPU'lu makinede `MERGEN3D_REQUIRE_GPU=1` ile koşuldu. clippy (`-D warnings`), rustfmt ve cargo-deny (lisanslar, yasaklar, kaynaklar) temiz.
- **Okuma ve yazma hızı** (1.026.895 atom):

  | Format | Boyut | Okuma |
  |---|---|---|
  | extXYZ | 55,5 MB | 182 ms |
  | POSCAR | 71,9 MB | 270 ms |
  | CIF (P1) | 59,6 MB | 1,33 s |

  - extXYZ yazma 283 ms sürüyor.
  - Uygulamada 1M atomluk XYZ açmak (okuma, sahne kurma, GPU'ya yükleme) yaklaşık 0,2 s sürüyor; hedef 2 s'nin altı.
- **Uygulama:**
  - Dosya açma: File › Open (Ctrl+O), pencereye sürükle-bırak ya da komut satırında dosya adı.
  - File › Save Structure As (Ctrl+Shift+S) formatı uzantıdan seçiyor.
  - Okuma ve yazma arka plan iş parçacığında yapılıyor; arayüz donmuyor.
  - Output paneli ve site tablosu gerçek veriyi gösteriyor: uzay grubu, Wyckoff konumu, site simetrisi, örgü parametreleri, formül ve Z.
  - Simetri analizi 20.000 atomun üstünde atlanıyor; bu sınır büyük süperhücreler için konuldu.
  - Demo süperhücresi her eksende ayrı sayıyla kurulabiliyor: panelde a, b, c alanları ve "a = b = c" bağı var, komut satırında `--supercell 2x4x3` yazılabiliyor (kullanıcı isteği, 2026-12-05). Açılan dosyalardan süperhücre üretmek yapı oluşturucuyla birlikte Faz 5'te (bkz. §4.4).
- **Notlar:**
  - COD'un ana sunucusu bağlantıyı reddetti. Korpus, COD'un Granada Üniversitesi'ndeki resmî aynasından (`qiserver.ugr.es`) indirildi; veri aynı (CC0). İndirme betiği önce ana sunucuyu deniyor.
  - bzip2 desteği saf Rust `libbz2-rs-sys` crate'iyle sağlanıyor.
    - Bu crate'in lisansı orijinal bzip2 lisansı: BSD benzeri, yalnızca bildirimin korunmasını istiyor.
    - `deny.toml`'a yalnızca bu crate için bir istisna eklendi.
    - İstenirse `.bz2` desteği çıkarılıp istisna kaldırılabilir.
  - cargo-deny'ın güvenlik ilanı (advisories) kontrolü yerelde çalışmadı, çünkü git PATH'te değil. CI zaten yalnızca lisans, yasak ve kaynak kontrollerini çalıştırıyor.
  - Projenin kendi dosya formatı (`.mergen`) Faz 3'te gelecek; File › Save Project o zamana kadar pasif.
- **Onay (2026-12-05):** Faz 1 onaylandı. Ara istek: demo süperhücresi eksen başına ayrı sayıyla kurulabilsin (yapıldı, bkz. Uygulama).

### Faz 2 — Yüksek performanslı yapı renderer'ı
- Küre/silindir impostorları, instancing, GPU-tabanlı culling + indirect draw
- Bağ arama: cell list, periyodik sınırlar, element çifti kuralları, rayon
- Stiller: top-çubuk, uzay doldurma, çubuk, tel kafes; birim hücre; sınır aralığı; bağ tamamlama
- Deferred hat: PBR, HDRI, GTAO, gölgeler, kenar çizgisi, AgX, TAA/SMAA; toon ve kontur modları
- GPU picking (ID tamponu), seçim vurgusu, üzerine gelince bilgi; SDF yazı ile etiketler; eksen pusulası
- **Bitiş kriteri:** 1M atom + ~2M bağ ≥ 60 FPS (referans donanımda); görsel kalite referans görüntülerle onaylanıyor.
- **Kararlar (2026-12-05):**
  - Varsayılan renk şeması: Jmol/CPK (şu anki tablo). Diğer şemalar Properties'ten seçilebilecek.
  - Açılıştaki görünüm: **Gerçekçi** (PBR, ortam ışığı, GTAO, yumuşak gölgeler). Klasik (düz Phong, gölgesiz) ve Stilize (toon + kontur) seçenek olarak gelir.
  - Bağ bulma: önce element çifti tablosu (sık görülen çiftler için min/maks uzunluk), tabloda olmayan çiftlerde kovalent yarıçaplar: uzaklık < r₁ + r₂ + 0,4 Å ise bağ. Çift başına kural düzenleme arayüzden yapılabilecek.
  - Faz tek parça kalıyor; bölünmüyor, sonunda tek demo ve onay var.
  - *Benim kararlarım:*
    - Bağ tablosu kendi yazdığımız, kaynakları belirtilmiş bir liste olacak; VESTA'nın dosyaları kopyalanmayacak.
    - Kenar yumuşatma TAA ile yapılacak: deferred hatta MSAA pahalı.
    - HDRI ortam ışığı programın içinde üretilecek (stüdyo tipi gökyüzü); dışarıdan görüntü indirilmeyecek.
    - Kısmi doluluk VESTA'daki gibi pasta dilimli kürelerle gösterilecek.

**Faz 2 sonuçları (2026-12-05):**

- **Bitiş kriteri karşılandı.** 1.026.895 atom ve 3.738.594 bağ (hedef ~2M bağdı), RTX 3050, Vulkan, kamera her karede dönerken:

  | Mod | FPS | Kare süresi |
  |---|---|---|
  | Ekran dışı 2560×1440 | 71,2 | 14,0 ms (p99 19,7 ms) |
  | Ekran dışı 1920×1080 | 78,6 | 12,7 ms (p99 19,8 ms) |
  | Pencere 1600×900, arayüz dahil, vsync yok | 84,4 | 11,9 ms (p99 17,3 ms) |

  - Faz 0'daki 421 FPS yalnızca düz gölgelendirmeli kürelerdi. Şimdiki sayılar tam hattın sayıları: bağlar, GTAO, gölgeler, TAA ve AgX.
  - Etiketler (20.000'e kadar) ve seçim açıkken 1080p'de 75 FPS.
  - 135.000 atomluk hücre 2×2×2 sınırla çizildiğinde 1,1M küre ve 3,9M bağ oluyor: 189 ms'de kuruluyor, 74 FPS'te dönüyor.
  - 1M atomluk demo 0,4 s'de kurulup GPU'ya yükleniyor (94,8 MB).
- **Renderer** (deferred):
  - Küre ve silindirler ışın izlenen impostor'lar. Veriler storage buffer'lardan köşe indeksiyle çekiliyor.
  - G-buffer: albedo, normal + pürüzlülük, nesne kimliği, ters Z derinlik.
  - İki aşamalı GPU Hi-Z örtme ayıklaması ve indirect draw. Gölge haritası için ayrı bir ayıklama geçişi var.
  - Üç aydınlatma modu:
    - Gerçekçi: PBR, program içinde üretilen stüdyo ortam ışığı, GTAO, PCF yumuşak gölgeler, AgX ton eşleme.
    - Klasik: Phong, gölgesiz.
    - Stilize: bantlı toon gölgelendirme ve kontur çizgileri.
  - TAA, Halton titreşimiyle çalışıyor. Kamera durunca 32 kareye kadar biriktiriyor; değişen piksel yalnızca kendini yeniden başlatıyor (seçim ve üzerine gelme işaretleri resmin geri kalanını titretmiyor).
  - Kısmi dolulukta site pasta dilimli küre olarak çiziliyor; boş kalan pay açık gri dilim.
- **Seçim ve bilgi:**
  - GPU picking kimlik tamponundan okunuyor: imlecin çevresindeki 7×7 pencere kareyi durdurmadan geri okunuyor, 3 piksel içindeki en yakın nesne alınıyor.
  - Seçim: tıklama, Shift/Ctrl ile ekleme, Select aracıyla kutu seçimi, Ctrl+A, Esc, Ctrl+I.
  - Seçilen atomlar renk tonu ve vurgu halkası alıyor; üzerine gelinen nesne daha soluk bir halka ve bilgi kartı alıyor. Kartta kesirli ve Kartezyen konum, doluluk, Wyckoff, site simetrisi, atom numarası ve görüntü, ya da bağ uzunluğu var.
  - Output paneli seçimi listeliyor; tam iki atom seçiliyken aralarındaki mesafeyi gösteriyor.
  - Hide aracı, Ctrl+H ve Ctrl+Shift+H ile atom gizleme ve gösterme.
  - Çift tıklama atomu (ya da bağın ortasını) döndürme merkezi yapıyor; boşluğa çift tıklama görünümü sığdırıyor.
  - Etiketler: SDF yazı (Hack fontundan, kendi uzaklık dönüşümümüzle), OFF / SELECTED / ALL. TAA'dan sonra çiziliyor, önündeki atomların arkasında kalıyor, zemin rengine göre açık ya da koyu.
- **Bağlar ve sınır:**
  - Bağ arama cell list ile O(N), periyodik sınırlardan geçiyor, rayon ile paralel.
  - Kurallar: element çifti tablosu (Allen 1987 bağ uzunlukları; metal–oksijen için Brese & O'Keeffe 1991 bağ değerliği R₀ − 0,45 ile R₀ + 0,85 Å arası), tabloda olmayan çiftlerde r₁ + r₂ + 0,4 Å. Anyon varken metal–metal bağı kurulmuyor.
  - Bonds penceresi: yapıdaki her element çifti için kuralın kaynağı (table, radii, edited, cations), min/maks düzenleme, açma/kapama ve bulunan bağların sayısı ile uzunluk aralığı. Dosyada bağ listesi varsa (MOL/SDF, PDB CONECT) o kullanılıyor; istenirse kurallara geçiliyor.
  - Boundary penceresi: kesirli koordinat aralığı (hazır: 1×1×1, 2×2×2, 3×3×3, −1 → 2) ve sınır dışı tamamlama (hiçbiri, bağlı komşular, bütün moleküller). Çizilecek atom sayısı önceden tahmin ediliyor; 10 milyonun üstü reddediliyor.
  - Yeniden kurma arka plan iş parçacığında yapılıyor; yalnızca sınır değiştiyse bağlar yeniden aranmıyor.
- **Arayüz:**
  - Style panelinde aydınlatma seçici; BOUNDARY düğmesi ve Bonds satırı artık çalışıyor.
  - Properties penceresi:
    - General: zemin rengi, aydınlatma modu, ortam kapatması (şiddet ve erişim), gölgeler, kontur, pozlama, çizgi kalınlığı, TAA.
    - Atoms: yarıçap ölçeği, renk şeması (Jmol ya da RasMol CPK), element başına renk ve yarıçap.
    - Bonds: top-çubuk bağ yarıçapı.
  - Çizgi kalınlığı, seçim halkası ve etiket boyutu ekran ölçeğine göre ayarlanıyor (DPI'a duyarlı).
  - Komut satırına eklenenler: `--lighting`, `--style`, `--zoom`, `--background`, `--select`, `--labels`, `--boundary`, `--colors`, `--show` (açılışta pencere aç), `--window-shot` (paneller dahil bütün pencerenin görüntüsü).
- **Referans görüntüler:** `docs/images/` (1280×800 render'lar ve iki tam pencere görüntüsü):
  - SrTiO₃ üç aydınlatma modunda
  - seçim ve etiketler
  - 1M atom
  - moleküler kristal (COD 7229365, moleküller hücre dışına tamamlanmış)
  - karışık Fe/Ni siteleri pasta kürelerle (pentlandit, COD 9000076), top-çubuk ve uzay doldurma
- **Testler:** toplam 184 test geçiyor (Faz 1 sonunda 127), bunların 18'i gerçek GPU'da çizip pikselleri denetliyor: picking, seçim halkaları, değişen pikselin yeniden başlaması, etiketlerin örtülmesi. GPU testleri sürücüyü kilitlememek için tek bir paylaşılan cihazda koşuyor. clippy (`-D warnings`), rustfmt ve cargo-deny temiz.
- **Notlar:**
  - Sınır ya da bağ kuralı değişince küre numaraları değiştiği için seçim ve gizlenen atomlar sıfırlanıyor.
  - Birim hücre çerçevesi, sınır büyüse de yalnızca 0–1 hücresini çiziyor (VESTA'daki varsayılan gibi).
  - RasMol şeması yalnızca 28 element tanımlıyor; kalanlar RasMol'deki gibi koyu pembe.
  - Fare ile etkileşim (üzerine gelme, tıklama, pencereler) birim ve GPU testleriyle sınandı; bir tam pencere görüntüsünde gerçek imleçle üzerine gelme kartı da çıktı. Gerçek kullanımda denemesi demo ile kullanıcıda.
  - Seçim küreleri sayıyor, atomları değil. Kutunun yüzlerindeki atomlar karşı yüzde de çizildiği için "tümünü seç" atom sayısından fazla çıkıyor. 59³ demoda 1.026.895 atoma karşılık 1.047.959 küre var; fark 21.064 (köşe Sr 60³ − 59³ = 10.621, yüz O 3 × 59² = 10.443). Kullanıcı bu davranışın kalmasını istedi (2026-12-05).
- **Onay (2026-12-05):** Faz 2 onaylandı.

### Faz 3 — Kristalografik gösterim → **v0.1 (MVP)**
- Polihedra (konveks gövde), termal elipsoitler, ~~kısmi doluluk gösterimi~~ ✔ (Faz 2'de pasta dilimli kürelerle yapıldı), vektörler
- Kafes düzlemleri, [uvw]/(hkl) görünümleri, mesafe/açı/dihedral ölçümü
- §4.1'den eklenenler (daha önce bir faza atanmamıştı): hidrojen bağları; kement seçimi; elemente, Wyckoff konumuna ve simetri eşdeğerine göre seçme
- Paneller: atom tablosu (sanal kaydırma, 1M satır), simetri bilgisi, yapı özeti; çoklu sekme, faz bindirme
- Proje dosyası kaydet/aç; yüksek çözünürlüklü görüntü dışa aktarma
- **Bitiş kriteri:** v0.1, yapı görselleştirmede VESTA'nın özellikleriyle eşdeğer ve çok daha hızlı bir görüntüleyici.
- **Kararlar (2026-12-05):**
  - Faz iki parçada ilerliyor; 3a sonunda demo ve ara onay var.
    - **3a — Sahnedeki gösterimler:** şeffaflık, polihedra, elipsoitler, vektörler, kafes düzlemleri, [uvw]/(hkl) görünümleri, ölçümler, hidrojen bağları, yeni seçim yolları.
    - **3b — Paneller ve dosyalar:** atom tablosu, simetri ve yapı özeti panelleri, çoklu sekme, faz bindirme, `.mergen` proje dosyası, yüksek çözünürlüklü görüntü dışa aktarma.
  - Sırasız şeffaflık (OIT) Faz 4'ten Faz 3'e çekildi. Polihedra ve kafes düzlemleri yarı saydam çiziliyor; Faz 4'teki izoyüzeyler aynı altyapıyı kullanacak.
  - Vektörler hem dosyadan hem elle geliyor: extXYZ `forces` sütunu ve manyetik CIF (`.mcif`) momentleri otomatik okunuyor; ayrıca bir Vectors penceresinden siteye elle vektör tanımlanabiliyor.
  - Ölçümler sahnede kalıcı: çizgi ve değer sahnede kalıyor, bir listeden gizlenip siliniyor, proje dosyasına kaydediliyor.
  - *Benim kararlarım:*
    - Polihedra merkezleri: Polyhedral stilinde anyona bağlı katyonlar otomatik merkez oluyor; ligantlar bağ kurallarından ve sınır tamamlamasından geliyor. Merkez elementi başına açılıp kapatılabiliyor. Yüz rengi merkez atomun rengi; kenarlar çizgiyle.
    - Şeffaflık tekniği: ağırlıklı karışımlı OIT (McGuire & Bavoil 2013). Deferred aydınlatmadan sonra ayrı bir geçişte çiziliyor ve TAA'dan önce birleştiriliyor, böylece saydam yüzlerin kenarları da yumuşuyor. Tıklama, saydam yüzlerin arkasındaki atomu buluyor.
    - Elipsoitler U_aniso'dan çiziliyor; her simetri kopyasında tensör kendi işlemiyle döndürülüyor (U′ = R U Rᵀ). Varsayılan olasılık %50 (ORTEP geleneği), ayarlanabilir. Yalnızca U_iso'su olan atomlar eşdeğer küre olarak çiziliyor. Elipsoitler ışın izlenen impostor; asal eksen çizgileri isteğe bağlı.
    - Manyetik momentler eksenel vektör olarak dönüşüyor: m′ = det(R) · R m; işlemde zaman tersinmesi (1′) varsa işaret de dönüyor.
    - Hidrojen bağları: D–H···A, D ve A ∈ {N, O, F}, H···A ≤ 2,5 Å ve D–H···A açısı ≥ 120°. Kesikli ince çizgiyle çiziliyor; varsayılan kapalı, Bonds penceresinden açılıyor.
    - Ölçümler küre numarasına değil, atoma ve hücre ötelemesine bağlanıyor; böylece sınır değişince kaybolmuyor. Ölçülen atomlardan biri artık çizilmiyorsa ölçüm gizleniyor.
    - Görüntü dışa aktarma (3b): PNG (8/16 bit), TIFF (16 bit), EXR; karo render ile 16K'ya kadar; şeffaf zemin ve DPI ayarı.
- **3b kararları (2026-12-05):**
  - *Kullanıcının kararları:*
    - `.mergen` tek dosya ve yapı içine gömülü: ayarlar, ölçümler ve kamera JSON olarak duruyor, yapının kendisi de dosyada; Faz 4'te hacim verisi de aynı kapsayıcıya girecek.
    - Faz bindirme VESTA'daki gibi hizalamalı: ikinci yapı aynı sahneye ekleniyor, öteleme ve eksen eşleme (dönüş) matrisiyle yerleştiriliyor; her fazın kendi görünürlüğü, stili ve sınırı var.
    - Atom tablosu salt okunur ve seçimle eşleşiyor: 1M satır sanal kaydırma, sıralama, filtre; tablodan seçmek sahnede seçiyor, sahnede seçilenler tabloda vurgulanıyor. Düzenleme Faz 5'te.
    - Çoklu sekmede yalnızca etkin sekme GPU'da; diğerleri CPU'da kalıyor ve geçişte yeniden yükleniyor.
  - *Benim kararlarım:*
    - Proje dosyası standart bir ZIP (deflate): `project.json` ve her faz için yapı. Yapı, açıldığı dosyanın baytları olarak gömülüyor; böylece yeniden açılınca atom sırası aynı kalıyor ve atomlara bağlı ölçümler, vektörler ve gizlemeler kaymıyor. Demo süperhücresi parametreleriyle saklanıyor. Faz 5'te düzenlenen yapılar için yerel bir yapı kaydı eklenecek. ZIP okuma/yazma `io` içinde, yeni bağımlılık olmadan (flate2 + crc32fast).
    - Bir proje bir sekmedir (tüm fazlarıyla). Save Project etkin sekmeyi kaydediyor; `.mergen` açmak yeni sekme açıyor.
    - Görünüm ayarları (aydınlatma, zemin, renkler) sekmeye ait ve projeye kaydediliyor; yeni sekme etkin sekmenin ayarlarını devralıyor.
    - Atom tablosu, Symmetry ve Summary, Output ve Log'un yanında yeni dock sekmeleri.
    - Görüntü dışa aktarma `png`, `tiff` ve `exr` crate'leriyle (hepsi saf Rust); `image` crate'i yalnızca `--screenshot` ve `--window-shot` için kalıyor. Karolar kenar payıyla çiziliyor (ortam kapatması karo sınırında kesilmesin diye); piksel tabanlı boyutlar (çizgi kalınlığı, etiketler, kontur) çıktı ölçeğine göre büyütülüyor.

**Faz 3a sonuçları (2026-12-05):**
- **Hız korunuyor.** 1.026.895 atom ve 3.738.594 bağ, RTX 3050, Vulkan, kamera her karede dönerken (saydamlık geçişi karede):

  | Mod | FPS | Kare süresi | Faz 2 |
  |---|---|---|---|
  | Ekran dışı 2560×1440 | 69,9 | 14,3 ms (p99 19,9 ms) | 71,2 |
  | Ekran dışı 1920×1080 | 77,6 | 12,9 ms (p99 19,1 ms) | 78,6 |

  Fark %1–2; ölçümden ölçüme oynama payı içinde.
- **Saydamlık:** ağırlıklı karışımlı OIT (McGuire & Bavoil 2013). Deferred aydınlatmadan sonra ayrı bir geçişte çiziliyor, TAA'dan önce birleştiriliyor. Polihedra ve kafes düzlemleri bunu kullanıyor; Faz 4'teki izoyüzeyler de kullanacak. Tıklama saydam yüzün arkasındaki atomu buluyor.
- **Polihedra:**
  - Merkeze bağlı ligantların konveks gövdesi. Kare yüz iki üçgen olsa da yalnızca gerçek yüz kenarları çiziliyor.
  - Ligantlar periyodik bağlardan geliyor, bu yüzden sınırdaki polihedra da tam.
  - Polyhedral stilinde (`3`) ya da Objects › Polyhedra'dan açılıyor. Merkezler element başına seçiliyor; varsayılan, anyonlara bağlı 3–6 koordinasyonlu katyonlar. Opaklık ve kenarlar ayarlanabiliyor.
  - Üzerine gelme kartı: CN, şekil adı, hacim, ⟨d⟩, bozulma indeksi (Baur 1974), ⟨λ⟩ (Robinson ve ark. 1971).
- **Termal elipsoitler:**
  - CIF'teki U_aniso ya da B'den Kartezyen U hesaplanıyor (Grosse-Kunstleve & Adams 2002). Her simetri kopyasında tensör, kopyayı üreten işlemle döndürülüyor (U′ = R U Rᵀ).
  - Olasılık %1–99 arası (varsayılan %50, ölçek 1,5382). Ellipsoitler ışın izlenen impostor olarak çiziliyor.
  - Yalnızca U_iso'su olanlar o U_iso'nun küresi. Pozitif tanımlı olmayan U'lar atlanıp sayıları uyarıyla gösteriliyor.
- **Vektörler:**
  - Üç bileşenli her sütun kaynak olabiliyor: extXYZ `forces`, manyetik CIF momentleri ya da başka bir sütun. Ayrıca seçili atomlara elle vektör verilebiliyor (Kartezyen ya da a, b, c boyunca).
  - Manyetik CIF'te `_space_group_symop_magn_operation` ve `_magn_centering` işlemleri okunuyor. Momentler eksen birim vektörleriyle veriliyor ve m′ = θ · det(R) · R m ile dağıtılıyor (θ zaman tersinmesi). Manyetik grup adı (BNS/OG) özet bilgisine ekleniyor.
  - Vectors penceresinde kaynak, uzunluk (otomatik ya da Å/birim), yarıçap, renk ve kuyruk/orta bağlama seçiliyor.
  - Otomatik ölçekte en uzun vektör 1,5 Å oluyor. Momentler atomun ortasına oturduğu için onlarda 3 Å; böylece iki uç da kürenin dışında kalıyor.
  - Okun üzerine gelince bileşenler, uzunluk ve a, b, c bileşenleri gösteriliyor.
- **Kafes düzlemleri:** Lattice Planes penceresinde istenen sayıda (hkl). Her birinin aralık katı, rengi ve opaklığı ayrı; d listeleniyor. Düzlemler sınır kutusuna kırpılıyor.
- **Yönelim:** Orientation penceresinde [u v w] doğrultusu boyunca ya da (h k l) düzlemine dik bakış; geçiş animasyonlu.
- **Ölçümler:**
  - Distance/Angle/Dihedral araçları (`D`, `A`, `E`) atomları sırayla topluyor; seçilenler halkayla gösteriliyor.
  - Sonuç kesikli çizgi ve turuncu değer olarak sahnede kalıyor. Değerler her zaman üstte çiziliyor ve atlasta °, Å gibi işaretler de var.
  - Measurements penceresinde liste, gizle, sil, tümünü sil ve panoya kopyala var. MEASURE göstergesi ilerlemeyi ya da son değeri gösteriyor.
  - Ölçümler atoma ve hücre ötelemesine bağlı, bu yüzden sınır değişince kaybolmuyor. Atomlarından biri artık çizilmiyorsa ölçüm gizleniyor, atom geri gelince yeniden görünüyor.
  - Aynı atom bir ölçümde iki kez seçilemiyor. Dihedral değeri orta bağın biraz dışına yazılıyor, böylece aynı bağın uzaklık değerini örtmüyor.
  - Dihedral işareti IUPAC kuralıyla belirleniyor.
- **Hidrojen bağları:** D–H···A (D, A ∈ {N, O, F}, H···A ≤ 2,5 Å, açı ≥ 120°), kesikli ince çizgi. Bonds penceresinden açılıyor; ölçütler ayarlanabiliyor.
- **Seçim:**
  - Select aracında Alt + sürükleme kement çiziyor (çift-tek kuralıyla içerideki küreler); Shift/Ctrl ile ekleniyor.
  - Edit › Select menüsünde element, site, Wyckoff konumu ya da seçililere simetri eşdeğeri seçilebiliyor. Wyckoff harfleri ve yörüngeler uzay grubu analizinden geliyor.
- **Komut satırına eklenenler:** `--style poly`, `--plane H,K,L[:AT]`, `--hbonds`, `--ellipsoids PCT`, `--vectors COL[:S]` (`moments`, `forces`), `--measure I,J[,K[,L]]`, `--along U,V,W`, `--normal H,K,L`, `--show polyhedra|planes|vectors|measurements|orientation`.
- **Referans görüntüler** (`docs/images/`, 1280×800):
  - TiO₆ polihedraları
  - %50 elipsoitler (COD 7229365)
  - (1 1 1) ve (1 -1 0) düzlemleri
  - rutilde uzaklık, açı ve dihedral
  - CsCl tipi bir antiferromıknatısta manyetik momentler (manyetik CIF)
- **Testler:** toplam 228 test geçiyor (Faz 2 sonunda 184). Bunların 24'ü gerçek GPU'da çizip pikselleri denetliyor; yeni olanlar opak ve saydam mesh, elipsoit, ok ve noktaya bağlı etiket testleri. clippy ve rustfmt temiz.
- **Notlar:**
  - Kement, Select menüleri ve yeni üzerine gelme kartları birim testleriyle sınandı, elle denenmedi. Gerçek kullanımda denemesi demo ile kullanıcıda.
  - Yeni bir yapı açılınca düzlemler, elle verilen vektörler ve ölçümler sıfırlanıyor. Proje dosyasına kaydedilmeleri 3b'de (`.mergen`).
  - Elipsoit kipinde yalnızca U_iso'su olan H atomları kendi U_iso küreleriyle çiziliyor (VESTA gibi). ORTEP, Mercury ve Olex2'de bunlar varsayılan olarak küçük, sabit yarıçaplı küreler. İstenirse seçenek olarak eklenebilir.
  - Manyetik momentte her atomun momenti, siteyi o atoma götüren ilk işlemden hesaplanıyor. Momentin site simetrisiyle uyumlu olup olmadığı denetlenmiyor.
- **Onay (2026-12-05):** Faz 3a onaylandı; 3b'ye geçildi.

**Faz 3b sonuçları (2026-12-06):**
- **Hız korunuyor.** 1.026.895 atom ve 3.738.594 bağ, RTX 3050, Vulkan, pencere 1600×900, arayüz dahil, vsync kapalı, kamera her karede dönerken:

  | Durum | FPS | p99 |
  |---|---|---|
  | Atoms paneli kapalı | 83,6 | 17,2 ms |
  | Atoms paneli açık, 1.026.895 satır | 84,2 | 17,1 ms |
  | Atoms paneli açık, filtre `Ti z>0.5` (100.949 satır) | 83,8 | 17,4 ms |

  Faz 2'de aynı ölçüm 84,4 FPS'ti. Tablo yalnızca görünen satırları çiziyor; sıralama ve filtreleme rayon ile paralel.
- **Atoms paneli:**
  - Sütunlar: sıra, site, element, kesirli x y z, Kartezyen X Y Z (Å), doluluk, Wyckoff harfi ve dosyanın atom başına sütunlarından en fazla dördü (üç bileşenlilerin uzunluğu).
  - Başlığa tıklamak o sütuna göre sıralıyor, ikinci tıklama sırayı ters çeviriyor.
  - Filtre: adlar ve satır aralıkları kapsamı genişletiyor (`Ti O1`, `#1-100`), koşullar daraltıyor (`z>0.5`, `Z<=3`, `occ<1`). Yapıda olmayan adlar uyarıyla gösteriliyor.
  - Satıra tıklamak atomu sahnede seçiyor; Shift aralık seçiyor, Ctrl ekleyip çıkarıyor, çift tıklama atomu döndürme merkezi yapıyor. Sahnede seçilenler tabloda işaretleniyor. "Selected only" seçimi süzüyor, SELECT filtredekileri seçiyor, COPY en fazla 200.000 satırı sekmeyle ayrılmış metin olarak kopyalıyor.
- **Summary paneli:** başlık, dosya ve format, formül ve Z, uzay grubu ve kristal sistemi, hücre parametreleri, hacim ve yoğunluk, atom sayıları; COPY ile metin olarak alınıyor.
- **Symmetry paneli:** uzay grubunun kısa ve tam H-M sembolü, Hall sembolü, kristal sistemi, sınıfı, Bravais örgüsü; dolu Wyckoff konumları ve site simetrileri; her işlem, uzayda ne yaptığıyla birlikte (dönme ekseni, ayna, kayma, vida, merkez).
- **Çoklu sekme:**
  - Her açılan dosya etkin sekmenin yanında yeni bir sekmede açılıyor; çok bloklu bir CIF'in her yapısı (en çok 16) ayrı bir sekme oluyor. Komut satırındaki ek dosyalar da sekmelerde açılıyor.
  - Görünüm ayarları, kamera, seçim, gizlenen atomlar, fazlar ve proje adı sekmeye ait. Yeni sekme etkin sekmenin ayarlarını devralıyor.
  - Yalnızca etkin sekme GPU'da. Geçişte sahne yeniden yükleniyor: 1M atom ve 3,7M bağ (94,8 MB) 26 ms sürüyor.
  - Ctrl+Tab ve Ctrl+Shift+Tab (ya da Ctrl+PageDown ve Ctrl+PageUp) sekme değiştiriyor, Ctrl+W kapatıyor. Arka planda bir iş sürerken sekme değiştirilmiyor.
- **Faz bindirme:**
  - Objects › Phases listesindeki ADD PHASE… ile ya da `--phase FILE@X,Y,Z:STYLE` ile ekleniyor. İlk faz belgenin yapısı; Bonds, Boundary ve Symmetry onunla ilgili.
  - Phase penceresinde görünürlük, stil, yerleştirme ve fazın kendi hücresindeki sınırı ayarlanıyor; fazı kaldırma da burada.
  - Yerleştirme VESTA'daki gibi: fazın bir [uvw] doğrultusu ilk fazın bir doğrultusuna paralel, ikinci doğrultusu ilk fazın ikinci doğrultusuna doğru; orijin ilk fazın hücresinde kesirli koordinatla. Dönme R = F_hedef · F_kaynakᵀ, burada F, (â, b̂⊥, â×b̂⊥) çatısı. Paralel ya da sıfır doğrultular hata mesajıyla gösteriliyor, faz yerinde kalıyor.
  - Her faz kendi stiliyle çiziliyor. Top-çubuk ve çubuk fazların bağları silindir; tel kafes fazların bağları iki renkli çizgi; polihedral fazlar kendi polihedralarıyla çiziliyor. Yer değiştirme tensörleri fazla birlikte dönüyor (U′ = R U Rᵀ).
  - Üzerine gelme kartı atomun hangi fazdan geldiğini ve o fazın hücresindeki kesirli koordinatını gösteriyor. Ölçümler fazlar arasında da yapılabiliyor.
- **Proje dosyası (`.mergen`):**
  - Tek bir ZIP: `project.json` ve `structures/` altında fazların geldiği dosyalar, bayt bayt ve her dosya bir kez. Böylece yeniden açılınca atom sırası aynı kalıyor; ölçümler, elle verilen vektörler ve gizlemeler kaymıyor.
  - `project.json`'da: her fazın kaynağı (dosya ve CIF bloğu ya da demo süperhücresi), sınırı, bağ kuralları, görünürlüğü, stili ve yerleştirmesi; görünüm (kamera, stil, yarıçap ölçeği, renkler ve element başına renk ve yarıçap, aydınlatma, zemin, etiketler, polihedra, düzlemler, hidrojen bağları, elipsoitler, vektörler, ölçümler, tablo filtresi).
  - ZIP okuma ve yazma `io` içinde yazıldı (flate2 + crc32fast, yeni bağımlılık yok). Python'un `zipfile`'ı bizim arşivlerimizi okuyor; başka araçların yazdığı arşivler de açılıyor.
  - Kaydederken bir kaynak dosya artık yoksa yapı CIF (hücreliyse) ya da XYZ olarak yazılıyor ve bir not düşülüyor. Açarken eksik ya da hatalı alanlar varsayılanda kalıyor, notlar Log'a gidiyor.
  - File › Save Project (Ctrl+S), Save Project As…; `.mergen` açmak yeni sekme açıyor ve sekmede projenin adı görünüyor. `--save-project PATH` komut satırından kaydediyor.
  - Uçtan uca denendi: üç fazlı bir proje kaydedildi, kaynak dosyalar silindi, proje yeniden açıldı. Fazlar, stiller, kamera, etiketler, aydınlatma ve ölçüm aynen geldi.
- **Görüntü dışa aktarma** (File › Export Image… ya da araç çubuğu):
  - Boyutlar: görünümün 1, 2 ya da 4 katı, 4K, 8K, 16K ya da elle (her kenar en çok 16.384 piksel). Biçimler: PNG 8 ve 16 bit, TIFF 16 bit, OpenEXR (doğrusal, yarım duyarlıklı).
  - Karolar 2048 piksel, kenar payıyla çiziliyor; böylece ortam kapatması ve konturlar karo sınırında kesilmiyor. Çizgi, halka, etiket ve kontur gibi piksel tabanlı boyutlar çıktıyla büyüyor.
  - Şeffaf zemin, her karoyu siyah ve beyaz zemin üzerinde çizip farktan alfa hesaplanarak elde ediliyor. DPI dosyaya yazılıyor (varsayılan 300).
  - Arayüz donmuyor: karolar kare kare çiziliyor, ilerleme bir pencerede gösteriliyor.
  - Süreler (8.640 atomluk demo, RTX 3050):

    | Boyut | Biçim | Süre |
    |---|---|---|
    | 1920×1080 | TIFF 16 bit / EXR | 0,2 s |
    | 1920×1080, şeffaf | PNG 8 bit | 0,4 s |
    | 7680×4320 | PNG 8 bit | 5,3 s |
    | 16384×9216 | PNG 8 bit | 18,4 s |
    | 16384×9216 | EXR | 15,8 s |

    16K görüntüde karo birleşim yerlerinde iz yok.
- **Komut satırına eklenenler:** birden çok dosya (her biri bir sekmede), `--tab output|atoms|summary|symmetry|log`, `--filter QUERY`, `--phase FILE[@X,Y,Z][:STYLE]`, `--save-project PATH`, `--show phase|export`, `--image PATH`, `--image-size WxH`, `--image-format png8|png16|tiff16|exr`, `--transparent`, `--dpi N`.
- **Referans görüntüler** (`docs/images/`):
  - `phases.png`: rutil üzerinde polihedral bir rutil fazı ve uzay dolduran bir su molekülü
  - `window-phases.png`: yeniden açılmış bir proje, Phase penceresi ve Summary paneli
  - `window-atoms.png`: 1M atomda filtrelenmiş Atoms tablosu
- **Testler:** toplam 258 test geçiyor (3a sonunda 228). Yenileri arasında ZIP gidiş-dönüşü ve başka araçların arşivleri, proje kaydet/aç (kaynak dosya silinmişken dahil), görünüm ayarlarının JSON gidiş-dönüşü, faz yerleşimi ve bindirme, atom tablosu filtre ve sıralaması, simetri paneli, karo bölme, şeffaflık ve her biçimin geri okunması var. clippy ve rustfmt temiz.
- **Notlar:**
  - Dosyanın atom başına sütunları (kuvvetler, momentler ve bunlardan çizilen vektörler) yalnızca ilk fazdan geliyor; diğer fazların atomlarında bu sütunlar boş kalıyor.
  - Fazlar arasında bağ aranmıyor; her faz yalnızca kendi bağlarıyla çiziliyor. Arayüz bağları gerekirse Faz 5'teki heteroyapı oluşturucuyla gelecek.
  - Phase penceresindeki düzenlemeler, ADD PHASE…, sekme kısayolları ve Save Project iletişim kutuları birim testleri, komut satırı ve pencere görüntüleriyle sınandı; fareyle elle denenmedi. Gerçek kullanımda denemesi demo ile kullanıcıda.
  - Proje dosyası şimdilik açılmış dosyaları gömüyor. Faz 5'te arayüzde düzenlenen yapılar için yerel bir yapı kaydı, Faz 4'te hacim verisi eklenecek (`version` alanı bunun için).
  - Demoda bir fazın sınırı 6 milyon atoma büyütülüp kurulum sürerken pencere zorla kapatıldı; Windows pencereyi "yanıt vermiyor" olarak kaydetti. Bu bir hata sayılmadı. Çok büyük sınırlarda bellek sınırı Faz 4'teki büyük hacimlerle birlikte ele alınacak.
- **Onay (2026-12-06):** Faz 3b onaylandı; Faz 3 ve v0.1 tamam. Faz 4'e geçildi.

### Faz 4 — Hacimsel veri
- CHGCAR ailesi (spin blokları dahil), cube, XSF okuyucu/yazıcıları; bellek eşlemeli paralel ayrıştırma
- GPU marching cubes (çoklu seviye, ± lob, periyodik döşeme, hacimle renklendirme), şeffaf izoyüzeyler (OIT Faz 3'te geliyor)
- Kesitler, 2D haritalar, konturlar, çizgi profilleri; hacim aritmetiği ve integral
- Doğrudan hacim render + transfer fonksiyonu düzenleyicisi
- **Bitiş kriteri:** 300³ CHGCAR 2 saniyenin altında açılıyor, izoyüzey kaydırıcısı gecikmesiz çalışıyor; çıktılar VESTA ile karşılaştırılıyor.
- **Kararlar (2026-12-06):**
  - *Kullanıcının kararları:*
    - Faz iki parçada ilerliyor; 4a sonunda demo ve ara onay var.
      - **4a — Biçimler ve izoyüzeyler:** CHGCAR ailesi, cube ve XSF okuma/yazma; izoyüzeyler (± lob, çoklu seviye, periyodik döşeme, başka hacimle renklendirme); hacmin projeye gömülmesi.
      - **4b — Kesitler, aritmetik ve hacim render:** kesitler, 2D haritalar, konturlar, profiller, hacim aritmetiği, integraller, doğrudan hacim render.
    - Kesitler 3D sahnede renkli bir düzlem olarak çiziliyor; aynı kesit alt paneldeki yeni bir 2D Map sekmesinde konturlar ve çizgi profilleriyle açılıyor.
    - GPU belleğini aşan ızgaralar otomatik küçültülüyor. Veri CPU'da tam çözünürlükte kalıyor, böylece integraller ve kesitler tam doğrulukta. GPU'ya sığmazsa f16'ya, yine sığmazsa 2× alt örneğe iniliyor; durum çubuğunda yazıyor.
  - *Benim kararlarım:*
    - Dosya bir kerede okunuyor, sayılar rayon ile paralel ayrıştırılıyor; yeni crate gerekmiyor. Gerekirse önce sorulacak.
    - CHGCAR değerleri ρ·V_hücre olarak saklanıyor; VESTA gibi V'ye bölünüp e/Å³ olarak gösteriliyor. ISPIN=2'de toplam ve manyetizasyon blokları, ayrıca yukarı ve aşağı spin ((toplam ± fark)/2) seçilebiliyor. Kolineer olmayan dosyalarda dört blok (toplam, m_x, m_y, m_z).
    - İzoyüzeyler GPU compute shader'da marching cubes ile çıkarılıyor; periyodik döşeme sınır kutusuna göre. Varsayılan renkler pozitif lob sarı, negatif lob camgöbeği; düzenlenebilir.
    - Hacim projeye kaynak dosyanın baytları olarak gömülüyor (yapılardaki gibi), deflate ile sıkıştırılıyor.
- **Kararlar (2026-12-06, Faz 4a onayından sonra):**
  - *Kullanıcının kararları:*
    - Kalan iş iki parçada, ara onaylı: **4b** kesitler ve 2D harita; **4c** hacim aritmetiği, integraller ve doğrudan hacim render.
    - Kesit düzlemi (hkl) ve uzaklıkla ya da seçili üç atomdan geçen düzlem olarak tanımlanıyor.
    - Hacim aritmetiği bir formül alanıyla: açık hacimler A, B, C… harfleriyle; sonuç yeni bir alan olarak çiziliyor ve kaydedilebiliyor.
    - İntegral: atom ya da nokta merkezli küre. Bader analizi Faz 6'ya kaldı.
    - Sürümler her fazda yayımlanmıyor; yalnızca kullanıcı istediğinde.
- **Kararlar (2026-12-06, Faz 4b onayından sonra):**
  - *Kullanıcının kararları:*
    - Aritmetiğin sonucu aynı sekmede açık verinin yeni bir alanı oluyor: Isosurfaces, Slices ve hacim render'ında seçiliyor, Save Volumetric Data As ile dosyaya yazılıyor.
    - Projede formül ve kaynak dosyalar (bayt bayt) saklanıyor; proje açılırken sonuç yeniden hesaplanıyor.
    - Doğrudan hacim render'ı ışıksız emisyon-soğurma modeliyle; renkler transfer fonksiyonundaki gibi okunuyor.
  - *Benim kararlarım:*
    - Formül dili: A, B, C… harfleri (her biri bir dosyanın ya da açık verinin bir alanı), sayılar, + − × ÷, ^, parantez, abs, sqrt, exp, log, log10, min, max. Ayrıştırıcı ve değerlendirici `mergen3d-core`'da, yeni crate yok; değerlendirme rayon ile parça parça ve f64 ile.
    - Sonuç açık verinin ızgarasında; aynı kutuyu kaplayan farklı ızgaralar üç doğrusal enterpolasyonla bu ızgaraya örnekleniyor, kutusu farklı bir dosya hata veriyor.
    - Küre integrali ızgara noktalarının hacim payıyla; küre yüzeyini kesen hücreler 4×4×4 alt örnekle. Atomlar (seçili ya da hücredeki hepsi, element başına yarıçap) ya da kesirli koordinatta bir nokta; her alan için ayrı sütun (spinli veride manyetik moment de çıkıyor).
    - Hacim render'ı GPU'da ışın yürütmeyle, 16 bit (filtrelenebilir) ayrı bir 3D dokudan; opak yüzeylerde duruyor, şeffaf yüzeylerle aynı OIT birikimine yazılıyor. Transfer fonksiyonu renk skalası ve sürüklenebilir opaklık noktalarıyla, arkasında değer histogramı.
    - Renk skalalarına algısal olarak düzgün Viridis ekleniyor (§4.3).

**Faz 4a sonuçları (2026-12-06):**
- **Ölçümler** (RTX 3050, i3-12100F, Vulkan; sentetik SrTiO₃ yük yoğunluğu, `cargo run --release -p mergen3d-io --example synthetic_chgcar -- N CHGCAR [--spin]` ile yazıldı):

  | İş | Izgara | Süre |
  |---|---|---|
  | CHGCAR okuma (491 MB) | 300³ | 0,40 s |
  | Spinli CHGCAR okuma (611 MB) | 256³ × 2 | 0,47 s |
  | Spinli CHGCAR'ı uygulamada açma (983 MB: okuma, bağlar, GPU'ya yükleme) | 300³ × 2 | ≈ 1 s |
  | İzoyüzeyi yeniden hesaplama (555.000–865.000 üçgen) | 256³ | 12,4 ms (ortanca), en çok 13,0 ms |
  | 2×2×2 hücreyi dolduran izoyüzey (7,6 milyon üçgen) | 300³ | 135 ms |
  | 40³ ızgara, tek hücre | 40³ | 1,5 ms |

  Hedefler 300³ CHGCAR için 2 s'nin, 256³ yeniden hesaplama için 30 ms'nin altıydı. Ölçümler `--ignored` testlerle tekrarlanabiliyor (`large_grids`, `headless`).
- **Biçimler:**
  - VASP: CHGCAR, CHG, PARCHG, AECCAR (yoğunluk, ρ·V saklanıyor, V'ye bölünüp e/Å³ gösteriliyor), LOCPOT (eV), ELFCAR. Ne tuttuğu dosya adından anlaşılıyor; adı bir şey söylemeyen ızgaralı POSCAR yoğunluk sayılıyor ve Log'a not düşülüyor. ISPIN=2'de toplam ve manyetizasyon, kolineer olmayanlarda toplam, m_x, m_y, m_z. Augmentation satırları atlanıyor. Yazarken Fortran düzeni (` -.12345678901E+01`).
  - Gaussian cube: Bohr ya da Å, molekül ya da kristal, orbital listesinde her orbital ayrı alan. Yazarken tek alan.
  - XSF: kristal ve molekül, `BEGIN_BLOCK_DATAGRID_3D` blokları; yazarken yapı ve tüm alanlar. Kısmi doluluklu yapılar XSF ve POSCAR'a yazılmıyor (hata mesajı).
  - Sayılar dosya bir kerede okunup rayon ile parçalar halinde paralel ayrıştırılıyor; yeni crate yok (`half` zaten çalışma alanındaydı).
- **İzoyüzeyler:**
  - GPU compute shader'da marching cubes: hücre başına bir iş parçacığı, atomik sayaçla yer ayırma; yer yetmezse arabellek büyütülüp yalnız eksik kalan yüzeyler yeniden hesaplanıyor. Normaller alanın gradyanından, yüzeyler pürüzsüz.
  - Vaka tablosu kodda üretiliyor: belirsiz yüzlerde içteki köşeler ayrı tutuluyor, böylece komşu hücreler anlaşıyor ve yüzey kapalı. Aynı tabloyla çalışan CPU sürümü testlerde referans: GPU ile üçgen sayıları birebir, alanlar 1e-4 içinde eşleşiyor.
  - Seviyeler: her birinin rengi, opaklığı, görünürlüğü; işaretli veride (orbital, manyetizasyon) +seviye ve −seviyede iki renkli iki lob. Yoğunluklarda kaydırıcı logaritmik. Varsayılan seviye değerlerin dağılımından seçiliyor (potansiyelde üst beşte bir).
  - Periyodik ızgara birim hücreyi kaplıyorsa yüzeyler sınır kutusu boyunca tekrarlanıyor ve kutunun yüzlerinde kesiliyor; kesik yüzeyin içi görünüyor.
  - Renklendirme: aynı dosyanın bir alanı (toplam yoğunluk üzerinde manyetizasyon) ya da aynı kutuyu kaplayan başka bir dosya (Other file…, örn. CHGCAR üzerinde LOCPOT); mavi-beyaz-kırmızı, spektrum, ısı, gri skalalar. Aralık, yüzeylerin geçtiği ızgara noktalarındaki değerlerden bulunuyor (Fit ile yeniden); işaret değiştiren değerlerde mavi-beyaz-kırmızı sıfıra göre simetrik. İkinci ızgaranın çözünürlüğü farklı olabilir, GPU'da üç doğrusal enterpolasyonla okunuyor.
  - Şeffaf yüzeyler polihedra ve düzlemlerle sırasız karışıyor (OIT); opak yüzeyler G-buffer'a, ortam kapatmasına ve gölgelere giriyor. İzoyüzeyler seçilemiyor; şeffaf olanların arkasındaki atomlara tıklanabiliyor.
  - Büyük ızgaralar: GPU'ya 1 GiB ve 3D doku sınırı içinde sığmazsa f16, yine sığmazsa 2, 3… noktada bir (çadır filtresiyle ortalanarak). CPU'da tüm değerler kalıyor. Durum çubuğundaki GRID hücresi ve pencere nasıl tutulduğunu yazıyor (`300×300×300 F32`, `F16 ÷2`).
- **Arayüz:** Objects › Isosurfaces… ve Style panelindeki *Isosurfaces* kutusu ile **Levels…** düğmesi; pencerede veri (nicelik, ızgara, alan seçimi, aralık, ortalama), seviyeler, renkler, seçenekler ve üçgen sayısı. File › Save Volumetric Data As: CHGCAR (tüm alanlar), cube (çizilen alan, spin kanalları dahil), XSF.
- **Proje:** hacim kaynak dosyasıyla birlikte gömülü kalıyor (yapılardaki gibi, deflate). `project.json` sürüm 2: izoyüzey ayarları (alan adıyla, seviyeler, renkler, skala, aralık) ve renklendirme dosyası (`volumes/` altında, bayt bayt). Kaynak dosya kaydederken yoksa hacim okunan değerlerden CHGCAR/LOCPOT/ELFCAR (olmazsa XSF) olarak yeniden yazılıyor. Uçtan uca denendi: LOCPOT ile renklendirilmiş bir proje kaydedildi, LOCPOT taşındı, proje açıldı; renklendirme, skala ve aralık geri geldi.
- **Komut satırı:** `--isosurface L[,L...]`, `--iso-field total|magnetization|up|down|AD`, `--iso-opacity A`, `--no-isosurfaces`, `--color-by ALAN|DOSYA`, `--color-scale diverging|spectrum|heat|gray`, `--color-range LO:HI`. `--offscreen` ve `--image` izoyüzeyleri de çiziyor; ekran dışı çalıştırma hesaplama sürelerini yazıyor.
- **Referans görüntüler** (`docs/images/`):
  - `isosurface-density.png`: silisyumda bağ yükü, şeffaf, sınırı dolduruyor (sentetik 80³)
  - `isosurface-lobes.png`: SrTiO₃ manyetizasyonunun ± lobları, sınırda kesilmiş
  - `isosurface-colored.png`: manyetizasyonla renklendirilmiş yük yoğunluğu izoyüzeyi
  - `window-isosurfaces.png`: 300³ ızgara ve Isosurfaces penceresi
- **Testler:** toplam 285 test geçiyor (v0.1'de 258); büyük ızgara ölçümleri için 3 test `--ignored` ile çalışıyor. Yenileri arasında her biçimin yazılıp geri okunması (spin, augmentation satırları, molekül), vaka tablosu ve kapalılık, GPU–CPU izoyüzey karşılaştırması (f16 dahil), döşeme ve arabellek büyütme, aydınlatma, kesme, şeffaflık ve renk haritası, ızgara sığdırma kuralları, seviye aralıkları, renklendirme aralığı, komut satırı, görünüm JSON'u ve proje gidiş-dönüşü (dosyalar silinmişken dahil) var. clippy ve rustfmt temiz.
- **Notlar:**
  - Demo ve ölçümler sentetik verilerle yapıldı; elimizde gerçek bir VASP çıktısı yok. Biçimler, VASP ve Gaussian'ın belgelenen düzenine göre yazıldı ve gidiş-dönüş testleriyle sınandı. Gerçek dosyalarla deneme ve VESTA ile görsel karşılaştırma demo sırasında ve 4b sonunda yapılacak.
  - Other file…, Save Volumetric Data As iletişim kutuları ve pencere kaydırıcıları birim testleri, komut satırı ve pencere görüntüleriyle sınandı; fareyle elle denenmedi.
  - f16 ve seyreltme yolu GPU testinde ve sığdırma kurallarıyla sınandı. 268 milyon noktayı aşan bir dosyayla uygulamada denenmedi; böyle bir metin dosyası 5 GB'ı geçiyor.
  - Proje ZIP'i ZIP64 kullanmıyor; tek bir gömülü dosya 4 GiB'ı aşamaz (yaklaşık 470³'lük spinli bir CHGCAR). Aşarsa kayıt hata mesajıyla duruyor.
  - İlk sentetik silisyum verisinde Gauss katkıları 3σ'da kesildiği için yüzeyde halkalar görüldü; sebep veri üreticisiydi, çizici değil. Üretici düzeltildi.
- **Onay (2026-12-06):** Faz 4a onaylandı; Faz 4b'ye geçildi. Kullanıcının kararıyla sürüm her fazda yayımlanmıyor: 4a yerelde commit edildi, push, etiket ve GitHub sürümü yok.

**Faz 4b sonuçları (2026-12-06):**
- **Ölçümler** (RTX 3050, i3-12100F, Vulkan; sentetik veriler):

  | İş | Izgara | Süre |
  |---|---|---|
  | Üç kesiti örnekleme, sınır 2×2×2 hücre (2.658.825 örnek) | 300³ × 2 (spinli) | 41,8 ms |
  | Silisyumda (1 1 0) kesiti (152 × 108 = 16.416 örnek) | 80³ | 0,4–0,7 ms |

  Renk, aralık, kontur ve opaklık değişince yeniden örnekleme yok; yalnız GPU'daki tek bir uniform yazılıyor. Pencere bu sahnede 144 FPS'de (ekran yenileme hızı) kalıyor.
- **Geometri** (`mergen3d-geometry::slice`):
  - Düzlem kesirli koordinatlarda h·x = uzaklık olarak tutuluyor; (hkl) için h tam sayı, üç atom için h = (x₂−x₁)×(x₃−x₁), en büyük bileşenine bölünmüş. Kartezyen normal ters örgüden; çokgen sınır kutusuyla kesiliyor (`box_plane`, kafes düzlemleriyle ortak kod). Doğrusal atomlar reddediliyor.
  - Kesit çerçevesi: düzlem içinde u ve v = n × u; çokgeni içine alan en küçük dikdörtgen. u yönü: l = 0 ise c × n (c haritada yukarı bakıyor; (100) için b, (110) için [−1 1 0]), değilse düzlemdeki en kısa örgü vektörü ((001) için a, (111) için [1 −1 0]); üç atomda birinciden ikinciye.
  - Konturlar marching squares ile, satırlar rayon ile paralel; eyer hücreleri hücre ortalamasıyla çözülüyor, maske dışındaki ve sonlu olmayan hücreler atlanıyor.
- **Örnekleme** (`app::slices`): aralık en ince ızgara adımının 0,75'i; kenar başına en çok 2048, toplam en çok 4 Mi örnek (sığmazsa aralık 1,25 kat büyüyor). Tüm örnekler rayon ile paralel, hacmin üç doğrusal enterpolasyonuyla; çokgen dışı örnekler maskeleniyor. Spin yukarı/aşağı toplam ve manyetizasyondan ±0,5 ağırlıkla okunuyor. Moleküllerde bölge ızgaranın kutusu.
- **Renk skalası:** doğrusal ya da logaritmik; konturlar skalada eşit aralıklı, uçlar hariç. Fit: işaret değiştiren veride (negatif kısım tepe değerin en az %5'i) simetrik mavi-beyaz-kırmızı; potansiyelde spektrum; yoğunlukta en küçük değer en büyüğün %1'inin altındaysa logaritmik ısı (alt uç en büyüğün 1e-4'ü), değilse doğrusal ısı.
- **Çizim** (`render::slice`, `slice.wgsl`): değerler R32Float dokuda, gölgelendiricide elle çift doğrusal okunuyor (filtrelenebilir float dokusu gerektirmeden). Çokgen ilk köşeden yelpaze; konturlar `fwidth` ile piksel cinsinden ölçülüyor, her yakınlaştırmada aynı kalınlıkta. Kesitler ışıksız (G-buffer'a çizgiler gibi); opaklar ikinci geometri geçişinde, şeffaflar OIT geçişinde (alfa = max(opaklık, kontur örtüsü)). Kesitler seçilemiyor; şeffaf kesitin arkasındaki atoma tıklanabiliyor.
- **Arayüz:**
  - Objects › Slices… (ve Objects tablosundaki *Slices* satırı): liste (görünürlük, ad, alan, kaldır; düzlem sınırı ıskalıyorsa "(outside)"), h k l ile *Add plane*, üç atom seçiliyken *Through 3 atoms*. Seçili kesitte düzlem (hkl ve sınır boyunca *At* kaydırıcısı, d ve orijine uzaklık), alan, skala, aralık, Fit, Log, kontur sayısı ve rengi, opaklık, değer aralığı ve örnek sayısı.
  - 2D MAP sekmesi: dokuda her örnek bir teksel; Å eksenleri (`nice_step`), polygon sınırı, konturlar, renk çubuğu (logaritmikte onluk işaretler, kontur seviyeleri). Tekerlek yakınlaştırıyor (0,5–200×), sağ ya da orta tuş kaydırıyor, çift tık sıfırlıyor. İmleçte u, v, kesirli koordinat ve hacimden enterpolasyonla değer. Sol sürükleme 400 noktalık çizgi profili çiziyor, altında grafik; sağ tık siliyor; *Copy profile* panoya metin olarak.
  - Dışa aktarma: PNG (en uzun kenar ≈ 1600 piksel, en çok 8× büyütme, çokgen dışı saydam, konturlar en büyük örtü tamponuyla bir kez karıştırılıyor) ve metin matrisi (# başlık, çokgen dışı NaN).
- **Proje:** `project.json` görünümüne `slices` (düzlem hkl/uzaklık ya da atomlar ve etiketleri, alan adıyla, skala, aralık, log, kontur sayısı, rengi ve opaklığı, opaklık, görünürlük) ve `map_slice` eklendi. Eksik ya da hatalı alanlar mevcut değerde kalıyor, Log'a not düşülüyor.
- **Komut satırı:** `--slice H,K,L[:UZAKLIK]` (varsayılan sınırın ortası), `--slice-atoms I,J,K` (1'den numaralı), `--slice-field`, `--slice-scale`, `--slice-range LO:HI`, `--slice-log`/`--slice-linear`, `--contours N` (≤ 64), `--slice-opacity`, `--map-image DOSYA`; `--tab map`, `--show slices`. `--offscreen` ve `--image` kesitleri çiziyor, örnekleme süresini yazıyor.
- **Referans görüntüler** (`docs/images/`):
  - `slices-3d.png`: silisyumda (1 1 0) ve (0 0 1) kesitleri, logaritmik ısı skalası, şeffaf izoyüzeyin altında
  - `slice-map.png`: (1 1 0) kesitinin 2D haritası, sekiz kontur (`--map-image`)
  - `window-slices.png`: Slices penceresi ve 2D MAP sekmesi
- **Testler:** toplam 300 test geçiyor (4a'da 285), 4 test `--ignored` ile. Yenileri: düzlem ve çerçeve geometrisi (hkl, üç atom, yön kuralları, sınır dışı), kontur parçaları (eyer, maske), örnekleme ve maske, Fit kuralları, profil ve metin çıktısı, PNG'nin saydam köşeleri, eksen adımı ve renk çubuğu işaretleri, komut satırı, proje gidiş-dönüşü, GPU testinde ışıksız renkler, kontur, logaritmik skala, şeffaflık ve arkadaki atomun seçilmesi. clippy ve rustfmt temiz.
- **Notlar:**
  - Demo yine sentetik verilerle yapıldı; gerçek VASP dosyalarıyla deneme ve görsel karşılaştırma dosyalar bulununca yapılacak.
  - Haritada profil sürükleme, yakınlaştırma ve kaydırma, dışa aktarma iletişim kutuları, *Through 3 atoms* düğmesi ve arayüzden proje kaydetme/açma birim testleri, komut satırı ve pencere görüntüleriyle sınandı; fareyle elle denenmedi.
  - Demo sırasında düzeltilenler: PNG'de konturlar parçaların üst üste binmesinden noktalı görünüyordu (en büyük örtü tamponuna geçildi); (1 1 0) haritası dikeydi (l = 0 için yön kuralı c × n oldu); haritada eksen etiketleri üst üste biniyordu (adım görünen genişliğe göre).
- **Onay (2026-12-06):** Faz 4b onaylandı; Faz 4c'ye geçildi. 4b yerelde commit edildi (`606dc5c`); push, etiket ve sürüm yok.

**Faz 4c sonuçları (2026-12-06):**
- **Ölçümler** (RTX 3050, i3-12100F, Vulkan; sentetik spinli SrTiO₃ yük yoğunluğu, 983 MB):

  | İş | Izgara | Süre |
  |---|---|---|
  | Formülle alan (`diff=A-B`), değerlendirme | 300³ × 2 | 28 ms (alanın eklenmesiyle 68 ms) |
  | Beş atom etrafında küre integrali (toplam, manyetizasyon, yukarı ve aşağı spin) | 300³ × 2 | 60–75 ms |
  | Hacim render ızgarasını GPU'ya yükleme (f16) | 300³ | 41 ms |
  | Hacim render, sınır 2×2×2 hücre, ekran dışı 1600×900 | 300³ | 5,2 ms/kare (194 FPS) |
  | Hacim render, silisyum, ekran dışı 900×700 | 40³ | 2,1 ms/kare |

  Renk, aralık, opaklık eğrisi ya da yoğunluk değişince ızgara yeniden yüklenmiyor; yalnız bir uniform yazılıyor. Küre integrali ilk sürümde 300³'te 1664 ms sürüyordu; satır aralıkları ve kesilen hücrelerde kısmi hacim payıyla 60 ms'ye indi, sonuçlar 1e-4 içinde aynı.
- **Formül** (`mergen3d-core::formula`): harfler (A–Z), sayılar, `+ - * / ^` (ayrıca `−`, `×`, `÷`; `^` en sıkı ve sağdan bağlanıyor), parantez, abs, sqrt, exp, log, log10, min, max. Bir kez küçük bir yığın makinesi programına çevriliyor; ızgara üzerinde rayon ile birkaç bin noktalık parçalar halinde f64 ile çalışıyor. Hatalar karakter konumuyla bildiriliyor.
- **Aritmetik** (`app::arithmetic`): her harf açık verinin ya da başka bir dosyanın bir alanı; aynı kutudaki farklı ızgaralar açık verinin ızgarasına üç doğrusal enterpolasyonla örnekleniyor, kutusu farklı dosya reddediliyor. Sonuç açık veriye yeni alan olarak ekleniyor ve çiziliyor; sonraki formüller onu kullanabiliyor. *Compute again* aynı adlı alanı yerinde yeniden hesaplıyor; *Edit* formülü geri yüklüyor, *Remove* alanı ve ona bağlı ayarları kaldırıyor.
- **Küre integrali** (`Volume::sphere_integrals`):
  - Her ızgara noktası hacmin |V|/N payını taşıyor; periyodik olmayan ızgarada yüzlerdeki noktalar trapez ağırlıkla. Periyodik ızgarada küre hücrenin kenarından sarıyor.
  - Her (j, k) satırında küreye yetişen i aralığı ikinci dereceden denklemle bulunuyor (yarıçap + hücre yarım köşegeni); k dilimleri rayon ile paralel.
  - Tamamen içerdeki noktalar tam sayılıyor. Yüzeyin kestiği noktalarda: hücre yarım köşegeni r/16'dan büyükse (küreye göre kaba ızgara) 4×4×4 alt örnek, üç doğrusal enterpolasyonla; değilse doğrusal kısmi hacim payı clamp(0,5 + (r − d)/w, 0, 1), w = Σ|s_a·n| (yansız).
  - Doğruluk: 300³'te Sr küresinin hacmi 31,0601 Å³ (tam değer 31,0593); sabit alanda köşe ve merkez küreleri 2e-3, Gauss dağılımının 2σ içindeki payı 48³'te 5e-3, 100³'te 2e-3, periyodik olmayan köşede sekizde bir küre 0,02 içinde.
  - Birimler: yoğunlukta e, manyetizasyonda (ve m_x, m_y, m_z'de) μB, potansiyelde eV·Å³, diğerlerinde değer·Å³. Yukarı ve aşağı spin (T ± M)/2 olarak doğrusal türetiliyor. Toplamlarda Σ|v|'nin 1e-9'unun altındaki gürültü sıfırlanıyor.
- **Hacim render** (`render::dvr`, `dvr.wgsl`):
  - Izgara ayrı bir R16Float 3D dokuda: logaritmik skalada ln(max(v, 1e-30)), doğrusalda v/max|v|; aralık uniform'da. Örnekleyici periyodikte Repeat, değilse ClampToEdge; donanım üç doğrusal filtreliyor.
  - Tam ekran geçiş, şeffaf yüzeylerden sonra ve OIT birleştirmeden önce; derinlik dokusu okunarak ışınlar opak yüzeylerde duruyor. Işın, kesirli koordinatlarda bölge kutusuyla kesiliyor (slab testi); bölge ızgara hücreyi kaplıyorsa sınır kutusu, değilse ızgaranın kutusu.
  - Adım en ince ızgara aralığının 1/1,5'i (çok büyük bölgelerde köşegen/640), ışın başına en çok 640 adım. Başlangıç pikselde gürültü + kare başına altın oranla kayıyor; TAA bantları siliyor. Her adımda α = 1 − exp(−opaklık × sönüm × adım); toplam opaklık 0,995'i geçince duruyor.
  - Sönüm = yoğunluk² × 16 / kutunun ortalama kenarı (Å⁻¹). Sonuç OIT birikimine, ışığın ortalama derinliğinden hesaplanan ağırlıkla yazılıyor.
- **Transfer fonksiyonu** (`app::volume_render`): uniform'da 256 RGBA8 giriş; renk skaladan, opaklık sıralı noktalardan (uçlar 0 ve 1'de) doğrusal. Şekiller Ramp, Valley, Band, Flat. Fit: işaret değiştiren veride (potansiyel değilse) mavi-beyaz-kırmızı Valley, aralık ±|v|'nin 0,999 yüzdeliği; potansiyelde doğrusal spektrum; onlarca kata yayılan yoğunlukta (ELF değilse) logaritmik Viridis, üst uç 0,9995 yüzdeliği, alt uç onun 1e-4'ü; diğerlerinde doğrusal Viridis. Histogram 128 kutu, en çok 1M örnekten, karekökle ölçekli.
- **Arayüz:**
  - Utilities › Volume Arithmetic…: işlenen satırları (harf, kaynak, alan, ızgara boyutu), *Add operand*, *Open file…*, formül ve ad, hata ya da eksik harf uyarısı, *Compute* / *Compute again*, yapılan alanlar listesi.
  - Utilities › Sphere Integrals…: hücredeki atomlar / seçili atomlar / bir nokta; element başına yarıçaplar (*Covalent radii* ile geri), *Integrate*; tablo (konum, yarıçap, her sütun birimiyle, hacim), küre ve hücre toplamları, kürelerin hücre hacmindeki payı, *Copy* (sekmeyle ayrılmış metin).
  - Objects › Volume Rendering… (ve Style panelinde *Volume* onay kutusu ile *Look…*, Objects tablosunda *Volume rendering* satırı): alan, histogram üzerinde opaklık eğrisi (tıkla ekle, sürükle, sağ tık ya da çift tıkla sil; imleçte değer ve opaklık), renk çubuğu, Low/High, Linear/Logarithmic, renk skalası, şekil düğmeleri, *Fit range* / *Fit all*, yoğunluk, GPU'daki ızgara notu.
  - Renk skalalarına Viridis eklendi; izoyüzey renklendirme, kesitler ve hacim render'ında seçilebiliyor.
- **Proje:** `project.json` sürümü 3. Formüllerin kaynak dosyaları `volumes/operands/` altında bayt bayt; `derived` her alanın adı, formülü ve işlenenleriyle, açılışta sırayla yeniden hesaplanıyor (kaydederken kaynak dosyası okunamayan alanlar Log'a notla bırakılıyor). Görünüme `integrals` (küreler, nokta, yarıçaplar) ve `volume_render` (görünürlük, alan, skala, log, aralık, opaklık noktaları, yoğunluk) eklendi.
- **Komut satırı:** `--formula AD=İFADE` (tekrarlanabilir), `--operand H=DOSYA[:ALAN]` (`.` açık veri), `--integrate cell|X,Y,Z[:R]` (`--offscreen` ile tabloyu yazıyor), `--radii EL=R,…`, `--volume`, `--volume-field`, `--volume-range LO:HI`, `--volume-log`/`--volume-linear`, `--volume-colors`, `--volume-opacity ramp|valley|band|flat`, `--volume-density`; `--show arithmetic|integrals|volume`. `--offscreen` ve `--image` hacim render'ını çiziyor, yükleme süresini yazıyor.
- **Referans görüntüler** (`docs/images/`):
  - `volume-rendering.png`: 300³ yük yoğunluğu, 2×2×2 hücre, logaritmik Viridis, tel çerçeve
  - `volume-silicon.png`: silisyumda hacim render, ışınlar atomlarda duruyor
  - `window-volume.png`, `window-integrals.png`, `window-arithmetic.png`: üç pencere 300³ veride
- **Testler:** toplam 318 test geçiyor (4b'de 300), 4 test `--ignored` ile. Yenileri: formül önceliği, fonksiyonlar, harfler, büyük ızgarada parçalar ve hata mesajları; dosya ve alan farkları, farklı ızgarada enterpolasyon, alanların sırayla yeniden yapılması; küre hacmi ve yükü (sabit alan, Gauss, periyodik olmayan köşe, kutu integrali); atomlar etrafında yük ve moment; Fit kuralları ve transfer fonksiyonu; hacim render parametreleri; GPU testinde opak ve ince hacim, sıfır opaklık, atomda duran ışın ve logaritmik skala renkleri; komut satırı ve proje gidiş-dönüşü. clippy ve rustfmt temiz.
- **Notlar:**
  - Demo yine sentetik verilerle yapıldı; gerçek VASP dosyalarıyla (ör. A − B − C yük farkı, Bader'e yakın atom yükleri) deneme dosyalar bulununca yapılacak.
  - Transfer fonksiyonu düzenleyicisinde fareyle nokta ekleme, sürükleme ve silme, pencere görüntüleri ve birim testleriyle sınandı; elle denenmedi.
  - Bader analizi Faz 6'da.
- **Onay (2026-12-06):** Faz 4c onaylandı; Faz 4 tamam. 4c yerelde commit edildi; push, etiket ve sürüm yok (v0.2.0 kullanıcı isteyince yayımlanacak).

### Faz 5 — Yapı oluşturucu
- §4.4'teki özellikler: gizmo'lar, atom işlemleri, hücre işlemleri, slab/heteroyapı/adsorpsiyon, selective dynamics. Molekül oluşturucu ve UFF Faz 7'ye taşındı.
- **Bitiş kriteri:** Gerçekçi bir iş akışı arayüzde baştan sona yapılabiliyor (ör. TiO₂(110) slab → molekül adsorpsiyonu → alt katmanları sabitle → POSCAR).
- **Kararlar (2026-12-06, Faz 4c onayından sonra):**
  - *Kullanıcının kararları:*
    - Faz üç parçada, ara onaylı: **5a** düzenleme temeli; **5b** hücre işlemleri ve katkılama; **5c** yüzeyler (slab, heteroyapı, adsorpsiyon).
    - Molekül oluşturucu (parça kütüphanesi, hidrojen ekleme, bağ dereceleri, UFF) Faz 7'ye ertelendi. 5c'de adsorbatlar küçük bir hazır listeden ve açık dosyalardan geliyor.
    - Simetrili kristalde *Simetriyi koru* anahtarı, varsayılan açık: düzenleme asimetrik birimdeki sitede yapılıyor, eşdeğer atomlar birlikte değişiyor (özel konumdan çıkan site çoğalıyor). Anahtar kapatılınca yapı P1'e iniyor, her atom ayrı düzenleniyor.
    - Etkileşim: ekranda gizmo (eksen okları, döndürme halkaları) ve Blender kısayolları: G taşı, R döndür, X/Y/Z (ya da a/b/c) eksen kilidi, sayı yazarak tam değer, Ctrl ile yapışma; yanında sayısal giriş paneli.
    - Ayrı düzenleme modu: Tab ya da EDIT DATA ile giriliyor. Modda gizmo görünüyor, düzenleme kısayolları çalışıyor, sol araç şeridi düzenleme araçlarına dönüyor; mod dışında yapı değişmiyor, mevcut kısayollar aynı kalıyor.
  - *Benim kararlarım (5a):*
    - Her değişiklik çekirdekteki `Edit` + `History` üzerinden (Faz 1'de hazırlandı); geri al/yinele sekme başına, 200 adım; Ctrl+Z, Ctrl+Shift+Z ve Ctrl+Y; Edit menüsünde "Undo Move 3 atoms" gibi. Yalnız yapı değişiklikleri geri alınıyor; görünüm ayarları değil.
    - Simetri korunurken site değişince o sitenin yörüngesi yeniden açılıyor (CIF açılışındaki yolla); seçim düzenlenen sitelerin atomlarında kalıyor. P1'e inişte her atom kendi sitesi oluyor, etiketler korunuyor, simetri `P 1` oluyor; bu da geri alınabilir.
    - Gizmo egui ile 3D görünümün üzerine çiziliyor (ekranda sabit boy, hep önde); eksenler Kartezyen, örgü (a, b, c) ya da görünüm. Ctrl ile adım 0,1 Å ya da 5°; örgü ekseninde 1/24 kesir. Sürükleme sırasında yalnız konumlar GPU'ya yazılıyor; bağlar ve polihedralar bırakınca yeniden kuruluyor.
    - Kısayollar modda: G, R, X ya da Delete (sil), Shift+A (periyodik tablodan ekle), Shift+D (çoğalt), Esc ya da sağ tık iptal, Enter onay. Ekleme seçili atoma bağ uzunluğunda ya da imleçte, seçimin ağırlık merkezinden geçen ekran düzleminde; ayrıca kesirli/Kartezyen koordinatla sayısal.
    - Structure Data penceresi (Edit › Edit Data…): hücre parametreleri (kesirli ya da Kartezyen konumları koruyarak), uzay grubu (numara ya da sembol; değişince yeniden açılıyor), site tablosu (etiket, element, x, y, z, doluluk, Uiso) hücre hücre düzenleniyor, satır ekle/sil. VESTA'nın penceresine benzemeyecek, Enstrüman görünümünde.
    - File › New: molekül ya da kristal (a, b, c, α, β, γ ve uzay grubu), yeni sekmede boş yapı.
    - Selective dynamics: seçili atomlar için x/y/z sabitleme; sabit atomlar 3D'de işaretleniyor, Atoms tablosunda sütun; POSCAR'a yazılıyor (sütun Faz 1'den beri okunup yazılıyor).
    - Proje: düzenlenen faz kayıpsız yerel bir kayıtla gömülüyor. *(Uygulamada değişti: kayıt baştan sona JSON; sayılar serde_json'un `float_roundtrip` özelliğiyle bit bit aynı geri okunuyor, ZIP içinde deflate ile sıkıştırılıyor. İkili diziler gerekmedi; bkz. Faz 5a sonuçları.)* Düzenlenmemiş fazlar eskisi gibi kaynak dosyalarıyla. Geçmiş projeye yazılmıyor.
    - Hacimsel verili sekmede atom düzenlemesi ızgarayı etkilemiyor; hücre değişirse ızgara kesirli olarak hücreyle birlikte gidiyor, Log'a not düşülüyor.
    - Hedef: 1M atomluk sahnede 1000 atomu sürüklerken 60 FPS; bırakınca yeniden kurulum 1M atomda 0,3 s'nin altında.
- **Faz 5a sonuçları (2026-12-07):**
  - **Çekirdek** (`mergen3d-core`):
    - `edit`: `History` uzunluk (200) ve bellek (1 GiB) sınırıyla; düzenlemeler `ReplaceContents` (hücre, siteler, atomlar, bağlar, simetri, sütunlar birlikte), `SetPositions`, `SetSpecies`, `SetColumn`, `SetLattice`, `TranslateAtoms`, `SetTitle`. Her biri üzerine yazdığını saklıyor, geri alma bit bit aynı.
    - `build`: düzenleyicinin işlemleri: `move_atoms`/`place_atoms`, `add_atoms`, `delete_atoms`, `set_element`, `set_fixed`, `set_lattice`, `set_space_group`, `reduce_to_p1`, site tablosu için `set_site`, `append_site`, `remove_site`, `set_atom`. Simetri korunurken site değişiyor ve yörünge CIF açılışındaki yolla yeniden açılıyor (0,1 Å içindeki kopyalar birleşiyor); özel konumdan çıkan site çoğalıyor. Yeni etiketler `next_label` ile (O3, O4…).
    - `display`: yeniden kurulum hızlandı: zaten sıralı bağlar kopyalanmıyor; sınır görüntüleri, komşuluk tablosu ve molekül bileşenleri (union–find, artık boyuta göre birleştiriyor) yan yana; komşu tamamlama HashSet'siz ve paralel; içerideki küreler zaten sıralıysa sıralama atlanıyor. Sahne kurulumunda çift istatistikleri ve polihedra ligandları gösterim modeliyle yan yana (`rayon::join`).
  - **Simetri:** `tables::declared_symmetry` numaradan (standart ayar) ya da H-M sembolünden (`P21/c`, `Fd-3m:1`, `Pnma`) uzay grubunu işlemleriyle veriyor; `hm_name` ayarı (`:1`, `:2`, `:H`, `:R`) yazıyor.
  - **Uygulama:**
    - Düzenleme modu (`ui::edit`): sol şerit Select, Move, Turn, Add; gizmo egui ile çiziliyor (eksenler x y z ya da a b c); G/R kipleri eksen kilidi, yazılan değer, Ctrl yapışma, Enter ya da tık onay, Esc ya da sağ tık iptal. Panel: Keep symmetry, eksen takımı, Move, Turn, Add ve Fix satırları. Periyodik tablo Add ve element değiştirme için.
    - Önizleme: 5000 atoma kadar sahne her adımda baştan kuruluyor (bağlar ve eşdeğer atomlar da izliyor); daha büyük yapılarda yalnız seçili küreler GPU'da kayıyor, bırakınca kuruluyor.
    - `app::editing`: her işlem `perform_edit` → `History` → `show_edited`; seçim, gizli atomlar ve ölçümler atom numaraları korunuyorsa kalıyor. Hacimsel verili sekmede ızgara hücreyi kaplıyorsa yeni hücreyle birlikte gerilip Log'a not düşülüyor.
    - Structure Data (`ui::data`): hücre (kesirli ya da Kartezyen konumları koruyarak), uzay grubu (numara ya da sembol, kristal sistemine uymayan hücre uyarısı), *Reduce to P1*, site ya da atom tablosu satır satır (+ Add, Apply, Cancel, Delete); sayılar virgülle ve kesirle (`1/3`) yazılabiliyor. New Structure: kristal (hücre, uzay grubu) ya da molekül, yeni sekmede, düzenleme modunda.
    - Selective dynamics: `selective_dynamics` sütunu (x, y, z serbest mi); panelde x/y/z düğmeleri (karışıksa `x~`), All, Free; 3D'de uyarı renginde kare ve eksen harfleri (en çok 5000 işaret); Atoms tablosunda *Fixed* sütunu (`x · z`).
    - Yerel kayıt (`app::record`): `mergen3d-structure` v1 JSON: başlık, hücre vektörleri, pbc, siteler (U_aniso dahil), atomlar, bağlar, simetri işlemleri, sütunlar, ek bilgiler; okurken doğrulanıyor.
    - Proje sürümü 4: düzenlenmiş ya da yeni yapının fazında `"edited": "structures/k/structure.json"` ve gerekiyorsa `"grid"` (ızgaranın kutusu); kaynak dosyası olmayan yapı yalnız kayıtla (`Built`). Eski projeler açılıyor.
  - **Komut satırı:** `--edit`, `--move`, `--turn`, `--element`, `--delete`, `--add`, `--fix`, `--cell`, `--space-group`, `--no-symmetry`, `--new crystal|molecule`, `--save-structure`; `--show data|new`. Örnek: `--new crystal --cell 5.64,5.64,5.64,90,90,90 --space-group Fm-3m --add Na@0,0,0 --add Cl@0.5,0.5,0.5` → Fm-3m, 8 atom, CIF'te 2 site.
  - **Ölçümler** (referans makine, 1.026.895 atom, 205.379 Sr atomu 0,1 Å taşındı):

    | Adım | Önce | Sonra |
    |---|---|---|
    | Bağ arama | 120 ms | 120 ms |
    | Gösterim modeli + istatistik + ligandlar | 280 ms | 110 ms (yan yana) |
    | GPU yükleme | 65 ms | 63 ms |
    | Toplam (`show_edited`) | 500 ms | 330 ms |

    Arayüzde elle: 1000 atom (Atoms tablosunda `#1-1000` → SELECT) gizmoyla sürüklenirken kare 6,5–7,3 ms (≈140 FPS; hedef 60 FPS ✔); bırakınca 310 ms.
    Yeniden kurulum hedefi 0,3 s'ydi; 0,31–0,33 s'de kaldı. Kalanın çoğu bağ aramada; bir sonraki adım düzenlenen atomların çevresinde bağları yerel olarak yenilemek olur (5b'de ya da Faz 10'da).
  - **Testler:** toplam 354 test geçiyor (Faz 4'te 318), 4 test `--ignored` ile. Yenileri: düzenlemelerin bit bit geri alınması ve bellek sınırı; simetri korunarak taşıma, özel konumdan çıkma, ekleme, silme, element değiştirme, P1'e iniş; hücre ve uzay grubu değiştirme, site satırları (boş kristale ekleme dahil); sabitleme açıklamaları ve sütunu; uzay grubu sembolleri; kayıt gidiş-dönüşü ve bozuk kayıtların reddi; düzenlenmiş ve yeni yapıların projede taşınması; Structure Data sayı okuma ve kristal sistemi kontrolü; gösterim modelinde kürelerin sırası; komut satırı. clippy ve rustfmt temiz.
  - **Elle deneme (2026-12-07):** 3×3×3 SrTiO₃ ve sıfırdan rutil üzerinde: gizmo okları ve halkaları, G Z 1.5 Enter, R ve sağ tıkla iptal, Ctrl+Z/Ctrl+Y, Structure Data'da satır düzenleme (`1/24` kesri) ve site ekleme (Tab ile alanlar arası), New Structure (P42/mnm → Ti 2a, O 4f, 6 atom), Fix z işaretleri, X ile site silme, E ile element değiştirme (O1 → F1), Add aracı; 1M atomda sürükleme ve yeniden kurulum. Bulunan ve düzeltilenler:
    - Gizmo yoğun sahnede aynı renkli bağların arasında kayboluyordu: çizgilerin altına koyu bir kenar eklendi.
    - Add aracı yönü yalnız çizili bağlardan hesaplıyordu; hücre köşesindeki atomda yeni atom sınırın öbür yanındaki bir komşunun görüntüsünün üstüne düşüyordu (0,38 Å). Artık atomun bütün bağları (görüntüleriyle) sayılıyor; her yanı dolu atomda yön ekranın yukarısı.
    - Bilgi kartı, Output, Atoms tablosu ve Structure Data `-0.00000` gösteriyordu: sıfıra yuvarlanan değerler işaretsiz yazılıyor.
  - **Bilinen sınırlar:**
    - Sürüklerken hücre sınırını geçen atom (yeniden kurulan önizlemede) öbür yüzdeki görüntüsüyle görünüyor; gizmo ise sürüklenen yerde kalıyor.
    - Büyük yapılarda sürüklerken yalnız küreler kaydığı için seçili atomların bağları uzayarak çiziliyor; bırakınca düzeliyor.
    - Bir süperhücre düzenlenince simetri bütün hücre için bulunuyor; Objects tablosunda site sütunu atom sayısını Wyckoff harfiyle yazıyor (`27a`) — süperhücre dosyası açıldığında da böyle (Faz 3'ten beri). *(5b'de düzeldi.)*
    - Hücre parametreleri kristal sistemine zorlanmıyor, yalnız uyarılıyor.
    - P1'e inişte etiketler korunuyor; anizotropik U'lu siteler kopya başına `etiket_k` olarak bölünüyor.
    - Serbest biçimde (P1 değil, site listesi olmayan yapı) element değiştirmek U_iso'yu düşürüyor.
    - Büyük bir P1 yapıda uzay grubu atamak O(n²) (yörüngeler birleştirilirken).
    - Büyük yapılarda sürükleme sırasında sabitleme işaretleri atomları izlemiyor, bırakınca yerine geliyor.
    - Bir metin alanı odaktayken Tab egui'de odağı taşıyor, düzenleme modunu değiştirmiyor.
- **Onay (2026-12-07):** Faz 5a onaylandı. Yerelde commit edildi ve 4a–4c commit'leriyle birlikte GitHub'a gönderildi (CI'da `actions/checkout` v5'e geçti, CI yeşil); etiket ve sürüm yok (v0.2.0 kullanıcı isteyince yayımlanacak).
- **Faz 5b kararları (2026-12-07, 5a onayından sonra):**
  - *Kullanıcının kararları:*
    - Arayüz: tek pencere, *Edit › Transform…*, üç sekme: **Cell**, **Strain**, **Doping**; Enstrüman görünümünde. Her işlem geri alınabiliyor; düzenleme modu gerekmiyor.
    - Simetri: süperhücre, dönüşüm matrisi ve Niggli sonucu P1; site etiketleri atom grubu olarak kalıyor (Ti1 → 8 atom). Standartlaştırmada (konvansiyonel ya da primitif hücre) moyo'nun bulduğu uzay grubu, siteleriyle birlikte atanıyor.
    - Katkılama ve boşluk: **rastgele** (tohumlu; aynı tohum aynı sonucu veriyor) ve **en uzak yayılım** (katkılar periyodik mesafeyle birbirinden en uzak; farthest-point). Kısmi doluluk ve farklı konfigürasyonların sayımı 5b'de yok.
    - Gerinim: eksen başına yüzde ve istenirse tam tensör (Voigt, 6 bileşen); atomlar kesirli koordinatlarını koruyor; tek yapı üretiyor (seri yok).
  - *Benim kararlarım (5b):*
    - **Cell sekmesi:**
      - Süperhücre: a, b, c sayıları ve "a = b = c" bağı (demo panelindeki gibi).
      - Dönüşüm matrisi P: satırlar yeni a′, b′, c′'nü eski a, b, c cinsinden veriyor (pymatgen/ASE düzeni; satırlar a′ = … etiketli), kesir yazılabiliyor (`1/2`); ayrıca kesirli köken kayması. det P ≤ 0 reddediliyor. Yeni hücrenin atomları eski atomların öteleme kopyalarından toplanıyor; 0,01 Å içindeki kopyalar birleşiyor. Kesirli P'de yapıda o ötelemeler yoksa atom sayısı beklenenle tutmuyor ve uyarılıyor.
      - Reduce: **Niggli** (moyo'nun public `Lattice::niggli_reduce`'u; yeni crate yok), **Primitive** ve **Conventional** (moyo'nun standart hücreleri, simetri aramasındaki toleransla).
      - Önizleme: yeni hücre 3D'de kesik çizgili kutu; pencerede yeni hücre parametreleri ve atom sayısı. *Apply* uyguluyor.
    - **Strain sekmesi:** eksen başına kipte a, b, c uzunlukları ayrı ayrı yüzde kadar değişiyor (açılar kalıyor); tensör kipinde Kartezyen ε (εxx εyy εzz εyz εxz εxy, tensör bileşenleri; kayma γ/2) ile hücre vektörleri (I + ε) ile çarpılıyor. Hacim değişimi gösteriliyor.
    - **Doping sekmesi:**
      - Hedef: seçili atomlar; seçim yoksa bir element ya da site (açılır liste).
      - Miktar: sayı ya da yüzde (yuvarlanan sayı yazılıyor).
      - İşlem: başka bir elemente değiştir (periyodik tablo) ya da boşluk (sil).
      - Yöntem: *Random* (tohum alanı, yeni tohum düğmesi) ya da *Spread* (ilk atom tohumdan, sonrakiler seçilenlere periyodik mesafesi en büyük olan; eşitlikte küçük numara).
      - Önizleme: değişecek atomlar sahnede seçiliyor; *Apply* uyguluyor. Simetrili yapı önce P1'e iniyor; değişen atomlar yeni etiketli bir site grubu oluyor (Nb1).
      - Rastgele sayılar çekirdekte kısa bir SplitMix64 ile (yeni crate yok); aynı yapı ve tohum her makinede aynı atomları seçiyor.
    - Sonuç aynı sekmede ve geri alınabilir (`ReplaceContents`); pencerede *New tab* seçeneği sonucu yeni sekmede açıyor.
    - Atom numaraları değişince (süperhücre, dönüşüm, boşluk) seçim, gizlemeler ve ölçümler temizleniyor; sübstitüsyon numaraları koruyor.
    - Hacimsel verili sekmede gerinim ızgarayı hücreyle birlikte götürüyor (5a'daki gibi); süperhücre, dönüşüm ve indirgemede ızgara eski kutusunda kalıyor ve Log'a not düşülüyor.
    - Objects tablosundaki `27a` düzeltiliyor: Wyckoff katlılığı standart hücreye göre (1a), atom sayısı ayrı sütunda.
    - Komut satırı: `--supercell` açılan dosyaya da uygulanıyor (dosya yoksa eskisi gibi demo); `--transform 1,-1,0/1,1,0/0,0,1` ve `--origin x,y,z`; `--reduce niggli|primitive|conventional`; `--strain 1,1,-0.5` (yüzde, a b c) ve `--strain-tensor xx,yy,zz,yz,xz,xy`; `--substitute Ti:Nb:10%`, `--vacancy O:2`, `--spread`, `--seed N`; `--show transform`.
    - Hedef: 1M atomluk süperhücre (SrTiO₃ 59³) üretimi 0,3 s'nin altında (gösterim hariç); *Spread* 1M aday arasında 1000 katkıyı 1 s'nin altında seçiyor.
- **Faz 5b sonuçları (2026-12-07):**
  - **Çekirdek** (`mergen3d-core`):
    - `cell` (yeni): `CellChange` (satır düzeninde matris + kesirli köken; `supercell`, `integral`, `determinant`, `lattice`, `expected_atoms`), `changed` ve `change_cell`. Yeni hücrenin atomları köşe kutusundaki ötelemelerden toplanıyor; kesirli matriste aynı türden ve 0,01 Å içindeki kopyalar periyodik hash ızgarasıyla birleşiyor; atom sayısı n·|det| ile tutmazsa reddediliyor (`BuildError::Mismatch`). Sınır 10 milyon atom (`MAX_ATOMS`). Gerinim: `strained_axes`, `strained_tensor`, `strain`; uzay grubu bütün işlemler metriği koruyorsa (WᵀGW = G) kalıyor, yoksa P1.
    - `doping` (yeni): `SplitMix64`, `choose` (Random: kısmi Fisher–Yates; Spread: hücre ızgarasıyla en uzak nokta, her adımda yalnız son seçilenin menzilindeki hücreler güncelleniyor; eşitlikte küçük numara), `substitute`, `vacancies`, `sort_by_element`. Değişen atomlar `next_label` ile yeni bir site grubu.
    - `build`: `set_space_group`'un çekirdeği `with_space_group` olarak ayrıldı (standart hücreler için); `BuildError`'a `Singular`, `TooMany`, `Mismatch`, `NoCandidates`.
  - **Simetri** (`mergen3d-symmetry`):
    - `standard` (yeni): `niggli_change` (moyo `Lattice::niggli_reduce`, P = Tᵀ) ve `standardized` (moyo'nun `std_cell` / `prim_std_cell`'i; yeniden analiz edilip `with_space_group` ile siteleriyle; merkezli grubun primitif hücresinde H-M sembolü yazılmıyor).
    - `Analysis::cells_per_standard` ve `multiplicity`: Wyckoff katlılığı yörünge boyu ÷ hücredeki standart hücre sayısı.
    - `translations` (yeni, elle denemede bulunan yavaşlık için): moyo süperhücrede her aday ötelemeyi bütün atomlarla eşleyip permütasyonları saklıyor, maliyet atom sayısının karesi (6.144 atom 0,48 s, 18.432 atom 4,6 s). Artık 64 konumdan büyük hücrede saf ötelemeler önce bulunuyor: aday yalnız bulunanların ürettiği gruba girmiyorsa (karışık sırada, erken çıkışla) doğrulanıyor, grup kapanışla büyüyor, ilkel taban tam sayılı Hermite biçimiyle (mod n) çıkıyor; moyo'ya ilkel hücre veriliyor, işlemler (giriş hücresinde tam sayılı olmayanlar moyo'daki gibi atlanarak), yörüngeler, Wyckoff harfleri ve site simetrileri geri taşınıyor. İki yol testlerde birebir aynı sonucu veriyor. Tolerans moyo'nunkinin yarısı: burada alınan her öteleme moyo'nun da alacağı bir öteleme.
    - Neredeyse tekrarlanan hücre (birkaç kusurlu süperhücre) moyo'yu saniyelerce tutuyor (6.144 atomda tek boşluk 2,9 s). moyo'nun eşleme sayısı tahmin ediliyor (nadir türün atom sayısı × ilk başarısız eşlemeye kadar beklenen atom); 10⁶'yı (≈0,4 s) aşarsa arama yapılmıyor (`SymmetryError::TooSlow`), Symmetry panelinde ve Log'da yazıyor.
  - **Uygulama:**
    - `ui::transform` (yeni): Cell (Supercell / Matrix / Reduce), Strain (eksenler ya da tensör), Doping sekmeleri; özet (parametreler, hacim, atom sayısı; det ≤ 0, sınırı aşan ve kesirli matris uyarıları); 3D'de halkalı kesik çizgili kutu ve a′ b′ c′ etiketleri; dopant elementi periyodik tablodan (`TableFor::Dope`).
    - `app::transform` (yeni): `change_cell`, `reduce_cell`, `strain_cell`, `preview_doping`, `apply_doping` (önizlenen seçimi aynen uyguluyor), `sort_atoms`; sonuç geçmişe ya da "başlık — açıklama" adlı yeni sekmeye.
    - Objects tablosundaki `27a` düzeldi: rutil süperhücresinde 2a ve 4f, atom sayısı ayrı sütunda. Izgara kuralı: atomlar kesirli koordinatlarını koruduysa (gerinim) ızgara hücreyle gidiyor; süperhücre ve yeni tabanda kutusunda kalıyor, Log'a not.
  - **Komut satırı:** `--supercell` açık dosyada ya da yeni yapıda düzenleme; `--transform`, `--origin`, `--reduce niggli|primitive|conventional`, `--strain`, `--strain-tensor`, `--substitute FROM:TO:N|N%` (FROM element, site ya da `selection`), `--vacancy FROM:N`, `--spread`, `--seed`, `--sort-atoms`; `--show transform`. Örnek: NaCl → `--reduce primitive --supercell 2x2x2 --substitute Na:K:25% --spread --vacancy Cl:1 --sort-atoms` → POSCAR `Na Cl K / 6 7 2`.
  - **Ölçümler** (referans makine):

    | İş | Atom | Süre |
    |---|---|---|
    | 59³ SrTiO₃ süperhücresi üretimi (çekirdek) | 1.026.895 | 35 ms (hedef 0,3 s ✔); arayüzde gösterim 0,43 s |
    | 1M aday arasında 1000 katkı, Spread | 1.000.000 | 223 ms (hedef 1 s ✔; ızgarasız ilk sürüm 2,37 s) |
    | Arayüzde 205.379 Ti arasında 1000 Nb, Spread | 205.379 | ≈110 ms |
    | 32×32×3 rutil süperhücresinin simetrisi | 18.432 | 10 ms (önce 4,6 s) |
    | Aynı süperhücreyi düzenlemeden sonra gösterme | 18.432 | 222 ms |
    | 6.144 atomda tek boşluk: simetri | 6.143 | 1,5 ms'de "aranmadı" (önce 2,9 s) |
    | Tek boşluklu 18.432 atomu gösterme | 18.431 | 22 ms |

  - **Testler:** toplam 381 test geçiyor (5a'da 354), 7 test `--ignored` ile (zamanlamalar). Yenileri: süperhücre kopyaları ve etiketler, geri almanın bit bit aynılığı, kesirli F→P, uyumsuz/tekil/fazla büyük matrisin reddi, eğik matris + köken, ortohegzagonal hücre, gerinimde simetri; SplitMix64 referans değerleri, tohumla tekrar, Spread'in ızgara ile kaba kuvvete eşitliği (eğik hücre, slab, molekül), sübstitüsyon, boşluk, sıralama; Niggli, standart hücreler ve geri dönüş, `cells_per_standard`; doğrudan ve ilkel hücre yoluyla analizin eşitliği (rutil, NaCl, eğik hücre, 2×1×1 perovskit, vürtzit ortohegzagonal ve 2×2×1, karışık site, katkılı hücreler), Hermite tabanı, tek boşluklu büyük hücrenin atlanması; süperhücrede Wyckoff katlılığı; ızgaranın gerinimle gidip süperhücrede kalması; komut satırı. clippy ve rustfmt temiz.
  - **Elle deneme (2026-12-07):** rutil üzerinde: 2×2×1 önizleme kutusu ve Apply; 32×32×3 süperhücre (sınırı aşacak bir sonraki adımda Apply kapalı ve uyarı); Summary/Symmetry'de P4₂/mnm ve 49.152 işlem; Doping'de All O, Vacancy, Preview ("1 of 12,288 atoms would change"), Apply; Ctrl+Z; Reduce › Primitive (6 atom, P4₂/mnm, 16 işlem; Keep symmetry geri geliyor); Strain a +%2 → Pnnm (58); 4×4×4 süperhücrede All Ti, 8 atom, periyodik tablodan Nb, Spread, New tab ("untitled — Substitute 8 Ti with Nb"); Matrix hazır ayarları. Bulunan ve düzeltilenler:
    - Büyük süperhücrede her Apply arayüzü donduruyordu (simetri araması): `translations` ile düzeldi (yukarıda).
    - Tek boşluklu büyük hücre saniyelerce aranıyordu: maliyet tahmini ve `TooSlow` (yukarıda).
    - "F → P" ve "I → P" düğmelerinde ok, küçük düğme yazı tipinde yoktu (kutu görünüyordu): hazır ayar adları eş aralıklı yazı tipinde.
  - **Karar değişiklikleri:**
    - Kesirli matriste atom sayısı tutmazsa uyarı yerine ret (yapı o ötelemelerle tekrarlanmıyor).
    - POSCAR yazıcısı atom sırasını koruyor (5a'daki test); katkıdan sonra blokların bölünmemesi için *Sort atoms by element* (ve `--sort-atoms`) eklendi.
    - Izgara kuralı "hücre ölçeği" yerine "atomlar kesirli koordinatlarını korudu mu": gerinim götürüyor, süperhücre ve taban değişimi götürmüyor (geri alma ve yinelemede de).
    - Simetri araması için ön adım ve maliyet sınırı (planda yoktu; elle denemede bulunan donmalar yüzünden).
  - **Bilinen sınırlar:**
    - Spread çok sayıda katkıda O(k · hücre) (her adımda en uzak hücre taranıyor): 205.379 Ti arasında 6.161 O boşluğu ≈0,9 s.
    - Çok eğik hücrelerde Spread'in sarılmış kesirli farkla bulduğu en yakın görüntü yaklaşık.
    - Standart hücreler atom başına sütunları (sabitleme, kuvvetler…) ve U_aniso'yu düşürüyor; etiketler yeniden veriliyor.
    - Reduce › Primitive/Conventional uygulanmadan önce yeni hücreyi göstermiyor (yalnız açıklama); Niggli gösteriyor.
    - Gerinim ve süperhücre alanları Apply'dan sonra değerlerini koruyor; yeniden Apply etkiyi katlıyor.
    - Neredeyse tekrarlanan büyük hücrelerde (birkaç kusurlu süperhücre; tek boşluklu rutilde ≈2.500 atomdan itibaren) simetri aranmıyor; ANALYSIS_LIMIT (20.000 atom) aynı kaldı, çünkü süperhücrenin işlem listesi öteleme sayısıyla büyüyor.
    - Büyük bir P1 yapıda uzay grubu atamak O(n²) (5a'dan).
- **Onay (2026-12-07):** Faz 5b onaylandı. Yerelde commit edildi; kullanıcının isteğiyle o gün GitHub'a gönderilmedi. 2026-12-08'de 5c ile birlikte gönderildi ve v0.2.0'da yayımlandı.
- **Faz 5c kararları (2026-12-07, 5b onayından sonra):**
  - *Kullanıcının kararları:*
    - Yerleşim karma: Transform penceresine iki yeni sekme, **Slab** ve **Interface** (önizleme kutusu, Apply / New tab). Adsorpsiyon düzenleme modunda yeni bir **Adsorb** aracı: siteler 3D'de işaretleniyor, tıklanan siteye molekül konuyor, gizmoyla ince ayar yapılıyor.
    - Slab: kalınlık katman sayısı ya da en az Å olarak; bütün farklı sonlanmalar bileşimleriyle listeleniyor ve önizlemeyle seçiliyor; istenirse simetrik slab (iki yüzde aynı düzlem); polar yüzeyde dipol uyarısı; (hkl), hegzagonalde dört indeksli yazım da; vakum Å.
    - Heteroyapı: sonuç tek yapı; ZSL aday listesi (atom sayısı, alan, gerinim %, açı) sıralı. Varsayılan: alttaş sabit, film geriliyor; istenirse alttaş geriliyor ya da ikisi paylaşıyor. Ara mesafe ve vakum Å.
    - Adsorbatlar: yaklaşık 25 türlük bir kataliz listesi ve açık sekmelerdeki ya da dosyadaki moleküller.
    - 5b'den üç küçük iş 5c'de: Reduce › Primitive/Conventional için önizleme kutusu; gerinim ve süperhücre alanları Apply'dan sonra sıfırlanıyor; standart hücreler (ve slab) atom başına sütunları ve U_aniso'yu taşıyor, etiketleri mümkünse koruyor.
    - Sabitleme: Slab sekmesinde "alttaki N katmanı sabitle"; ayrıca *Edit › Select*'te "z = … Å'un altındaki atomlar", ardından 5a'daki Fix.
    - Kapsam: 5c tek parça (5d yok); Faz 5 TiO₂(110) iş akışı demosuyla bitiyor.
  - *Benim kararlarım (5c):*
    - **Slab** (çekirdekte yeni `surface` modülü):
      - Miller indisleri yapının şu anki hücresine göre. Dört indeksli yazımda i = −(h + k) denetleniyor ve atılıyor; indisler en küçük tam sayılara indiriliyor.
      - Yönelimli birim hücre: düzlem içi iki örgü vektörü tam sayılı (Bezout katsayılarıyla), üçüncüsü determinant 1 olacak biçimde. Düzlem içi taban Lagrange ile indirgeniyor (γ ≥ 90°); üçüncü vektörden düzlem içi tam sayı katları çıkarılarak normale olabildiğince yaklaştırılıyor; taban sağ elli. Hücre 5b'deki `cell::changed` ile kuruluyor, böylece sütunlar taşınıyor.
      - Düzlemler: atomlar normal boyunca yüksekliklerine göre 0,1 Å toleransla (periyodik) kümeleniyor. Sonlanmalar: düzlemler arasındaki her boşluğun ortasından bir kesim; düzlem dizisi (bileşim ve aralık) aynı olan kesimler tekleniyor. Adı üst ve alt düzlemin bileşiminden; stokiyometrik olanlar işaretli.
      - Slab n katman (n · d_hkl) üst üste. Yeni örgü standart yönde: a′ x ekseninde, yüzey normali z'de; c = (n · d + vakum) · n̂. Slab varsayılan olarak kutunun ortasında, istenirse altta. Sekmede düzlem içi süperhücre (a × b) de var.
      - Simetrik slab: üst yüzdeki düzlem alt yüzdekiyle aynı bileşime gelene kadar üstten düzlem kırpılıyor (en çok bir katman); stokiyometri bozulursa pencerede yazıyor.
      - Dipol: bütün atomların yükseltgenme basamağı biliniyorsa slabın normal yönündeki dipolü e·Å olarak yazılıyor; bilinmiyorsa iki yüz farklı bileşimdeyse "polar olabilir" uyarısı.
      - Sonuç P1; site etiketleri atom grubu olarak kalıyor (5b süperhücresindeki gibi). Symmetry paneli 3D uzay grubunu kendiliğinden buluyor (katman grubu yok).
      - Alttaki N katmanı sabitle: katman, kalınlıktaki birimle aynı (bir d_hkl tekrarı); `selective_dynamics` sütunuyla.
      - Önizleme: slabın kutusu 3D'de, yapının kendi çerçevesinde kesik çizgili (5b'deki gibi); pencerede atom sayısı, kalınlık, alan, sonlanmalar.
    - **Heteroyapı** (ZSL; Zur ve McGill):
      - Alttaş etkin sekme, film başka bir açık sekme; ikisinin de a–b düzlemi kullanılıyor (önce slab yapılıyor).
      - Arama: alan katları en büyük alana kadar (varsayılan 400 Å²), alan oranı ön elemesiyle. Her alan katı için 2D Hermite biçimli süperörgüler, Lagrange ile indirgenmiş; eşleme uzunlukta %3, açıda 1° toleransla, indirgenmiş tabanın eşdeğerleri de denenerek. Sıralama önce alana, sonra gerinime göre.
      - Kurulum: iki süperhücre `cell::changed` ile (3×3 tam sayılı matris, c değişmiyor). Hedef düzlem içi örgü alttaşınki, filminki ya da ortalamaları; atomlar düzlem içi kesirlerini ve yüksekliklerini koruyor. Yığın: alttaş, ara mesafe (en üst alttaş atomundan en alt film atomuna), film, vakum. Çakışan film etiketleri `next_label` ile yeniden adlanıyor; sütunlar birleşiyor.
    - **Adsorpsiyon siteleri:**
      - Üst yüzey: normal boyunca en büyük boşluğun (vakum) altındaki en üst atomlar; yüzey atomları en üstten belli bir derinlik içinde (varsayılan 1 Å, panelden değişiyor).
      - Top siteler atomların üstünde. Bridge siteler periyodik Delaunay üçgenlemesinin kenar ortalarında, hollow siteler üçgenlerin ağırlık merkezlerinde (3 × 3 kopya üzerinde Bowyer–Watson, ana hücredekiler alınıyor). Hollow'un altında bir alt yüzey atomu varsa hcp, yoksa fcc.
      - Eşdeğer siteler yerel çevre imzasıyla tekleniyor (tür, komşu elementler, 0,1 Å'a yuvarlanmış uzaklıklar).
      - Yükseklik kovalent yarıçaplardan: top'ta z_atom + d; bridge ve hollow'da √(d² − r²) (r yatay uzaklık). Panelden değişiyor.
      - Sınır: yaklaşık 1000 yüzey atomu (daha büyük yüzeyde site araması yapılmıyor, yazıyor).
    - **Adsorbatlar:**
      - Çekirdekte şablonlar: bağlanan atom kökende, molekül +z yönünde. Liste: H, O, N, C, OH, H₂O, O₂, H₂, N₂, CO (C altta), CO₂ (O altta, uçtan), NO, NH₃, NH₂, NH, CH₄ (H altta), CH₃, CH₂, CH, CH₃OH (O altta), OCH₃, OOH, COOH (C), CHO (C), HCOO (O, iki dişli), C₂H₄ (yatay).
      - Açık sekmeden ya da dosyadan molekül: bağlanan atom seçiliyor; "yukarı" bağlanan atomdan kütle merkezine doğru. Normal etrafında dönüş derece olarak.
      - Ekleme uzay grubu olan yapıyı önce P1'e indiriyor; eklenen atomlar seçili kalıyor (Move ve Turn ile ince ayar); geri alınabilir.
    - **Standart hücrelerde sütunlar:**
      - moyo'nun `std_linear` ve `std_origin_shift`'iyle (x_std = P⁻¹ (x − p)) her yeni atom girdideki bir atoma eşleniyor; sütunlar ve etiket oradan geliyor. Ön adımda ilkel hücre kullanıldıysa (5b'deki `translations`) dönüşüm onunla birleştiriliyor.
      - U_aniso Kartezyene çevriliyor (U_cart = A N U Nᵀ Aᵀ), moyo'nun `std_rotation_matrix`'iyle döndürülüyor ve yeni hücreye geri çevriliyor.
      - Etiketler: bir yörüngenin atomları girdide tek bir siteden geliyorsa o etiket, yoksa `next_label`.
    - **Transform penceresi:** Apply'dan sonra süperhücre 1 × 1 × 1'e, gerinim sıfıra, matris birim matrise dönüyor. Reduce › Primitive/Conventional seçilince yeni hücre girdinin çerçevesinde kutu olarak çiziliyor (A · P, köken p).
    - **Edit › Select › Below Height…:** z (Å) değerinin altındaki atomlar seçiliyor; sonra Fix.
    - **Komut satırı:** `--slab H,K,L` (ya da `H,K,I,L`), `--layers N` ya da `--thickness Å`, `--vacuum Å`, `--termination N`, `--same-faces`, `--at-bottom`, `--fix-bottom N`; `--interface FİLM`, `--interface-match N`, `--interface-gap Å`, `--interface-strain film|substrate|both`, `--max-area Å²`; `--adsorb MOL[@top|bridge|hollow|fcc|hcp[:N]]`, `--adsorb-height Å`, `--adsorb-turn derece`; `--select-below Å`. Sıra: reduce, transform, slab, süperhücre, gerinim, katkılama, heteroyapı, adsorpsiyon, sabitleme, sıralama, kayıt.
    - **Proje:** yeni bir kayıt yok; slab, heteroyapı ve adsorpsiyon düzenleme olarak 5a'daki yerel kayıtla projeye giriyor.
    - **Hedefler:** 1M atomluk slab üretimi 0,5 s'nin altında (çekirdek, gösterim hariç); ZSL araması (400 Å²) 50 ms'nin altında; 1000 yüzey atomunda site bulma 20 ms'nin altında.
- **Faz 5c sonuçları (2026-12-08):**
  - **Çekirdek** (`mergen3d-core`):
    - `surface` (yeni): `parse_miller` (üç ya da dört indis; `110`, `1,1,0`, `1-10`), yönelimli birim hücre (Bezout, Lagrange, sağ elli), düzlemler (0,1 Å), sonlanmalar (aralıklar 0,05 Å içinde aynıysa tek), `SurfaceCut::slab` ve `make_slab`. `Slab` atom, katman, düzlem, kalınlık, vakum, alan, iki yüz, kırpılan düzlem, sabitlenen atom, stokiyometri ve dipolü veriyor.
    - `interface` (yeni): `find_matches` (ZSL; her eşleşme 2×2 eşleme matrisini taşıyor, alana göre sıralanıp yuvarlanmış eşlemesi daha önce görülenler atılıyor: bunlar küçük bir eşleşmenin süperhücreleri), `build_interface`, `make_interface`; film ve alttaşın aldığı gerinim ayrı ayrı.
    - `adsorption` (yeni): yüzey çerçevesi (en geniş ≥ 3 Å boşluk vakum), yüzey derinliği, yukarıdan 0,3 Å'dan yakın atomlar tek nokta, periyodik Delaunay, 0,6 Å içinde alt katman atomu olan üçgen hcp, aynı çembere düşen üçgenler dörtlü hollow, en yakın uzaklığın 1,5 katından uzun köprüler boşluk sayılıyor; sınıflar 3,5 Å'luk kabuk imzasıyla. 26 hazır molekül (`ADSORBATES`), `Adsorbate::from_structure`, `adsorb`. Eklenen atomlar `adsorbate` sütunuyla işaretleniyor; site araması bunları her adımda (vakum, tepe, yüzey, hcp denetimi, kabuk) dışarıda bırakıyor.
    - `build`: `space_group_sites` (yeni siteler girdideki atomlara izleniyor; etiket, sütun ve yer değiştirme oradan), `u_cartesian` ve `u_in_cell`. `cell::changed` artık U_aniso'yu yeni hücreye çeviriyor (önce aynen kopyalıyordu; süperhücrede zararsızdı, eğik matriste yanlıştı).
  - **Simetri:** `standardized` her yeni atomu moyo'nun dönüşümüyle (önce ilkel hücre bulunduysa onunla birleşerek) girdideki atoma izliyor: etiketler korunuyor (bölünen siteler yeniden numaralanıyor), sütunlar geliyor, U_aniso dönüyor. `standard_outline`: Reduce önizlemesi için standart hücrenin girdinin çerçevesindeki kökeni ve kenarları (x_girdi = B (P x_std + p); B ilkel taban ya da birim matris).
  - **Uygulama:**
    - `ui::surfaces` (yeni): Slab ve Interface sekmeleri; kesim hkl'ye, önizleme SlabSpec'e (200.000 atoma kadar), eşleşmeler (film, seçenekler) ikilisine göre önbellekte. Yerinde Apply'dan sonra Miller alanı boşalıyor (slabın slabını önizlemesin diye) ve görünüm yeni yapıya oturuyor.
    - `ui::adsorb` ve `app::surfaces` (yeni): Adsorb aracı, site işaretleri (top daire, bridge çubuk, fcc ve hcp ters yönlü üçgen, dörtlü hollow kare), sınıf renkleri ve gösterge, üzerine gelince rozet (atom kartı o sırada gizli), tıklayınca ekleme ve seçim; molekül paneli (hazır ya da sekmeden, bağlanan atom, yükseklik, dönüş, derinlik).
    - *Select › Below Height*; Transform penceresinde beş sekme, Reduce önizlemesi (kutu, uzay grubu, atom sayısı), Apply'dan sonra sıfırlanan alanlar.
    - Komut satırından açılan pencere artık düzenlenmiş yapıya oturuyor ve `--zoom`, `--along`, `--normal` ona uygulanıyor (önce görünüm düzenlemeden önceki yapıya göreydi, `--zoom` animasyonla eziliyordu). `--offscreen` düzenleme verilince uyarıyor.
  - **Komut satırı:** `--slab`, `--layers`, `--thickness`, `--termination`, `--same-faces`, `--at-bottom`, `--fix-bottom`, `--vacuum`; `--interface`, `--interface-match`, `--interface-gap`, `--interface-strain`, `--max-area`, `--match-tolerance` (%); `--adsorb MOL[@SITE[:N]]`, `--adsorb-height`, `--adsorb-turn`; `--select-below`. Sonlanmalar, eşleşmeler ve site sınıfları yazdırılıyor. Örnek: `rutile.cif --slab 110 --layers 4 --fix-bottom 2 --supercell 3x2x1 --adsorb CO@top:3 --save-structure x.vasp` → 146 atom, 72 sabit, POSCAR `Ti O C O / 48 96 1 1`.
  - **Ölçümler** (referans makine, zamanlama testleri tek başına):

    | İş | Boyut | Süre |
    |---|---|---|
    | Slab üretimi (çekirdek) | 1.000.000 atom | ≈ 14 ms (hedef 0,5 s ✔) |
    | ZSL araması, 400 Å² | grafen / hBN | 1,1–2,2 ms (hedef 50 ms ✔) |
    | Site bulma ve sınıflama | 960 yüzey atomu | ≈ 15 ms (hedef 20 ms ✔; öbür zamanlama testleriyle aynı anda 21,9 ms) |
    | hBN / grafen, %0,5 tolerans | 27 : 28 hücre, 110 atom | −%0,09 gerinim |

  - **Testler:** toplam 413 test geçiyor (5b'de 381), 10 test `--ignored` ile (zamanlamalar). Yenileri: Miller yazımları, yönelimli hücrenin birim modülerliği ve bir aralık yükselmesi, hegzagonal bazal düzlem, rutil (110)'un üç düzlemi ve üç sonlanması, yön, ortalama ve stokiyometri, sıfır vakum, NaCl (111)'in polarlığı ve Same faces, fcc (111) ve Å kalınlığı, sütunlar ve sabit katmanlar, At bottom, geri alma, slabda dönen U_aniso; özdeş yüzler 1:1 (bir kez), grafen/hBN gerinimi, kare üstünde altıgen, yığın sırası, çakışan etiketler, dönme; fcc (111) ve (100) siteleri, yığın içinde yüzey yok, şablonların yönü, dosyadan molekül, Pt üstünde CO ve geri alma, eklenen moleküllerden sonra sitelerin değişmemesi, hollow yükseklikleri, rutil (110) siteleri; standart hücrelerde etiket, sütun ve U_aniso, büyük süperhücrenin ilkel hücre yoluyla izlenmesi, standart hücre çerçevesi; komut satırı. clippy ve rustfmt temiz.
  - **Elle deneme (2026-12-07/08):** rutil üzerinde Slab sekmesi ((100) ve (110) hazır ayarları, sonlanmalar, 2× kopya, 2 katman sabit → 48 atomluk önizleme, 24 sabit, Apply, görünüm oturuyor); Adsorb aracı (48 site, 11 sınıf, rozet, tıklayınca CO, C–O 1,13 Å, seçili ve gizmo); Interface sekmesi (film listesi, aday tablosu, çerçeve); komut satırında TiO₂(110) + CO iş akışı, Same faces ve At bottom, hBN/grafen. Bulunan ve düzeltilenler:
    - CO eklendikten sonra siteler molekülün üstünde aranıyordu (yalnız 2 site): `adsorbate` sütunu ve dışarıda bırakma.
    - Yerinde Apply'dan sonra Slab sekmesi slabın slabını önizliyordu: Miller alanı boşalıyor, boş alanda kısa bir not.
    - ZSL listesi 1:1'in n:n katlarıyla doluyordu: eşleme matrisiyle tekleme.
    - Slab sonrası görünüm boş kalıyordu: yerinde slab ve heteroyapıdan sonra görünüm oturuyor.
    - Site rozeti atom kartıyla üst üste biniyordu: site üzerindeyken kart gizli.
    - Galeri görüntüsü için komut satırında süperhücreden sonra görünüm kırpılıyordu: yukarıdaki çerçeveleme düzeltmesi.
  - **Karar değişiklikleri:**
    - Yüzey derinliği varsayılanı 1 Å değil 1,5 Å: rutil (110)'da köprü O sırası Ti ve düzlemdeki O'nun 1 Å'dan fazla üstünde; Ti'ler de yüzey sayılsın diye (panelden ve `--adsorb` ile değişiyor).
    - Komut satırında düzenlemeler sabit bir sırada değil, yazıldıkları sırayla uygulanıyor (5a–5b'deki gibi); örnekteki `--slab … --supercell 3x2x1` önce slabı, sonra düzlem içi kopyayı yapıyor.
    - `adsorbate` sütunu planda yoktu (elle denemede bulunan hata yüzünden); yapıyla kaydediliyor (extXYZ'de sütun, projede yerel kayıtta).
    - Dörtlü hollow ayrı bir tür oldu (kare yüzeylerde iki fcc/hcp üçgeni yerine).
    - `--match-tolerance` (yüzde) ve `--offscreen` uyarısı eklendi.
  - **Bilinen sınırlar:** §0.4'te [5c] diye işaretli (adsorpsiyon tek tek ve yalnız üst yüzde, 1.000 yüzey atomu sınırı; dipol yükseltgenme basamağı ister; heteroyapıda iki taraf da slab olmalı, yanal kayma taraması yok; düzenlemeler `--offscreen`'de uygulanmıyor).
- **Onay (2026-12-08):** Faz 5c onaylandı; Faz 5 böylece tamamlandı. Yerelde commit edildi (`1da62f7`). Kullanıcının isteğiyle aynı gün 5b ile birlikte GitHub'a gönderildi; v0.2.0 (Faz 4–5) etiketi ve GitHub sürümü yayımlandı.

### Faz 6 — Bilimsel analiz
- Simetri paneli, kırınım (XRD/nötron/SAED + deneysel bindirme), Wulff morfolojisi, geometri/koordinasyon analizleri
- Bader analizi (Faz 4c'den taşındı)
- Grafikler (`egui_plot` ya da kendi çizimimiz; yeni bağımlılık sorulacak); grafiklerin SVG/PDF dışa aktarımı
- **Bitiş kriteri:** XRD tepe konumları ve şiddetleri referans yazılımlarla (VESTA, pymatgen) eşleşiyor.
- **Faz 6 kararları (2026-12-08, sağlamlaştırma turunun onayından sonra):**
  - *Kullanıcının kararları (hepsi önerilen seçenek):*
    - Faz üç parçada, ara onaylı: **6a** kırınım ve grafik altyapısı; **6b** yapı analizi (koordinasyon, BVS ve yükseltgenme basamağı, distorsiyon, ECoN, kısmi RDF) ve Wulff; **6c** Bader, simetri paneli ve ertelenen sağlamlık işleri. Bitiş kriteri olan XRD önce.
    - Grafikler kendi çizimimiz (egui_plot eklenmiyor): 2D MAP'in eksen kodu ortak bir modüle çıkıyor, aynı model ekrana ve dosyaya çiziyor.
    - Dışa aktarma: SVG, PDF (kendi küçük vektör yazıcımız, yeni bağımlılık yok), PNG, CSV.
    - Yerleşim: alt panelde sekmeler (DIFFRACTION; 6b'de yapı analizi için bir tane daha); Analysis menüsü açıyor, ayarlar sekmenin içinde.
    - Deneysel desen: xy, xye, csv (.xrdml, Bruker .raw, GSAS şimdilik yok).
    - XRD'de temel fiziğe ek olarak dosyadaki B/U'dan termal faktör ve Kα2 ikilisi. Tercihli yönelim ve anormal saçılma şimdilik yok.
    - Doğrulama pymatgen'le: 6a testlerine gelince scratchpad'deki ayrı bir sanal ortama kuruluyor (PyPI'den ≈150 MB; izin bu kararla verildi); referans tepe listeleri küçük metin dosyaları olarak repoya giriyor. *(Kurulum 587 MB tuttu; kullanıcıya söylendi. Ortam scratchpad'de, repoya girmiyor.)*
  - *Benim kararlarım (6a, uygularken ayrıntılanacak):*
    - Hesaplar yeni `analysis` crate'inde (`core` ve `symmetry`'ye bağlı, arayüz kodu yok).
    - Yansımalar küre içindeki bütün (hkl)'ler tek tek hesaplanıp aynı d ve |F|'ye sahip olanlar birleştirilerek bulunuyor: çokluk simetriden türetilmiyor, P1 dahil her yapıda doğru. *(Uygulamada değişti: şiddet zaten her yansımanın toplamı, bu yüzden simetriden bağımsız; aileler ise uzay grubunun dönmeleri ve tersleri (Laue grubu) altındaki yörüngeler, çünkü aynı d ve |F|'ye kazara düşen ayrı aileler (kübikte {511} ve {333}) ayrı listelenmeli. Dönme yoksa eşit |F|²'ye düşülüyor.)*
    - Anot hazır ayarları Cu, Mo, Co, Fe, Cr, Ag (Kα1, Kα2); serbest λ'da ikili yok. Lorentz-polarizasyon monokromatörsüz (1 + cos²2θ) / (sin²θ cos θ); nötronda yalnız Lorentz.
    - Tepe profili pseudo-Voigt; FWHM sabit ya da Caglioti (U, V, W).
    - Form faktörü ve saçılma uzunluğu tablolarının kaynağı ve lisansı uygulamadan önce seçilip buraya yazılacak; pymatgen'le eşleşmesi için aynı kaynak tercih ediliyor. *(Seçildi: pymatgen'in veri dosyaları (MIT). X-ışını için Doyle & Turner (1968) dört Gauss'lu elektron saçılma faktörü fitleri (De Graef & McHenry'nin tablosu, Z = 1–98), nötron için Sears (1992) koherent saçılma uzunlukları (NIST). `tables.rs` bir betikle üretildi; başlığında kaynaklar ve pymatgen'in lisansı var.)*
    - SAED kinematik: sıfırıncı Laue bölgesi, elektron form faktörleri X-ışını faktörlerinden Mott–Bethe ile, hızlandırma gerilimi (varsayılan 200 kV) ve kamera uzunluğu. *(Uygulamada ters yönde: tablo zaten elektron faktörlerini veriyor; X-ışını faktörleri ondan Mott–Bethe ile, f = Z − 41,78214 s² Σ aᵢ exp(−bᵢ s²), pymatgen gibi.)*
    - Manyetik nötron saçılması (mCIF momentlerinden) Faz 6'nın dışında; istenirse sonra.
- **Faz 6a sonuçları (2026-12-08):**
  - **Analiz** (`mergen3d-analysis`, yeni; `core`, `glam`, `rayon`, `thiserror`'a bağlı):
    - `scattering` ve `tables`: Mott–Bethe sabiti 41,78214 Å⁻²; s = sinθ/λ = |g|/2; kukla atom ve Z = 0 için veri yok, desenden çıkarılıyor ve adı yazılıyor.
    - `diffraction`: yansımalar |g| ≤ 2/λ küresinde, yarım uzay ve Friedel eşleri, |h| ≤ g_max |a|; iş sınırı atom × yansıma ≤ 2·10⁹ (aşılırsa hata). F = Σ f(s) · doluluk · exp(−B s²) · exp(2πi h·r), rayon ile paralel. Tepeler 10⁻⁷ bağıl |g| içinde birleşiyor; aileler Laue yörüngeleri, temsilci en çok negatif olmayan indisli olan; en büyük tepe 100, 10⁻³'ün altı atılıyor. LP (1 + cos²2θ)/(sin²θ cosθ), nötronda yalnız Lorentz. Kα2 oranı 0,5, I₂ = I₁ · 0,5 · LP(θ₂)/LP(θ₁). Hegzagonal eksenler (γ = 120°, a = b) dört indisle.
    - `profile`: birim alanlı pseudo-Voigt, ±60 FWHM menzil, en çok 200.000 nokta, eğri en yüksek noktası 100 olacak şekilde; sabit ya da Caglioti genişlik (en az 10⁻⁴°).
    - `saed`: hu + kv + lw = 0 düzlemi, göreli λ (200 kV'ta 0,025079 Å), λL, x en yakın güçlü noktaya, y = zon × x; 10⁻⁴'ün altındaki noktalar atılıyor.
    - `measured`: yorum ve başlık satırları, boşluk/virgül/noktalı virgül, ondalık virgül, BOM, sıralama; üçüncü sütun σ.
  - **Uygulama:**
    - `plot` (yeni): `Plot`, `Layer`, `Mark` (çizgi, çubuk, disk, etiket) ve `Frame`; `Canvas` arayüzünü ekran (egui), SVG, PDF ve PNG uyguluyor. PDF: Courier ve Symbol (Yunan harfleri), WinAnsi, kendi xref tablosu. PNG: en yüksek kaplamalı çizgiler, Hack fontu `ab_glyph` ile (yeni bağımlılık yok: `ab_glyph` ve `epaint_default_fonts` çalışma alanında zaten vardı, Cargo.lock'a yeni paket girmedi), 3× ölçek, 300 dpi bilgisi. Dosyalar 640 × 400 nokta, kâğıt renkleri. `axis`: 2D MAP'le ortak tik adımı ve yazısı.
    - `diffraction` (model) ve `ui::diffraction`: girdiler (`Inputs`) ve yapı değişince tek bir arka plan işi; ayarlar sütunu (236 px) ve içerik; POWDER (eğri, çubuklar, Bragg tikleri, en güçlü 40 tepenin hkl'si, ölçülen desen, gösterge), TABLE (sanal satırlar, Copy), ELECTRON (disk alanı şiddetle, iç noktaların etiketi). Nokta boyutu ve etiketler noktalar arası piksel uzaklığına göre (kısa panelde etiket yok, noktalar küçülüyor); varsayılan genişlik uzun kenarın erişimi pek aşmayacağı kadar.
    - `Scene` uzay grubunun dönmelerini taşıyor (dosyadan, yeni ve düzenlenmiş yapıda; fazlar birleşince yok).
    - Analysis menüsü: *Powder Diffraction Pattern…* ve *Electron Diffraction…* kristalde etkin; *Crystal Shape (Wulff)…* 6b'ye, *Symmetry…* 6c'ye işaret ediyor.
  - **Komut satırı:** `--diffraction cu|mo|co|fe|cr|ag|xray:λ|neutron:λ`, `--no-alpha2`, `--two-theta LO:HI`, `--no-thermal`, `--fwhm`, `--caglioti U,V,W`, `--eta`, `--step`, `--measured`; `--peaks`, `--pattern`, `--powder-plot`; `--zone`, `--voltage`, `--camera-length`, `--g-max`; `--spots`, `--saed-plot`. Dosyalar düzenlemelerden sonraki yapıdan, pencerede ve `--offscreen`'de; pencerede seçenekler paneli de kuruyor. Süre ve tepe sayısı yazdırılıyor.
  - **Ölçümler** (referans makine, release):

    | Yapı | Hesap | Süre |
    |---|---|---|
    | Kalsit (30 atom), Cu, 5–90° | 1.230 yansıma → 33 tepe | 1 ms |
    | Faujasit (832 atom, a = 24,7 Å), Cu | 51.416 yansıma → 162 tepe | 72 ms |
    | Faujasit, Mo | 525.270 yansıma → 736 tepe | 788 ms |
    | Kalsit 4 × 4 × 2 (960 atom), Cu | 39.702 yansıma → 33 tepe (birim hücreyle aynı) | 63 ms |
    | Faujasit, SAED [001] | 548 nokta | 6 ms |

  - **pymatgen karşılaştırması:** 31 yapı (Si, NaCl, rutil, termal faktörlü Si ve NaCl, 26 COD yapısı: P1'den kübiğe, hegzagonal ve romboedral eksenler, karışık ve kısmi doluluk) için XRDCalculator ve NDCalculator (2026.10.24) ile Cu (0–90°), nötron λ = 1,54 Å (10–120°) ve beş yapıda Mo: 67 desen, 0,01'in üstündeki 11.384 tepe 10⁻⁵° ve şiddetin 10⁻⁶'sı içinde. Referanslar ve atomlar (`*.ref`, `*.cell`) `crates/analysis/tests/pymatgen`'de; `tools/diffraction_reference.py` onları yeniden üretiyor. Karşılaştırma CIF okumasından bağımsız: iki program aynı atom listesini alıyor.
  - **Testler:** toplam 447 test geçiyor (sağlamlaştırma turunda 418), 11 test `--ignored` ile. Yenileri: saçılma faktörleri (X-ışını elektron sayısından başlayıp düşüyor, negatif nötron uzunlukları), elmas yapılı Si'nin yansımaları ve Kα2, NaCl'nin güçlü/zayıf sırası, termal faktör, nötron, dönmesiz ailelerin eşit genliğe düşmesi, hegzagonal dört indis, hatalı girdiler; pseudo-Voigt alanı ve genişliği, Caglioti, eğrinin tepeleri; SAED (200 kV dalga boyu, Si [001]'in {220} ağı, sıfır zon); ölçülen desen biçimleri ve hataları; pymatgen karşılaştırması; eksen tikleri, PDF'te Symbol'den Yunan harfleri ve geçerli xref, PNG'de kırpma ve Hack genişliği; arka plan hesabının bir kez yapılması, en güçlü tepelerin etiketi; komut satırı. clippy ve rustfmt temiz.
  - **Elle deneme (2026-12-08):** pencerede kalsit üzerinde POWDER, TABLE ve ELECTRON bilgisayar kullanımıyla açıldı; komut satırı ayarlarının panele geçtiği pencere görüntüsüyle doğrulandı. Bulunan ve düzeltilenler:
    - TABLE'da dört indisli hkl, d sütununun üstüne biniyordu: hkl sütunu artık sola hizalı.
    - Kısa ve geniş panelde ELECTRON deseni küçük bir lekeydi, noktalar ve etiketler üst üste biniyordu: nokta boyutu ve etiketler piksel aralığına göre, varsayılan genişlik panelin en-boy oranına göre.
    - *Plot…* arayüzden denendi: önerilen ad `9007286_powder`, `.pdf` yazılınca PDF kaydedildi, durum satırı yolu verdi, dosya Chromium'un PDF görüntüleyicisinde doğru çizildi. *Peaks CSV…*, *Curve CSV…*, *CSV…* ve ölçülen desen için *Open…* arayüzden denenmedi; aynı okuma ve yazma kodu komut satırından denendi.

- **Faz 6b kararları (2026-12-08, 6a ve kapatma tuşlarından sonra; iki tur soru):**
  - *Kullanıcının kararları (hepsi önerilen seçenek):*
    - Wulff şekli alt paneldeki yeni yapı analizi sekmesinde (SITES · RDF · WULFF): fareyle döndürülen, yüzleri aile rengine boyalı vektör çizim, 6a'nın grafik modeliyle SVG/PDF/PNG; yanında yüz alanı oranları ve ağırlıklı γ. 3D görünümde ayrı belge yok.
    - Yükseltgenme basamakları: dosyada varsa ondan, yoksa BVS'den yük nötrlüğünü koruyarak tahmin (pymatgen'in BVAnalyzer'ı gibi); tabloda element başına elle değiştirilebilir.
    - BVS parametreleri: Brese–O'Keeffe, pymatgen'in veri dosyaları (MIT); element parametrelerinden her çift için R₀, b = 0,37 Å; tahmin ICSD istatistikleriyle; pymatgen'le karşılaştırılıyor.
    - Distorsiyon: klasik ölçüler (Baur indeksi, kuadratik uzama, bağ açısı varyansı, ECoN ve ağırlıklı ortalama bağ uzunluğu, hacim, şekil adı); CShM yok.
    - Koordinasyon bağ kurallarından (3D'deki bağlar ve çokyüzlülerle aynı); ECoN kurallardan bağımsız ölçü olarak yanında.
    - Wulff yüzey enerjileri: (hkl) ve γ tablosu, Laue simetrisiyle genişletme, J/m² ya da eV/Å², CSV okuma ve yazma; sonuçlar pymatgen'in WulffShape'iyle doğrulanıyor.
    - RDF: sayı yoğunluğuyla normalize g(r), seçilen çiftler ve toplam; Gauss yumuşatma, r_max (varsayılan 10 Å), adım; isteğe bağlı n(r); molekülde normalize edilmemiş dağılım; CSV, SVG, PDF, PNG.
  - *Benim kararlarım (uygularken ayrıntılanacak):*
    - Sekmenin adı ANALYSIS. Analysis menüsü: *Coordination & Bond Valence…* (SITES), *Radial Distribution…* (RDF), *Crystal Shape (Wulff)…* (WULFF).
    - Hesaplar `mergen3d-analysis`'te: `bond_valence` (pymatgen'in `bvparam_1991.yaml` ve `icsd_bv.yaml` dosyalarından betikle üretilen tablolar, 6a'daki `tables.rs` gibi), `rdf`, `wulff`; bağ açısı varyansı ve ECoN `geometry::Polyhedron`'a.
    - BVS, bağ kurallarından bağımsız olarak 4 Å içindeki katyon–anyon çiftlerinden (pymatgen gibi; üstel azalma yüzünden kesme önemsiz, kuralın kaçırdığı uzun bağlar da sayılıyor); işaret elektronegatiflikten. Gösterilen BVS standart b = 0,37 Å ile. Yükseltgenme tahmini pymatgen'in kendi ölçeğiyle (b = 0,31 Å; ICSD istatistikleri bu ölçekte çıkarılmış), eşdeğer siteler gruplanarak, en olası yük nötr atama aranarak.
    - Wulff: her yüz ailesi için γ uzaklığında yarım uzaylar, kesişim konveks gövdeden (dual) bulunuyor; yüzler, kenarlar ve alanlar ondan. Çizim için grafik modeline dolu çokgen (`Mark::Polygon`) ekleniyor (ekran, SVG, PDF, PNG).
    - Komut satırı: `--sites` (CSV), `--rdf` (CSV), `--rdf-plot`, `--wulff` (h k l γ listesi ya da CSV), `--wulff-plot`, `--wulff-table`; 6a'daki gibi düzenlemelerden sonraki yapıdan.

- **Faz 6b sonuçları (2026-12-09):**
  - **Analiz** (`mergen3d-analysis`; artık `geometry`'ye de bağlı, testlerde `symmetry` ve `io`):
    - `bond_valence` ve `bv_tables`: tablolar pymatgen 2026.10.24'ün `bvparam_1991.yaml` ve `icsd_bv.yaml` dosyalarından `tools/bond_valence_tables.py` ile üretildi (başlıkta kaynaklar ve MIT lisansı). R₀ her çift için Brese & O'Keeffe'in element parametrelerinden (r, c), tablolu çift değerleri kullanılmıyor (pymatgen gibi; Si–O 1,700 Å, Ti–O 1,814 Å). Çiftler 4 Å içinde ve pymatgen'in kuralıyla: iki elementten biri O'Keeffe–Brese'in elektronegatif listesinde (H, B, C, Si, N, P, As, Sb, O, S, Se, Te, F, Cl, Br, I), daha elektronegatif olan değerliği eksi alıyor; dolulukla ağırlıklı, aynı sitenin kısmi dolu alternatif konumları birbirini saymıyor. Gösterilen toplamlar b = 0,37 Å; tahmin pymatgen'in ölçeğiyle b = 0,31 Å, GGA'da uzaklıklar × 1,015. Tahmin: eşdeğer siteler gruplanıyor, her grup için ICSD istatistiklerinden olası basamaklar, yük nötr en olası atama aranıyor (BVAnalyzer gibi, kısmi dolulukta da).
    - `geometry::Polyhedron`: bağ açısı varyansı (Robinson: tetrahedronda 6 açı ve 109,47°, oktahedronda en küçük 12 açı ve 90°, m − 1'e bölünüyor; öbür şekillerde yok) ve ECoN ile ağırlıklı ortalama bağ uzunluğu (Hoppe, yinelemeli; serbest fonksiyon olarak da).
    - `rdf`: kristalde (üç yönde periyodik) g_ab = V/(N_a N_b) × sıralı çift sayısı / kabuk hacmi, toplam Σ c_a c_b g_ab; doluluk atomları ve çiftleri ağırlıklandırıyor, aynı yerdeki atomlar sayılmıyor. Molekül ve slabda Å başına çift. n(r) yumuşatılmamış sayımdan; Gauss yumuşatma (±4σ) sayımlara uygulanıyor; en çok 200.000 nokta. Elementler katyonlar önce, sonra dosyadaki sırayla. Çiftler için `core::bonds::fold_pairs` (yeni): hücre listesiyle, kesme hücreden uzun olsa da her çift bir kez, paralel.
    - `wulff`: aileler Laue işlemleriyle (dönmeler ve tersleri) düzlemlere; simetrinin önceki bir satırdan zaten ürettiği aile ilk enerjiyi tutuyor ve işaretleniyor (`duplicate_of`); paralel düzlemlerden ((100) ve (200)) düşük γ'lı olan sınırlıyor. n/γ dual noktalarının konveks gövdesi (`geometry::convex_hull`), her üçgen bir köşe; köşeler kapsamın 10⁻⁷'si içinde birleşiyor. Ölçüler pymatgen gibi: alan oranları, alan ağırlıklı γ, şekil faktörü A/V^(2/3), anizotropi, eşit hacimli kürenin yarıçapı. Kapanmayan şekil hata. Enerji dosyası: boşluk, virgül, noktalı virgül ya da sekme; `#` yorumları; başlıkta "ev" geçerse eV/Å² (1 eV/Å² = 16,02176634 J/m²).
  - **Uygulama:**
    - `plot`: `Mark::Polygon` (ekran, SVG `<polygon>`, PDF dolgu, PNG'de süper örneklemeli dolgu), `Plot.axes` (kapalıyken çerçeve ve tik yok, 12 nokta kenar), kare dosya boyutu 520 × 480 nokta (`write_sized`); göstergede çokgen katmanları dolu kare.
    - `analysis` (model): `AnalysisTab` (görünüm, `Sites`, `RdfView`, `WulffView`); yapı kimliği `Arc` adresi; siteler ve RDF 6a gibi arka plan işinde ve yalnız görünen görünüm için; Wulff eşzamanlı (Ni'de 6 aile, 50 yüz 0,3 ms). Site satırları: komşular 3D'deki bağlardan, iyonik yapıda katyonların yalnız anyonları; aynı yerdeki komşular birleşiyor; dosyadaki basamaklar yalnız her sitede varsa. Wyckoff konumu Symmetry panelinin satırlarından (standart hücre katlılığı, süperhücrede de).
    - `ui::analysis`: başlıkta segmentli SITES · RDF · WULFF, özet ve dışa aktarma düğmeleri; ayarlar sütunu; site tablosu (yatay kaydırma, tıklayınca seçim, çift tıklayınca 3D'de ortalama); RDF grafiği (okuma, tekerlekle yakınlaştırma, sürükleyerek kaydırma, çift tıklayınca sıfırlama); Wulff çizimi (sürükleyerek döndürme, çift tıklayınca ilk görünüş: c yukarı, a solda öne, b sağda, biraz yukarıdan) ve 300 px'lik sonuç paneli. Yüz etiketleri yalnız izleyiciye 75°'den az dönük ve çizimin %3'ünden büyük yüzlerde.
    - Utilities menüsü: *Coordination & Bond Valence…*, *Radial Distribution…* (atom varsa) ve artık etkin *Crystal Shape (Wulff)…* (kristalde). Menünün adı 6a'dan beri Utilities; README ve CHANGELOG'daki "Analysis →" düzeltildi (bu plandaki "Analysis menüsü" de o menüdür).
  - **Komut satırı:** `--sites`, `--gga`, `--rdf`, `--rdf-plot`, `--rdf-max`, `--rdf-step`, `--rdf-sigma`, `--rdf-pairs` (`Ti-O,O-O`), `--rdf-n`, `--wulff` (dosya ya da `h,k,l,γ/…`), `--wulff-unit j|ev`, `--wulff-plot`, `--wulff-table`; `--tab analysis`. Dosyalar düzenlemelerden sonraki yapıdan, pencerede ve `--offscreen`'de (ekran dışı yol 6a'da yalnız kırınımı yazıyordu, analiz de eklendi); süreler yazdırılıyor. Pencerede seçenekler paneli kuruyor ve onu seçeneklerin ilgili olduğu görünümde açıyor (Wulff, sonra RDF, sonra siteler).
  - **Ölçümler** (referans makine, release):

    | Yapı | Site tablosu | RDF (10 Å) |
    |---|---|---|
    | Kalsit (30 atom, 6 kısmi) | < 1 ms | < 1 ms |
    | Faujasit (832 atom, 10 kısmi) | 2 ms | 3 ms |
    | Kalsit 4 × 4 × 2 (960 atom) | 2 ms | 7 ms |
    | SrTiO₃ demo (8.640 atom) | 10 ms | 16 ms |
    | Kalsit 20 × 20 × 8 (96.000 atom) | 137 ms | 148 ms |
    | SrTiO₃ 40³ (320.000 atom) | 559 ms | 398 ms |

    Wulff: kalsit 4 aile 0,1 ms, Ni 6 aile (50 yüz) 0,3 ms.
  - **pymatgen karşılaştırması:**
    - BVS ve yükseltgenme: korpustan en küçük 60 COD yapısı (≤ 120 atom, anyonlu, pymatgen'in reddettiği aşırı dolu siteler hariç), iki programa aynı atom listesi (`*.cell`) ve pymatgen'in eşdeğer site grupları. Toplamlar (b = 0,31 Å) 10⁻⁶ içinde; 48 yapıda 1.250 atomun basamağı aynı, 12 yapıyı ikisi de reddediyor. Referanslar `crates/analysis/tests/bond_valence`'ta, `tools/bond_valence_reference.py` yeniden üretiyor.
    - Wulff: 9 kristal (Fm-3m, Im-3m, I4/mmm, P4/nmm, P6₃/mmc, P6/mmm, Pmmm, Cmcm, C2/m), 4–9 aile; hacim, alan, ağırlıklı γ, şekil faktörü, anizotropi, yarıçap ve köşe sayısı 10⁻⁸ bağıl, alan oranları 10⁻⁸ içinde. pymatgen simetriyi örgünün holoedrisiyle uyguluyor; test kristallerinde Laue grubu holoedriye eşit. `tools/wulff_reference.py`.
  - **Testler:** toplam 489 test geçiyor (kapatma tuşlarında 452), 12 test `--ignored` ile. Yenileri: düzgün şekillerde açı varyansı 0 ve ECoN 6, makaslanmış oktahedronda 400/11, uzun bağların 1'den az sayılması; R₀'ın element parametrelerinden çıkışı, SrTiO₃'te toplamlar ve basamaklar, karışık sitelerde element başına tek basamak, parametresi olmayan elementlerin adı; fcc kabukları (12, 6, 24, 12, 24) ve ilk tepe alanı, uzakta 1'e inen g(r), NaCl kısmileri ve toplamı, karışık Na/K doluluğu, su molekülü, yumuşatmanın alanı koruması, hatalı ayarlar, CSV; uzun kesmede `fold_pairs`'ın kaba kuvvetle eşleşmesi; küp, oktahedron, kesik küp, simetrisiz hegzagonal prizma, yinelenen ve paralel aileler, kapanmayan şekiller, enerji dosyası; pymatgen karşılaştırmaları; PNG çokgen dolgusu; perovskit siteleri, dosya basamaklarının önceliği, site başına satır, süperhücrede standart Wyckoff konumu; RDF grafiğinin eğrileri; lejantın verinin az olduğu köşeye geçmesi ve sığmayınca sütunlara bölünmesi, doğru parçası–dikdörtgen kesişimi; düşük indisli aileler ve Wulff çiziminin ön yüzleri; komut satırı ve görünüm seçimi. clippy (`-D warnings`) ve rustfmt temiz.
  - **Komut satırı ve pencere görüntüleriyle deneme (2026-12-09):** kalsit, spinel, faujasit, Ni ve SrTiO₃ demo üzerinde dosyalar ve görüntüler; `--window-shot` ile SITES (kalsit) ve WULFF (Ni). Bulunan ve düzeltilenler:
    - Site tablosunda Wyckoff sütunu harf yerine hücredeki atom sayısını yazıyordu (kalsit 4 × 4 × 2'de "192b"; harfsiz yapıda yalnız sayı): artık Symmetry panelindeki standart hücre konumu ("6b"), harf yoksa boş.
    - Wulff çiziminde kenardan görünen ince yüzlerin etiketleri komşu yüzlere taşıyordu: etiket yalnız yeterince büyük ve dönük yüzlerde.
    - İlk bakış +a, −b tarafındandı (açıklama "a ile b arası" diyordu): a solda öne, b sağda.
    - Sonuç panelinde (hkl) metni "(100   )" gibi içten boşluklu yazılıyordu.
    - `--offscreen` analiz dosyalarını yazmıyordu; `--tab analysis` reddediliyordu.
  - **Elle deneme (2026-12-09):** pencerede kalsit üzerinde bilgisayar kullanımıyla: Utilities menüsünün üç yeni öğesi; SITES'ta satır seçimi (ayar sütununda Ca'nın altı bağı) ve çift tıkla 3D görünümün siteye ortalanması; GGA kutusu (tasarım gereği yalnız tahmini etkiliyor, toplamları değil); Ca için elle +3 (turuncu, ΔV −0,58, GII 0,272 → 0,325); RDF'de g(r) ve n(r); WULFF'ta *Low-index* (6 aile, 30 yüz), fareyle döndürme, (001) enerjisini 0,8'e indirince alan oranının %25,7 → %32,2 olması; alt paneli sürükleyerek büyütme. Bulunan ve düzeltilen:
    - Grafik lejantının zemini yoktu ve hep sağ üstteydi: n(r) eğrileri sağ üste yükseldiği için lejantla üst üste biniyordu; kısa panelde 9 satırlık lejant çizim alanından taşıp eksen etiketlerinin üstüne çıkıyordu. Lejant artık zeminli ve çerçeveli bir kutuda, veri parçalarının (çizgi parçaları, çubuklar, noktalar, etiketler, çokgen kenarları) daha az geçtiği üst köşede (eşitlikte sağda); sığmayınca sütunlara bölünüyor. Ekranda ve dosyalarda aynı; `analysis-rdf.png` ve `analysis-wulff.png` yeniden üretildi (toz deseninde lejant yok, değişmedi).
    - *Plot…*, *CSV…*, *Energies CSV…*, *Open…* dosya pencereleri arayüzden denenmedi (6a'da aynı pencere kodu denendi); aynı yazma kodu komut satırından denendi.
  - **Notlar:**
    - COD 1540775 (MgAl₂O₄, origin 1) dosyasında O konumu u = 0,361; Mg–O 1,55 Å ve Mg'nin BVS'si 6,9 çıkıyor. Okuyucunun değil dosyanın değeri (gerçek spinelde u ≈ 0,387, Mg–O 1,91 Å); pymatgen aynı sonucu veriyor.
    - pymatgen'in çift kuralı yüzünden alüminosilikatlarda Si komşu Al ve Na'ya da değerlik veriyor: faujasitte Si 4,29, Al 4,16 (yalnız Si–O ve Al–O ile 4,97 ve 3,81). Faujasit-Na'da Na dolulukları (0,97, 0,93, 0,16, 0,18) yük nötr bir tamsayı atamaya izin vermediğinden basamaklar tahmin edilmiyor; elle verilebilir.
    - 2026-12-09'da `cargo fmt` yazarken oturum kesildi; `analysis/rdf.rs`, `analysis/wulff.rs` ve `bench.rs` NUL baytlarla dolu kaldı. `bench.rs` git'ten geri alındı, öbür ikisi yeniden yazıldı.

### Faz 7 — DFT çıktıları ve kuantum kimya
- vasprun.xml, OUTCAR (son yapı, kuvvetler, manyetik momentler), QE, CASTEP, FHI-aims
- Gaussian, ORCA, Molden; GPU'da MO hesabı; IR/Raman spektrumları
- mmCIF, SHELX, VESTA `.vesta` içe aktarma
- **Bitiş kriteri:** Her format için örnek korpus ve testler hazır; MO ızgaraları referans cube dosyalarıyla sayısal olarak eşleşiyor.

### Faz 8 — Animasyon ve zaman serileri
- Yörünge modeli (kare indeksi + bellek eşleme ile diskten akış); XDATCAR, LAMMPS, çok kareli extXYZ
- Zaman çizelgesi, oynatma, enterpolasyon, NEB; fonon/titreşim modları (phonopy, OUTCAR, Gaussian/ORCA)
- Kamera anahtar kareleri; video dışa aktarma
- **Bitiş kriteri:** 1M atomlu, binlerce karelik bir yörünge akıcı oynatılıyor ve videoya aktarılıyor.

### Faz 9 — Path tracer ve ileri stilize render
- BVH (SAH, paralel kurulum), compute-shader path tracer, malzeme modeli, HDRI, alan derinliği
- İlerlemeli viewport önizlemesi + karo karo nihai render, OIDN gürültü giderici
- İllüstrasyon/eskiz stilleri; 3D sahnenin SVG/PDF dışa aktarımı
- **Bitiş kriteri:** Makale/kapak kalitesinde görüntüler; render süresi hedefleri fazın başında netleşir.

### Faz 10 — Cilalama → **v1.0**
- Profil çıkarma (Tracy), bellek optimizasyonu, komut paleti, kısayol düzenleyici, tercihler
- Kullanıcı kılavuzu, örnek galeri, kurulum paketleri (Windows MSI, Linux AppImage)
- **Bitiş kriteri:** v1.0 yayını.

---

## 6. Kalite ve test stratejisi

- **Birim ve gidiş-dönüş testleri:** her format için okuma → yazma → okuma; düzenlemelerin bit bit geri alınması; proje gidiş-dönüşü ✔
- **Özellik tabanlı testler (proptest):** rastgele kristaller bütün yapı formatlarından geçiyor, konveks gövde rastgele noktalarla sınanıyor ✔; simetri işlemleri ve hücre dönüşümleri için henüz yok (5b'de elle seçilmiş örneklerle sınandı)
- **Referans karşılaştırması:** COD'dan 300 CIF, spglib sonuçlarıyla (uzay grubu, yörüngeler, Wyckoff) ✔
- **GPU testleri:** headless render (WARP / lavapipe / gerçek GPU), piksel denetimi: derinlik, picking, şeffaflık, izoyüzey, kesit, hacim render ✔. `docs/images/` görüntüleriyle otomatik karşılaştırma yok (§0.4).
- **Benchmark'lar:** criterion (`core`: bonds, demo_scene; `io`: formats), `--benchmark` ve `--offscreen` ile ölçümler, zamanlama testleri `--ignored` ile. CI yalnız kısa bir ekran dışı benchmark koşuyor; §3.3 hedeflerinde gerileme henüz otomatik yakalanmıyor (§0.4, Faz 10).
- **Test korpusu:** COD'dan CIF'ler ✔; gerçek DFT ve kuantum kimya çıktıları henüz yok (Faz 4 açık maddesi, Faz 7)
- **Elle deneme:** her fazın sonunda demo; 5a'dan beri arayüzde elle deneme listesi faz sonuçlarında

---

## 7. Kapsam dışı (şimdilik)

- Python ve CLI betik desteği (mimari hazır, sonradan eklenebilir)
- macOS ve Web sürümleri (wgpu sayesinde ileride mümkün)
- 3D model dışa aktarma (glTF/OBJ/STL), Blender aktarımı
- Biyomolekül gösterimleri (cartoon/ribbon, moleküler yüzeyler)
- Türkçe arayüz
- DFT/MD hesabı yapmak (program hesap motoru değildir; girdi hazırlar, çıktıları görselleştirir)

---

## 8. Riskler ve önlemler

| Risk | Önlem |
|---|---|
| wgpu'da donanım ışın izleme desteği deneysel | Path tracer compute shader ve kendi BVH'mizle yazılır; RT çekirdekleri ileride isteğe bağlı |
| CIF lehçelerinin çeşitliliği, bozuk dosyalar | Hoşgörülü ayrıştırıcı + kullanıcıya uyarı listesi; büyük COD korpusuyla test |
| 1M satırlık tabloların arayüzü yavaşlatması | Sanal kaydırma (yalnızca görünen satırlar çizilir) |
| Büyük hacimlerin GPU belleğini aşması (600³ f32 ≈ 864 MB) | f16 doku, alt örnekleme veya bölgesel yükleme |
| H.264 patentleri | Telifsiz AV1 + GIF yerleşik; H.264 yalnızca sistem ffmpeg'i üzerinden |
| Bağımlılık lisans uyumu | CI'da `cargo-deny` ile otomatik kontrol |

---

## 9. Açık konular (ilgili faz başlamadan konuşulacak)

1. ~~**Proje adı**~~ ✔ Çözüldü: **MERGEN3D** (Molecular & Electronic Rendering Graphics Engine); crate'ler `mergen3d-*`. Proje dosyası uzantısı: `.mergen` (2026-12-05).
2. ~~**Performans ölçüm makinesi**~~ ✔ Çözüldü: RTX 3050 + i3-12100F (bkz. §3.3)
3. ~~**Ayrıntılı arayüz yerleşimi**~~ ✔ Çözüldü: VESTA benzeri yerleşim (üç seçenekli tasarım taslağından seçildi); Faz 0'da uygulandı.
4. ~~**Varsayılan renk şeması**~~ ✔ Çözüldü: Jmol/CPK; Faz 2'de Properties › Atoms'a RasMol CPK şeması ve element başına renk/yarıçap düzenleme eklendi (2026-12-05).
5. ~~**Görsel kimlik (arayüz stili)**~~ ✔ Çözüldü: üç taslaktan (A · Gök, B · Cam, C · Enstrüman) **C · Enstrüman** seçildi ve uygulandı (`crates/app/src/ui/theme.rs`, `widgets.rs`).
   - Görünüm: grafit yüzeyler, 1 px çizgiler, 2 px köşeler, camgöbeği vurgu `#3FD0C9`; ölçümler turuncu.
   - Öğeler: büyük harf mono başlıklar, numaralı bölümler (01 STYLE…), alt çizgili sekmeler, segmentli düğmeler, kısayol harfli araç şeridi, belge şeridi.
   - 3D görünüm: Å cetvelleri, köşe göstergeleri (HUD), çerçeveli eksen pusulası.
   - Fontlar: egui'nin varsayılanları kalıyor (ek font indirilmedi).
   - Paneller: egui_dock sürükle-bırak yerleşimi korunuyor, yalnızca yeniden stillendirildi.
   - Henüz arkası olmayan özellikler (belge sekmeleri, Ctrl K komut paleti, RENDER, ölçüm göstergesi) pasif gösteriliyor; ipuçları hangi fazda geleceklerini söylüyor. (Ölçüm göstergesi 3a'da, belge sekmeleri 3b'de çalışır oldu; kalanlar §0.1'de.)
   - **Onay (2026-12-05):** Enstrüman görünümü onaylandı.
6. ~~**Faz 5c — Yüzeyler**~~ ✔ Çözüldü (2026-12-07): bütün sorular önerilen seçeneklerle yanıtlandı, 5b'deki üç küçük iş de 5c'ye alındı; bkz. §5 "Faz 5c kararları".
   - Arayüz: Transform penceresine dördüncü bir *Surface* sekmesi mi, ayrı bir pencere mi?
   - Slab: kalınlık katman sayısı mı Å mı (ikisi birden?); sonlanma seçimi (bütün farklı kesimlerin listesi); simetrik ve stokiyometrik slab seçenekleri; vakumun yeri (ortada slab ya da altta); sonucun simetrisi (P1 mi, yeniden arama mı).
   - Heteroyapı (ZSL): en büyük alan, gerinim toleransı (%) ve açı sınırları; hangi katmanın gerildiği; sonuç tek yapı mı (önerilecek), iki faz mı.
   - Adsorpsiyon: yüzey atomlarının seçimi (en üstteki X Å ya da görünürlük), site türleri (top, bridge, hollow fcc/hcp).
   - Hazır adsorbat listesi (ör. H, O, N, C, OH, H₂O, CO, CO₂, NO, NH₃, CH₄, O₂, H₂) ve açık sekmeden molekül alma; bağlanan atom, yükseklik, dönüş.
   - Alt katmanları sabitleme: z eşiği mi, katman sayısı mı.
   - 5b'den küçük işler 5c'ye mi (Reduce önizleme kutusu, Apply'dan sonra alanların sıfırlanması, standart hücrede sütunların korunması)?
7. **Yol haritası** (5c onaylanınca soruldu, 2026-12-08):
   - ~~5b'nin GitHub'a gönderilmesi ve v0.2.0'ın zamanı~~ ✔ Kullanıcı "şimdi push ve v0.2.0" dedi; 5b ve 5c gönderildi, v0.2.0 yayımlandı.
   - ~~Faz sırası: 6 mı 7 mi önce?~~ ✔ Faz 6 (2026-12-08). Kullanıcı yapılanlarla tutarlı bir öneri istedi: Faz 6 mevcut verinin üstüne kuruluyor (XRD ve yapı faktörleri yapılardan, Bader Faz 4 ızgaralarından, Wulff 5c'nin yüzey kodundan, BVS Faz 2 parametrelerinden), Analysis menüsündeki pasif öğeleri ve 5c'nin dipol açığını kapatıyor, doğrulaması yerelde yapılabiliyor; Faz 7 dış veriye bağlı ve relaksasyon adımları Faz 8'in zaman çizelgesiyle anlam kazanıyor. Kullanıcı "Evet, böyle" dedi.
   - ~~Ertelenenlerin yeri~~ ✔ Kullanıcı önce bir öncelik sırası istedi, sunulan sırayı kabul etti (2026-12-08): (1) elle denenmemiş arayüz öğeleri, (2) cargo-deny güvenlik ilanları, (3) `--offscreen` düzenlemeleri → Faz 6'dan önce kısa bir sağlamlaştırma turu; (4) seçim ve gizlemelerin korunması, (5) bellek koruması, (6) BVS ile yükseltgenme basamağı, (7) simetri işleri → Faz 6; (8) gerçek VASP dosyaları → Faz 7'nin başı; (9) ZIP64 → Faz 8; (10) 8K dışa aktarma hızı → Faz 9; (11) adsorpsiyonda kaplama ve heteroyapıda yanal kayma → istenirse, yoksa Faz 10; (12–14) performans cilası, küçük sınırlar ve altyapı → Faz 10.
8. ~~**Faz 6 — Bilimsel analiz**~~ ✔ Çözüldü (2026-12-08): iki tur soru, bütün cevaplar önerilen seçenek; bkz. §5 "Faz 6 kararları".
   - Alt fazlar ve sıra; grafikler kendi çizimimiz mi egui_plot mu; XRD doğrulaması neye karşı; sonuçların yeri (sekme mi pencere mi).
   - 6a: deneysel desen formatları; grafik dışa aktarma biçimleri; XRD'nin ek fiziği (termal faktör, Kα2, tercihli yönelim, anormal saçılma); pymatgen'in kurulma zamanı.
9. ~~**Faz 6b — Yapı analizi ve Wulff**~~ ✔ Çözüldü (2026-12-08): iki tur soru, bütün cevaplar önerilen seçenek; bkz. §5 "Faz 6b kararları".
   - Wulff şeklinin yeri (sekmede vektör çizim mi, 3D belge mi); yükseltgenme basamaklarının kaynağı; BVS parametrelerinin kaynağı (Brese–O'Keeffe mi bvparm2020 mi); CShM.
   - Koordinasyonun belirlenmesi (bağ kuralları mı, CrystalNN benzeri mi); Wulff yüzey enerjilerinin girişi; RDF'nin biçimi.
