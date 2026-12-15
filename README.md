# PC TV port

Starší notebook se zavřeným víkem má fungovat jako TV box. Uživatel přepne televizi na HDMI a během několika sekund může vybírat aplikace. Když notebook nepoužívá, má se sám uspat.

**Vývojová verze** · Chrome, Video, Fotky a Soubory sdílejí jedno okno Slintu. Viz [plán](docs/plan.md) a [architektura](docs/architektura.md).

## Spuštění ve VS Code a WSL 2

Ve WSLg využívá Slint XWayland kvůli pádům Westonu při změnách velikosti a přesunech oken. Na již připraveném Ubuntu doinstaluj `sudo apt install libxkbcommon-x11-0`, pokud balíček chybí. Na cílovém Debianu zůstává podpora Waylandu.

V Ubuntu s WSLg otevři složku projektu příkazem `code .` nebo použij ve VS Code příkaz **WSL: Reopen Folder in WSL**. Zkontroluj, že vlevo dole vidíš **WSL: Ubuntu**.

1. **Ctrl+Shift+B** sestaví projekt a spustí službu i menu. Zavřením okna ukončíš také službu spuštěnou touto úlohou.
2. **Tasks: Run Test Task** spustí testy celého workspace.

V menu vyber položku šipkami a potvrď Enterem, mezerníkem nebo kliknutím. Čas vpravo nahoře otevře rychlý panel. V nastavení přejdeš do levé nabídky šipkou vlevo, z hlasitosti šipkou nahoru.

**Nastavení → Zařízení** každou sekundu obnoví barevný rozpis RAM, vytížení CPU a GPU, obsazení disku a seznam procesů. Procesy lze řadit podle paměti nebo CPU. Ve WSL jsou RAM, procesy, CPU a disk údaje linuxového prostředí. GPU může ukazovat zátěž celé grafické karty včetně Windows. Pomlčka znamená nedostupný údaj.

### Jazyk rozhraní

V **Nastavení → Jazyk** vyber češtinu nebo angličtinu. PC TV přepne texty ihned. Volba se ukládá do `$XDG_CONFIG_HOME/pc-tv-port/language` (obvykle `~/.config/pc-tv-port/language`). Náhled volbu neukládá. Chrome dostane vybraný jazyk při spuštění. Webové stránky, názvy souborů a uložených záložek mají vlastní obsah.

Další překlad přidáš zkopírováním [en.json](crates/tv-ui/locales/en.json) například do `sk.json` ve stejné složce. Nastav `code` na `sk`, `name` na `Slovenčina` a `locale` na `sk_SK`. Přelož hodnoty ve `strings`, zachovej ID a značky jako `{day}`. Po restartu se jazyk objeví v nabídce. Chybějící texty se převezmou z angličtiny. Pro samostatně nasazenou aplikaci nastav `PC_TV_LOCALES_DIR` na adresář s překlady. Čeština i angličtina jsou také součástí programu.

### Chrome

Po návratu domů zůstane Chrome v paměti. Dlaždice Chrome a přepínač aplikací obnoví stejnou relaci. Vybraná oblíbená stránka se otevře v další kartě. Pro úplné ukončení použij **Spuštěné aplikace → Chrome → Zavřít**. Pozastavená relace trvá do zavření PC TV.

Při přepnutí Chromu na celou obrazovku (F11, video, prezentace) se skryje ikona PC TV vpravo nahoře. Po ukončení tohoto režimu se vrátí. Maximalizace samotného okna PC TV ji ponechá viditelnou.

Když web otevírá stránku na nové kartě nebo v novém okně, PC TV čeká na potvrzení. Platí to i pro `target="_blank"`, `window.open()` a odkazy na jinou doménu. Předvolené **Ne** nebo Esc požadavek odmítne. Šipka doprava a OK povolí jen tento jeden přechod. Odkazy ve stejné kartě a ruční otevření prázdné karty přes Ctrl+T nebo tlačítko Nová karta fungují bez dotazu.

Dlaždice i uložené odkazy otevřou skutečný Chrome ve stejném okně PC TV. Karty, adresní řádek, nabídka pod třemi tečkami, nastavení i profil pocházejí z Chromu. Profil PC TV je oddělený od běžného profilu v počítači a ukládá se do `$XDG_DATA_HOME/pc-tv-port/chrome`, obvykle `~/.local/share/pc-tv-port/chrome`.

