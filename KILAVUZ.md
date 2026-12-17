# DiskSpire 1.3.2

DiskSpire, dosya ve klasörlerini binalar halinde gösteren bir 3D disk analiz aracıdır. Bir dosya büyüdükçe binası yükselir. Uygulamayı kendi kullanıcı hesabınla çalıştırabilirsin.

**1.3.2 sürümünü keşfet** · [Windows’ta tarama yöntemi](#windows-tarama-yöntemleri) · [Benzer fotoğraflar](#benzer-fotoğraflar) · [Arşiv Şehri](#arşiv-şehri) · [Sistem alanı](#sistem-alanı) · [Geri alma kasası](#geri-alma-kasası) · [CSV ve PDF raporları](#csv-ve-pdf-raporları)

<!-- source-only -->
**[Sürümler ve indirmeler](https://github.com/ahmtsahin/DiskSpire/releases)** <!-- latest-release -->

## Paketler

GitHub’da projenin **Releases** sayfasını aç. 1.3.2 listeleniyorsa **Assets** bölümünden sistemine uygun arşivi indir. Windows için `DiskSpire-1.3.2-windows-x64.zip`, Linux için `DiskSpire-1.3.2-linux-x86_64.tar.gz`, Mac için `DiskSpire-1.3.2-macOS-universal.zip` paketini seç. İndirdiğin arşivi `DiskSpire-1.3.2-SHA256SUMS.txt` ile doğrulayabilirsin. İstersen [kaynak koddan da derleyebilirsin](#teknik-kapsam).
<!-- /source-only -->

[İngilizce kılavuz](GUIDE.md) · [MIT lisansı](LICENSE) · [Üçüncü taraf bildirimleri](THIRD_PARTY_NOTICES.txt)

| Sistem | Nasıl açılır? | Notlar |
|---|---|---|
| Windows x64 · DirectX 12 | Taşınabilir `DiskSpire.exe` dosyasını aç. Kurulum gerekmez. | Dosya imzalı değil. Tablonun altındaki nota bak. |
| Linux x86_64 · glibc 2.35+ · Vulkan · Wayland veya X11 | Arşivin bulunduğu dizinde aşağıdaki komutları çalıştır. | DiskSpire, WSLg’de öncelikle X11’i kullanır. |
| macOS 11 ve üzeri · Metal · Apple Silicon veya Intel | ZIP’i çıkar, `DiskSpire.app` dosyasını Uygulamalar klasörüne taşı ve aşağıdaki Mac adımlarını izle. Mac’te [kaynak koddan da derleyebilirsin](#teknik-kapsam). | Apple’ın noter onayı yok. Tablonun altındaki nota bak. |

Uygulama yeni olduğu ve ücretli bir imza sertifikası bulunmadığı için Windows bilgisayarını koruduğunu söyleyen bir uyarı gösterebilir. Önce arşivi projenin sürümler sayfasından indirdiğini ve SHA-256 değerinin yayımlanan listeyle eşleştiğini kontrol et. Ardından **Ek bilgi → Yine de çalıştır** seçeneğini kullan.

macOS, internetten inen ve Apple’ın onaylamadığı uygulamaları engeller. DiskSpire’ın hasarlı olduğunu söyleyebilir, Terminal de `operation not permitted` yanıtını verebilir. Önce arşivin SHA-256 değerini kontrol et ve `DiskSpire.app` dosyasını Uygulamalar klasörüne taşı. Sonra Terminal’de şu komutları çalıştır. İlk komut indirme işaretini yalnızca DiskSpire’dan kaldırır. Yeni bir sürüm indirdiğinde bu adımı tekrarla.

```sh
xattr -dr com.apple.quarantine /Applications/DiskSpire.app
open /Applications/DiskSpire.app
```

Linux’ta arşivin bulunduğu dizinde şu komutları çalıştır.

```sh
tar -xzf DiskSpire-1.3.2-linux-x86_64.tar.gz
./DiskSpire-1.3.2-linux-x86_64/DiskSpire
```

Linux’ta iletişim kutuları için GTK 3 veya Zenity, dosya yöneticisini açmak için `xdg-open` veya `gio open`, çöp kutusuna taşımak için `gio trash` gerekir. Klasör seçici açılmazsa başlatma komutunun sonuna `--path "$HOME/Downloads"` ekleyebilirsin. macOS erişim izni isterse taramak istediğin klasörlere izin ver. Her iki sistemde de 3D görüntü için derinlik ve HDR dokularında 4× MSAA desteği gerekir.

WSLg’de yerel X11 ekranı açıksa uygulama onu kullanır. Windows kullanıcı klasöründen başlattığında klasör seçici o konumu açar. Diğer konumlardan başlattığında Linux ev dizinin açılır. Bağlı Windows sürücülerini soldaki `c` ve `d` gibi kısayollardan seçebilirsin.

WSLg’de X11 ve ekran kartı erişimi varsa DiskSpire, etkileşimli pencere için Mesa’nın D3D12 sürücüsünü EGL üzerinden dener. Seçilen ekran kartını terminalde görebilirsin. Otomatik kalite için uygulamayı `--eco` olmadan aç. Sorun yaşarsan Linux terminalinde `WGPU_BACKEND=vulkan ./DiskSpire` komutuyla Vulkan’a dönebilirsin. Bu tercihler yalnızca uygulamanın çalıştığı süreci etkiler.

Vulkan işlemci üzerinde çalışıyorsa DiskSpire, hareket sırasında 3D çözünürlüğünü sınırlar. Kamera durunca ayrıntıyı artırır. Yazılar pencerenin kendi çözünürlüğünde kalır. Video ve ekran görüntüsü dışa aktarımında tam çizim kalitesi korunur.

## İlk kullanım

DiskSpire açıldığında kamera 5,2 saniyelik bir uçuşla örnek şehre yaklaşır, ardından yavaşça döner. **Diskini keşfet** panelini hemen kullanabilirsin. Bu aşamada klasörlerin taranmaz, disk kapasitesi ve kullanıcı klasörünün yolu gösterilmez. Yıkım kendiliğinden başlamaz.

- Kendi dosyalarını görmek için **Klasör seç** düğmesini veya **O** tuşunu kullan. Klasörü Windows’ta EXE üzerine, Linux ve macOS’ta uygulama penceresine de bırakabilirsin. Taramayı **Esc** ile durdurabilirsin.
- Bir sürücüyü taramak için **Diskler** düğmesine veya **D** tuşuna bas. Linux ve macOS’ta ev dizinini ve `/` kökünü de burada bulabilirsin.
- Tarama yapmadan gezmek için **Örnek şehri gez** düğmesine veya **Esc** tuşuna bas. Örnekteki boyutlar kurgusaldır. Örnek şehirden gerçek dosya taşınamaz.
- Binaların nasıl yükseldiğini görmek için **Canlı şehir demosu** düğmesine veya **B** tuşuna bas.

Ayrıntılar için bir binaya tıkla. Klasöre girmek için çift tıkla veya **İçine gir** düğmesini kullan. **Backspace** ile üst klasöre dön. Sol tuşla sürükleyerek şehri kaydır. Sağ tuşla yatay sürükleyerek döndür, dikey sürükleyerek eğ. Fare tekerleği şehrin üzerinde yakınlaştırır, sağ listedeyken listeyi kaydırır.

**F1** ile [şehir rehberini](#şehir-nasıl-okunur) açabilirsin. **Boşluk** veya **Yıkımı önizle**, seçili öğenin ya da temizlik listesindeki öğelerin yıkımını canlandırır. **Şehri geri kur** simülasyonu sıfırlar. Bu işlemler gerçek dosyaları değiştirmez. Günün saatini değiştirmek için **N** tuşunu ya da sağ alttaki **Akşam**, **Gece** ve **Gündüz** düğmelerini kullan.

## Windows tarama yöntemleri

**D** ile **Diskler** ekranını aç ve sürücü satırına tıkla. Varsayılan **Otomatik** yöntem, `C:\` gibi sabit ve yerel NTFS sürücülerinin kökünde dizin indeksini kullanır. Diğer konumlarda **Standart** yöntemle tarama yapar. İndeks taraması başarısız olursa DiskSpire standart taramaya geçer. İptal edersen tarama durur.

- **Varsayılan yöntemi seç.** DiskSpire, **Ayarlar → Tarama yöntemi** bölümündeki **Otomatik** veya **Standart** seçimini kaydeder. **Tarama hızı** iş parçacığı sayısını ayrı olarak belirler. [Zamanlanmış taramalar](#zamanlanmış-tarama) varsayılan olarak kapalıdır, kendi ayarlarını kullanır ve yönetici izni istemez.
- **MFT toplamını gör.** MFT, Otomatik yöntemden yavaştır. Aynı klasör taramasını yapar, ayrıca NTFS indeksinin tamamını okur. [Kayıp GB](#kayıp-gb) ekranında korumalı dosyaları da içerebilen bir toplam görmek istediğinde kullan. Temizlik listesi boşken uygun sürücünün yanındaki **MFT (yönetici)** düğmesine bas. Her MFT taramasında Windows Kullanıcı Hesabı Denetimi (UAC) penceresinde aynı hesapla onay vermen gerekir. Yalnızca indeksi bir kez sorgulayan yardımcı işlem yönetici izni alır. **Yenile** kaydettiğin yöntemi kullanır. Yeni bir MFT ölçümü için düğmeye tekrar bas.

Her yöntemde aynı şehir görünümünü ve tüm araçları kullanabilirsin. DiskSpire dosya adlarını listelerken ve araçları çalıştırırken normal izinlerini kullanır. [Geçmiş](#geçmişteki-iki-tarihi-karşılaştır), [büyüme uyarıları ve bildirimler](#büyüme-uyarıları) için aynı kurallar geçerlidir. [Kayıp GB](#kayıp-gb) ekranındaki ayrı MFT toplamı korumalı verilerin mantıksal boyutlarını da içerebilir. Bu toplam geçmişe kaydedilmez ve uyarı hesabına katılmaz.

İndeksten alınan boyutlar tahminidir. [Temizliği](#gerçek-temizlik) onaylamadan önce DiskSpire yalnızca seçtiğin dosya ve klasörleri normal izinlerinle yeniden kontrol eder. **Tarama süresi** hem tarama sırasında hem sonuç ekranında görünür. UAC onayını beklerken ve geçmişi kaydederken geçen süre sayılmaz.

## Canlı şehir demosu

Karşılama ekranında veya örnek şehirde **Canlı şehir demosu** düğmesine tıkla ya da **B** tuşuna bas. [Senaryo seçme ekranında](media/live-city-demos.jpg) bir karta tıkla, kartın numarasına bas veya ok tuşlarıyla seçip **Enter** tuşuna bas. **Esc** ile seçim ekranını kapatabilirsin.

| Tuş | Senaryo | Ne göreceksin? |
|---|---|---|
| **1** | Oyun indirme | 24 saniyelik simülasyonda kurgusal *Orbit Valley* oyunu 100 GB’a ulaşırken tek bir kule yükselir. |
| **2** | ZIP çıkarma | 24 saniyelik simülasyonda `Travel Photos.zip` arşivinden dosyalar çıktıkça bir mahalle oluşur. |
| **3** | npm install | Gerçek bir yazılım kurulumu sırasında kaydedilen [42 ölçüm](demo/README.md) oynatılır. 24,964 saniyede `node_modules` klasöründe 24.046 dosya oluşur. |

Üç demo da uygulamaya gömülü verilerle çevrimdışı çalışır. Klasörlerin taranmaz, oyun indirilmez, dosyalar arşivden çıkarılmaz ve paket kurulmaz. İstersen **S** ile MP4 kaydedebilirsin.

Kamera, binaların yükselişini takip edebilmen için yavaş ve akıcı hareket eder. Her demo **1×** hızında başlar. Hız düğmesine tıklayarak 1×, 1,5×, 2×, 4× ve 0,5× arasında geçiş yapabilirsin. **Boşluk** ile duraklat veya oynat. Zaman çizelgesini sürükleyerek istediğin ana git. Animasyonlar açıksa ve demoyu kendi akışına bırakırsan şehir tamamlandıktan **4 saniye** sonra yıkım simülasyonu başlar ve binalar parka dönüşür. Bekleme süresi oynatma hızından bağımsızdır.

Oynatma sırasında başka bir senaryo seçmek için **Demo değiştir** düğmesine veya **B** tuşuna bas. **Esc** ile demodan çıkabilirsin. [Live City](#live-city-ve-build-replay) kendi klasörünü izlerken **B** tuşu o oturumun tekrarını açar.

## Kopyaları bul, boş alanı tahmin et ve dosya ara

Bu üç aracı örnek şehirde deneyebilir veya **O** ile kendi klasörünü tarayabilirsin. Araçlar dosyalarını değiştirmez. **Esc** ile ana görünüme dön. Gerçek bir taramada arama sonuçlarından veya kopyalar arasından bir dosya seçip **Şehirde bul** düğmesine tıkla ya da **Enter** tuşuna bas. Dosyanın bulunduğu klasör açılır ve ilgili bina seçilir.

| **U · Kopyalar** | **Y · Tahmin** | **K · Ara** |
|---|---|---|
| [![Aynı dosyanın kopyalarını birleştiren çizgiler](media/duplicate-city.jpg)](media/duplicate-city.jpg) | [![Boş alanın ne kadarının kullanılabileceğini gösteren parseller](media/disk-forecast.jpg)](media/disk-forecast.jpg) | [![Arama sonuçları ve eşleşen dosyaların binaları](media/smart-search.jpg)](media/smart-search.jpg) |

**U** ile örnek şehirde temsili dosyalardan oluşan kopya gruplarını görebilirsin. Bu ekran örnek olarak işaretlidir. Kendi klasöründe **İçeriği karşılaştır** düğmesine bastığında uygulama, taradığın ana klasörün tamamında aynı boyuttaki boş olmayan dosyaları okur. SHA-256 değerleri eşleşirse dosyaları bayt bayt karşılaştırır. Değişen veya okunamayan adayları atlar, aynı dosyaya verilen sabit bağlantıları tekrar saymaz. Toplam, her grupta bir kopya hariç diğerlerinin mantıksal boyutudur. Gerçekte açılacak alan farklı olabilir. Bu ekranda dosya silinmez.

**Y** ile mevcut eğilim sürerse **7, 30 veya 90 gün** sonra ne kadar boş alan kalacağını görebilirsin. Her parsel bugünkü boş alanın 1/49’unu temsil eder. Binalar diskin tahmini tüketimini gösterir. Hangi dosyanın büyüyeceğine dair tahmin yapılmaz. Örnek şehirde bugün 20 GB boş alan var. 30 gün sonra 8 GB kalacağı öngörülüyor.

Kendi diskin için aynı klasörü en az 72 saate yayılan dört farklı günde elle veya [zamanlanmış taramayla](#zamanlanmış-tarama) tara. Tahmin, klasörün bulunduğu diskin tamamındaki boş alanı izler. UTC’ye göre günde bir ölçüm kullanır. Ölçümler arasında en az 12 saat olmalı ve önceki ölçüm son sekiz gün içinde yapılmış olmalı. Disk değişirse yeni ölçümler gerekir. Ölçümler yetersizse, boş alan çok dalgalanıyorsa, sabit kalıyorsa veya artıyorsa dolma süresi gösterilmez.

**K** veya **Ctrl+F** ile taradığın klasörün tamamında dosya ara. macOS’ta **Cmd+F** de kullanabilirsin. Liste, eşleşen en büyük 1.000 dosyayı gösterir. Hızlı yaş filtreleri başlangıçta **Son erişim** tarihini kullanır. Bu düğmeye tıklayarak **Son değişiklik** tarihine geçebilirsin.

- `>1GB unused:6m` ile 1 GB’tan büyük, kayıtlı son erişim ve değişiklik tarihleri en az 180 gün öncesine ait dosyaları bulabilirsin. İşletim sistemi erişim zamanını geç güncelleyebilir veya hiç kaydetmeyebilir. Bir dosyanın burada görünmesi kullanılmadığını kanıtlamaz.
- `ext:zip,iso age:180d` ile son erişim tarihine bakmadan en az 180 gündür değişmeyen ZIP ve ISO dosyalarını bulabilirsin.

İçeriği doğrulamak için dosya okumak bazı dosya sistemlerinde son erişim zamanını güncelleyebilir. **Kopyalar → Yeniden kontrol et** ana klasörü yeniden tarar ve güncel listedeki dosyaları karşılaştırır. Şehir güncellenir, geçmişe yeni tarama eklenmez. Değişen veya artık bulunamayan öğeler temizlik listesinden çıkarılır. Temizlikten önce kalan seçimlerini kontrol et.

### Benzer fotoğraflar

Klasörünü taradıktan sonra **U → [Benzer fotoğraflar](media/similar-photos.jpg) → Yerel görselleri karşılaştır** yolunu izle. Uygulama taradığın ana klasördeki uygun görselleri okur. Örnek şehirde bu özelliği iki temsili çizimle deneyebilirsin. Bir çift seçip önizlemelerden birine tıklayarak ilgili binaya odaklan. **Şehirde bul** ile dosyanın bulunduğu klasöre git. Bu işlem temizlik listesine dosya eklemez.

DiskSpire görsellerin kenar çizgilerini (dHash), renklerini ve en boy oranlarını karşılaştırır. Yeniden boyutlandırılmış veya farklı biçimde kaydedilmiş görseller eşleşebilir. Benzerlik puanı karar vermene yardımcı olur. Çözünürlüğü daha yüksek bir dosya da kalite kaybetmiş olabilir. İkisini de gözden geçir. Birebir kopyalar için **Kopyalar → İçeriği karşılaştır** seçeneğini kullan.

**Benzer fotoğraflar** ekranında **Yeniden kontrol et** seçeneği ana klasörü yeniden tarar. Yeni ve değişen görseller karşılaştırmaya girer. Açık şehir güncellenir, geçmişe yeni tarama eklenmez. Değişen veya artık erişilemeyen öğeler temizlik listesinden çıkarılır. Temizlikten önce kalan seçimlerini gözden geçir.

JPEG (`.jpg`, `.jpeg`, `.jpe`, `.jfif`), PNG, GIF, WebP, BMP ve TIFF desteklenir. Animasyonlarda ilk kare kullanılır. Uygulama en çok 50.000 adayı inceler ve en fazla 500 çift gösterir. Birbirine çok benzeyen büyük görsel gruplarında karşılaştırma sayısını sınırlar. 64 MiB’tan büyük dosyaları, 48 megapikseli aşan veya bir kenarı 16.384 pikselden uzun olan görselleri ve kod çözücü sınırını aşan öğeleri atlar. Önizlemeler bellekte kalır.

### Arşiv Şehri

Taranan klasörde bir arşiv seçip **I** tuşuna bas veya arşive çift tıklayarak [Arşiv Şehri](media/archive-city.jpg) görünümünü aç. Arşiv dosyasının boyutuyla içerikte kayıtlı açılmış boyutları karşılaştır. **Enter** ile klasöre gir, **Backspace** ile üst klasöre çık, **Esc** ile asıl taramaya dön. Görünüm salt okunurdur. Arşivden dosya çıkarılmaz, içindeki öğeler temizlik listesine eklenemez.

ZIP, JAR, APK, 7z, TAR, TAR.GZ, TGZ ve Joliet dahil ISO 9660 disk görüntüleri incelenebilir. Aynı yol birden fazla kez geçiyorsa açılmış boyuta ve dosya sayısına yalnızca o yoldaki son dosya dahil edilir. Önceki sürümler, güvensiz yollar ve bağlantılar atlanan öğe sayısına eklenir. Şifreli dizinler ve desteklenmeyen biçimler açılmayabilir. Listeleme sınırı 100.000 öğedir. Sıkıştırılmış TAR arşivlerini tararken en fazla 2 GiB açılmış veri küçük bir tamponla sırayla okunur. Bu yüzden büyük arşivleri açmak zaman alabilir.

## Kayıp GB

Normal görünümde **M** tuşuna bas veya [Kayıp GB](media/missing-gb.jpg) düğmesine tıkla. İşletim sisteminin diskte kullanıldığını bildirdiği alanı, taranan dosyaların kapladığı alanla karşılaştırabilirsin. Rapor tarama sırasında okunan üst verileri kullanır. Dosyaların mantıksal boyutunu ve dosya sisteminin bu dosyalara ayırdığı alanı ayrı gösterir. Ayrılan alanı ölçülemeyen dosyalar ayrıca belirtilir. Linux ve macOS’ta dosya sistemi bildiriyorsa sisteme ayrılan alanı da görebilirsin.

Sabit bağlantılar aynı dosyaya birden çok yoldan erişim sağlar. DiskSpire tanıdığı her yolu gösterir ancak dosyanın boyutunu tekil toplama yalnızca bir kez ekler. Paylaşılan dosyayı ve onu içeren klasörleri temizlemeye karşı korur.

Farkı yorumlarken neyi taradığını dikkate al. Tek klasör seçtiysen diskin geri kalanı taramanın dışındadır. Tüm diski taradığında bile sistem verileri, anlık görüntüler ve okunamayan öğeler fark yaratabilir. Paylaşılan bloklar birden fazla kez sayılırsa ölçüm disk kullanımını aşabilir. Gösterilen fark temizleyerek kazanabileceğin alanı belirtmez.

Korumalı klasörler, bağlantılar ve çevrimdışı dosyalar atlanan öğe sayılır. Diskin kendisinden gelen hatalar ayrıca **disk okuma hatası** olarak gösterilir, çünkü bir klasörün büyük bölümü toplamda eksik kalabilir. DiskSpire böyle bir klasörü açmayı bir kez daha dener. Yine olmazsa ana ekranda önemli dosyalarını yedeklemeni ve diski kontrol etmeni ister.

### Sistem alanı

**M → [Sistem alanı](media/system-space.jpg)** ile taradığın diske ait ek ölçümleri görebilirsin. Görünüm salt okunurdur. Alınamayan ölçümlerin yanında erişim reddi, veri sağlayıcısının başlatılamaması veya zaman aşımı gibi nedenler görünür. Bazı ölçümler hem taramayla hem de birbiriyle örtüşebilir. Bu yüzden ayrı gösterilir, ölçüm farkından tekrar düşülmez.

Windows’ta ilk ölçüm mevcut izinlerinle yapılır. Korumalı bir sayaç okunamazsa **Yönetici izniyle tekrar ölç** düğmesini kullanabilirsin. Windows’un izin penceresinde **Windows PowerShell** adını görebilirsin. Bu tek seferlik işlem yalnızca gölge kopyaların kapladığı alanı, anlık görüntü sayısını ve sistem diskindeki geri yükleme noktalarını sorgular. DiskSpire mevcut izinleriyle çalışmaya devam eder. İptal edersen önceki ölçümler korunur. İzin verilse de çalışmayan bir hizmet varsa ilgili satırda hata görünür. Örnek şehir, zamanlanmış taramalar ve dışa aktarma işlemleri yönetici izni istemez.

| Sistem | Erişilebildiğinde gösterilen bilgiler |
|---|---|
| Windows | Geri Dönüşüm Kutusu, disk belleği ve hazırda bekletme dosyaları, gölge kopyaların kapladığı alan ve sayısı, sistem diskindeki geri yükleme noktası sayısı, çevrimdışı dosya boyutları |
| Linux | Aynı diskteki kullanıcı çöp kutusu ve sana ait erişilebilir işlemlerin açık tuttuğu silinmiş dosyalar |
| macOS | Aynı diskteki kullanıcı çöp kutusu, aynı APFS kapsayıcısındaki diğer birimlerin kullandığı alan, anlık görüntü sayısı ve çevrimdışı dosya boyutları |

## CSV ve PDF raporları

**X** ile [Raporlar](media/reports.jpg) ekranını aç. Bir hedef klasör seçip **CSV** veya **PDF** düğmesine bas. Her iki biçimde de tüm taramanın özeti, en büyük 100 dosya, önbellek adayları, varsa geçmiş ve yeterli ölçüm olduğunda disk tahmini yer alır. PDF’de ayrıca şehir görünümü bulunur. PDF en fazla 100 önbellek adayı ve 100 kopya çifti gösterir. Uygun adayların ve doğrulanmış kopyaların tamamı için CSV kullan.

**Dosya adlarını ve yolları ekle** ile **Birebir kopyaları doğrulamak için yerel dosyaları oku** başlangıçta kapalıdır. İkinci seçeneği açarsan içerik karşılaştırması yapılır. Görsel benzerlik tek başına birebir kopya sayılmaz. Adlar gizlense de boyutlar, tarihler ve yerleşim bilgi verebilir. Paylaşmadan önce raporu incele.

Şehri açmadan rapor almak için mevcut bir hedef klasör belirt. Aşağıdaki PowerShell örneği seçilen klasörü tarar ve varsa geçmişini okur. Dosya adlarını rapora eklemez ve yeni geçmiş kaydı oluşturmaz.

```powershell
.\DiskSpire.exe --report=csv --path "$HOME\Downloads" --output "$HOME" | Out-String
```

Komut, kaydedilen dosyanın yolunu gösterir. CSV dosyaları UTF-8 olarak yazılır. Boyutlar bayt, zaman damgaları Unix başlangıcından itibaren saniye cinsindedir. `--path=DİZİN` ve `--output=DİZİN` biçimlerini de kullanabilirsin. Giriş klasörünü hiç belirtmezsen örnek rapor hazırlanır. Bir yol seçeneğini boş bırakırsan veya iki kez verirsen rapor oluşturulmadan hata döner.

## Büyüme uyarıları

Normal görünümde **J** tuşuna bas veya [Büyüme uyarıları](media/growth-alerts.jpg) düğmesine tıkla. Son 50 uyarı kullanıcı hesabına özel olarak bu bilgisayarda tutulur. **Geçmişi göster**, uyarıyı oluşturan iki tarama hâlâ 30 günlük geçmişteyse onları seçer. Uyarıları okundu olarak işaretleyebilir veya başlangıç ölçümünü kaybetmeden uyarı geçmişini temizleyebilirsin.

1. İzlemek istediğin klasörün içine gir ve **J → Bu klasörü izle** seçeneğini kullan. Taramayı bir üst klasörden başlatmış olsan bile o anda açık olan klasör ayarlara eklenir. İstersen **Ayarlar → Zamanlanmış tarama** bölümünden klasörlerini ekleyip **Büyüme uyarıları** seçeneğini açabilirsin. Eşiği belirle ve kaydet. Başlangıç eşiği **10 GB**. Ayrıca 100 MB, 1 GB, 5 GB, 25 GB veya 50 GB seçebilirsin. Yeni bir klasör eklediğinde diğer klasörlerin başlangıç ölçümleri korunur.
2. Başlangıç ölçümü için doğrudan izlenen klasörü tara. DiskSpire aynı diskte, aynı klasörün art arda yapılan iki taramasında tekil dosyaların mantıksal boyutlarını karşılaştırır. Bağlantılar, yalnızca çevrimiçi dosyalar ve her taramada atlanan diğer öğeler karşılaştırmayı etkilemez. Disk değişirse, güvenilir bir ölçüm alınamazsa veya önceki taramada okunamayan bir öğe yeniden okunabilirse başlangıç ölçümü yenilenir. Artış seçtiğin eşiğe ulaşır veya eşiği aşarsa uyarı oluşur.
3. Elle taramaya devam et veya [zamanlanmış taramayı](#zamanlanmış-tarama) aç. Zamanlanmış tarama kapalıyken de elle yapılan taramalar uyarı oluşturabilir. Live City sırasında gözlenen anlık değişiklikler uyarı oluşturmaz.

**Büyüme uyarıları** ve **Masaüstü bildirimleri** ayrı ayrı açılır. İkisi de varsayılan olarak kapalıdır. Bildirimlerin görünmesi işletim sisteminin desteğine ve ayarlarına bağlıdır. Windows sistem tepsisini kullanır. Linux’ta `notify-send` gerekir. macOS bildirim izni isteyebilir. Masaüstü bildirimleri kapalıyken de uyarı geçmişini panelde görebilirsin.

## Zamanlanmış tarama

**Varsayılan olarak kapalıdır.** Tarama yöntemi olarak **Otomatik** seçmek zamanlanmış taramayı açmaz. Pencere kapalıyken de geçmiş kaydı almak istiyorsan önce uygulamayı kullanacağın konuma yerleştir.

1. Normal görünümde **P → Zamanlanmış tarama → Klasör ekle** yolunu izle. En çok sekiz farklı yerel klasör seçebilirsin. Tam klasör yolunda simgesel bağlantı, dizin bağlantısı veya ağ sürücüsü bulunmamalı.
2. Taramayı **Açık** konumuna getir. **Saatte bir**, **6 saatte bir** veya **Günde bir** seçeneklerinden birini seç. İlk açılışta 6 saat seçilidir. **Özel** ile aralığı 15 dakikalık adımlarla 15 ile 1.440 dakika arasında ayarlayabilirsin.
3. **Kaydet** düğmesine bas. Bu ayar sonraki oturumlarda da geçerlidir. Son çalıştırma zamanını ve sonucunu aynı ekrandan kontrol edebilirsin.

- **Windows’ta** Görev Zamanlayıcı, ayarları kaydetmenden yaklaşık bir dakika sonra ilk taramayı başlatabilir. Bunun için Windows oturumun açık, bilgisayar boşta ve prize takılı olmalı. Görev bilgisayarı uykudan uyandırmaz. Bilgisayarı kullanmaya başladığında veya pil gücüne geçtiğinde tarama durur. Bilgisayar yeniden boşta kaldığında Windows yarım kalan taramayı yeniden başlatabilir.
- **Linux’ta** kullanıcı hesabında `systemd --user` çalışmalı. `diskspire-history.timer` ilk kez etkinleştirildikten yaklaşık bir dakika sonra devreye girer. Sonraki çalıştırmalar için her taramanın bitiminden itibaren seçtiğin süre kadar bekler. Güç kaynağı, sistem yükü ve varsa masaüstünün boşta olup olmadığı kontrol edilir. WSL kullanıyorsan Linux dağıtımının ve kullanıcıya ait systemd oturumunun açık olması gerekir.
- **macOS’ta** kullanıcı hesabına ait `launchd` görevi, masaüstü oturumunda seçtiğin sıklıkta çalışır. Taramanın başlaması için bilgisayarın harici güç kaynağına bağlı olması ve en az beş dakikadır kullanıcı girişi almaması gerekir.

Koşullar uygun değilse tarama atlanabilir veya yarıda kesilebilir. DiskSpire tek bir düşük öncelikli iş parçacığıyla seçtiğin klasörleri sırayla tarar, sonuçları bu bilgisayara kaydeder ve kapanır. Arka planda sürekli çalışan bir hizmet kurmaz ve tarama sırasında ekran kartıyla 3D çizim yapmaz. Büyük klasörlerin taranması yine de diske yük getirebilir. Örneğin yalnızca indirmeleri takip edeceksen İndirilenler klasörünü seç.

Kapatmak için **Kapalı → Kaydet** seçeneğini kullan. Hesabına eklenen Windows görevi, Linux zamanlayıcısı ve hizmet dosyaları veya macOS LaunchAgent kaydı kaldırılır. Seçtiğin klasörler ve önceki kayıtlar korunur. Uygulamayı taşırsan yeni konumundan açıp **Zamanlanmış tarama** ayarlarını yeniden kaydet.

Klasör yolları ve tarama tercihleri [veri dizinindeki](#yerel-dosyalar) `schedule-v1.txt` dosyasında, son çalıştırmanın sonucu aynı dizindeki `last-scan.txt` dosyasında tutulur.

## Geçmişteki iki tarihi karşılaştır

1. Normal görünümde **Tarihleri karşılaştır** düğmesini veya **T** tuşunu kullan. Örnek şehirdeysen önceden taradığın klasörü seç. Gerçek bir taramada alt klasöre girmiş olsan bile karşılaştırma ilk taradığın kök klasör için açılır. **Zamanlanmış tarama** ekranındaki klasörün yanında **Geçmişi göster** düğmesiyle de yeniden tarama yapmadan kayıtlara ulaşabilirsin.
2. Aynı köke ait iki farklı taramayı **A** ve **B** olarak seçip **Karşılaştır** düğmesine bas. Son 30 günün zamanlanmış taramaları ve elle başlattığın taramalar aynı listede yer alır. Yalnızca bir kayıt varsa normal görünüme dönüp aynı kökü **F5** ile yeniden tarayarak ikinci kaydı oluşturabilirsin.
3. Toplam boyut ve dosya sayısı farkını incele. **Artış** ve **Azalma** arasında geçiş yap, bir öğeyi seç ve **Önce** ile **Sonra** görünümlerine bak. **Esc** ile tarih seçimine dön.

Her kayıt, taranabilen içeriğin toplam boyutunu ve dosya sayısını içerir. Öğe ayrıntıları kökün doğrudan altındaki en büyük 512 öğeyle sınırlıdır. Taramalardan biri öğe atladıysa veya tüm öğeler kayda sığmadıysa **Eksik veri** uyarısı görünür. Bu durumda yalnızca iki kayıtta da bulunan öğeler karşılaştırılır. Bir öğenin ilk 512 dışında kalması silindiğini göstermez. Listedeki farkların toplamı bu yüzden kökün net değişiminden farklı olabilir.

Zamanlanmış tarama açılmadan önceki dönem için geriye dönük kayıt üretilemez. İki tarama arasındaki anlık hareketleri görmek istiyorsan kurulumdan veya indirmeden önce **Live City**’yi başlat.

## Tekrarda iki an arasındaki artışı incele

1. Üç demodan birinde, Build Replay’de veya en az iki ölçüm alınmış bir Live City oturumunda **Artışı incele** düğmesine tıkla ya da **T** tuşuna bas. Analiz o ana kadarki kaydın bir kopyasını kullanır. Canlı izleme arka planda sürer.
2. Grafikte **A** ve **B** işaretlerini sürükle. Her işaret en yakın kayıtlı ölçüme yerleşir. **Tüm oturum** başlangıç ve bitişi seçer. **En büyük artış** klasör boyutunun en çok arttığı iki ardışık ölçümü seçer.
3. Net boyut değişimini ve dosya sayısı farkını kontrol et. **Artış** ve **Azalma** ile listeyi filtrele. Bir satıra tıklayarak binaya odaklan, **Önce** ve **Sonra** arasında geçiş yap. Bir öğenin artıştaki payı hesaplanırken yalnızca büyüyen öğelerin artışları toplanır.
4. **Esc** ile tekrara dön. Burada **S** kaydın tamamını dışa aktarır. Analiz salt okunurdur ve temizlik işlemi başlatmaz.

**npm install** demosunda **14,412–15,213 saniye** aralığını dene. Klasör 69.747.430 bayt büyür ve dosya sayısı 991 artar. Boyut artışının 50.095.082 baytı `next` klasöründen gelir.

169 parsele sığmayan öğeler de karşılaştırmaya dahildir. Tarama bazı öğeleri atladıysa **Eksik veri** uyarısı görünür. İki ardışık kayıtlı ölçüm arasında 4.096’dan fazla değişiklik varsa bu bölümü kapsayan aralıklarda klasör toplamları gösterilir, öğe sıralaması gizlenir.

## Sistem dili ve tarama hızı

DiskSpire açılışta Windows görüntü dilini, Linux’ta sırasıyla `LC_ALL`, `LC_MESSAGES` ve `LANG` değişkenlerinden ilk dolu olanı, macOS’ta ise tercih edilen ilk dili kullanır. Sistem dili Türkçeyse uygulama Türkçe açılır. Desteklenmeyen diller için varsayılan İngilizcedir. **P → Dil** ile yalnızca bu oturumun dilini değiştirebilir veya sistem seçimine dönebilirsin.

Türkçe, İngilizce, Almanca, Fransızca, İspanyolca, İtalyanca, Portekizce, Felemenkçe, Lehçe, Rusça, Japonca, Basitleştirilmiş Çince ve Korece desteklenir. Gerçek dosya ve klasör adları aynı kalır. İşletim sisteminin iletişim kutuları ve hata metinleri sistem dilinde görünebilir. Linux’ta Fontconfig ve DejaVu Sans gibi bir yazı tipi kullanabilirsin. Uzak Doğu dilleri için ek yazı tipi paketleri gerekebilir.

**Tarama hızı** altındaki açıklama seçili ayara ve güç durumuna göre değişir. Otomatik modda düğmedeki sayı, o andaki koşullarla bir sonraki taramada kullanılacak sayıdır. Pilde veya güç tasarrufunda üst sınır 6 olur. Diğer seçenekler 6 veya 12 iş parçacığı kullanır.

## Özellikler

- **Güvenli seçim.** İçinde korunan bir ad veya sistem öğesi bulunan üst klasör de temizlikten çıkarılır. Taşıma öncesinde içerik yeniden kontrol edilir ve onayın istenir.
- **Okunabilir etiketler.** En büyük sekiz öğe çatı tabelası için adaydır. Uzak, çok küçük, birbiriyle çakışan veya bilgi balonunda zaten yazan isimler elenir. Yıkım sırasında çevre tabelaları gizlenir. Gündüz görünümünde gölge ve ışık dengesi yenilendi.
- **Tutarlı boyutlar.** Klasörün tüm sayfaları aynı yükseklik ölçeğini kullanır. Temizlik listesindeki 200 öğeye kadar bütün parseller tek haritada kalır. Tümünü görmek için uzaklaşabilirsin.
- **Geçmiş.** Tarih ve boyut farkı alt çubukta ayrı bir alana taşındı. İmleç ve tıklama aynı kaydı kullanır. 180 günlük sınıf kayıt tarihine göre belirlenir. Aynı kayda dönerken yinelenen sıralama ve her karede yapılan dizin aramaları azaltıldı.
- **Performans.** Sabit parseller için ekran kartı önbelleği eklendi. Kamera veya geometri değiştiğinde yeni veri yüklenir. Gün değişimi bitince hızlı çizim isteği kesilir. Duman animasyonunda Debug sürümünü durduran tam sayı taşması düzeltildi.
- **Klip.** Normal görünümde S tuşu veya Klip kaydet düğmesiyle 5 saniyelik yerel MP4 oluşturabilirsin. İstersen başarılı temizlik sonrası otomatik kayıt için Ayarlar’ı aç.

## Live City ve Build Replay

`npm install` sırasında `node_modules` binasının yükselişini veya bir dosyanın indirilirken nasıl büyüdüğünü izleyebilirsin.

1. **V** tuşuna bas veya **Live City**’yi seç. Örnek şehirde proje kökünü ya da indirme klasörünü seçmen istenir. Taradığın bir klasörün **Öğeler** görünümündeysen bulunduğun klasör izlenir. Temizlik listesine öğe eklediysen önce bunları listeden çıkar.
2. İlk ölçümü bekle. Ayrı bir terminalde proje klasörüne geçip `npm install` çalıştır veya izlenen klasöre bir dosya indirmeye başla. DiskSpire yalnızca değişiklikleri izler.
3. İlk değişiklikten sonra **B** tuşuna bas veya **Build Replay**’i seç. Kurulumun tamamını izlemek için önce bitmesini bekle. O ana kadarki kaydı izlerken canlı takip sürer. **Boşluk** ile duraklat veya oynat. Zaman çizelgesini sürükleyerek istediğin ana git, hız düğmesiyle oynatma hızını değiştir. **Esc** veya **Canlıya dön** ile güncel görünüme dön.
4. Tekrar bittiğinde kamera büyüyen binaların tamamını gösterecek kadar uzaklaşır. **Yıkımı önizle** ile bu binaları parka dönüştürebilirsin. **Şehri geri kur** bu efekti geri alır. Simülasyon dosyaları değiştirmez.
5. **Çıkmadan önce kaydet.** İki görünümde de **S**, dosya adlarını ve yolları göstermeyen bir MP4 oluşturur. Binaların üstünde adları görünsün istersen önce kaydet düğmesinin altındaki **Videoda adlar** seçeneğini aç. Seçenek kapalı gelir ve izlediğin her yeni klasörde yeniden kapanır. Yıkım önizlemesi açıksa efekt de videonun sonuna eklenir. Videoyu [klip klasöründe](#yerel-dosyalar) bulabilirsin. Live City’de **V**, **Esc** veya **Çıkış** oturumu sonlandırır, bellekteki kaydı siler ve klasörü normal görünümde yeniden tarar.

Proje kökünü izlersen `node_modules` tek bir kule olarak büyür. Daha fazla ayrıntı için mevcut `node_modules` klasörünü izle ve proje kökünde `npm install` çalıştır. Her doğrudan alt klasör bir parsele karşılık gelir. Bu nedenle `@next` gibi bir kapsamın altındaki paketler aynı binada görünür.

Süreli çekimde `--live --clip` seçeneklerine `--preview` eklersen videonun sonunda yıkımı görürsün. Kayıt için en az bir boyut veya yerleşim değişikliği gerekir. `--seconds` 0.25–3600 saniye arası değer kabul eder. `--live --movie` tekrarın ham BGRA karelerini arayüz ve **gerçek dosya adlarıyla** verir. Anonim paylaşım için `--clip` kullan. Binaları adlarıyla göstermek için `--names` ekle.

Her bina izlediğin klasörün doğrudan altındaki bir dosyayı veya klasörü temsil eder. Alt klasörlerin içeriği üst klasörün boyutuna dahildir. En fazla 169 parsel gösterilir ve değişen öğelere öncelik verilir. İzlenen öğelerin konumu sabit kalır. Bina yüksekliği sabit bir logaritmik ölçekle hesaplanır. Boş bir dosya veya klasör, ilk bayt yazılana kadar yalnızca sınırı çizili bir arsa olarak görünür.

DiskSpire, ad değişikliklerini izlemek için Windows’ta NTFS dosya kimliklerini, Linux ve macOS’ta aygıt ve inode bilgilerini kullanır. Kimlik bilgisi alınamadığında adları karşılaştırır ve `.crdownload`, `.part` gibi yaygın geçici indirme uzantılarını tanır.

Her tekrar boş arsadan başlar. Klasörde önceden içerik varsa kısa bir açılışta önce o şehir kurulur, ardından kaydedilen değişiklikler oynar. Açılış boyunca boyut ve dosya sayısı ilk ölçümdeki değerlerinde sabit kalır. Bu kural kaydedilen videolarda da geçerlidir. Veri taşımayan çevre mahalleleri klasörün toplam boyutuyla birlikte kurulur. Canlı görünümde şehir baştan yerindedir.

Oturum salt okunurdur. Bellekte en fazla 1.200 ölçüm tutulur. Sınıra ulaşıldığında eski ölçümler seyreltilir. Tekrar oynatılırken iki saniyeden uzun hareketsiz aralıklar kısaltılır ve değişiklik yokken sahne sabit kalır. Canlı güncellemeler 30 günlük geçmişe tek tek yazılmaz.

DiskSpire düzenli kontrollerin yanında Windows dosya bildirimlerini, Linux’ta `inotify`, macOS’ta `kqueue` bildirimlerini kullanır. Büyük klasörlerde izleme sınırına ulaşılırsa düzenli kontrollerle devam eder. WSL’de `/mnt` altına Windows’tan yazılan dosyalar bir sonraki kontrole kadar görünmeyebilir. Daha hızlı güncelleme için Linux ev dizinindeki bir projeyi izle.

Ölçüm sıklığı klasör boyutuna ve güç moduna bağlıdır. Yalnızca ilgilendiğin klasörü izle. İki ölçüm arasındaki kısa yazma işlemleri veya ad değişiklikleri gözden kaçabilir. Bazı uygulamalar indirme başında tüm alanı ayırır veya dosya boyutunu ancak dosyayı kapatınca günceller. Binalar dosyanın mantıksal boyutunu gösterir.

## Ayarlar ve pil

**P** tuşuyla veya **Ayarlar** düğmesiyle görüntü ve tarama tercihlerini değiştirebilirsin. Görüntü ve etkileşimli tarama hızı ayarları bu oturum boyunca geçerlidir. Windows’ta [tarama yöntemi](#windows-tarama-yöntemleri) kalıcıdır. **Zamanlanmış tarama** için kaydettiğin klasörler ve sıklık ayrıca saklanır.

| Ayar | Nasıl çalışır? |
|---|---|
| Otomatik görüntü | Tam çözünürlükle başlar. Sürekli yavaşlamada iç çözünürlüğü düşürür. Pilde en çok %80 kullanır. |
| Dengeli | 3D sahne için en çok %80 iç çözünürlük kullanır. Yazılar ve düğmeler ekran çözünürlüğünde kalır. |
| Ekonomi | %62 iç çözünürlük ve en fazla 30 FPS hedefler. Ortam karartması kapalıdır. |
| Tarama hızı → Otomatik | Etkileşimli taramada kullanılabilen mantıksal işlemcilerin yaklaşık dörtte üçünü, en fazla 12 iş parçacığını kullanır. Pilde en çok 6 kullanır. |
| Tarama hızı → 6 veya 12 iş parçacığı | Sonraki tarama için sabit iş parçacığı sayısını seçer. |

Ön planda hareketli sahneler için 60 FPS, durgun görüntü ve pil için 30 FPS hedeflenir. Pencere arka planda kaldığında hedef 5 FPS, pilde veya Ekonomi modunda 3 FPS olur. Yaklaşık 1,5 saniye sonra arka plan çizimi düşük çözünürlüğe geçer. Küçültülmüş pencerede çizim durur. Windows animasyonları kapalıysa kamera sarsıntısı ve demoların sonundaki otomatik yıkım devre dışı kalır.

## Yerel dosyalar

| Sistem | Veri dizini | MP4 klipleri |
|---|---|---|
| Windows | `%LOCALAPPDATA%\DiskSpire` | `DiskSpire.exe` yanındaki `DiskSpire-Clips` |
| Linux | `$XDG_DATA_HOME/diskspire` veya `~/.local/share/diskspire` | Veri dizinindeki `clips` klasörü |
| macOS | `~/Library/Application Support/DiskSpire` | `~/Movies/DiskSpire-Clips` |

Windows’ta DiskSpire, [tarama yöntemi](#windows-tarama-yöntemleri) seçimini `%LOCALAPPDATA%\DiskSpire\scan-method-v1.txt` dosyasına kaydeder.

Zamanlanmış tarama ayarları ve klasör yolları `schedule-v1.txt`, son çalışma bilgileri `last-scan.txt`, geçmiş kayıtları ise `history` içinde tutulur. `growth-v1.txt` dosyasında başlangıç ölçümleri ve uyarı kayıtları bulunur. Bunlar gerçek klasör yollarını, okunamayan öğelerin yollarını, zamanları ve boyutları içerir. Geri alma kasası varsayılan olarak `history` ile aynı dizindeki `vault-v1` klasörünü kullanır. `.dsv` dosyaları şifrelenmemiş dosya içeriklerini ve yollarını saklar. Yarım kalan işlemlerden `.new` dosyaları kalabilir. Kasa taşındıktan sonra DiskSpire veri dizinindeki `vault-location-v1.txt` kaydını ve etkin kasadaki `.diskspire-location` işaretini eşleştirir. Bu dosyaları paylaşma. Konumu değiştirmek için **Kasayı taşı** seçeneğini kullan. Raporlar seçtiğin hedef klasöre kaydedilir. DiskSpire bu verileri ve klipleri internete yüklemez.

## Yerel video

- **Klip kaydet** seçili öğenin veya temizlik listesindeki öğelerin yıkım önizlemesini kaydeder. Gerçek dosyaları taşımaz.
- **Temizlikten sonra 5 saniyelik klip** varsayılan olarak kapalıdır. Açarsan taşıma başarıyla tamamlandığında işlem öncesindeki parsel verilerinden yıkım ve park dönüşümü yeniden çizilir. Gösterilen toplam, taşınan öğelerin mantıksal boyutudur. Gerçek disk kazancı farklı olabilir.
- Video 1280 × 720, 24 FPS ve H.264 biçimindedir. **Ayarlar → Klip klasörünü aç** ile erişebilirsin.
- MP4 kaydı masaüstünü görüntülemez. Varsayılan olarak dosya adları ve yollar gizlidir. **Videoda adlar** veya `--names` ile tekrar videosunda doğrudan alt öğelerin adları görünür. Boyutlar, türlerin görsel temsili, öğe sayısı ve düzen videoda yer alabilir. `--still` ve `--movie` ile alınan ham karelerde gerçek adlar ve yollar görünebilir. Paylaşmadan önce kaydı izle.
- Yalnızca MP4 kaydı için libx264 destekli FFmpeg ve klip dizininde yazma izni gerekir. Kayıt kısa süreli ek GPU ve bellek kullanır.

## Şehir nasıl okunur?

[Karşılama ekranında](media/welcome.jpg) veya şehir görünümlerinde **F1** ile rehberi aç. Normal şehirde sol üstteki renk açıklamasına, diğer görünümlerde **?** düğmesine de tıklayabilirsin. **←** ve **→** tuşlarıyla [Renkler ve ışıklar](media/city-guide.jpg), **Araçlar** ve **Kontroller** sekmeleri arasında geçiş yap. Rehber açıkken tekrar duraklar, Live City kaydı sürer. Rehberi **F1** veya **Esc** ile kapat.

Normal şehirde parselin kenarındaki ince ışık ve çatıdaki neon şerit öğenin kategorisini gösterir. **Turkuaz** kuleler dosyaları, **mavi** çizgiler klasörleri, **turuncu** fabrikalar olası önbellek veya derleme klasörlerini belirtir. Sarmaşıklı **mor** binalar en az 180 gündür değişmeyen öğeleri gösterir. Klasörlerde alt öğeler dahil en son değişiklik tarihi kullanılır. Bir öğenin rengi tek başına güvenle silinebileceğini göstermez.

| Görünüm | Zemin ışıkları ve işaretler |
|---|---|
| Normal şehir | Altın sarısı çerçeve seçili öğeyi, yeşil çerçeve imlecin altındaki binayı gösterir. |
| Arama | Yeşil çerçeveler aramayla eşleşen dosyaları gösterir. |
| Duplicate City | Mor çerçeveler seçilen gruptaki kopyaları işaretler. Mor yaylar aynı içeriğe sahip dosyaları birbirine bağlar. |
| Benzer fotoğraflar | Mor yay incelenen iki görseli bağlar. Daha yüksek çözünürlük etiketi piksel sayılarını karşılaştırır. |
| Disk tahmini | Turkuaz kuleler tahmini kullanımı gösterir. Turuncu kuleler bugünkü boş alanın son beşte birine girildiğini belirtir. |
| Live City ve Build Replay | Altın sarısı ışık odaktaki binayı gösterir. |
| Artış analizi ve tarih karşılaştırması | Yeşil çerçeve büyüyen veya yeni eklenen, mercan rengi çerçeve küçülen veya kaldırılan öğeleri gösterir. Kaldırılanlar için **Önce**, eklenenler için **Sonra** görünümüne bak. |
| Yıkım önizlemesi | Turuncu ışık yıkımı, yeşil ışık oluşan parkı gösterir. |

- Normal şehirde her veri parseli bir öğeyi temsil eder. Büyük öğelerin ana binaları daha yüksektir. Küçük farkları görebilmek için yükseklik ölçeği doğrusal değildir. İşaretsiz çevre mahalleleri, alçak yan binalar, ağaçlar, araçlar ve tekneler görsel ayrıntıdır.
- Sol üstteki çubuk, bulunduğun düzeydeki öğelerin toplam boyutunun kategorilere dağılımıdır. Lejantta her kategorinin toplamı yazar.
- Sağ liste, bulunduğun düzeydeki öğeleri büyükten küçüğe sıralar. Satırların altındaki çubuk, öğeyi bu düzeyin en büyük öğesiyle karşılaştırır. Öğeler ve Önbellekler görünümünde bir sayfada en çok 169 veri parseli gösterilir. Listede ilerideki bir öğeyi seçince harita o sayfaya geçer. En yüksek bina ekranı kapatıyorsa **Üstten bak** seçeneğini dene.
- Sayaç dosyaların mantıksal boyutlarını toplar. Sıkıştırma, seyrek dosyalar, sabit bağlantılar ve ortak içerik gerçek disk kazancını değiştirebilir. 1 GB bir milyar bayttır.

## Gerçek temizlik

**Önbellekler** görünümü seçili klasörde birbiriyle iç içe olan adaylardan yalnızca en üsttekini gösterir. Böylece aynı alan iki kez önerilmez. **Konumu aç** ile içeriği incele.

**Listeye ekle** ile incelemek istediğin dosyayı veya klasörü seç. **Önbellekler** ekranındaki 30 günlük toplu işlem de yalnızca listeye ekler. Bir klasör ve içindeki dosya birlikte eklenemez. Liste en fazla 200 öğe tutar.

**İncele** ile her yolu ve boyutu ayrı ayrı kontrol et. Son adımda taşıma için ayrıca onay istenir. Klasörün tüm içeriği birlikte taşınır. Emin değilsen iptal et.

Uygulama işlemden önce adları, boyutları, dosya zaman damgalarını ve tarama sonuçlarını tekrar kontrol eder. İşlem sırasında içeriğin değişme riskini azaltmak için üzerinde çalıştığın bir projeyi temizlemeden önce kullanan programları kapat. Eksik taranmış öğeler, örnek ve geçmiş kayıtları, taramanın kökü, bilinen sistem dizinleri ve Docker veri dizinleri gibi korunan yollar taşınamaz.

- **Windows’ta** yalnızca sabit yerel disklerde [Geri Dönüşüm Kutusu](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-setoperationflags) kullanılır. **Windows onayına geç** düğmesiyle açılan pencerede varsayılan yanıt **Hayır** olur. Windows kalıcı silme uyarısı verirse iptal et.
- **Linux ve macOS’ta** yalnızca ev dizinin veya geçici dosya dizinin altında, aynı dosya sisteminde bulunan ve sana ait uygun öğeler taşınabilir. Ev dizininin kendisi, İndirilenler gibi standart klasörlerin kökü, `.ssh`, `.git` ve `~/Library` gibi korunan yollar kapsam dışındadır. Linux `gio trash` komutunu, macOS kendi Çöp Sepeti’ni kullanır.

Temizlik başarıyla tamamlandığında DiskSpire, taşınmasını onayladığın öğeleri ve içlerindekileri sürücüyü yeniden taramadan mevcut görünümden çıkarır. Taşıma yarıda kalırsa ekrandaki tarama sonucu geçersiz olur ve uygulama örnek şehre döner. Kaynak klasörü, çöp kutusunu ve geri alma kasasını kontrol et. Ardından klasörü veya sürücüyü yeniden tara.

DiskSpire taşıma başarısız olursa kalıcı silmeye geçmez. Kutuyu kendisi boşaltmaz. Hem kutu hem kasa diskte yer kaplar.

### Geri alma kasası

**İncele** ekranında tahmini yedek boyutunu, yedek için kullanılabilir alanı ve sistemin çöp kutusunu boşalttıktan sonra kaynak diskte açılması beklenen net alanı kontrol et. **Kasa aynı diskteyse net kazanç sıfır veya negatif olabilir.** Yedek diskte yer kaplamaya devam eder. Uzun yolları **←** ve **→** tuşlarıyla sayfa sayfa inceleyebilirsin.

Temizlik listesinde öğeler varken de **Z** ile [Geri alma kasasını](media/undo-vault.jpg) açabilirsin. Başlangıç sınırı **5 GB**. Bu sınırı **1, 5, 10, 25 veya 50 GB** olarak ayarlayabilirsin. Kasayı **İncele** ekranından açtıysan geri döndüğünde aynı seçimlerle devam edersin.

Temizliği onayladığında DiskSpire her öğenin yerel bir kopyasını oluşturur ve SHA-256 ile doğrular. Doğrulama başarısız olursa veya yeterli alan yoksa işlem özgün dosyalar taşınmadan durur.

**İncele** ekranı, 30 günden eski doğrulanmış yedeklerin kapladığı alanı gösterir ve bu alanı kullanılabilir kotaya ekler. Temizliği onayladığında DiskSpire yalnızca bu hesaba giren yedekleri kaldırabilir. Bu sırada süresi dolan diğer yedekler kasada kalır. Onları da kaldırmak için temizliği yeniden inceleyip onaylaman gerekir.

- **Yedeği geri yükle.** Önce temizlik listesini boşalt. **Z** ile kasayı açıp yedeğin yanındaki **İncele** düğmesine tıkla. **←** ve **→** ile özgün yolun tamamını kontrol edip **Geri yükle** seçeneğini kullan. Üst klasör hâlâ mevcut olmalı. Var olan öğelerin üzerine yazılmaz. Yedek kasada kalır.
- **Kasada yer aç.** Tek kopya için **İncele → Yedeği sil**, listedeki tüm yedekler için **Kasayı boşalt** seçeneğini kullan. Seçimini gözden geçirip **Kalıcı olarak sil** ile onayla. Yalnızca kasadaki doğrulanmış kopyalar kalıcı olarak silinir. Özgün dosyalara dokunulmaz.
- **Yarım kalan kayıtları incele.** Kasa, yarım kalan kayıtların sayısını ve boyutunu gösterir. **Yarım kalanları incele → Kurtar ve temizle** yolunu izle. Onay verdiğinde doğrulanmış tam yedekler kurtarılır, eksik geçici dosyalar kalıcı olarak silinir. Özgün dosyalar değişmez.
- **Kasayı taşı.** Önce yarım kalan kayıtları incele. **Kasayı taşı** ile yalnızca senin erişebildiğin yerel bir klasör seç ve işlemi onayla. DiskSpire burada yeni bir `DiskSpire-Vault` alt klasörü oluşturur. Yeni kopyaları doğruladıktan sonra eskilerini kaldırır. Var olan hedef klasörün üzerine yazılmaz. Geri taşımak için **Varsayılan konuma dön** seçeneğini kullan. Etkin kasa diskini bağlı tut. Erişim kesilirse devam etmeden önce doğru diski yeniden bağla.

Kasa diskinin harfi veya konumu değişirse **Z → Kasayı yeniden bağla** ile eski `DiskSpire-Vault` klasörünü veya üst klasörünü seç. DiskSpire kasa kimliğini doğrular. Eski diske artık erişemiyorsan **Yeni yerel kasa** seçeneği ayrı onay ister. Önceki konum kaydı ve eski yedekler korunur. Yeni kasa kendi listesiyle açılır. `vault-disconnected-*.txt` dosyalarını paylaşma.

Kasadaki dosyalar **şifrelenmeden** saklanır ve gerçek yollarla dosya içeriklerini taşır. Erişim denetim listeleri (ACL), genişletilmiş öznitelikler ve alternatif veri akışları korunmaz. Önemli dosyaların ayrıca yedeğini al. DiskSpire dışında silinen öğeler için sistemin çöp kutusunu veya kendi yedeklerini kontrol et.

## 30 günlük geçmiş

Başarıyla tamamlanan her etkileşimli veya zamanlanmış tarama, seçilen kökün toplam boyutunu ve dosya sayısını kaydeder. Doğrudan altındaki en büyük 512 öğenin adı, boyutu, dosya sayısı, öznitelikleri ve son değişiklik zamanı da kayda girer. Tam taramalarda varsa dosya kimlikleri saklanır. Yeni kayıtlar [veri dizinindeki](#yerel-dosyalar) `history` klasöründedir. Windows’ta önceki Disk Şehri kayıtları `%LOCALAPPDATA%\DiskSehri\gecmis` dizininden yerinde okunur. Aynı kök yeniden tarandığında 30 günden eski DiskSpire kayıtları temizlenir. Geçmiş dosya içeriklerini yedeklemez.

0.8.0 sürümünden itibaren, ölçülebildiğinde diskin toplam kapasitesi, boş alanı ve disk kimliğinin özet değeri de kaydedilir. Eski kayıtları tarih karşılaştırmasında kullanabilirsin. Tahmine yalnızca disk ölçümü içeren kayıtlar katılır. Eski sürümler yeni kayıtları karşılaştıramayabilir.

İkinci bir kayıt için **Yenile** düğmesine bas. Alt çubukta geçmiş noktasını işaretleyince tarih, boyut ve son taramaya göre değişim görünür. Noktayı seçmek veya grafikte sürüklemek eski görünümü açar. **Bugün** ile güncel sonuca dön. Grafik tarama kayıtlarını sırayla gösterir. Pencere kapalıyken yeni kayıt almak için **Zamanlanmış tarama** ayarını açıp kaydetmen gerekir.

## Kısayollar

| İşlem | Tuş |
|---|---|
| Şehir rehberini aç veya kapat | F1 |
| Rehberi kapat veya karşılama ekranından örnek şehre geç | Esc |
| Klasör veya sürücü seç | O veya D |
| Taramadaki dosyaları ara | K veya Ctrl+F, macOS’ta Cmd+F |
| Kopyaları incele | U |
| Benzer fotoğrafları karşılaştır | U → Benzer fotoğraflar |
| Seçili arşivi aç veya kapat | I |
| Geri alma kasasını aç veya temizlik incelemesinden kasaya geç | Z |
| Temizlik ve kasa ekranlarında uzun yolun sayfalarını değiştir | ← veya → |
| CSV veya PDF raporu hazırla | X |
| Sistemin kullandığı alanı incele | M → Sistem alanı |
| Boş alan tahminini aç | Y |
| Disk kullanımını ve ölçüm farkını incele | M |
| Büyüme uyarılarını gör | J |
| Arama veya kopya sonuçlarındaki dosyayı şehirde bul | Enter |
| Arama, kopya veya tahmin ekranından çık | Esc |
| Ayarları aç veya kapat | P |
| Live City’yi başlat veya kapat | V |
| Karşılama ekranında, örnek şehirde veya demo oynarken senaryo seçimini aç | B |
| Seçim ekranında oyun indirme, ZIP çıkarma veya npm install demosunu oynat | 1, 2 veya 3 |
| Senaryo seç ve başlat | Ok tuşları ve Enter |
| Senaryo seçimini kapat | Esc |
| Live City’de Build Replay’i aç | B |
| Normal görünümde geçmişteki iki tarihi karşılaştır | T |
| Demolarda, Build Replay’de veya Live City’de artışı incele | T |
| Analizden tekrara dön veya demodan çık | Esc |
| Tekrarı duraklat veya oynat | Boşluk |
| Tekrardan canlı görünüme dön | Esc |
| Önizleme klibini veya canlı oturumun tekrarını kaydet | S |
| Yeniden tara | R veya F5 |
| Örnek şehre dön | F2 |
| Listeyi göster veya gizle | L |
| Seçimi değiştir | Yukarı, aşağı, Page Up, Page Down, Home, End |
| Alt klasöre gir veya geri dön | Enter veya Backspace |
| Konumu sistemin dosya yöneticisinde aç | E |
| Önbellekler veya temizlik listesi | C veya Q |
| Seçili öğeyi listeye ekle veya çıkar | A |
| Normal görünümde yıkım önizlemesini başlat veya sıfırla | Boşluk |
| Kamerayı döndür veya ortala | Sol, sağ veya 0 |
| Yakınlaş veya uzaklaş | Fare tekerleği veya sayısal tuş takımında + ve – |
| Akşam, gece ve gündüz arasında geç | N |
| Üstten görünüm | 2 |
| Şehrin üzerinde uçuşu başlat | G |
| Tam ekran veya arayüzü gizle | F veya F11 ve H |
| Diyaloğu kapat veya taramayı durdur | Esc |

## Dil seçenekleri

`--language-info` sistemin ve uygulamanın dilini bildirir. `--lang=auto` sistem seçimini kullanır. Elle seçim için `--lang=tr`, `en`, `de`, `fr`, `es`, `it`, `pt`, `nl`, `pl`, `ru`, `ja`, `zh` veya `ko` kodlarını aynı biçimde kullanabilirsin. Örneğin Windows’ta `DiskSpire.exe --lang=de`, Linux ve macOS’ta `./DiskSpire --lang=de` uygulamayı Almanca açar.

## Teknik kapsam

Paketleme için Python 3.9 veya üzeri gerekir. Sürüm derlemesinden sonra Windows’ta `python scripts/package.py windows`, Linux’ta `bash scripts/package-linux.sh` komutu arşivi `dist/` dizinine yazar. [GitHub Actions iş akışı](.github/workflows/desktop.yml) Windows, Ubuntu ve iki Mac mimarisinde test yapar. Herkese açık depolarda indirme bağlantılarını günceller. Gizli test depolarında kaynaktaki bağlantıları korur.

<!-- source-only -->
`Cargo.lock` veya lisans betiği değiştiğinde `cargo fetch --locked` çalıştır. Python 3.11 veya üzeriyle `python scripts/notices.py --write` komutunu kullan. Lisansları inceleyip `python scripts/notices.py --verify` ile doğrula. Paketleme, lisans dosyasını çevrimdışı kontrol eder. Sağlama toplamları yazılmadan önce kaynak arşivi, kılavuzlar ve lisanslar denetlenir.

**GitHub yayını için** `origin` tanımlıysa `python scripts/package.py links` çalıştır. Depoyu doğrudan belirtmek için `python scripts/package.py links OWNER/REPO` kullanabilirsin. README ve Türkçe kılavuzdaki indirme bağlantıları, yayımlanmış beta ve kararlı sürümlerin birlikte bulunduğu `/releases` sayfasına yönelir. Depo sayfasında da görünmeleri için değişiklikleri kaydet ve depoya gönder.

Varsayılan daldaki bir commit için `Cargo.toml` sürümüyle eşleşen yeni bir etiket gönder. Kararlı sürüm için `v1.3.2`, beta için `v1.3.2-beta.1` kullanabilirsin. `-alpha.N`, `-beta.N` ve `-rc.N` eklerinde N yerine sıra numarasını yaz. Derleme ve doğrulama başarılı olduğunda GitHub Actions arşivler ve sağlama toplamlarıyla bir **taslak** oluşturur. Ekli etiketler ön sürüm olarak işaretlenir. İndirilen paketleri dene, taslağı kontrol et ve elle yayımla.
<!-- /source-only -->

Dizin üst verileri paralel olarak okunur. DiskSpire erişemediği öğeleri ve simgesel bağlantıları atlar. Windows’ta standart tarama yönetici izni gerektirmez. [MFT taraması](#windows-tarama-yöntemleri) için her seferinde ayrıca onay gerekir. Yeniden ayrıştırma noktaları ve çevrimdışı içerik izlenmez. Linux ve macOS’ta özel dosyalar atlanır ve tarama başka bir dosya sistemine geçmez. Bağlı bir diski incelemek için doğrudan o diski seç. 10 milyon öğenin üzerindeki tek taramalar durdurulur. Sürücü seçicisi en çok 12 konum gösterir. Dosya adı ve klasör yapısından yapılan çıkarımlar kesin temizlik tavsiyesi değildir.

Şehir Rust ve wgpu ile koddan çizilir. Video kaydı gerekmiyorsa harici medya aracı yüklemen gerekmez. Ekran kartı süreleri birden fazla okuma tamponu ile toplanır. Ölçüm her karede GPU sonucunu beklemez.

Kaynak koddan derlemek için Rust’a ek olarak Windows’ta MSVC araç zinciri, Linux’ta C bağlayıcısı, macOS’ta Xcode Command Line Tools gerekir. Kaynak klasöründe aşağıdaki komutları çalıştır. Normal test komutu Windows Geri Dönüşüm Kutusu’na taşıma yapan özel testi çalıştırmaz.

```sh
cargo test --locked
cargo test --release --locked
cargo build --release --locked
```

Windows’ta `.\target\release\DiskSpire.exe`, Linux ve macOS’ta `./target/release/DiskSpire` ile başlat. Linux ve macOS’ta `target/release` dizininden aşağıdaki örneklerle indirmeleri izleyebilir veya pencere açmadan proje dosyalarını sayabilirsin.

```sh
./DiskSpire --live --path "$HOME/Downloads"
./DiskSpire --count --path "$HOME/Projects" --workers=6
```

Apple Silicon ve Intel işlemciler için tek bir uygulama paketi hazırlamak istersen Mac’te kaynak klasöründe şu komutları çalıştır.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash scripts/package-macos.sh
```

[Paketleme betiği](scripts/package-macos.sh) macOS 11 ve üzeri için `dist/DiskSpire-1.3.2-macOS-universal.zip` arşivini oluşturur. Uygulama yerel bir ad hoc imzayla imzalanır. Apple’ın noter onayı yoktur.

## Komut satırı seçenekleri

DiskSpire bir pencere uygulaması olduğu için Windows’ta komut satırı onun bitmesini beklemez. Sonuç hazır olunca komut isteminin altında görünür. Beklemesini istersen çıktıyı başka bir komuta aktar. PowerShell’de komutun sonuna `| Out-Host`, sonucu saklamak için `| Out-File sonuc.txt` ekle. Komut İstemi’nde `| more` kullan.

```powershell
.\DiskSpire.exe --count --path "$HOME\Downloads" | Out-Host
```

`--count` Windows’ta kaydettiğin [tarama yöntemini](#windows-tarama-yöntemleri), diğer sistemlerde Standart yöntemi kullanır. Her sayım için en fazla bir yöntem seçebilirsin. Bu seçenekler yalnızca `--count` ile çalışır ve kayıtlı tercihini değiştirmez. Geriye dönük uyumluluk için `--ntfs-preview`, `--automatic-scan` ile aynı işi yapar.

| Komut seçeneği | İşlev |
|---|---|
| `--path "D:\Projeler"` | Klasörü açılışta tara |
| `--compare-history --path "D:\Projeler"` | Tekrar taramadan aynı klasörün iki geçmiş kaydını seç |
| `--still --missing-gb` | Örnek disk kullanım raporunu tek karede göster. `--path` ile klasörün üst verilerini geçmiş kaydı oluşturmadan tara. |
| `--still --system-space` | Sistem alanı ölçümlerini göster. Gerçek disk ölçümleri için `--path DİZİN` ekle. |
| `--still --similar` | Örnek görsel çiftini göster. `--path DİZİN` eklersen görsel karşılaştırmasını başlatır. Gerçek görüntüler ve yollar karede görünebilir. |
| `--still --archive=file.zip --path DİZİN` | Taranan dizine göre verilen arşiv yolunu kullanarak salt okunur arşiv görünümünü göster. |
| `--still --vault` | Kasa listesini göster. Gerçek dosya yolları karede görünebilir. |
| `--still --reports` | Rapor kaydetmeden rapor ayarlarını göster. |
| `--report=csv --output DİZİN` veya `--report=pdf --output DİZİN` | Mevcut hedef klasöre örnek rapor kaydet. Gerçek tarama için `--path DİZİN`, adlar ve yollar için `--names`, dosya içeriğini okuyup kopyaları doğrulamak için `--verify-copies` ekle. |
| `--still --alerts` | Örnek uyarıları tek karede göster. `--path` ile yeni ölçüm kaydetmeden mevcut uyarı geçmişini görüntüle. |
| `--still --duplicates` | Örnek kopya gruplarını tek karede göster. `--path` eklersen seçtiğin klasörde içerik doğrulaması doğrudan başlar. |
| `--still --forecast --horizon=30` | 7, 30 veya 90 günlük tahmini tek karede göster. Varsayılan süre 30 gündür. `--path` ile klasörün kayıtlı geçmişini kullan. |
| `--still --search="ext:zip,iso >1GB age:30d"` | Örnek şehirdeki veya `--path` ile seçtiğin klasördeki arama sonuçlarını tek karede göster. |
| `--demos` | Canlı şehir demosunun senaryo seçim ekranını aç |
| `--game-demo` | 100 GB oyun indirme simülasyonunu oynat |
| `--zip-demo` | ZIP çıkarma simülasyonunu oynat |
| `--npm-demo` | Gömülü npm kurulum kaydını oynat |
| `--npm-demo --clip --names --preview` | Öğe adları ve yıkım önizlemesiyle MP4 kaydet |
| `--npm-demo --still --analyze --start=14.412 --end=15.213` | Karşılaştırmayı standart çıktıya tek bir ham BGRA karesi olarak yaz. Değerler kayıt başından itibaren saniye cinsindendir ve en yakın ölçüme yuvarlanır. |
| `--live` | Live City için klasör seç |
| `--live --path "D:\Projeler\uygulamam"` | Projeyi Live City’de izlemeye başla |
| `--live --path "D:\Projeler\uygulamam" --clip --seconds=30` | 30 saniye izle ve tekrarı anonim MP4 olarak kaydet |
| `--live --path "D:\Projeler\uygulamam" --clip --names` | Tekrar MP4'ünde öğe adlarını göster |
| `--count --path "D:\Projeler" --workers=12` | Yalnızca sayımları yaz. 1–12 arası değer kabul edilir. Geçmiş oluşturmaz. |
| `--count --path C:\ --automatic-scan` | Bu sayım için yöntemi otomatik seç. |
| `--count --path C:\ --standard-scan` | Bu sayım için standart tarama kullan. |
| `--count --path C:\ --ntfs-mft` | Yalnızca Windows’ta, uygun yerel sabit NTFS sürücüsünün kökünde ve aynı hesapla yönetici onayı alarak çalışır. Ayrı MFT toplamını `mft_logical_bytes` olarak yazar. |
| `--balanced`, `--eco` | Görüntü profilini seç |
| `--clip` | Örnek şehrin beş saniyelik videosunu oluştur. `--path` verilirse seçilen dizinin en büyük öğesini önizler. |
| `--bench`, `--bench --measure` | Örnek şehir testi ve isteğe bağlı GPU zamanları. Çalışma klasöründeki `disk-check.txt` güncellenir. |
| `--still`, `--movie` | Standart çıktıya ham BGRA kareleri gönder. Öntanımlı görüntü 1920 × 1080, film 36 saniye ve 60 FPS. |
| `--size=1920x1080`, `--fps=60`, `--from=0`, `--to=36` | Görüntü boyutu ve film aralığı. 84 × 48 pikselin altındaki boyutlarla geçersiz film aralıkları kontrollü olarak reddedilir. |
