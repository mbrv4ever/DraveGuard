# DraveGuard

Beveiliging, opschonen en onderhoud voor je pc, groot en duidelijk. **Versie 2.0 is helemaal opnieuw gemaakt in Rust: snel, licht, één programma (± 5,5 MB), niets installeren.**

![DraveGuard](docs/scherm.jpg)

## 🎬 Uitlegvideo

[![Uitlegvideo DraveGuard](https://dravenlock.nl/video/DraveGuard.jpg)](https://dravenlock.nl/video/DraveGuard.mp4)

[▶ Bekijk de uitlegvideo](https://dravenlock.nl/video/DraveGuard.mp4) (Nederlands)

*Categorie: Systeem en beveiliging · versie 2.0*

## ⬇️ Downloaden (Windows, niets installeren)

### [👉 Download DraveGuard 2.0](https://github.com/mbrv4ever/DraveGuard/releases/latest)

1. Klik op de link en download het **.zip**-bestand.
2. Pak het uit: rechtsklik → **Alles uitpakken...**
3. Dubbelklik op **DraveGuard.exe**.

> Zie je een blauw scherm "Windows heeft uw pc beschermd"? Klik op **Meer informatie** → **Toch uitvoeren**.

Had je DraveGuard 1.x? Zet de map `cache` uit de oude map naast de nieuwe **DraveGuard.exe**. Dan heb je je lijst met bekende virussen, je sleutel en je quarantaine meteen terug.

## Wat kan het?

- **Overzicht:** zeven lampjes voor de beveiliging van Windows (Defender, virusdefinities, firewall, UAC, SmartScreen, Windows Update, BitLocker). DraveGuard kijkt alleen, hij verandert niets aan je instellingen.
- **Scannen:** snelscan of een eigen map. Bekende virussen (lijst met kenmerken van MalwareBazaar), eigen regels en slimme controles (dubbele extensie, verstopte namen). Optioneel ClamAV. Met een onschuldig testbestand.
- **Quarantaine:** verdachte bestanden worden onklaar gemaakt en apart gezet. Terugzetten kan altijd.
- **Opschonen:** rommel, dubbele bestanden, grote bestanden en oude downloads. Alles via de Prullenbak.
- **Systeem:** geheugen, processor en schijf, de grootste gebruikers per programma, een waarschuwing bij een geheugenlek, en opstartitems uitzetten (altijd terug te draaien).
- **Drivers:** je hardware, apparaten met een fout in gewone taal, en knoppen naar de officiële sites. DraveGuard installeert zelf nooit drivers.
- **Wachter:** realtime wacht op Downloads, Bureaublad en Temp, een geplande snelscan, privacy-controle (heeft Windows iets weer aangezet?), wat er nieuw meestart en wie er verbinding heeft met internet. Kan in het systeemvak blijven.
- **Onderhoud:** adware en ongewenste programma's, browsers (extensies, gekaapte startpagina, beleid, proxy, hosts), schijfgezondheid, herstelpunt, sfc en DISM, en programma-updates via winget.
- **Telefoon (DraveCare):** Android-telefoon via adb: bestanden naar de pc, back-up van contacten, sms en bestanden, opruimen, batterij, apps en een volledige controle.
- Nederlands of Engels, vanzelf volgens je Windows. Alles draagbaar in de map `cache` naast het programma. Snelgids in beide talen in `docs/`.

**Defensief:** DraveGuard downloadt nooit malware, alleen lijsten met kenmerken (hashes). Iets veranderen gebeurt alleen na jouw OK.

## English

Security, cleaning and maintenance for your PC, big and clear. Version 2.0 is rewritten in Rust: fast, light, one program, no installation. Security overview, virus scan with quarantine, junk and duplicate cleaner, system monitor, drivers, real-time watch with scheduled scans and privacy check, adware and browser check, repair tools, winget updates and Android phone maintenance (DraveCare). Dutch or English, following your Windows language. See `docs/DraveGuard-QuickGuide.pdf`.

## Vanaf de broncode

Geschreven in **Rust** (eframe/egui, rusqlite, sysinfo, winreg, tray-icon, ureq).

```
cargo build --release
```

Testen zonder venster: `DraveGuard.exe --zelftest` (uitslag in `cache\zelftest.txt`).
De oude Python-versie (1.x) staat nog in de map `python-1.x/`.

## Licentie

Vrije software onder de **GNU GPL v3.0** (zie [LICENSE](LICENSE)). Gemaakt door **Dravenlock** (Roger & Claudio). Donaties welkom, nooit verplicht: [paypal.me/roger076](https://paypal.me/roger076) · service@dravenlock.nl
