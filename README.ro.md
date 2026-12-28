<div align="center">

# ClipCopilot

[Русский](README.md) · [English](README.en.md) · **Română**

**Istoricul clipboardului la Win+V: căutare, imagini, traducere prin TextCopilot și o filă pentru telefon**

![Windows 11](https://img.shields.io/badge/Windows-11-0078D4)
[![Compilare și teste](https://github.com/AgressiveRuiner/clipcopilot/actions/workflows/ci.yml/badge.svg)](https://github.com/AgressiveRuiner/clipcopilot/actions/workflows/ci.yml)
![Rust 1.95+](https://img.shields.io/badge/Rust-1.95%2B-B7410E)
[![Licență MIT](https://img.shields.io/badge/Licen%C8%9B%C4%83-MIT-green)](LICENSE)

**[Descarcă clipcopilot.exe](https://github.com/AgressiveRuiner/clipcopilot/releases/latest)**

<img src="docs/ro/journal.png" width="270" alt="Istoricul: texte, un link și o imagine, jos butoanele „Tastatură” și „Traduce”">
<img src="docs/ro/translate.png" width="270" alt="Un text în engleză tradus în rusă și română">
<img src="docs/ro/phone.png" width="270" alt="Fila „Telefon” cu textele primite">

</div>

Apăsați `Win+V`, începeți să scrieți, apăsați `Enter`: elementul este lipit acolo unde era cursorul.

- **Reține mai mult.** 200 de elemente în loc de 25: text cu formatare, imagini, fișiere. Se vede de unde a fost copiat fiecare.
- **Caută imediat.** Doar scrieți, nu trebuie să faceți clic pe căutare.
- **Repară tastatura greșită.** „Ghbdtn” devine „Привет” fără internet.
- **Corectează și traduce.** Butoanele [TextCopilot](https://github.com/AgressiveRuiner/textcopilot/blob/main/README.ro.md): rusa și româna sunt corectate, engleza este tradusă în ambele.
- **Clipboard comun cu iPhone și Android.** O filă separată, prin Wi-Fi-ul de acasă și fără cloud.
- **Protejează ce este personal.** Parolele din managerele de parole nu sunt reținute, elementele fixate se păstrează criptate.

**Cuprins:** [Instalare](#instalare) · [Limba](#limba) · [Taste](#taste) · [TextCopilot](#textcopilot) · [Telefon](#telefon) · [WinRust](#winrust) · [Confidențialitate](#confidențialitate) · [Limitări](#limitări)

## Instalare

1. Descărcați `clipcopilot.exe` din [ultima versiune](https://github.com/AgressiveRuiner/clipcopilot/releases/latest) și puneți-l într-un folder permanent, de exemplu `%LOCALAPPDATA%\Programs\ClipCopilot`.
2. Porniți-l. Programul nu este semnat, așa că SmartScreen vă va avertiza. Deschideți detaliile avertismentului și alegeți să îl rulați oricum.
3. Faceți clic dreapta pe pictograma de lângă ceas și activați pornirea automată.

Nu sunt necesare drepturi de administrator. Istoricul integrat în Windows nu este șters: ieșiți din ClipCopilot și `Win+V` îl deschide din nou.

<details>
<summary>Compilați singur</summary>

Aveți nevoie de [Rust](https://rustup.rs) 1.95 sau mai nou și de instrumentele C++ din Visual Studio Build Tools.

```powershell
git clone https://github.com/AgressiveRuiner/clipcopilot
cd clipcopilot
cargo test
cargo build --release   # target\release\clipcopilot.exe
```

`cargo test --test e2e -- --ignored` verifică programul în întregime: apasă singur `Win+V` și lipește text. Nu atingeți între timp mouse-ul și tastatura.

</details>

## Limba

Fereastra, meniul și mesajele sunt în română, rusă sau engleză. Implicit programul folosește limba Windows, iar pentru orice altă limbă folosește engleza. Ca să alegeți singur, scrieți `language = "ro"` (sau `"ru"`, `"en"`) în `config.toml`: fereastra se schimbă în câteva secunde.

Pagina de configurare pentru telefon se deschide în limba telefonului, ca numele acțiunilor să fie aceleași cu cele de pe ecran. Traducerea funcționează în continuare doar din engleză în rusă și română.

## Aspect

Culorile provin din tema [„Clay”](https://github.com/AgressiveRuiner/winrust-clay): fundal gri închis și accent teracotă. Dacă aplicațiile Windows sunt setate pe modul luminos, și fereastra este luminoasă.

## Taste

| Tastă | Acțiune |
|---|---|
| `Win+V` | deschide sau închide istoricul |
| `Enter` sau clic | lipește |
| `Shift+Enter` | lipește fără formatare |
| `Ctrl+1` … `Ctrl+9` | lipește elementul după număr |
| litere | caută după text, nume de fișiere și programe |
| `Ctrl+P` | fixează sau anulează fixarea |
| `Ctrl+Shift+P` | arată doar elementele fixate |
| `Delete` | șterge elementul |
| `Ctrl+L` | textul în cealaltă tastatură (engleză și rusă) |
| `Ctrl+T` | corectează sau traduce prin TextCopilot |
| `Tab` | fila „Calculator” sau „Telefon” |
| `Esc` | înapoi, golește căutarea, închide |

Setările sunt în `%APPDATA%\ClipCopilot\config.toml` și pot fi deschise din meniul de lângă ceas. Toate câmpurile sunt descrise în [exemplu](config.example.ro.toml).

## TextCopilot

ClipCopilot folosește motorul [TextCopilot](https://github.com/AgressiveRuiner/textcopilot/blob/main/README.ro.md): același profil de stil, același model și aceeași regulă a celor două limbi. Nu este obligatoriu ca TextCopilot să fie pornit.

- `Ctrl+T` arată rezultatul, dar nu lipește nimic până nu apăsați `Enter`.
- Pentru corectare și traducere este nevoie de [acces la Claude API](https://github.com/AgressiveRuiner/textcopilot/blob/main/README.ro.md#acces-la-api). Schimbarea tastaturii funcționează și fără el.
- Dacă TextCopilot este pornit, copiile temporare pe care le face la `Ctrl+Shift+Y` nu ajung în istoric.

## Telefon

Telefoanele nu permit programelor să urmărească clipboardul în fundal, așa că schimbul este pornit de o scurtătură: una trimite textul pe calculator, cealaltă îl preia.

1. Deschideți istoricul, fila „Telefon”, și apăsați „Activează schimbul cu telefonul”. Dacă Windows întreabă despre accesul la rețea, permiteți-l pentru rețelele private.
2. Îndreptați camera telefonului spre codul QR. Se deschide o pagină cu pașii pentru telefonul dvs.

**iPhone.** Creați manual două scurtături în aplicația Scurtături; pagina arată fiecare pas. Este comod să le porniți printr-o apăsare dublă și una triplă pe spatele telefonului.

**Android.** Aveți nevoie de [HTTP Shortcuts](https://github.com/Waboodoo/HTTP-Shortcuts), o aplicație gratuită cu cod deschis. Nu trebuie să creați nimic: scurtăturile sunt adăugate de un buton din pagină. Le puteți porni de pe ecranul principal sau din setările rapide, iar textul poate fi trimis și prin partajare.

Pagina nu se încarcă? Verificați că telefonul este în aceeași rețea Wi-Fi, nu în cea pentru oaspeți, că VPN-ul este oprit și că Windows permite accesul ClipCopilot în rețelele private.

Ce vine de pe telefon apare doar în fila lui. Telefonul primește ultimul text copiat pe calculator. Deocamdată se transmite doar text, până la 1 MB. Puteți conecta mai multe telefoane, fila este comună.

## WinRust

ClipCopilot funcționează împreună cu [WinRust](https://github.com/HuhDept/WinRust). WinRust are propriul panou pentru clipboard, care poate prelua `Win+V` când Windows Explorer este oprit. Dacă se deschide acesta în locul ClipCopilot, dezactivați combinația pentru istoricul clipboardului în setările de taste WinRust.

## Confidențialitate

- Istoricul se păstrează în memorie. Pe disc se scriu doar elementele fixate, iar cu `keep_after_restart = true` tot istoricul. Fișierul este criptat pentru contul dvs. Windows (DPAPI).
- Nu se reține ce marchează programele ca personal și nimic din `excluded_processes`.
- Textul ajunge pe internet doar când apăsați `Ctrl+T`: la Claude API, împreună cu regulile stilului dvs.
- Schimbul cu telefonul este oprit până când îl activați. Accesul este protejat de o cheie aleatorie, iar cererile din afara rețelei locale sunt respinse. Conexiunea nu este criptată (HTTP), așa că într-un Wi-Fi străin este mai bine să opriți schimbul: butonul de sub codul QR face acest lucru, iar cheia veche nu mai funcționează.
- Interceptarea tastaturii este necesară pentru `Win+V`: Windows nu cedează altfel această combinație. Se compară doar codul tastei și nu se înregistrează nimic. Tot codul este în [`src/hook.rs`](src/hook.rs).

## Limitări

Testele automate trec pe Windows, dar scurtăturile nu au fost încă verificate pe un iPhone sau un telefon Android real, iar corectarea și traducerea au fost verificate cu o imitație a Claude API.

- În ferestrele pornite ca administrator, `Win+V` deschide istoricul integrat: Windows nu arată programelor obișnuite tastele apăsate în astfel de ferestre.
- În browsere și în programele Electron istoricul se deschide lângă mouse, nu lângă cursorul de text.
- Fereastra este desenată de program, așa că un cititor de ecran nu o poate citi.
- Adresa calculatorului din scurtăturile telefonului se poate învechi dacă routerul atribuie alt IP. Pagina de configurare folosește singură un nume permanent, dacă acesta funcționează în rețeaua dvs.

## Licență

[MIT](LICENSE)
