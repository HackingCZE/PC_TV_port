# Plán realizace a otevřená rozhodnutí

[Zpět na požadavky](../README.md) · [Architektura, studie a postup vývoje](architektura.md)

**První etapa je schválená.** Začínáme přípravou VS Code, Ubuntu ve WSL 2 a strukturou projektu podle Q47–Q52. Další etapy navazují na výsledky testů.

## Proč začít u televizoru

Počítač může vidět připojený displej, i když divák sleduje jiný vstup. [HDMI-CEC](https://www.kernel.org/doc/html/latest/userspace-api/media/cec/cec-intro.html) umožňuje TV a připojeným zařízením posílat povely. Ověříme tři nezávislé schopnosti sestavy.

1. Dostane zapnutý notebook rozlišitelnou zprávu, když uživatel vybere jeho HDMI?
2. Která tlačítka ovladače předá TV notebooku?
3. Vyvolá vybraný vstup probuzení i v době, kdy žádný náš program neběží?

Použijeme jen vestavěné CEC. Samotná podpora CEC nezaručuje probuzení. Při [uspání](https://docs.kernel.org/admin-guide/pm/sleep-states.html) se běh aplikací pozastaví. Probuzení musí zvládnout hardware, firmware a ovladač zařízení. U myši záleží i na [podpoře probuzení přes USB](https://docs.kernel.org/driver-api/usb/power-management.html#what-is-remote-wakeup) na konkrétním portu.

Reakci na víko lze nastavit v [systemd-logind](https://manpages.debian.org/trixie/systemd/logind.conf.5.en.html). Samostatně vyřešíme výběr displeje, zámek relace a časovač nečinnosti. BIOS budeme řešit podle výsledku testu. Před trvalým provozem ověříme stav baterie a chlazení se zavřeným víkem.

## Strom rozhodnutí

### Kolo 1 · Potvrzeno 14. 12. 2026

| Větev | Rozhodnutí | Další krok |
|---|---|---|
| Q1 · Probuzení | Při konfliktu času a spotřeby dát přednost spolehlivému probuzení do 3 s | → přípustné režimy spánku, limit příkonu, chování při nesplnění |
| Q2 · Zapnutí a restart | Měřit každý zvlášť. Ponechat 5 s jako cíl, delší start kvůli firmwaru neblokuje první verzi | → hranice pro vydání, optimalizace startu |
| Q3 · Příslušenství | Bez externího CEC adaptéru. Pokud vestavěné CEC chybí, probouzet myší a ovládat myší nebo telefonem | → ověřit kliknutí se zavřeným víkem, F14 do budoucna |
| Q4 · Nečinnost | Výchozích 15 minut, uživatel může zadat libovolnou vlastní dobu. Přehrávání včetně Chromu, promítání a přenos souborů brání uspání | → pauza, vypnutí TV, přepnutí jinam, odpočet |
| Q5 · Návrat | Po probuzení obnovit poslední aplikaci. Po zapnutí a restartu zobrazit menu | → chování videa, ztráta HDMI a výpadek napájení |
| Q6 · Ovladač TV | Cílit na šipky, OK, Zpět, Domů a přehrávání/pauzu. Hlasitost ovladačem ponechat TV | → mapování skutečně předaných kláves, náhrady, chování v Chromu |
| Q7 · Síť | Telefon i notebook na existující domácí Wi-Fi. Ovladač v prohlížeči na stálé místní adrese, bez internetu | → adresa a port, párování, platnost PINu, více telefonů |
| Q8 · Telefon ve spánku | V první verzi stačí ovládat probuzený box. Probuzení otevřením adresy ovladače vyzkoušíme při testu hardwaru podle Q39 | → F14, ověření síťového probuzení |
| Q9 · Soubory | V první verzi místní uživatelské složky a USB disky | → formáty disků, síťová úložiště, konflikty názvů, mazání a odpojení |
| Q10 · Video | Začít s Full HD 1080p, místním MP4/H.264 se zvukem AAC a YouTube v Chromu | → další kodeky, titulky, rozlišení, placené služby |
| Q11 · Prezentace | V první verzi automatické promítání fotek. PPTX a PDF odložit | → formáty, pořadí snímků, intervaly, případný kancelářský prohlížeč |
| Q12 · Zvuk | Při prvním připojení preferovat HDMI, následně si pamatovat ruční volbu | → chování při ztrátě výstupu, návrat HDMI a Bluetooth |

### Kolo 2 · Potvrzeno 14. 12. 2026

| Navazuje na | Otázka | Rozhodnutí |
|---|---|---|
| Q4 | Q13 · Časovač | Vlastní čas v hodinách, minutách a sekundách, možnost vypnout automatické uspávání. Volbu uložit i po restartu. |
| Q4, Q5 | Q14 · Pauza | Po pauze nebo skončení poslední aktivní úlohy počítat celý interval od začátku. Po probuzení ponechat video na pauze. |
| Q4 | Q15 · Varování | Posledních 30 s před uspáním zobrazit odpočet, vstupem ho zrušit. U kratších intervalů upozornění vynechat. |
| Q3, Q4 | Q16 · Odchod z HDMI | Při spolehlivě zjištěném vypnutí TV nebo změně vstupu pozastavit média a použít běžný časovač. Jinak změnu neodhadovat. |
| Q5, Q6 | Q17 · Navigace | Domů zobrazí menu bez zavření aplikace, Zpět se vrátí o krok. Nabídnout samostatné ukončení aplikace. |
| Q12 | Q18 · Nedostupný výstup | Ztišit zvuk až do návratu zařízení nebo ruční volby jiného výstupu, aby se nerozezněly reproduktory notebooku. |
| Q7, Q8 | Q19 · Adresa | Jedna místní adresa, na TV také QR kód a záložní IP s portem. |
| Q7 | Q20 · PIN | Jednorázový šestimístný PIN na TV, zapamatování spárovaného prohlížeče, možnost odebrat přístup. |
| Q7 | Q21 · Více telefonů | Více spárovaných telefonů může současně ovládat systém bez předávání řízení (F15). |
| Q9 | Q22 · Soubory | Při shodě názvů nabídnout přeskočení, přejmenování nebo potvrzené nahrazení. Mazání potvrzovat. |
| Q10, Q11 | Q23 · Rozsah médií | Pro první verzi navíc MKV s H.264, externí titulky SRT a fotky JPEG, PNG a WebP. |
| Q11 | Q24 · Promítání | Výchozí interval 5 s, pořadí podle názvu, opakování. Interval i náhodné pořadí lze nastavit. |
| Q2 | Q25 · Nasazení | Po vývoji ve WSL 2 ověřit instalaci ve VirtualBoxu a pak start z USB bez zásahu do Windows na notebooku. O trvalé instalaci rozhodnout po výsledcích. |

### Kolo 3 · Potvrzeno 14. 12. 2026

| Navazuje na | Otázka | Rozhodnutí |
|---|---|---|
| Q21 | Q26 · Společný kurzor | Všechny telefony ovládají stejný kurzor a aktivní okno. Box zpracuje povely v pořadí přijetí. |
| Q21 | Q27 · Psaní | Dva režimy. Živé psaní okamžitě přenáší každý znak, smazání a změnu ve vybraném poli. Druhý režim odešle celý připravený text najednou. |
| Q20, Q21 | Q28 · Přehled přístupu | U každého telefonu zobrazit vlastní název, stav připojení a možnost okamžitě odebrat jen jeho přístup. |
| Q13, Q21 | Q29 · Aktivita telefonu | Nečinná stránka nebrání uspání. Po uspání nabídne velké kulaté tlačítko pro probuzení. Při načtení stránky se stejná akce spustí automaticky. Viz F14. |
| Q17 | Q30 · Přepínání a RAM | Jedna aplikace přes celou obrazovku. Menu ukáže spuštěné aplikace a opětovná volba obnoví okno. Nad 75 % RAM začne 30s odpočet do zavření nejméně aktivních aplikací. Volby Zrušit, Vybrat ručně a Zavřít všechny. Viz F16. |
| Q14, Q17 | Q31 · Média na pozadí | Při odchodu z videa na Domů nebo do jiné aplikace video pozastavit. Pokračovat ručně. |
| Q17, Q23 | Q32 · Aplikace | V první verzi dodat ověřenou sadu aplikací. Instalaci dalších aplikací přímo z menu odložit. |
| Q17, Q21 | Q33 · Architektura | Oddělit grafické menu v Rustu od místní služby pro telefony, aby restart menu nerušil jejich spojení. |
| Q17, Q25 | Q34 · Zotavení | Po pádu aplikace zobrazit menu. Po pádu menu ho automaticky obnovit, při opakovaném selhání zastavit smyčku restartů. |
| Q25 | Q35 · Aktualizace | Dostupnost kontrolovat automaticky. Instalovat po potvrzení uživatelem, bez samovolného restartu. |
| Q25 | Q36 · Výpadek napájení | Po návratu proudu preferovat automatické zapnutí, pokud ho firmware nabízí. Jinak počítat s ručním zapnutím. |

### Kolo 4 · Potvrzené chování a upřesnění vývoje

| Navazuje na | Otázka | Rozhodnutí |
|---|---|---|
| Q27 | Q37 · Výchozí klávesnice | Začít v režimu Živě a na každém telefonu si pamatovat poslední volbu. |
| Q26, Q27 | Q38 · Souběžné úpravy | Během živého psaní upozornit druhý telefon před převzetím editace téhož pole. Ostatní povely zůstanou dostupné. |
| Q8, Q29 | Q39 · Priorita probuzení | Zkusit probuzení z telefonu už při testu hardwaru. Pokud to sestava neumí, vydat první verzi s probuzením myší. |
| Q29, Q36 | Q40 · Úplné vypnutí | Po řádném vypnutí odpojit a znovu připojit napájecí adaptér. Notebook má nastartovat bez otevření víka a stisku vypínače. Závisí na firmwaru. |
| Q30 | Q41 · Měření RAM | Použít dostupnou paměť Linuxu. Po návratu na 75 % nebo méně odpočet automaticky zrušit. |
| Q30 | Q42 · Pořadí zavírání | Zavřít nejdéle nepoužitou aplikaci na pozadí, přeměřit RAM a pokračovat jen nad 75 %. Vynechat aktivní okno, přehrávání a přenosy souborů. |
| Q30, Q34 | Q43 · Neuložená práce | Žádat běžné zavření, nevynucovat ukončení. Výzvu k uložení předat uživateli i při volbě Zavřít všechny. |
| Q30 | Q44 · Ruční zásah | Výběr aplikací zastaví odpočet. Po zrušení upozornit znovu nejdříve za 5 minut, pokud využití zůstává vysoké. |
| Q32, Q33 | Q45 · První prototyp | Rust UI a služba v jednom Cargo workspace, PipeWire s WirePlumberem a NetworkManager. Slint a Wayland bereme jako kandidáty pro prototyp. Náklady výměny popisuje [architektura](architektura.md). |
| Q25, Q33 | Q46 · Testovací obraz | Cílem zůstává opakovatelně sestavitelné živé ISO pro VirtualBox a USB. Při vývoji chceme rychle překládat, spouštět a měřit změny bez přepisování média. Konkrétní postup navrhuje Q47. |

### Kolo 5 · Vývoj a testování

| Navazuje na | Otázka | Rozhodnutí |
|---|---|---|
| Q25, Q46 | Q47 · Každodenní vývoj | Vyvíjet přes VS Code ve WSL 2. Po ověření aplikací a pravidel přejít k instalaci a testu celého systému ve VirtualBoxu. Potom ověřit cílový hardware. |
| Q33, Q45 | Q48 · Struktura | Tři balíčky v jednom Cargo workspace. Sdílená pravidla v tv-core, běžící stav a integrace v tv-service, jednoduché MVVM v tv-ui. |
| Q30, Q45 | Q49 · RAM | Samostatný simulátor zatím vynechat. Ve WSL 2 ověřit pravidla jednotkovými testy. Ve VirtualBoxu přidělit omezenou RAM testovacímu Debianu a ověřit skutečné chování. |
| Q40 | Q50 · Provoz bez otevření víka | Pokud chybí zapnutí připojením adaptéru, pro běžné používání nabídnout jako výchozí akci spánek. Úplné vypnutí ponechat v nabídce s upozorněním. |

### Kolo 6 · Potvrzeno pro první etapu

| Navazuje na | Otázka | Rozhodnutí |
|---|---|---|
| Q47 | Q51 · Distribuce pro vývoj | Použít stávající Ubuntu 24.04 ve WSL 2 pro vývoj a testy. Pro cílový Debian sestavit a ověřit programy přímo v Debianu. |
| Q46, Q47 | Q52 · První instalace ve VM | Začít běžným instalačním ISO Debianu a přidat naše programy opakovatelným postupem. Vlastní obraz sestavit po ověření této instalace a samostatně ho zkusit v čisté VM. |

Po testech zbývá vybrat konkrétní režim spánku, ověřit dostupná tlačítka ovladače a rozhodnout o případných odchylkách od časových cílů. Před finálním nasazením vyřešíme obnovu systému a rozsah finálního vzhledu.

### F19 · Zapnutí připojením adaptéru

U vypnutého počítače ještě Debian ani Rust neběží. Hledáme funkci firmwaru typu **Wake on AC**. Například [Dell Latitude 3120](https://www.dell.com/support/manuals/en-uk/latitude-11-3120-2-in-1-laptop/lat3120_sm/power-management?guid=guid-64342636-0550-4fe0-b456-f66831ec8bad&lang=en-us) nabízí zapnutí při zasunutí napájení i po řádném vypnutí. To nedokládá podporu na našem neidentifikovaném notebooku. Obnova po výpadku napájení sama tuto schopnost nepotvrzuje.

První zkouška proběhne po korektním vypnutí. Víko necháme zavřené, odpojíme a připojíme adaptér a ověříme zapnutí i obraz na TV. Odpojení adaptéru za chodu nepoužijeme jako způsob vypínání. Chování po skutečném výpadku zaznamenáme samostatně.

### F14 · Probuzení přes web

Otevřená stránka může i bez spojení ukázat tlačítko. Ztráta Wi-Fi sama nedokazuje uspání. Při novém načtení musí být stránka dostupná i přes spánek notebooku, nebo musí už síťový požadavek vyvolat probuzení. Pro uložení stránky v telefonu přes [service worker](https://developer.mozilla.org/en-US/docs/Web/API/Service_Worker_API) potřebujeme na domácí síti HTTPS. Uložená stránka sama probuzení nezajistí.

Ve spánku webová služba notebooku neběží. Otevření adresy v prohlížeči běžně neposílá zvláštní budicí paket. Nejprve ověříme, zda [Wake on Wireless LAN](https://wireless.docs.kernel.org/en/latest/en/users/documentation/wowlan.html) na dané kartě umí probudit notebook příchozím spojením na port ovladače. Pokud umí jen budicí paket, alternativou je již zapnutý domácí router s vhodnou službou. Ten by paket odeslal a po probuzení zpřístupnil ovladač. Žádné další zařízení zatím nepředpokládáme.

Zvlášť vyzkoušíme stisk tlačítka na otevřené stránce, její obnovení a nové otevření adresy po delším spánku. Ověříme dostupnost názvu, skutečné probuzení, načtení ovladače a odmítnutí povelů nespárovaného telefonu. Nečinný druhý telefon nesmí box ihned po uspání znovu probudit. Při ztrátě Wi-Fi a opakovaném načtení za běhu nesmí dojít k vypnutí. Pokud funkce nebude spolehlivá, zůstane probuzení myší.

### F16 · Hlídání paměti

Použijeme `100 × (1 − MemAvailable / MemTotal)` z [linuxového /proc/meminfo](https://docs.kernel.org/filesystems/proc.html). Zohlední i uvolnitelnou část mezipaměti. Přesně 75 % odpočet nespouští. Porovnáváme nezaokrouhlenou hodnotu. Při volbě „Zavřít všechny“ zůstanou menu, služba pro telefony a systémové procesy dostupné.

Odpočet se vztahuje na naši správu aplikací. Při náhlém vyčerpání paměti může [jádro Linuxu zasáhnout dřív](https://docs.kernel.org/admin-guide/sysctl/vm.html#oom-kill-allocating-task). Automatické ukončení aplikace kvůli RAM odlišíme od pádu, aby ji systém znovu nespustil.

## Navržené etapy po schválení

| Etapa | Práce | Podmínka dokončení |
|---|---|---|
| 0 · VS Code + WSL 2 | Založit workspace, spustit službu a jednoduché menu přes WSLg. Zobrazit aktuální využití paměti ve WSL. Ověřit [rychlost úprav a oddělení pravidel od vzhledu](architektura.md). | Testy tv-core projdou včetně časovače a hranice RAM. Menu přijme údaj ze služby, po změně vzhledu se překreslí. Zapsat dobu prvního a opakovaného překladu. |
| 1 · Instalace ve VirtualBoxu | Po průchodu etapy 0 nainstalovat Debian na čistý virtuální disk. Přidat náš software, jeden automaticky přihlášený účet, grafickou relaci, zvuk a síť. Uchovat VM pro další testy. | F01. Po odpojení instalačního ISO naběhne menu i po restartu bez zadávání hesla a bez připojení k síti. Na omezené RAM ověřit F16, až bude dostupná správa oken. |
| 2 · Ověření hardwaru | Spustit [Debian Live z USB](https://www.debian.org/CD/live/) bez zásahu do Windows. Zjistit modely, možnosti spánku, zapnutí připojením napájení, HDMI, CEC, Wi-Fi, síťové probuzení, zvuk, dekódování videa a [kompatibilitu Chromu](https://support.google.com/chrome/answer/95346?hl=en). | Záznam výsledků níže, včetně nefunkčních cest. Ověřit F02–F05, F14, F19 a N01 v rozsahu dostupného hardwaru. |
| 3 · První funkční průchod | V Rustu zobrazit tlačítka pod sebou. Zprovoznit spuštění a přepínání aplikací, návrat do menu, přepnutí zvuku, časovač, probouzení, hlídání RAM a zotavení po pádu. | F03–F08, F16, F17, N01, N04, N05. Celý průchod zopakovat bez otevření víka. |
| 4 · Média a soubory | Zapojit přehrávač, prohlížeč fotek a správce souborů. Před vlastním vývojem vyzkoušet existující programy s ovladačem. | F09–F11. Přehrát video a promítnout složku. Na testovacích souborech ověřit výběr, přesun a kopii, také přerušenou operaci bez ztráty zdroje. |
| 5 · Telefony | Přidat místní službu, QR kód, párování PINem, touchpad, tlačítka a psaní. Ověřit souběh i uvnitř cizích aplikací. | F12, F13, F15, N06. Vyzkoušet chybný i již použitý PIN, český text v Chromu, souběh dvou telefonů a opětovné spojení po spánku. |
| 6 · Cílové UI a nasazení | Doplnit dlaždice, vzhled, uložení voleb a ověření po restartu. Připravit aktualizace, instalaci a obnovu podle schválené varianty. | F18, F19. Ověřit potvrzení aktualizace i chování po návratu proudu. Projít požadavky první verze na TV z pohovky, změřit N02 a N03 na cílovém disku a zopakovat testy příkonu. |

Kandidáty jsou Slint pro UI, lehký kompozitor Wayland pro okna, PipeWire s WirePlumberem pro zvuk a NetworkManager pro síť. Před výběrem kompozitoru ověříme zejména návrat z celé obrazovky, přepínání oken a předávání vstupu z telefonu do Chromu.

## K pozdějšímu ověření · Hodiny při webovém videu

- Prozkoumat, jak u aktivní karty Chromu rozpoznat přehrávané video přes celou obrazovku. Ověřit i vložené přehrávače, ztlumené video a případ, kdy zvuk patří jiné kartě.
- Vyzkoušet volbu, při které se hodiny ukážou až s ovládáním přehrávače, například při pohybu myši nebo stisku ovladače. Po skrytí ovládání by měly opět zmizet.
- Ponechat samostatné nastavení pro zobrazení hodin v Chromu. Automatiku zatím neimplementovat.

## Protokol měření

Ve WSL 2 testujeme pravidla a běžící linuxové aplikace. VirtualBox slouží k ověření celé instalace, startu služeb, správy oken a práce s omezenou pamětí. HDMI, probuzení, příkon a časy změříme na cílovém notebooku s připojenou TV a zavřeným víkem. Žádné měření zatím neproběhlo.

| Zkouška | Postup a sledovaný výsledek |
|---|---|
| Psaní | V Chromu i v nastavení vyzkoušet českou diakritiku, smazání, vložení, automatickou opravu a nahrazení výběru uprostřed slova. V režimu Živě se změna ihned projeví právě jednou. Druhý režim pole nezmění až do odeslání. |
| RAM ve WSL 2 | Předat pravidlům hodnoty 74,9 %, 75 % a 75,1 % a okamžiky 0, 29 a 30 s. Ověřit návrat na 75 %, ochranu aktivních aplikací a pětiminutovou prodlevu po zrušení. Žádný proces skutečně nezavírat. |
| RAM ve VirtualBoxu | Ve VM s omezenou RAM otevřít testovací aplikace a sledovat skutečné využití. Po překročení 75 % ověřit 30s upozornění, postupné zavírání a přeměření. Opakovat s ručním výběrem, zrušením i zavřením všech včetně výzvy k uložení. Zkontrolovat dostupnost menu a ovladače. |
| Pád a přepínání | Zkontrolovat obnovu stejného okna, pauzu videa a návrat do menu po pádu. Při restartu menu zůstane telefon připojený. Simulovat opakované pády a ověřit zastavení restartů. |
| Dva telefony | Spárovat A a B samostatně. Během pohybu kurzoru z A měnit hlasitost z B, poté role obrátit. Ověřit účinek obou vstupů bez přepínání řízení. Odpojit A uprostřed držení tlačítka. Žádné tlačítko nesmí zůstat stisknuté a B musí dál fungovat. |
| Odebrání přístupu | Připojit oba telefony. Zrušit párování A, zkusit povel i nové připojení bez PINu. Obojí musí systém odmítnout, B musí dál ovládat TV box. |
| HDMI a ovladač | Za běhu přepnout z jiného zdroje na notebook a zpět bez odpojení kabelu. Zaznamenat CEC zprávy, předaná tlačítka a rozdíl proti pouhému zapnutí TV. |
| Časovač | Vyzkoušet 15 minut, vlastní interval, odpočet i volbu „Nikdy“ po restartu. Opakovat během přehrávání v Chromu, místního videa, promítání fotek a kopírování. Po pauze ověřit celý interval a po probuzení zachování pozice. |
| Spánek | Pro každý dostupný režim (`s2idle`, `deep`) zvlášť zkusit výběr správného HDMI a kliknutí připojenou myší. Prověřit také nechtěná probuzení při výběru jiného vstupu. |
| Návrat | Ověřit obraz, odezvu ovládání, zvuk přes HDMI, Wi-Fi a stav aplikace. Ověřit opakované uspání s víkem stále zavřeným. |
| Časy | Navržených 10 pokusů na scénář. Natočit povel a TV v jednom záběru. Zapsat první obraz, první viditelnou reakci na vstup, prostřední a nejhorší čas i počet selhání. U myši vykázat zvlášť čekání před kliknutím. |
| Studený start a restart | TV už je zapnutá na správném vstupu. Měřit podle N02 a N03. [systemd-analyze](https://manpages.debian.org/trixie/systemd/systemd-analyze.1.en.html) pomůže rozdělit čas startu, připravenost UI ověřit přímo na TV. |
| Příkon a zátěž | Ustálený průměr za 10 minut v každém režimu, bez příkonu TV. Zapsat stav nabíjení. Při přehrávání navíc zaznamenat vytížení CPU, vynechané snímky a teplotu. |
