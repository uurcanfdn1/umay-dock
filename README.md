# Umay Dock

UMAY OS R11 ile birlikte kullanılan Windows masaüstü panelinin Rust kaynakları. Proje, Kenar Alpha 0.2.40 üzerine geliştirilmiştir.

## Derleme

Windows x64 için Rust ve Microsoft C++ Build Tools ile Windows SDK kurulu bir terminalde `cargo build --locked --release` çalıştır. Cargo, `target/release` altında uygulamayı (`umay-dock.exe`) ve sistem tepsisi bileşenini (`kenar_tray_observer.dll`) oluşturur. İkisini aynı klasörde tut. GNU hedefiyle derlemek için `--target x86_64-pc-windows-gnu` ekle ve MinGW-w64 araçlarını PATH'e ekle.

Windows bildirim erişimi için `packaging` klasöründeki manifestler ve `New-KenarIdentity.ps1` ile imzalı MSIX kimliği oluşturulabilir. Bu betik uygulamanın `umay-dock.exe` adıyla bir paketleme klasöründe bulunmasını, Windows SDK araçlarını ve bir imzalama sertifikasını gerektirir.

## Hızlı Komut Paleti

Hızlı Komut Paleti artık Umay Dock uygulamasına dahildir. Umay Dock çalışırken `Alt+Space` tuşlarına basarak veya sistem tepsisi menüsündeki **Hızlı Komut Paleti** seçeneğinden açabilirsiniz. **Sistem** ayarlarında özelliği etkinleştirebilir veya kapatabilirsiniz. Paletin tema, arama sağlayıcıları ve özel kısayolları kendi arayüzündeki dişli simgesinden yönetilir. Ayarlar `%LOCALAPPDATA%\KenarAlpha\command-palette.json` içine kaydedilir; eski `config.json` tespit edilirse ilk çalıştırmada içe aktarılır.

Umay Dock, iki pencere sisteminin birbirini engellememesi için paleti aynı `umay-dock.exe` dosyasının dahili `--command-palette` modunda yalnızca açılması istendiğinde başlatır. Palet kapatıldığında süreç sona erer. Ayrı bir Hızlı Komut Paleti kurulumu veya EXE dosyası gerekmez.

## WinSS ekran görüntüsü

WinSS 0.7.4'ün alan, pencere, monitör, tüm masaüstü yakalama ve resim düzenleme araçları UmayDock'un ana `umay-dock.exe` dosyasına eklendi. **Sistem** ayarlarında **WinSS ekran görüntüsü** anahtarı bulunur. UmayDock tepsisine sağ tıklayarak **Ekran görüntüsü al · WinSS** ya da **Ekran görüntüsü ayarları** seçilebilir. Varsayılan kısayollar alan yakalamak için `PrtSc`, tüm ekranlar için `Ctrl+Shift+S` olup WinSS'nin kendi ayarlar ekranından değiştirilebilir. Komut satırından `umay-dock.exe --winss-capture area|window|monitor|desktop` veya `umay-dock.exe --winss-settings` komutları kullanılabilir.

WinSS özel olarak UmayDock'un yönettiği yardımcı süreçlerde çalışır. UmayDock kapanırken Windows iş grubu kapatılır ve yakalama alt süreçleri sonlandırılır. Ekran görüntüsü ayarları WinSS'nin önceki `%APPDATA%\win_ss_gui\config.json` dosyasında kalır; önceki kişisel kısayollar ve kayıt klasörü tercihleri korunur. WinSS için ayrıca bir otomatik başlangıç kaydı oluşturulmaz.

## v0.2.46 — sürüm bilgisi düzeltmesi

Umay Dock EXE dosyasının Windows özelliklerindeki **Dosya sürümü** ve
**Ürün sürümü** alanları da yayımlanan sürümle eşleşir. Yeni yayın iş akışı,
Inno Setup kurulumundan sonra bunu kontrol eder; kişisel ayarlar korunur.

## v0.2.44 — Başlat sağ tık menüsünde uygulama işlemleri

**Sabitlenenler** ve **Sık kullanılanlar** alanındaki uygulamaların sağ tık menüsüne
**Yönetici olarak çalıştır** ve **Dosya konumunu aç** eklendi. İlk seçenek
Windows'un normal UAC onayını kullanır; ikinci seçenek bilinen EXE veya
kısayolu Dosya Gezgini'nde seçer. Windows'un gerçek dosya/kısayol yolunu
sunmadığı sanal/Store uygulamalarında desteklenmeyen işlemler pasif gösterilir.
Mevcut sabitleme, grup ve program başlatma davranışları değişmedi.

## v0.2.43 — oyunlarda tam ekran koruması

LoL ve diğer gerçek veya kenarlıksız tam ekran uygulamalar öndeyken,
**sürekli göster** kapalı olsa bile alt Dock fare ekranın altına
geldiğinde açılmaz. Tam ekran uygulamadan çıkınca normal otomatik
gizleme/alt kenardan açılma davranışı devam eder. Sıradan büyütülmüş
pencerelerde Dock eskisi gibi çalışır.

## v0.2.42 — üst panel ekran kenarına sıfır hizalama

Üst panelin normal ve genişletilmiş çizim yolları ekranın en üstündeki ve
sol/sağ kenarındaki ilk fiziksel pikseli de kaplar. Böylece %100, %125,
%150 ve %200 DPI ölçeklerinde antialiasing yüzünden oluşan ince boşluk
ortadan kalkar. Alt Dock davranışı ve eski ayarlar korunur.

## v0.2.41 — otomatik gizlenen Dock davranışı

Alt Dock **sürekli göster** modu kapalı olduğunda fare ekranın alt kenarına gelene kadar gizli kalır. Açıldığında görev çubuğu çalışma alanından yer ayırmadan, sıradan büyütülmüş pencerelerin üzerine yüzen, köşeleri yuvarlatılmış **kompakt** Dock olarak açılır. Büyütülmüş pencerenin genişliği değiştirilmez. **v0.2.43'ten itibaren tam ekran oyunların üzerinde açılmaz.** Alt Dock **sürekli göster** modu açıkken önceki tam genişlik, konumlandırma ve pencere davranışı korunur.
