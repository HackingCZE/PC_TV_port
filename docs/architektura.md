# Jak vyvíjet TV box bez opakované instalace

[Požadavky](../README.md) · [Plán a otevřené otázky](plan.md)

**Etapa 0.** Základ tvoří dva programy v Rustu, menu a služba, a sdílená knihovna. [Rychlé spuštění](../README.md#spuštění-ve-vs-code-a-wsl-2) používá VS Code ve WSL 2.

## Vývoj a ověření ve třech prostředích

1. **VS Code + WSL 2** — editor běží ve Windows, [rozšíření WSL](https://code.visualstudio.com/docs/remote/wsl) spouští linuxové nástroje ve zvolené distribuci. Rust a Cargo potřebujeme i uvnitř distribuce. [WSLg](https://learn.microsoft.com/en-us/windows/wsl/tutorials/gui-apps) zobrazí okno Slintu na ploše Windows. Ve WSL vybírá Slint při sestavení s podporou obou protokolů X11 přes XWayland. Důvodem jsou pády Westonu při práci s oknem přes Wayland. Tady vyvíjíme pravidla, službu, menu a jejich komunikaci. Vlastní přihlášení a správu celé grafické relace ověříme až ve VM.
2. **Debian ve VirtualBoxu** — po průchodu testů ve WSL spustíme instalaci z ISO na čistý virtuální disk. Ověříme start bez instalačního média, chování celé relace a správu paměti. Pro opakované zkoušky si ponecháme nainstalovaný systém a snímek výchozího stavu.
3. **Notebook s TV** — nejdřív z USB bez zásahu do Windows. Teprve tady lze posoudit HDMI, ovladač TV, probouzení, napájení a rychlost videa na cílovém hardwaru.

## Od úpravy k výsledku

| Co měním | Kde výsledek uvidím | Co se musí zopakovat |
|---|---|---|
| Barvu, rozložení, popisek nebo velikost tlačítka | Okno linuxové aplikace přes WSLg | Uložit soubor `.slint`. Zapnutý živý náhled načte změnu. |
| Pravidla pro RAM, nečinnost nebo výběr aplikace | Rychlé testy bez grafiky ve WSL 2 | Spustit cílený test. Po změně Rustu znovu sestavit a spustit dotčený program. |
| Přepínání oken v Chromu, službu nebo zvuk | Jednou nainstalovaný Debian ve VirtualBoxu | Synchronizovat zdroje, sestavit linuxovou verzi ve VM, restartovat změněný proces. Ponechat uložené výsledky kompilace. |
| Probuzení, HDMI, teplotu či výkon videa | Notebook se zavřeným víkem | Na běžící Debian přenést kompatibilní linuxový program a restartovat jen jej. Pro test startu nebo změnu jádra je nutný restart systému. |
| Obsah distribuce a start z čistého média | Nová VM nebo testovací USB | Sestavit a ověřit obraz při vydání nebo při ověřování změny samotného obrazu. |

[Slint Live Preview](https://docs.slint.dev/latest/docs/slint/guide/tooling/live-preview/) umí zachovat napojení na běžící Rust. Přejmenování vlastnosti nebo události používané Rustem může vyžadovat nový překlad. Náhled zapneme jen pro vývoj. [Cargo](https://doc.rust-lang.org/cargo/reference/profiles.html#incremental) umí při dalším překladu využít dřívější výsledky. První sestavení se závislostmi proto měříme zvlášť.

### Jak vyzkoušíme RAM bez samostatného simulátoru

**Ve WSL 2** dostane stejná funkce jako v ostrém provozu hodnoty paměti, čas a seznam aplikací jako vstup. Test jí například předá 75,1 % v čase 0, 29 a 30 sekund. Ověříme výsledek okamžitě bez čekání, plnění paměti nebo ukončování procesů. V menu můžeme zobrazit skutečné využití paměti WSL. Při vývoji nebudeme automaticky zavírat procesy hostitele ani vývojové distribuce.

**Ve VirtualBoxu** přidělíme RAM jen testovacímu Debianu pomocí [Base Memory](https://docs.oracle.com/en/virtualization/virtualbox/7.2/user/working-with-vms.html). Například při 2 GiB a hlášeném `MemTotal` přesně 2 GiB začne odpočet při `MemAvailable` pod 512 MiB. Rozhodují skutečná čísla z hostovaného Debianu. Samotné snížení RAM překročení hranice nezaručí. Teprve řízeným spuštěním testovacích aplikací ověříme odpočet a jejich postupné zavírání. Globální [limit paměti WSL 2](https://learn.microsoft.com/en-us/windows/wsl/wsl-config) by ovlivnil i jiné distribuce.

Pro běžnou práci použij `bash scripts/dev.sh`. Pro samostatný vývoj vzhledu spusť službu a menu ve dvou linuxových terminálech VS Code. Při prvním zapnutí živého náhledu se přeloží další závislosti.

```bash
cargo test -p tv-core memory
cargo run -p tv-service
SLINT_LIVE_PREVIEW=1 cargo run -p tv-ui --features slint/live-preview
```

### Co budeme měřit

- **Délka vývoje** — první sestavení, opakovaný překlad po jedné změně v Rustu a čas od uložení vzhledu do překreslení. [Cargo build --timings](https://doc.rust-lang.org/cargo/commands/cargo-build.html#option-cargo-build---timings) ukáže čas překladu jednotlivých balíčků. Nezahrnuje dobu do zobrazení okna.
- **Odezva aplikace** — od příjmu povelu přes změnu stavu po zobrazení výsledku. Zvlášť měřit telefon a místní vstup. Zapsat prostřední a nejhorší hodnotu z opakování.
- **Výkon notebooku** — paměť, CPU, snímky videa, příkon a probuzení měřit na cílové sestavě v optimalizovaném sestavení bez živého náhledu. [Protokol zkoušek](plan.md#protokol-měření) rozlišuje časy jednotlivých scénářů.

## Kde má být které rozhodnutí

**MVC** rozlišuje model, zobrazení a zpracování vstupu v kontroléru. **MVVM** přidává mezi zobrazení a model vrstvu ViewModel, která připravuje stav obrazovky a zpřístupňuje uživatelské akce. Pro menu doporučuji jednoduchou variantu MVVM. Řízení paměti, spánku ani procesů do ViewModelu nepatří.

Schválený [Cargo workspace](https://doc.rust-lang.org/cargo/reference/workspaces.html) obsahuje dva spustitelné programy a jednu knihovnu. Složky přidáme až s první funkcí, která je potřebuje.

```text
Cargo.toml
crates/
  tv-core/                   pravidla a sdílené typy v čistém Rustu
    src/memory.rs            rozhodnutí, které aplikace lze zavřít
    src/protocol.rs          místní přenos paměti a povelů aplikací
  tv-service/                běžící služba, vlastník skutečného stavu
    src/linux.rs             načítání údajů z /proc/meminfo
    src/apps.rs              spouštění povolených programů
    src/main.rs              obsluha místního spojení
  tv-ui/                     aplikace zobrazovaná na TV
    src/view_model.rs        stav obrazovky a akce bez typů Slintu
    locales/*.json           texty podle ID a názvy jazyků
    src/i18n.rs              načtení překladů a volba jazyka
    src/chrome.rs            proces Chrome, přenos obrazu a vstupů
    src/device.rs            měření zátěže a výpis procesů
    src/media/               soubory, fotografie a přehrávání videa
    src/main.rs              propojení se Slintem a službou
    ui/                      vzhled v souborech .slint
```

Menu komunikuje se službou přes místní unixový socket `pc-tv-port.<uid>.v2` v abstraktním jmenném prostoru Linuxu. Obě strany kontrolují totožnost uživatele protistrany. Každé spojení přenese jeden požadavek s jednobajtovým kódem a jednu odpověď.

- Povel 0 vrací celkovou a dostupnou RAM v KiB jako dvě čísla `u64` v pořadí little-endian. Menu se dotazuje každou sekundu. Spojení se po restartu služby obnoví samo.
- Povel 5 vrací stav čtyř dlaždic. Služba zachovává povely 1 a 6 pro externí Chrome kvůli kompatibilitě. Menu je nepoužívá. Staré povely 2 až 4 vracejí stav nedostupnosti.

Modul `tv-ui/src/media` drží historii složek, výběr a přehrávání. Prohlížeč a přehrávač využívají stejný `MenuWindow`. Čtení adresářů a dekódování obrázků probíhá mimo vlákno Slintu. Video dekóduje libmpv v režimu softwarového vykreslování. Na překreslení čeká nejvýše jeden snímek RGB. Po odchodu z přehrávače se uzavře řídicí kanál, vlákno uvolní vykreslovací kontext a pak přehrávač. Výkon na konkrétním notebooku ještě vyžaduje měření.

Slint čte texty přes `Ui.t(id)`. Vazba na index jazyka obnoví otevřenou obrazovku po změně. Rust čte stejné klíče přes `i18n::t`. Pracovní vlákna dostávají jazyk při otevření aplikace nebo požadavku na data. Ukládá se kód jazyka, takže změna pořadí jazyků nezmění volbu uživatele.

Modul `chrome` spouští běžný Chrome se samostatným profilem na privátním virtuálním displeji Xvfb. RandR nastavuje rozlišení podle fyzických pixelů okna PC TV až do 4096 × 2304. Při tažení se rozlišení mění nejvýše jednou za 100 ms. Chrome po změně překreslí stránku a XTEST používá stejné rozměry pro polohu myši. Číslo virtuálního displeje je mimo rozsah běžných displejů, aby jeho abstraktní socket nezastínil displej WSLg `:0`. Při pádu rodiče dostane Xvfb od Linuxu signál SIGTERM. Zprávy `_NET_WM_STATE_FULLSCREEN` z aktivního okna Chromu řídí viditelnost ikony PC TV. Xvfb přijímá lokální připojení přes abstraktní unixový socket s dočasným autorizačním souborem. TCP je vypnuté. Vstupy předává XTEST. Po oznámení změny přes XDamage převezme pracovní vlákno obraz včetně všech nabídek a předá poslední snímek Slintu. Domů pozastaví vlastní skupinu procesů Chromu pomocí SIGSTOP a pracovní vlákno přestane snímat obraz. Obnovení nebo ukončení ji nejprve probudí přes SIGCONT. Přenos snímků má režii, zejména u videa.

Na privátním displeji PC TV zachytává `MapRequest` oken Chromu s rolí `browser` nebo `pop-up`. První hlavní okno zobrazí hned. Další čeká na volbu uživatele ve Slintu a souběžné žádosti se odmítnou. Chrome DevTools pozastaví nové stránky. PC TV rozlišuje samostatné okno a kartu podle odpovědi `Browser.getWindowForTarget`. Po první stránce získá automatický souhlas jen prázdná karta Chromu bez otevírající stránky ve známém okně. Kontrola probíhá pro všechny weby bez procházení odkazů v DOM. Při zamítnutí PC TV zastaví navigaci, uvolní původní stránku a zavře konkrétní kartu podle `targetId` nebo okno podle X11 ID. Potvrzení neslouží jako síťový filtr.

Modul `chrome/focus.rs` přes zděděné roury Chrome DevTools registruje lokální skript `focus.js` v izolovaném kontextu jednotlivých karet. Neotevírá žádný síťový port. Skript zvýrazňuje vybraný prvek a sleduje aktivní položku našeptávače. Rámeček kreslí jako samostatnou vrstvu pomocí HTML Popover API, takže ho neořízne kontejner karty. Vrstva nepřebírá vstup. Při posunu nebo změně rozložení se její poloha přepočítá. Po Esc a první svislé šipce hledá viditelný ovládací prvek nad nebo pod vyhledáváním podle rozložení stránky. Pokud ho nenajde, ponechá Chromu zpracování Tab nebo Shift+Tab. Skript nečte hodnoty formulářových polí.

Panel Zařízení žádá o vzorky jen po dobu zobrazení. Pracovní vlákno čte `/proc`, využití souborového systému `/` a podle dostupnosti NVIDIA NVML nebo `gpu_busy_percent` z DRM. Podíl CPU vychází z rozdílu dvou vzorků vůči součtu časů všech jader. V grafu RAM odhadujeme paměť aplikací podle `AnonPages` a část jádra součtem `SUnreclaim`, `KernelStack` a `PageTables`. Zbytek obsazené paměti patří do ostatních, dostupnou část udává `MemAvailable`. RSS jednotlivých procesů může opakovaně zahrnovat sdílené stránky.

| Příklad s RAM | Odpovědnost |
|---|---|
| Linux hlásí 81 % a poslední použití aplikací | Služba načte údaje a dodá je pravidlům. |
| Překročení 75 %, výběr kandidátů, lhůta 30 s | Knihovna rozhodne podle předaných údajů a času. Služba hlídá termín i při restartu menu. |
| Text „Za 12 s se zavře Chrome“, seznam a dostupné akce | ViewModel připraví data pro obrazovku. |
| Velikost tlačítka Zrušit, barva a zvýraznění | Slint zobrazí stav a předá stisk. Služba vyhodnotí zrušení. |

## Co bude stát výměna technologií

| Změna | Co zůstane | Co upravit a znovu ověřit |
|---|---|---|
| Slint za jinou knihovnu UI | Služba, pravidla, zprávy a ViewModel bez závislosti na Slintu | Přepsat vizuální komponenty, propojení akcí, práci s fokusem a případné animace. |
| Jiný kompozitor pro Wayland | Zpravidla vzhled a většina služby | Spuštění relace, zkratky, aktivace a zavírání oken, předání vstupu z telefonu a návrat z Chromu. |
| Přechod z Waylandu na X11 | Pravidla a pravděpodobně většina Slint UI | Přizpůsobit správu oken, vstup, displeje a integraci aplikací. Opakovat testy celé relace. |

[Wayland](https://wayland.freedesktop.org/architecture.html) je protokol. Konkrétní kompozitor spravuje zobrazení oken a vstup. [Slint přes Winit](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/) podporuje Windows, Wayland i X11. To usnadňuje přenos samotného menu. Ovládání cizích oken vyžaduje samostatnou zkoušku.

**Kontrola oddělení** — testy pravidel musí projít bez Slintu a grafické relace. Změna prahu RAM nesmí vyžadovat editaci souboru vzhledu. Změna vzhledu nesmí vyžadovat přestavbu služby.

## Co dokládají odborné práce

| Studie | Zjištění a omezení | Důsledek pro projekt |
|---|---|---|
| [Parnas, 1972, Communications of the ACM](https://doi.org/10.1145/361598.361623) | Na příkladu porovnává dva způsoby dělení programu. Doporučuje skrýt rozhodnutí, která se mohou měnit. Jde o návrhový argument. | Držet závislosti na Slintu a správci oken v konkrétních modulech. |
| [Kouroshfar a kol., 2015, MSR](https://seal.ics.uci.edu/publications/2015MSR.pdf) | V historii zkoumaných projektů změny přes hranice modulů více souvisely s chybami než změny uvnitř modulu. Korelace sama nedokazuje příčinu. | Sledovat, zda jednoduchá úprava pravidelně nutí měnit mnoho částí současně. |
| [Verdecchia, Malavolta a Lago, 2019, IEEE ICSA](https://doi.org/10.1109/ICSA.2019.00023) | Syntéza literatury a zkušeností s architekturou aplikací pro Android. Zahrnuje doporučení pro oddělení prezentace a práce se stavem. | Jeden vlastník stavu ve službě a snadno testovatelná příprava obrazovky. |
| [Wilson, Wedyan a Omari, 2022, IEEE IDSTA](https://doi.org/10.1109/IDSTA55301.2022.9923083) | V malé ukázce C# vyšlo MVVM lépe u části metrik včetně pokrytí testy. Čtyři testy na variantu a jediný příklad nestačí k obecnému závěru pro Rust. | Volbu MVVM ověřit konkrétní změnou menu i testem bez grafiky. |

Žádná z těchto studií neurčuje nejlepší počet balíčků pro tento TV box. Navržené tři balíčky odpovídají dvěma schváleným programům a jejich společným pravidlům.