Při otevření z klávesnice se ukáže také lišta pro ovladač. Myší ji vyvoláš ikonou TV vpravo nahoře. Zkratky na liště otevírají přímo ovládací prvky Chromu.

| Ovládání | Akce |
|---|---|
| Podržet Zpět / Esc po 0,6 s | Vyvolat TV lištu odkudkoliv na stránce i z nastavení Chromu |
| Krátké Zpět / Esc | Zavřít našeptávač, rozbalovací nabídku nebo TV lištu |
| ↓ nebo ↑ hned po krátkém Esc na stránce | Po zavření našeptávače vybrat prvek pod nebo nad polem. Pokud tam žádný není, použije se pořadí klávesy Tab. |
| ↑ na liště | Přesunout výběr na horní řádek karet, zvýrazněný oranžovým rámečkem |
| ← / → na kartách | Přepínat otevřené karty rovnou, bez potvrzování |
| OK na kartách | Vrátit ovládání aktuální stránce |
| ↓ na kartách | Vrátit se k poslednímu tlačítku TV lišty |
| ← / → a OK na liště | Vybrat a potvrdit akci, například novou kartu, přepnutí karet, účet nebo nabídku |
| ↓ na liště | Přejít na stránku |
| Podržet ↑ nebo ↓ na stránce | Plynule posouvat stránku podle chování webu |
| Šipky a OK na stránce | Vybrat blízký odkaz, tlačítko nebo pole a aktivovat ho |
| Tab / Shift+Tab | Další nebo předchozí prvek, pokud si stránka šipky zpracovává sama |
| Domů / Home | Pozastavit Chrome se všemi kartami a vrátit se do hlavního menu PC TV |

Na webových stránkách ukazuje oranžový rámeček aktuálně vybraný prvek. V našeptávači zvýrazní aktivní návrh, pokud ho stránka označuje přes ARIA. Systémové nabídky Chromu a vnitřní stránky `chrome://` si ponechávají vlastní vzhled.

Pro prohlížeč je kromě Google Chrome potřeba balíček `xvfb` (`sudo apt install xvfb`). Plynulost videa a přehrávání chráněného obsahu je potřeba ověřit na cílovém notebooku.

**Přidat stránku** přijímá adresy HTTP a HTTPS. Bez schématu použije HTTPS. Piš na obrazovce nebo fyzickou klávesnicí, Tab přepíná pole a Backspace maže. Oblíbené stránky se ukládají do `$XDG_CONFIG_HOME/pc-tv-port/sites.json`, standardně do `~/.config/pc-tv-port/sites.json`.

### Místní média

**Video** a **Fotky** otevřou odpovídající složku. **Soubory** začnou v domovském adresáři. Ve WSL jsou dostupné i složky z `/mnt/c/Users/$USER`, pokud máš stejné uživatelské jméno. Výchozí adresář můžeš změnit nastavením `PC_TV_MEDIA_ROOT` na absolutní cestu. Prohlížeč umožňuje čtení souborů a vstup do složek včetně již připojených disků. Kopírování, přesuny a mazání zatím nejsou zapojené.

| Ovládání | Akce |
|---|---|
| Esc nebo Backspace | Zpět do stejné složky a na původní položku, v prohlížeči krok zpět |
| Home | Do hlavního menu |
| Page Up / Page Down | Předchozí nebo další stránka po osmi položkách |
| Mezerník | Pauza, pokračování nebo promítání fotek po pěti sekundách |
| ← / → pod videem | Výběr tlačítka, OK provede jeho akci |
| ↑ ve videu | Přechod na časovou osu, kulička se zvětší |
| ← / → na ose | Posun videa o 10 sekund |
| ↓ nebo OK na ose | Návrat na poslední vybrané tlačítko |
| Kliknutí nebo tažení na ose | Přechod na vybraný čas |
| ← / → u fotek | Předchozí nebo další fotka |

Po třech sekundách bez vstupu ovládání plynule zmizí. Pohyb myši, kliknutí nebo první OK ho znovu ukáže. Další OK na tlačítku pauzy pozastaví video a ponechá ovládání na obrazovce. Mezerník funguje přímo i při skrytém ovládání. Při promítání se ovládání s každou novou fotkou neobjevuje.

Úloha **PC TV: testovací média** používá lokální `target/test-media`. Pro opakování grafického testu ulož [klip MDN](https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.mp4) jako `Videos/Květina.mp4` a [tři fotografie ze scikit-image](https://github.com/scikit-image/scikit-image/tree/v0.24.0/skimage/data) do `Pictures` pod tímto adresářem. Média jsou mimo Git.

```bash
PC_TV_MEDIA_ROOT="$PWD/target/test-media" cargo test -p tv-ui play_local_media_in_one_window -- --ignored
```

### Náhled designu

Ve VS Code vyber **Tasks: Run Task → PC TV: náhled designu** nebo spusť `cargo run --locked -p tv-ui -- --design`. Náhled používá ukázková data. Nespouští službu ani externí aplikace a neukládá stránky. Dlaždice zobrazí návrhy aplikací. F5 ukáže upozornění na RAM, F6 uspání, F7 vypnutí, F8 pět obrazovek telefonu (přepínej šipkami) a F9 párování.

Změny vzhledu platí jen do ukončení menu. Systémová nastavení, přehrávač v náhledu, souborové operace v náhledu, telefon, QR kód, PIN a odpočty jsou vizuální prototypy. Zvuk, síť ani napájení notebooku se nemění.

Slint načítá společné prvky z [widgets.slint](crates/tv-ui/ui/widgets.slint), barvy a stav z [state.slint](crates/tv-ui/ui/state.slint). [menu.slint](crates/tv-ui/ui/menu.slint) skládá stránky do plochy 16∶9. Živý Chrome využívá celou plochu okna a při změně velikosti překreslí obsah v novém rozlišení. SVG pocházejí z dodaného návrhu, písmo [Inter](https://github.com/google/fonts/tree/main/ofl/inter) má [licenci OFL](crates/tv-ui/ui/fonts/OFL.txt). Pro kontrolní snímky do `target/` spusť ve WSLg `cargo test -p tv-ui render_design -- --ignored`.

Totéž z terminálu v kořeni projektu

```bash
export CARGO_TARGET_DIR="$HOME/.cache/pc-tv-port/target"
cargo test --workspace --locked
bash scripts/dev.sh
```

Pro novou instalaci Ubuntu 24.04 použij stabilní [Rust přes rustup](https://rustup.rs/) a doinstaluj závislosti v Ubuntu.

```bash
sudo apt update
sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-0 libfontconfig1-dev libwayland-dev fonts-dejavu-core
sudo apt install --no-install-recommends libmpv-dev
rustup component add clippy rustfmt
```

[Google Chrome pro Linux](https://www.google.com/chrome/) se instaluje zvlášť z balíčku DEB pro Ubuntu nebo Debian. Chybějící aplikaci menu oznámí při pokusu o spuštění. Sestavení probíhá v linuxové mezipaměti, takže projekt může zůstat na disku Windows. Údaj o RAM patří distribuci WSL.

## Provozní podmínky

- Notebook je trvale na adaptéru. Baterie je nespolehlivá, při výpadku napájení nelze počítat s uložením rozdělané práce.
- Odhadem má alespoň 8 GB RAM. Přesný model notebooku, TV, grafiky a disku zatím neznáme.
- Základem bude minimální Debian bez běžné pracovní plochy. Vlastní prostředí a logiku ovládání napíšeme v Rustu. Aplikace třetích stran poběží jako běžné linuxové programy.
- Grafické menu a místní služba pro telefony poběží odděleně. Restart menu zachová spojení s telefony. První verze nabídne předinstalované aplikace. Instalaci dalších aplikací přímo z menu odkládáme.
- První rozhraní bude svislý seznam tlačítek s viditelně označenou volbou. Dlaždice a vizuální úpravy přijdou později.

## Funkční požadavky

| ID | Požadavek | Jak poznáme splnění |
|---|---|---|
| F01 | Jeden místní účet s možností správy a automatickým přihlášením | Po zapnutí a restartu je na TV rovnou menu. Probuzení obnoví poslední aplikaci bez zámku či výběru uživatele. PIN se týká jen telefonu. |
| F02 | Provoz na napájení se zavřeným víkem | TV přes HDMI zůstane funkční. Zavření víka samo nezamkne ani neuspí systém. Interní displej zůstane zhasnutý. |
| F03 | Úsporný režim při nečinnosti | Výchozí prodleva je 15 minut. Vlastní dobu v hodinách, minutách a sekundách nebo volbu „Nikdy“ si systém pamatuje i po restartu. Přehrávání včetně Chromu, promítání fotek a přenos souborů brání automatickému uspání. |
| F04 | Probuzení se zavřeným víkem | Přednost má výběr HDMI vstupu na TV, pokud ho sestava rozpozná a umí se probudit. Jinak musí stačit kliknutí myší. Obě cesty hodnotíme zvlášť. |
| F05 | Ovladač TV podle vestavěné podpory HDMI-CEC | Využijeme dostupné šipky, OK, Zpět, Domů a Play/Pause. Hlasitost ovladačem řídí TV. Bez CEC použijeme myš a telefon, bez externího CEC adaptéru. |
| F06 | Domovská obrazovka a souběh aplikací | Na TV je jedna aplikace přes celou obrazovku. Domů otevře menu se spuštěnými aplikacemi. Výběr běžící aplikace obnoví její okno. Zpět vrátí uživatele o krok. Ukončit aplikaci zavře. V cílové podobě budou v menu velké dlaždice čitelné z pohovky. |
| F07 | Nastavení | Uživatel změní hlasitost, výstup zvuku a čas do uspání. Výchozí výstup je HDMI, později má přednost uložená ruční volba. Při ztrátě výstupu zvuk ztichne do jeho návratu nebo ruční volby jiného zařízení. V cílovém UI lze měnit i pozadí a barvy. |
| F08 | Google Chrome | Otevře se skutečný Google Chrome, lze vyhledávat, psát a vrátit se do menu. |
| F09 | Video | Otevření ze správce souborů, pauza, pokračování a ukončení. Plynulé Full HD 1080p pro MP4 a MKV (H.264/AAC) a YouTube v Chromu. Podpora externích titulků SRT. |
| F10 | Fotografie a prezentace fotek | JPEG, PNG a WebP. Předchozí a další snímek, spuštění a zastavení promítání složky. Výchozí interval 5 s, řazení podle názvu a opakování. Lze změnit interval a zapnout náhodné pořadí. PPTX a PDF odkládáme. |
| F11 | Správce souborů | Místní složky, USB flash disky a externí disky. Navigace, vícenásobný výběr, přetažení, kopírování, vyjmutí a vložení. Při shodě názvů přeskočit, přejmenovat nebo potvrdit nahrazení. Mazání vyžaduje potvrzení. Síťová úložiště odkládáme. |
| F12 | Párování telefonu | Na domácí Wi-Fi lze otevřít stálou adresu z QR kódu na TV nebo zadat zobrazenou IP a port. Prohlížeč si po zadání jednorázového šestimístného PINu z TV zapamatuje přístup. Ten lze jednotlivě odebrat. Ovladač funguje bez internetu a instalace aplikace. V první verzi stačí dostupnost po probuzení. |
| F13 | Režimy telefonu | Touchpad s kliknutím, směrová tlačítka a dva režimy klávesnice. Výchozí režim **Živě** ihned promítne každý znak, smazání i úpravu do vybraného pole na TV včetně Chromu. **Odeslat celý text** ponechá koncept na telefonu až do odeslání a vloží ho najednou. Každý telefon si pamatuje vlastní volbu. Před převzetím živé editace stejného pole dostane druhý telefon upozornění. Ostatní povely zůstávají dostupné. Náhled obrazovky je volitelný. |
| F15 | Více telefonů | Spárované telefony současně ovládají společný kurzor a aktivní okno. Box zpracuje povely v pořadí přijetí. V nastavení je název a stav každého telefonu. Odebrání přístupu nebo odpojení jednoho neovlivní ostatní. |
| F16 | Správa RAM | Při využití RAM nad 75 % zobrazit na TV upozornění se seznamem nejméně aktivních aplikací a 30sekundovým odpočtem. Po vypršení automaticky zavřít nejméně aktivní aplikace. Během odpočtu lze zásah zrušit, ručně vybrat aplikace k zavření nebo zavřít všechny uživatelské aplikace. |
| F17 | Zotavení po pádu | Po pádu aplikace zobrazit menu. Pokud spadne menu, obnovit ho automaticky. Při opakovaných pádech zastavit smyčku restartů. |
| F18 | Aktualizace | Dostupnost kontrolovat automaticky. Instalovat až po potvrzení uživatelem, bez samovolného restartu. |
| F19 | Zapnutí bez otevření víka | Po řádném vypnutí má stačit odpojit a znovu připojit napájecí adaptér. Také po výpadku proudu má notebook sám nastartovat. Obě situace závisí na firmwaru a ověříme je zvlášť. Pokud připojení adaptéru notebook nezapne, výchozí akcí bude spánek. Před úplným vypnutím upozorníme na možné ruční zapnutí. |

### Postup při vysokém využití RAM (F16)

- Použijeme dostupnou paměť Linuxu včetně uvolnitelné části mezipaměti. Při poklesu na 75 % nebo méně odpočet skončí bez zásahu.
- Po odpočtu postupně žádáme o zavření aplikací na pozadí od nejdéle nepoužité. Po každé přeměříme RAM. Automaticky vynecháme aktivní aplikaci, přehrávání i přenosy souborů.
- Ruční výběr zastaví odpočet. Po zrušení upozornění se při trvajícím překročení limitu může objevit další nejdříve za 5 minut.
- I při volbě „Zavřít všechny“ dostane uživatel možnost reagovat na výzvu k uložení práce. Aplikace násilně neukončujeme.

### Pravidla uspávání a návratu (F01, F03, F04)

- Po pauze nebo dokončení poslední úlohy bránící uspání začne běžet celý nastavený interval. Pozastavené video po probuzení zůstane na stejném místě, dokud uživatel nepokračuje.
- Posledních 30 sekund se zobrazuje odpočet. Jakýkoliv uživatelský vstup ho zruší. Při kratší prodlevě se odpočet nezobrazuje.
- Při spolehlivě zjištěném vypnutí TV nebo přepnutí na jiný vstup se média pozastaví. Dál platí běžná pravidla uspávání.
- Odchod na Domů nebo do jiné aplikace pozastaví video. Přehrávání pokračuje až na pokyn uživatele.
- Otevřený ovladač v telefonu nebrání spánku. Automatické obnovení spojení na pozadí se nepočítá jako aktivita. Nové načtení stránky je samostatná akce podle F14.

### Pozdější rozšíření

**F14 · Probuzení z telefonu.** Po uspání notebooku se na otevřené stránce ovladače zobrazí velké kulaté tlačítko **Probudit**. Otevření adresy nebo opětovné načtení stránky automaticky vyvolá stejnou akci jako stisk tlačítka. Po úspěchu se obnoví ovladač. Již běžící notebook zůstane zapnutý. Probuzení samo neuděluje oprávnění k ovládání. Vyzkoušíme už při testu hardwaru. Pokud to sestava neumí, pro první verzi stačí probuzení myší. Zapnutí po úplném vypnutí řeší F19.

## Nefunkční požadavky

| ID | Cíl | Ověření |
|---|---|---|
| N01 | Probuzení za 1–3 s nebo rychleji | Od potvrzení vstupu HDMI po první viditelnou reakci na povel. Při náhradní cestě měřit i čas od kliknutí. |
| N02 | Zapnutí z vypnutého stavu za 3–5 s nebo rychleji | Od připojení adaptéru po ovladatelné menu na již zapnuté TV. Zahrnout firmware notebooku. Čas od stisku vypínače měřit zvlášť pro srovnání. |
| N03 | Restart za 3–5 s nebo rychleji | Od potvrzení restartu po ovladatelné menu, včetně ukončení původní relace. |
| N04 | Nízký příkon při nečinnosti | Změřit průměrný příkon notebooku včetně adaptéru v zásuvce. Z dostupných režimů zvolit nejúspornější se spolehlivým probuzením do 3 s. |
| N05 | Jednoduché ovládání na dálku | Vždy je vidět vybraná položka. Základní menu jde projít bez přesného míření kurzorem. |
| N06 | Soukromé ovládání | Ovládání je dostupné jen v určené místní síti. Bez platného spárování nesmí telefon odesílat vstupy. Po chybném PINu se ovládání nezpřístupní. |

Probuzení do 3 s má přednost před úsporou energie. U zapnutí a restartu zůstává cíl 5 s, překročení kvůli firmwaru nebrání prvnímu vydání. Na konkrétní sestavě zatím neproběhlo měření. RAM a CPU budeme sledovat při startu, v menu a při přehrávání. Hranice 75 % RAM spouští postup F16.
