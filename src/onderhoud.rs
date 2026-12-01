// DraveGuard - Totaal onderhoud: adware/ongewenste programma's, browsers (extensies, kapers, beleid, proxy, hosts),
// schijf en herstel (herstelpunt, sfc, DISM, Windows.old) en programma-updates (winget).
// Regel: ALLES kijkt eerst alleen. Iets veranderen gebeurt pas na jouw OK. Geen registry-cleaner (levert niets op, maakt veel stuk).
use crate::systeem::{hive, opstart_lijst, reg_tekst, StartItem};
use crate::*;
use serde_json::Value;
use winreg::enums::*;

#[derive(Clone)]
pub enum Data { Programma(String), Taak(String), Dienst(String), Opstart(StartItem), Browser(String, String), Beleid(String, String, String, bool), Proxy(bool), Hosts(usize, String) }
#[derive(Clone)]
pub struct OV { pub soort: &'static str, pub naam: String, pub detail: String, pub ernst: u8, pub reden: String, pub actie: String, pub data: Data }
const LET_OP: u8 = 1; const VERDACHT: u8 = 2;

const PUP: &[&str] = &["web companion", "webcompanion", "lavasoft", "adaware web", "conduit", "ask toolbar", "ask.com", "babylon", "mywebsearch", "mindspark", "opencandy",
    "wajam", "crossrider", "sweetim", "search protect", "searchprotect", "segurazo", "shield antivirus", "bytefence", "reimage", "restoro",
    "driver support", "driversupport", "driver updater", "driverupdate", "onesafe", "pc cleaner", "pccleaner", "mypc backup", "pc accelerate",
    "advanced pc care", "pc speed maximizer", "speedupmypc", "regclean", "registry reviver", "pc optimizer pro", "systweak", "iobit toolbar",
    "hola vpn", "hola better internet", "superfish", "browsefox", "multiplug", "yontoo", "linkury", "smartbar", "delta toolbar", "snap.do", "qone8",
    "trovi", "safe finder", "safefinder", "searchmine", "mystartsearch", "istartsurf", "nationzoom", "sweet-page", "coupon", "shopper pro",
    "price gong", "superweb", "awesomehp", "wincleaner", "total av", "pc app store", "appsforpc", "wave browser", "wavebrowser", "shift browser",
    "onelaunch", "one launch", "clara browser", "kiwi software"];
const PUP_GOED: &[&str] = &["adaware antivirus", "malwarebytes", "ccleaner"];
const SLECHTE_EXT: &[&str] = &["search manager", "searchmanager", "new tab search", "pdf converter pro", "weather tab", "video downloader professional", "easy pdf combine", "fastsearch", "quick searcher"];
fn pup(teksten: &[&str]) -> String {
    let s = teksten.join(" ").to_lowercase();
    if PUP_GOED.iter().any(|g| s.contains(g)) { return String::new(); }
    PUP.iter().find(|n| s.contains(*n)).map(|n| n.to_string()).unwrap_or_default()
}
fn verdacht_cmd(s: &str) -> bool {
    let l = s.to_lowercase();
    let woorden: Vec<&str> = l.split(|c: char| c.is_whitespace() || "\"'();,|&".contains(c)).collect();
    woorden.iter().any(|w| *w == "-enc" || *w == "iex" || *w == "iwr") ||
    ["-encodedcommand", "frombase64string", "downloadstring", "downloadfile", "invoke-webrequest", "invoke-expression", "mshta http", "bitsadmin /transfer", "certutil -urlcache", "/i:http"].iter().any(|p| l.contains(p))
}
fn kort_pad(p: &str) -> String { let h = thuis().to_string_lossy().to_string(); if h.len() > 3 { p.replace(&h, "%USERPROFILE%") } else { p.to_string() } }
fn kort(s: &str, n: usize) -> String { s.chars().take(n).collect() }

// ---------------------------------------------------------------- 1. adware
pub fn programmas() -> Vec<(String, String, String, String)> {
    let mut v = Vec::new();
    let mut gezien = std::collections::HashSet::new();
    for (h, pad) in [("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"), ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"), ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall")] {
        let Ok(k) = hive(h).open_subkey_with_flags(pad, KEY_READ) else { continue };
        for sub in k.enum_keys().flatten() {
            let Ok(s) = k.open_subkey(&sub) else { continue };
            let g = |n: &str| reg_tekst(&s, n).unwrap_or_default();
            let naam = g("DisplayName");
            if naam.is_empty() || g("SystemComponent") == "1" || !gezien.insert((naam.to_lowercase(), g("DisplayVersion"))) { continue; }
            let un = { let q = g("QuietUninstallString"); if q.is_empty() { g("UninstallString") } else { q } };
            v.push((naam, g("Publisher"), g("DisplayVersion"), un));
        }
    }
    v
}
pub fn scan_adware() -> Vec<OV> {
    let mut v = Vec::new();
    for (naam, uitg, versie, un) in programmas() {
        let r = pup(&[&naam, &uitg]);
        if !r.is_empty() { v.push(OV { soort: "programma", naam, detail: format!("{}  {}", uitg, versie), ernst: LET_OP, reden: format!("{} ({}).", t("Lijkt op een bekend ongewenst programma", "Looks like a known unwanted program"), r),
            actie: t("De-installeren (opent het eigen verwijderprogramma)", "Uninstall (opens its own uninstaller)").into(), data: Data::Programma(un) }); }
    }
    for tk in ps_json("Get-ScheduledTask | ? { $_.TaskPath -notlike '\\Microsoft\\*' } | % { [pscustomobject]@{Naam=$_.TaskName; Pad=$_.TaskPath; Staat=\"$($_.State)\"; Exe=(($_.Actions | % { $_.Execute }) -join ';'); Arg=(($_.Actions | % { $_.Arguments }) -join ';')} }", 90000) {
        let (exe, alles) = (js(&tk, "Exe"), format!("{} {}", js(&tk, "Exe"), js(&tk, "Arg")));
        let l = alles.to_lowercase();
        let (mut reden, mut ernst) = (String::new(), LET_OP);
        if verdacht_cmd(&alles) { reden = t("Start een verborgen of gecodeerd commando, of downloadt iets.", "Runs a hidden or encoded command, or downloads something.").into(); ernst = VERDACHT; }
        else if l.contains("\\appdata\\local\\temp\\") || l.contains("\\windows\\temp\\") { reden = t("Start een programma uit een tijdelijke map.", "Starts a program from a temporary folder.").into(); ernst = VERDACHT; }
        else { let r = pup(&[&js(&tk, "Naam"), &exe]); if !r.is_empty() { reden = format!("{} ({}).", t("Lijkt op een bekend ongewenst programma", "Looks like a known unwanted program"), r); } }
        if !reden.is_empty() && !js(&tk, "Staat").eq_ignore_ascii_case("disabled") {
            v.push(OV { soort: "taak", naam: js(&tk, "Naam"), detail: kort(&kort_pad(alles.trim()), 220), ernst, reden, actie: t("Taak uitzetten (kan terug)", "Disable task (can be undone)").into(),
                data: Data::Taak(format!("{}{}", { let p = js(&tk, "Pad"); if p.is_empty() { "\\".to_string() } else { p } }, js(&tk, "Naam"))) });
        }
    }
    for d in ps_json("Get-CimInstance Win32_Service | Select Name,DisplayName,PathName", 60000) {
        let pad = js(&d, "PathName"); let l = pad.to_lowercase();
        let reden = if ["\\appdata\\", "\\temp\\", "\\users\\public\\"].iter().any(|m| l.contains(m)) { t("Dienst draait vanuit een gebruikers- of tijdelijke map (ongebruikelijk).", "Service runs from a user or temporary folder (unusual).").to_string() }
            else { let r = pup(&[&js(&d, "Name"), &js(&d, "DisplayName"), &pad]); if r.is_empty() { String::new() } else { format!("{} ({}).", t("Lijkt op een bekend ongewenst programma", "Looks like a known unwanted program"), r) } };
        if !reden.is_empty() {
            let dn = js(&d, "DisplayName");
            v.push(OV { soort: "dienst", naam: if dn.is_empty() { js(&d, "Name") } else { dn }, detail: kort(&kort_pad(&pad), 220), ernst: LET_OP, reden,
                actie: t("Dienst stoppen en op 'handmatig' zetten (kan terug)", "Stop service and set to 'manual' (can be undone)").into(), data: Data::Dienst(js(&d, "Name")) });
        }
    }
    for it in opstart_lijst().into_iter().filter(|i| !i.uit) {
        let l = it.waarde.to_lowercase();
        let r = pup(&[&it.naam, &it.waarde]);
        let (reden, ernst) = if verdacht_cmd(&it.waarde) { (t("Start een verborgen of gecodeerd commando.", "Runs a hidden or encoded command.").to_string(), VERDACHT) }
            else if l.contains("\\temp\\") { (t("Start iets uit een tijdelijke map.", "Starts something from a temporary folder.").to_string(), VERDACHT) }
            else if !r.is_empty() { (format!("{} ({}).", t("Lijkt op een bekend ongewenst programma", "Looks like a known unwanted program"), r), LET_OP) } else { (String::new(), LET_OP) };
        if !reden.is_empty() { v.push(OV { soort: "opstart", naam: it.naam.clone(), detail: kort(&kort_pad(&it.waarde), 220), ernst, reden, actie: t("Uitzetten bij opstarten (kan terug)", "Disable at startup (can be undone)").into(), data: Data::Opstart(it) }); }
    }
    v
}

// ---------------------------------------------------------------- 2. browsers
const GOEDE_ZOEK: &[&str] = &["google.", "bing.com", "duckduckgo.com", "ecosia.org", "startpage.com", "qwant.com", "search.brave.com", "yahoo.com", "search.yahoo", "ixquick", "mojeek", "swisscows", "kagi.com", "you.com", "perplexity.ai", "gibiru", "searx", "metager"];
const SLECHTE_ZOEK: &[&str] = &["trovi", "mystartsearch", "istartsurf", "snap.do", "delta-search", "qone8", "searchmine", "safefinder", "safe-finder", "yahoo.com/yhs/", "search.yahoo.com/yhs", "searchlee", "bing.com/?pc=", "nationzoom", "sweet-page", "awesomehp", "mysearch", "search.conduit", "ask.com", "babylon.com", "wajam", "hao123"];
const WINKELS: &[&str] = &["clients2.google.com/service/update2/crx", "edge.microsoft.com/extensionwebstorebase", "chromewebstore", "extension-updates.opera.com"];
fn zoek_oordeel(u: &str) -> Option<u8> {
    let l = u.to_lowercase();
    if l.is_empty() { return None; }
    if SLECHTE_ZOEK.iter().any(|s| l.contains(s)) { return Some(VERDACHT); }
    if GOEDE_ZOEK.iter().any(|s| l.contains(s)) { return None; }
    Some(LET_OP)
}
fn lees_json(p: &Path) -> Value { std::fs::read(p).ok().and_then(|b| serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)).ok()).unwrap_or(Value::Null) }
fn ext_naam(map: &Path, m: &Value) -> String {
    let naam = m["name"].as_str().unwrap_or("").to_string();
    if let Some(sl) = naam.strip_prefix("__MSG_").and_then(|x| x.strip_suffix("__")) {
        for taal in ["nl", m["default_locale"].as_str().unwrap_or("en"), "en", "en_US"] {
            if let Some(o) = lees_json(&map.join("_locales").join(taal).join("messages.json")).as_object() {
                if let Some((_, v)) = o.iter().find(|(k, _)| k.eq_ignore_ascii_case(sl)) { if let Some(s) = v["message"].as_str() { return s.to_string(); } }
            }
        }
    }
    naam
}
pub fn scan_browsers() -> (Vec<OV>, usize) {
    let (mut v, mut aantal) = (Vec::new(), 0usize);
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default());
    let roam = PathBuf::from(std::env::var("APPDATA").unwrap_or_default());
    let slecht = |naam: &str| { let r = pup(&[naam]); if !r.is_empty() { return r; } let l = naam.to_lowercase(); SLECHTE_EXT.iter().find(|x| l.contains(*x)).map(|x| x.to_string()).unwrap_or_default() };
    for (br, rel, exe, pagina) in [("Chrome", r"Google\Chrome\User Data", "chrome.exe", "chrome://extensions"), ("Edge", r"Microsoft\Edge\User Data", "msedge.exe", "edge://extensions"),
                                   ("Brave", r"BraveSoftware\Brave-Browser\User Data", "brave.exe", "brave://extensions"), ("Vivaldi", r"Vivaldi\User Data", "vivaldi.exe", "vivaldi://extensions")] {
        let ud = local.join(rel);
        let Ok(l) = std::fs::read_dir(&ud) else { continue };
        let mut profielen: Vec<PathBuf> = l.flatten().map(|e| e.path()).filter(|p| p.join("Preferences").is_file() && !p.ends_with("System Profile")).collect();
        profielen.sort();
        for pm in profielen {
            let pref = lees_json(&pm.join("Preferences"));
            let sec = lees_json(&pm.join("Secure Preferences"));
            let mut inst = serde_json::Map::new();
            for d in [&pref, &sec] { if let Some(o) = d["extensions"]["settings"].as_object() { for (k, w) in o { inst.insert(k.clone(), w.clone()); } } }
            let pnaam = pref["profile"]["name"].as_str().map(String::from).unwrap_or_else(|| pm.file_name().unwrap_or_default().to_string_lossy().to_string());
            if let Ok(el) = std::fs::read_dir(pm.join("Extensions")) { for e in el.flatten() {
                let eid = e.file_name().to_string_lossy().to_string();
                let mut versies: Vec<PathBuf> = std::fs::read_dir(e.path()).map(|r| r.flatten().map(|x| x.path()).filter(|p| p.join("manifest.json").is_file()).collect()).unwrap_or_default();
                versies.sort();
                let Some(vm) = versies.last() else { continue };
                let m = lees_json(&vm.join("manifest.json"));
                let s = inst.get(&eid).cloned().unwrap_or(Value::Null);
                let loc = s["location"].as_i64().unwrap_or(-1);
                if loc == 5 || loc == 10 { continue; }
                let naam = ext_naam(vm, &m);
                let upd = m["update_url"].as_str().unwrap_or("").to_lowercase();
                let winkel = s["from_webstore"].as_bool().unwrap_or(false) || WINKELS.iter().any(|w| upd.contains(w));
                let aan = s["disable_reasons"].as_array().map_or(true, |a| a.is_empty()) && s["disable_reasons"].as_i64().unwrap_or(0) == 0 && s["state"].as_i64().unwrap_or(1) != 0;
                let mut perms: Vec<String> = Vec::new();
                for k in ["permissions", "host_permissions"] { if let Some(a) = m[k].as_array() { perms.extend(a.iter().filter_map(|x| x.as_str().map(String::from))); } }
                if let Some(cs) = m["content_scripts"].as_array() { for c in cs { if let Some(a) = c["matches"].as_array() { perms.extend(a.iter().filter_map(|x| x.as_str().map(String::from))); } } }
                let breed = perms.iter().any(|p| ["<all_urls>", "*://*/*", "http://*/*", "https://*/*"].contains(&p.as_str()));
                aantal += 1;
                let r = slecht(&naam);
                let (reden, ernst) = if !r.is_empty() { (format!("{} ({}).", t("Bekende ongewenste extensie", "Known unwanted extension"), r), VERDACHT) }
                    else if [2, 3, 6, 8].contains(&loc) && !winkel && !s["was_installed_by_default"].as_bool().unwrap_or(false) { (t("Door een ander programma geïnstalleerd, niet uit de winkel (klassieke adware-truc).", "Installed by another program, not from the store (classic adware trick).").to_string(), if breed { VERDACHT } else { LET_OP }) }
                    else if !winkel && loc != 4 && breed { (t("Niet uit de officiële winkel, en mag alle websites lezen.", "Not from the official store, and may read all websites.").to_string(), LET_OP) }
                    else { (String::new(), LET_OP) };
                if !reden.is_empty() && aan {
                    v.push(OV { soort: "extensie", naam: format!("{}  ({}, {})", naam, br, pnaam), detail: eid.clone(), ernst, reden, actie: format!("{} {} {}", t("Extensiepagina van", "Open the extensions page of"), br, t("openen om hem te verwijderen", "to remove it")), data: Data::Browser(exe.into(), pagina.into()) });
                }
            }}
            let dsp = &pref["default_search_provider_data"]["template_url_data"];
            let zurl = dsp["url"].as_str().unwrap_or("");
            if let Some(o) = zoek_oordeel(zurl) {
                v.push(OV { soort: "browser", naam: format!("{} {} ({}): {}", t("Zoekmachine in", "Search engine in"), br, pnaam, dsp["short_name"].as_str().unwrap_or("?")), detail: kort(zurl, 160), ernst: o,
                    reden: t("Onbekende of gekaapte zoekmachine.", "Unknown or hijacked search engine.").into(), actie: format!("{} {} {}", t("Instellingen van", "Open the settings of"), br, t("openen", "")), data: Data::Browser(exe.into(), pagina.replace("extensions", "settings/search")) });
            }
            let mut urls: Vec<String> = pref["session"]["startup_urls"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if let Some(h) = pref["homepage"].as_str() { urls.push(h.into()); }
            for u in urls { if zoek_oordeel(&u) == Some(VERDACHT) {
                v.push(OV { soort: "browser", naam: format!("{} {} ({})", t("Startpagina in", "Start page in"), br, pnaam), detail: kort(&u, 160), ernst: VERDACHT, reden: t("Startpagina wijst naar een bekende kaper.", "Start page points to a known hijacker.").into(),
                    actie: format!("{} {} {}", t("Instellingen van", "Open the settings of"), br, t("openen", "")), data: Data::Browser(exe.into(), pagina.replace("extensions", "settings/onStartup")) });
            }}
        }
    }
    for (br, rel, exe) in [("Firefox", r"Mozilla\Firefox\Profiles", "firefox.exe"), ("LibreWolf", r"librewolf\Profiles", "librewolf.exe"), ("Waterfox", r"Waterfox\Profiles", "waterfox.exe")] {
        let Ok(l) = std::fs::read_dir(roam.join(rel)) else { continue };
        for pm in l.flatten().map(|e| e.path()) {
            if let Some(adds) = lees_json(&pm.join("extensions.json"))["addons"].as_array() { for a in adds {
                let loc = a["location"].as_str().unwrap_or("");
                if a["type"].as_str() != Some("extension") || !["app-profile", "app-system-share", "winreg-app-user", "winreg-app-global"].contains(&loc) { continue; }
                let naam = a["defaultLocale"]["name"].as_str().or(a["id"].as_str()).unwrap_or("?").to_string();
                aantal += 1;
                let r = slecht(&naam);
                let ss = a["signedState"].as_i64();
                let (reden, ernst) = if !r.is_empty() { (format!("{} ({}).", t("Bekende ongewenste extensie", "Known unwanted extension"), r), VERDACHT) }
                    else if loc.starts_with("winreg") { (t("Via het register door een ander programma geïnstalleerd.", "Installed by another program via the registry.").to_string(), LET_OP) }
                    else if matches!(ss, Some(-1) | Some(-2) | Some(0)) { (t("Niet ondertekend door Mozilla.", "Not signed by Mozilla.").to_string(), LET_OP) } else { (String::new(), LET_OP) };
                if !reden.is_empty() && a["active"].as_bool().unwrap_or(false) {
                    v.push(OV { soort: "extensie", naam: format!("{}  ({})", naam, br), detail: a["id"].as_str().unwrap_or("").into(), ernst, reden, actie: format!("{} {} {}", t("Add-ons-pagina van", "Open the add-ons page of"), br, t("openen", "")), data: Data::Browser(exe.into(), "about:addons".into()) });
                }
            }}
            if let Ok(tekst) = std::fs::read_to_string(pm.join("prefs.js")) {
                if let Some(r) = tekst.lines().find(|r| r.contains("\"browser.startup.homepage\"")) {
                    let u = r.split('"').nth(3).unwrap_or("");
                    if zoek_oordeel(u) == Some(VERDACHT) { v.push(OV { soort: "browser", naam: format!("{} {}", t("Startpagina in", "Start page in"), br), detail: kort(u, 160), ernst: VERDACHT, reden: t("Startpagina wijst naar een bekende kaper.", "Start page points to a known hijacker.").into(),
                        actie: format!("{} {} {}", t("Instellingen van", "Open the settings of"), br, t("openen", "")), data: Data::Browser(exe.into(), "about:preferences#home".into()) }); }
                }
            }
        }
    }
    v.extend(scan_beleid()); v.extend(scan_proxy()); v.extend(scan_hosts());
    (v, aantal)
}
fn beleid_reden(n: &str) -> Option<(&'static str, &'static str)> {
    Some(match n.to_lowercase().as_str() {
        "extensioninstallforcelist" => ("Dwingt extensies af die je niet kunt verwijderen.", "Forces extensions you can't remove."),
        "homepagelocation" => ("Dwingt een startpagina af.", "Forces a start page."),
        "restoreonstartupurls" => ("Dwingt pagina's bij het opstarten af.", "Forces pages at startup."),
        "defaultsearchprovidersearchurl" => ("Dwingt een zoekmachine af.", "Forces a search engine."),
        "defaultsearchproviderenabled" => ("Regelt de zoekmachine via beleid.", "Controls the search engine via policy."),
        "newtabpagelocation" => ("Dwingt een nieuwe-tabbladpagina af.", "Forces a new tab page."),
        "proxyserver" => ("Dwingt een proxy af (verkeer loopt via een andere computer).", "Forces a proxy (traffic goes through another computer)."),
        "proxypacurl" => ("Dwingt een proxy-script af.", "Forces a proxy script."),
        "extensions" => ("Firefox-beleid installeert extensies.", "Firefox policy installs extensions."),
        "homepage" => ("Firefox-beleid dwingt een startpagina af.", "Firefox policy forces a start page."),
        "searchengines" => ("Firefox-beleid regelt de zoekmachine.", "Firefox policy controls the search engine."),
        _ => return None,
    })
}
pub fn scan_beleid() -> Vec<OV> {
    let mut v = Vec::new();
    for (br, pad) in [("Chrome", r"SOFTWARE\Policies\Google\Chrome"), ("Edge", r"SOFTWARE\Policies\Microsoft\Edge"), ("Brave", r"SOFTWARE\Policies\BraveSoftware\Brave"), ("Firefox", r"SOFTWARE\Policies\Mozilla\Firefox")] {
        for h in ["HKLM", "HKCU"] {
            let Ok(k) = hive(h).open_subkey_with_flags(pad, KEY_READ) else { continue };
            let mut namen: Vec<(String, String, bool)> = k.enum_values().flatten().map(|(n, _)| { let w = reg_tekst(&k, &n).unwrap_or_default(); (n, w, false) }).collect();
            for n in k.enum_keys().flatten() {
                let inhoud = k.open_subkey(&n).map(|s| s.enum_values().flatten().map(|(vn, _)| reg_tekst(&s, &vn).unwrap_or_default()).collect::<Vec<_>>().join("; ")).unwrap_or_default();
                namen.push((n, inhoud, true));
            }
            for (n, w, sub) in namen {
                let Some(r) = beleid_reden(&n) else { continue };
                let ernst = if ["extensioninstallforcelist", "proxyserver", "proxypacurl"].contains(&n.to_lowercase().as_str()) { VERDACHT } else { LET_OP };
                v.push(OV { soort: "beleid", naam: format!("{}-{}: {}", br, t("beleid", "policy"), n), detail: kort(&w, 200), ernst, reden: t(r.0, r.1).into(),
                    actie: t("Beleidsregel verwijderen (met back-up, beheerder nodig)", "Remove policy rule (with backup, admin needed)").into(), data: Data::Beleid(h.into(), pad.into(), n, sub) });
            }
        }
    }
    v
}
pub fn scan_proxy() -> Vec<OV> {
    let mut v = Vec::new();
    let Ok(k) = hive("HKCU").open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings") else { return v };
    let server = reg_tekst(&k, "ProxyServer").unwrap_or_default();
    if reg_tekst(&k, "ProxyEnable").as_deref() == Some("1") && !server.is_empty() {
        v.push(OV { soort: "proxy", naam: t("Proxy staat aan", "Proxy is on").into(), detail: server, ernst: LET_OP, reden: t("Je internetverkeer loopt via een andere computer. Klopt dat niet, dan is het verdacht.", "Your internet traffic goes through another computer. If that's not right, it's suspicious.").into(),
            actie: t("Proxy uitzetten (kan terug)", "Turn proxy off (can be undone)").into(), data: Data::Proxy(false) });
    }
    if let Some(pac) = reg_tekst(&k, "AutoConfigURL").filter(|x| !x.is_empty()) {
        v.push(OV { soort: "proxy", naam: t("Proxy-script ingesteld", "Proxy script set").into(), detail: pac, ernst: LET_OP, reden: t("Een script bepaalt waar je verkeer heen gaat. Klopt dat niet, dan is het verdacht.", "A script decides where your traffic goes. If that's not right, it's suspicious.").into(),
            actie: t("Proxy-script verwijderen (met back-up)", "Remove proxy script (with backup)").into(), data: Data::Proxy(true) });
    }
    v
}
fn hosts_pad() -> PathBuf { PathBuf::from(std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into())).join(r"System32\drivers\etc\hosts") }
const BELANGRIJK: &[&str] = &["google.", "bing.", "microsoft.", "windowsupdate", "live.com", "office", "facebook.", "apple.", "paypal.", "ing.nl", "rabobank", "abnamro", "sns", "asnbank", "bunq",
    "digid", "belastingdienst", "mijnoverheid", "github.", "amazon.", "bol.com", "avast", "avg.", "malwarebytes", "kaspersky", "eset", "norton", "bitdefender", "virustotal"];
fn lokaal_ip(ip: &str) -> bool {
    match ip.parse::<std::net::IpAddr>() { Ok(std::net::IpAddr::V4(a)) => a.is_private() || (a.octets()[0] == 100 && (64..128).contains(&a.octets()[1])), Ok(std::net::IpAddr::V6(a)) => { let s = a.segments()[0]; (s & 0xffc0) == 0xfe80 || (s & 0xff00) == 0xfd00 }, _ => false }
}
pub fn scan_hosts() -> Vec<OV> {
    let mut v = Vec::new();
    let Ok(tekst) = std::fs::read(hosts_pad()).map(|b| String::from_utf8_lossy(&b).to_string()) else { return v };
    for (i, r) in tekst.lines().enumerate() {
        let r2 = r.split('#').next().unwrap_or("").trim();
        let delen: Vec<&str> = r2.split_whitespace().collect();
        if delen.len() < 2 { continue; }
        let ip = delen[0];
        let blok = ["0.0.0.0", "127.0.0.1", "::1", "::"].contains(&ip);
        for n in delen[1..].iter().map(|x| x.to_lowercase()) {
            if n == "localhost" || n == "localhost.localdomain" || !BELANGRIJK.iter().any(|b| n.contains(b)) { continue; }
            if blok { v.push(OV { soort: "hosts", naam: format!("{} {}", t("Hosts blokkeert", "Hosts blocks"), n), detail: format!("{} {}: {}", t("regel", "line"), i + 1, r.trim()), ernst: LET_OP,
                reden: t("Een belangrijke site of beveiligingssite wordt geblokkeerd.", "An important or security site is blocked.").into(), actie: t("Regel uit het hosts-bestand halen (met back-up)", "Remove the line from the hosts file (with backup)").into(), data: Data::Hosts(i + 1, r.to_string()) }); }
            else if !lokaal_ip(ip) { v.push(OV { soort: "hosts", naam: format!("{} {}", t("Hosts stuurt om:", "Hosts redirects:"), n), detail: format!("{} {}: {}", t("regel", "line"), i + 1, r.trim()), ernst: VERDACHT,
                reden: t("Een belangrijke site wordt naar een ander adres gestuurd (phishing-truc).", "An important site is sent to another address (phishing trick).").into(), actie: t("Regel uit het hosts-bestand halen (met back-up)", "Remove the line from the hosts file (with backup)").into(), data: Data::Hosts(i + 1, r.to_string()) }); }
        }
    }
    v
}
fn backup_map() -> PathBuf { let p = cache().join("onderhoud_backup"); let _ = std::fs::create_dir_all(&p); p }
fn reg_backup(volledig: &str, naam: &str) -> String {
    let doel = backup_map().join(format!("{}_{}.reg", naam, chrono::Local::now().format("%Y-%m-%d_%H%M%S")));
    let _ = opdracht_rc("reg", &["export", volledig, &doel.to_string_lossy(), "/y"], 30000);
    doel.to_string_lossy().to_string()
}
/// Voert de oplossing uit (pas na jouw OK). Ok(bericht) of Err(bericht).
pub fn doe(v: &OV) -> Result<String, String> {
    let beheerder = || t(" (start DraveGuard als beheerder)", " (run DraveGuard as administrator)");
    match &v.data {
        Data::Programma(cmd) => {
            if cmd.is_empty() { return Err(t("Geen verwijderprogramma gevonden.", "No uninstaller found.").into()); }
            let mut c = std::process::Command::new("cmd");
            #[cfg(windows)] { use std::os::windows::process::CommandExt; c.raw_arg(format!("/C \"{}\"", cmd)); c.creation_flags(0x0800_0000); }
            c.spawn().map_err(|e| e.to_string())?;
            Ok(t("Verwijderprogramma gestart: volg de stappen op het scherm.", "Uninstaller started: follow the steps on screen.").into())
        }
        Data::Taak(n) => { let (out, rc) = opdracht_rc("schtasks", &["/Change", "/TN", n, "/DISABLE"], 30000); if rc == 0 { Ok(t("Taak uitgezet.", "Task disabled.").into()) } else { Err(format!("{}{}", out.trim(), beheerder())) } }
        Data::Dienst(n) => { let _ = opdracht_rc("sc", &["stop", n], 30000); let (out, rc) = opdracht_rc("sc", &["config", n, "start=", "demand"], 30000);
            if rc == 0 { Ok(t("Dienst gestopt en op handmatig gezet.", "Service stopped and set to manual.").into()) } else { Err(format!("{}{}", out.trim(), beheerder())) } }
        Data::Opstart(it) => systeem::uitzetten(it).map(|_| t("Uitgezet (kan terug bij Systeem > Opstarten).", "Disabled (can be undone under System > Startup).").into()),
        Data::Browser(exe, pagina) => { open_met(exe, pagina); Ok(format!("{} {}", t("Browser geopend op", "Browser opened at"), pagina)) }
        Data::Beleid(h, pad, naam, sub) => {
            let volledig = format!("{}\\{}", h, pad);
            let b = reg_backup(&volledig, "beleid");
            let (out, rc) = if *sub { opdracht_rc("reg", &["delete", &format!("{}\\{}", volledig, naam), "/f"], 30000) } else { opdracht_rc("reg", &["delete", &volledig, "/v", naam, "/f"], 30000) };
            if rc == 0 { Ok(format!("{} {}", t("Verwijderd. Back-up:", "Removed. Backup:"), b)) } else { Err(format!("{}{}", out.trim(), beheerder())) }
        }
        Data::Proxy(pac) => {
            let volledig = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
            let b = reg_backup(volledig, "proxy");
            let (out, rc) = if *pac { opdracht_rc("reg", &["delete", volledig, "/v", "AutoConfigURL", "/f"], 30000) } else { opdracht_rc("reg", &["add", volledig, "/v", "ProxyEnable", "/t", "REG_DWORD", "/d", "0", "/f"], 30000) };
            if rc == 0 { Ok(format!("{} {}", t("Gedaan. Back-up:", "Done. Backup:"), b)) } else { Err(out.trim().to_string()) }
        }
        Data::Hosts(nr, tekst) => {
            let hp = hosts_pad();
            let b = backup_map().join(format!("hosts_{}.bak", chrono::Local::now().format("%Y-%m-%d_%H%M%S")));
            std::fs::copy(&hp, &b).map_err(|e| format!("{}{}", e, beheerder()))?;
            let inhoud = String::from_utf8_lossy(&std::fs::read(&hp).map_err(|e| e.to_string())?).to_string();
            let mut regels: Vec<String> = inhoud.split_inclusive('\n').map(String::from).collect();
            if *nr >= 1 && *nr <= regels.len() && regels[nr - 1].trim() == tekst.trim() {
                regels[nr - 1] = format!("# (uitgezet door DraveGuard) {}", regels[nr - 1]);
                std::fs::write(&hp, regels.concat()).map_err(|e| format!("{}{}", e, beheerder()))?;
                let _ = opdracht_rc("ipconfig", &["/flushdns"], 20000);
                Ok(format!("{} {}", t("Regel uitgezet. Back-up:", "Line disabled. Backup:"), b.display()))
            } else { Err(t("Het hosts-bestand is intussen veranderd; zoek opnieuw.", "The hosts file has changed meanwhile; search again.").into()) }
        }
    }
}

// ---------------------------------------------------------------- 3. schijf en herstel
pub fn schijven() -> Vec<(Lamp, String, String, String)> {
    let mut v = Vec::new();
    for s in ps_json("Get-PhysicalDisk | % { $r = $_ | Get-StorageReliabilityCounter -ErrorAction SilentlyContinue; [pscustomobject]@{Naam=$_.FriendlyName; Soort=\"$($_.MediaType)\"; Gezond=\"$($_.HealthStatus)\"; Bus=\"$($_.BusType)\"; Grootte=$_.Size; Temp=$r.Temperature; Slijtage=$r.Wear; Fouten=$r.ReadErrorsUncorrected; Uren=$r.PowerOnHours} }", 90000) {
        let gezond = js(&s, "Gezond").to_lowercase();
        let bus = js(&s, "Bus").to_uppercase();
        let mut soort = js(&s, "Soort");
        if ["", "unspecified", "0"].contains(&soort.to_lowercase().as_str()) { soort = if bus == "USB" { t("USB-schijf", "USB drive").into() } else { t("Onbekend", "Unknown").into() }; } else if bus == "USB" { soort += " (USB)"; }
        let mut detail = format!("{}, {}", soort, mens(s["Grootte"].as_u64().unwrap_or(0)));
        if let Some(tp) = s["Temp"].as_i64().filter(|x| *x > 0) { detail += &format!(", {} °C", tp); }
        let slijt = s["Slijtage"].as_i64();
        if let Some(w) = slijt { detail += &format!(", {} {}%", t("slijtage", "wear"), w); }
        if let Some(u) = s["Uren"].as_i64() { detail += &format!(", {} {}{}", u, t("uur aan", "hours on"), if u >= 24 * 365 { format!(" ({} {} {})", t("ruim", "over"), u / (24 * 365), t("jaar", "years")) } else { String::new() }); }
        let fout = s["Fouten"].as_i64().unwrap_or(0);
        if fout > 0 { detail += &format!(", {} {}", fout, t("leesfout(en)", "read error(s)")); }
        let (lamp, reden) = if !gezond.is_empty() && gezond != "healthy" { (Lamp::Rood, t("Windows meldt dat deze schijf NIET gezond is. Maak meteen een back-up!", "Windows reports this drive is NOT healthy. Make a backup right away!").to_string()) }
            else if slijt.unwrap_or(0) >= 80 { (Lamp::Geel, t("De SSD is flink versleten. Denk aan vervangen en maak een back-up.", "The SSD is quite worn. Consider replacing it and make a backup.").to_string()) }
            else if fout > 0 && bus == "USB" { (Lamp::Grijs, t("Bij een USB-schijf is de foutentelling vaak onbetrouwbaar. Windows vindt de schijf gezond. Houd wel een back-up.", "On a USB drive the error count is often unreliable. Windows thinks the drive is healthy. Keep a backup.").to_string()) }
            else if fout >= 10 { (Lamp::Geel, t("Leesfouten die niet hersteld konden worden. Maak een back-up en houd deze schijf in de gaten.", "Read errors that could not be fixed. Make a backup and keep an eye on this drive.").to_string()) }
            else if fout > 0 { (Lamp::Groen, t("Een paar oude leesfouten in de hele levensduur. Windows vindt de schijf gezond.", "A few old read errors over its lifetime. Windows thinks the drive is healthy.").to_string()) }
            else { (Lamp::Groen, t("Gezond.", "Healthy.").to_string()) };
        v.push((lamp, js(&s, "Naam"), detail, reden));
    }
    v
}
pub fn herstelpunten() -> Vec<String> {
    ps_json("Get-ComputerRestorePoint | Select Description,@{n='Datum';e={$_.ConvertToDateTime($_.CreationTime).ToString('dd-MM-yyyy HH:mm')}}", 60000)
        .iter().map(|r| format!("{}   {}", js(r, "Datum"), js(r, "Description"))).collect()
}
pub fn herstelpunt_maken() -> Result<String, String> {
    if !is_admin() { return Err(t("Voor een herstelpunt moet DraveGuard als beheerder draaien.", "DraveGuard must run as administrator to make a restore point.").into()); }
    let voor = herstelpunten().len();
    let uit = ps("try { Enable-ComputerRestore -Drive \"$env:SystemDrive\\\" -ErrorAction SilentlyContinue; Checkpoint-Computer -Description 'DraveGuard - voor onderhoud' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop; 'OK' } catch { 'FOUT: ' + $_.Exception.Message }");
    if uit.ends_with("OK") { if herstelpunten().len() != voor { Ok(t("Herstelpunt gemaakt.", "Restore point created.").into()) } else { Ok(t("Windows maakt maar één herstelpunt per 24 uur; het recentste herstelpunt blijft gelden.", "Windows makes only one restore point per 24 hours; the most recent one still counts.").into()) } }
    else { Err(uit.replace("FOUT: ", "")) }
}
fn map_grootte(p: &Path) -> u64 {
    let mut tot = 0; let mut st = vec![p.to_path_buf()];
    while let Some(m) = st.pop() { if let Ok(l) = std::fs::read_dir(&m) { for e in l.flatten() { if let Ok(ft) = e.file_type() { if ft.is_dir() && !ft.is_symlink() { st.push(e.path()); } else if let Ok(md) = e.metadata() { tot += md.len(); } } } } }
    tot
}
pub fn windows_old() -> (PathBuf, u64) { let p = PathBuf::from(format!("{}\\Windows.old", std::env::var("SystemDrive").unwrap_or("C:".into()))); let g = if p.is_dir() { map_grootte(&p) } else { 0 }; (p, g) }

// ---------------------------------------------------------------- 4. programma-updates (winget)
#[derive(Clone)]
pub struct Upd { pub naam: String, pub id: String, pub versie: String, pub nieuw: String, pub kies: bool }
fn winget_tabel(tekst: &str) -> Vec<Upd> {
    let regels: Vec<String> = tekst.replace("\r\n", "\n").split(['\n', '\r']).map(|r| r.trim_end().to_string()).collect();
    for (i, r) in regels.iter().enumerate() {
        let rt = r.trim();
        if i == 0 || rt.len() < 20 || !rt.chars().all(|c| c == '-') { continue; }
        let kop: Vec<char> = { let k = &regels[i - 1]; let s = k.find(|c: char| c.is_alphanumeric()).unwrap_or(0); k[s..].chars().collect() };
        let mut starts = vec![]; let mut in_woord = false;
        for (j, c) in kop.iter().enumerate() { if !c.is_whitespace() && !in_woord { starts.push(j); in_woord = true; } else if c.is_whitespace() { in_woord = false; } }
        if starts.len() < 4 { return vec![]; }
        let mut uit = vec![];
        for r2 in &regels[i + 1..] {
            let t2 = r2.trim();
            if t2.is_empty() { continue; }
            if t2.starts_with('-') || (t2.chars().next().map_or(false, |c| c.is_ascii_digit()) && !t2.contains("  ") && t2.split_whitespace().count() <= 8) { break; }
            let ch: Vec<char> = r2.chars().collect();
            if ch.len() < starts[3] { continue; }
            let cel = |k: usize| -> String { let a = starts[k].min(ch.len()); let b = if k + 1 < starts.len() { starts[k + 1].min(ch.len()) } else { ch.len() }; ch[a..b].iter().collect::<String>().trim().to_string() };
            let id = cel(1);
            if !id.is_empty() && !id.contains(' ') { uit.push(Upd { naam: cel(0), id, versie: cel(2), nieuw: cel(3), kies: true }); }
        }
        return uit;
    }
    vec![]
}
pub fn updates_zoeken() -> Result<Vec<Upd>, String> {
    let (out, rc) = opdracht_rc("winget", &["upgrade", "--accept-source-agreements", "--disable-interactivity"], 180000);
    if rc == -1 && out.is_empty() { return Err(t("winget ontbreekt. Installeer 'App Installer' uit de Microsoft Store.", "winget is missing. Install 'App Installer' from the Microsoft Store.").into()); }
    Ok(winget_tabel(&out))
}

// ---------------------------------------------------------------- lange klussen met live uitvoer (sfc, DISM, winget)
pub struct Lang { pub regels: Mutex<Vec<String>>, pub pct: Mutex<Option<u32>>, pub klaar: AtomicBool, pub uitslag: Mutex<String> }
fn cp850(b: &[u8]) -> String {
    const HOOG: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";
    if let Ok(s) = std::str::from_utf8(b) { return s.to_string(); }
    let h: Vec<char> = HOOG.chars().collect();
    b.iter().map(|&c| if c < 128 { c as char } else { h.get(c as usize - 128).copied().unwrap_or('?') }).collect()
}
fn voortgang(r: &str) -> Option<u32> {
    let l = r.to_lowercase();
    if !r.contains('%') || !(r.trim_start().starts_with('[') || ["verificat", "verification", "voltooid", "complete"].iter().any(|w| l.contains(w))) { return None; }
    let voor = &r[..r.find('%')?];
    let getal: String = voor.chars().rev().skip_while(|c| c.is_whitespace()).take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect::<Vec<_>>().into_iter().rev().collect();
    getal.replace(',', ".").parse::<f32>().ok().map(|x| x as u32)
}
pub fn lang(prog: &'static str, args: Vec<String>, klaar_tekst: &'static str) -> Arc<Lang> {
    let l = Arc::new(Lang { regels: Mutex::new(vec![]), pct: Mutex::new(None), klaar: AtomicBool::new(false), uitslag: Mutex::new(String::new()) });
    let l2 = l.clone();
    std::thread::spawn(move || {
        let mut c = std::process::Command::new(prog);
        c.args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
        let rc = match c.spawn() {
            Err(e) => { *l2.uitslag.lock().unwrap() = e.to_string(); -1 }
            Ok(mut kind) => {
                let mut out = kind.stdout.take().unwrap();
                let mut buf: Vec<u8> = Vec::new();
                let mut stuk = [0u8; 512];
                let mut utf16 = false;
                loop {
                    let n = out.read(&mut stuk).unwrap_or(0);
                    if n == 0 { break; }
                    buf.extend_from_slice(&stuk[..n]);
                    if buf.len() > 4 && buf.iter().skip(1).step_by(2).take(16).filter(|b| **b == 0).count() > 6 { utf16 = true; }
                    let tekst = if utf16 { let even = buf.len() / 2 * 2; String::from_utf16_lossy(&buf[..even].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) } else { cp850(&buf) };
                    let delen: Vec<&str> = tekst.split(['\r', '\n']).collect();
                    if delen.len() > 1 {
                        for d in &delen[..delen.len() - 1] {
                            let d = d.trim().trim_start_matches('\u{feff}');
                            if d.is_empty() || d.chars().all(|c| "-\\|/ ".contains(c)) { continue; }
                            if let Some(p) = voortgang(d) { *l2.pct.lock().unwrap() = Some(p.min(100)); continue; }
                            l2.regels.lock().unwrap().push(d.to_string());
                        }
                        let rest = delen[delen.len() - 1].to_string();
                        buf = if utf16 { rest.encode_utf16().flat_map(|u| u.to_le_bytes()).collect() } else { rest.into_bytes() };
                    }
                    if let Some(c) = wachter::EGUI_CTX.get() { c.request_repaint(); }
                }
                kind.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1)
            }
        };
        let r = l2.regels.lock().unwrap();
        let slot: Vec<String> = r.iter().rev().take(3).cloned().collect::<Vec<_>>().into_iter().rev().collect();
        drop(r);
        let mut u = l2.uitslag.lock().unwrap();
        if u.is_empty() { *u = if rc == 0 { format!("{} {}", t(klaar_tekst, klaar_tekst), slot.join(" ")) } else { format!("{} {}. {}", t("Foutcode", "Error code"), rc, slot.join(" ")) }; }
        drop(u);
        log(&format!("{} klaar (code {})", prog, rc));
        l2.klaar.store(true, Ordering::Relaxed);
        if let Some(c) = wachter::EGUI_CTX.get() { c.request_repaint(); }
    });
    l
}

// ---------------------------------------------------------------- het tabblad
enum Wil { Oplossen(OV), Lang(&'static str), Herstelpunt, Updates }
pub struct Onderhoud {
    sub: u8,
    ak: Option<Arc<Klus<Vec<OV>>>>, adware: Option<Vec<OV>>,
    bk: Option<Arc<Klus<(Vec<OV>, usize)>>>, browsers: Option<(Vec<OV>, usize)>,
    sk: Option<Arc<Klus<(Vec<(Lamp, String, String, String)>, Vec<String>, u64)>>>, schijf: Option<(Vec<(Lamp, String, String, String)>, Vec<String>, u64)>,
    uk: Option<Arc<Klus<Result<Vec<Upd>, String>>>>, updates: Option<Result<Vec<Upd>, String>>,
    doe_k: Option<Arc<Klus<Result<String, String>>>>, lang: Option<(String, Arc<Lang>)>, wil: Option<Wil>, gedaan: std::collections::HashSet<String>,
    upd_rij: Vec<Upd>,
}
impl Onderhoud {
    pub fn new() -> Self { Onderhoud { sub: 0, ak: None, adware: None, bk: None, browsers: None, sk: None, schijf: None, uk: None, updates: None, doe_k: None, lang: None, wil: None, gedaan: Default::default(), upd_rij: vec![] } }
    pub fn voorbeeld(&mut self, sub: u8) {
        self.sub = sub;
        if sub == 0 {
            self.adware = Some(vec![
                OV { soort: "programma", naam: "PC Speed Maximizer".into(), detail: "Speed Software  3.2.1".into(), ernst: LET_OP, reden: format!("{} (pc speed maximizer).", t("Lijkt op een bekend ongewenst programma", "Looks like a known unwanted program")), actie: t("De-installeren (opent het eigen verwijderprogramma)", "Uninstall (opens its own uninstaller)").into(), data: Data::Programma(String::new()) },
                OV { soort: "taak", naam: "UpdateCheckerTask".into(), detail: r"powershell.exe -w hidden -enc SQBFAFgAIAAoAE4AZQB3AC0ATwBi...".into(), ernst: VERDACHT, reden: t("Start een verborgen of gecodeerd commando, of downloadt iets.", "Runs a hidden or encoded command, or downloads something.").into(), actie: t("Taak uitzetten (kan terug)", "Disable task (can be undone)").into(), data: Data::Taak(String::new()) },
            ]);
        }
        if sub == 2 {
            self.schijf = Some((vec![(Lamp::Groen, "Samsung SSD 980 500GB".into(), "SSD, 465.8 GB, 38 °C, slijtage 3%".into(), t("Gezond.", "Healthy.").into()),
                (Lamp::Geel, "WDC WD10EZEX-08WN4A0".into(), "HDD, 931.5 GB, 41 °C, 12 leesfout(en)".into(), t("Leesfouten die niet hersteld konden worden. Maak een back-up en houd deze schijf in de gaten.", "Read errors that could not be fixed. Make a backup and keep an eye on this drive.").into())],
                vec!["28-11-2026 10:14   Windows Update".into(), "21-11-2026 09:02   DraveGuard - voor onderhoud".into()], 0));
        }
    }
    fn lijst(&mut self, ui: &mut egui::Ui, v: &[OV], leeg: &str) {
        if v.is_empty() { ui.label(RichText::new(leeg).size(18.0).color(GOED)); return; }
        for o in v {
            let sl = format!("{}|{}|{}", o.soort, o.naam, o.detail);
            let lamp = match o.ernst { VERDACHT => Lamp::Rood, LET_OP => Lamp::Geel, _ => Lamp::Grijs };
            egui::Frame::new().fill(PANEL).corner_radius(10.0).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 10.0, lamp_kleur(lamp));
                    ui.label(RichText::new(&o.naam).size(18.0).strong().color(TEKST));
                });
                ui.label(RichText::new(&o.reden).size(16.0).color(TEKST));
                if !o.detail.is_empty() { ui.label(RichText::new(&o.detail).size(14.0).color(ZACHT)); }
                if self.gedaan.contains(&sl) { ui.label(RichText::new(t("✔ Gedaan", "✔ Done")).size(16.0).strong().color(GOED)); }
                else if !o.actie.is_empty() && ui.add(egui::Button::new(RichText::new(&o.actie).size(16.0).color(BG).strong()).fill(ACCENT2).corner_radius(8.0)).clicked() { self.wil = Some(Wil::Oplossen(o.clone())); }
            });
            ui.add_space(4.0);
        }
    }
    pub fn rapport(&self) -> Option<PathBuf> {
        let mut r = vec![format!("DraveGuard - {} - {}", t("Totaal onderhoud", "Full maintenance"), chrono::Local::now().format("%d-%m-%Y %H:%M")), String::new()];
        for (kop, l) in [("Adware", self.adware.clone()), ("Browsers", self.browsers.as_ref().map(|b| b.0.clone()))] {
            if let Some(l) = l { r.push(format!("== {} ({}) ==", kop, l.len())); for o in l { r.push(format!("- {}: {} [{}]", o.naam, o.reden, o.detail)); } r.push(String::new()); }
        }
        if let Some((s, h, w)) = &self.schijf { r.push(format!("== {} ==", t("Schijven", "Drives"))); for x in s { r.push(format!("- {}: {} - {}", x.1, x.2, x.3)); } r.push(format!("{} {}", t("Herstelpunten:", "Restore points:"), h.len())); r.push(format!("Windows.old: {}", mens(*w))); r.push(String::new()); }
        if let Some(Ok(u)) = &self.updates { r.push(format!("== Updates ({}) ==", u.len())); for x in u { r.push(format!("- {}  {} -> {}", x.naam, x.versie, x.nieuw)); } }
        if r.len() <= 2 { return None; }
        let m = cache().join("rapporten"); let _ = std::fs::create_dir_all(&m);
        let p = m.join(format!("onderhoud_{}.txt", chrono::Local::now().format("%Y-%m-%d_%H%M")));
        std::fs::write(&p, r.join("\n") + "\n").ok().map(|_| p)
    }
    pub fn ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) -> Option<String> {
        let mut melding = None;
        ui.horizontal_wrapped(|ui| {
            for (i, s) in [t("Adware", "Adware"), t("Browsers", "Browsers"), t("Schijf en herstel", "Drive and repair"), t("Programma-updates", "Program updates")].iter().enumerate() {
                if sub_knop(ui, s, self.sub == i as u8).clicked() { self.sub = i as u8; }
            }
            ui.add_space(16.0);
            if sub_knop(ui, t("Rapport opslaan", "Save report"), false).clicked() {
                melding = Some(match self.rapport() { Some(p) => { open_ding(&p.to_string_lossy()); format!("{} {}", t("Rapport opgeslagen:", "Report saved:"), p.display()) } None => t("Zoek eerst iets, dan kan ik een rapport maken.", "Search something first, then I can make a report.").into() });
            }
        });
        if !is_admin() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Sommige dingen (herstelpunt, sfc, beleid, hosts) vragen beheerdersrechten.", "Some things (restore point, sfc, policy, hosts) need administrator rights.")).size(15.0).color(LETOP));
                if ui.add(egui::Button::new(RichText::new(t("Herstart als beheerder", "Restart as administrator")).size(15.0).color(TEKST)).fill(PANEL2).corner_radius(8.0)).clicked() {
                    if !herstart_beheerder("onderhoud") { melding = Some(t("Herstarten als beheerder is geannuleerd.", "Restart as administrator was cancelled.").into()); }
                }
            });
        }
        ui.add_space(6.0);
        // ---- lopende oplossing?
        if let Some(k) = self.doe_k.clone() {
            if let Some(r) = k.uit.lock().unwrap().take() { self.doe_k = None; melding = Some(match r { Ok(s) => s, Err(e) => format!("{} {}", t("Niet gelukt:", "Failed:"), e) }); }
            else { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new(t("Bezig...", "Working...")).size(17.0)); }); ctx.request_repaint_after(Duration::from_millis(200)); }
        }
        let wacht_even = |ui: &mut egui::Ui, s: &str| { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new(s).size(18.0).color(TEKST)); }); ctx.request_repaint_after(Duration::from_millis(300)); };
        match self.sub {
            0 => {
                ui.label(RichText::new(t("Zoekt naar adware en 'mogelijk ongewenste programma's': programma's, geplande taken, diensten en opstartitems. Jij beslist.", "Looks for adware and 'potentially unwanted programs': programs, scheduled tasks, services and startup items. You decide.")).size(17.0).color(TEKST));
                if self.adware.is_none() && self.ak.is_none() { if knop(ui, t("Zoek adware", "Find adware"), true).clicked() { self.ak = Some(klus(|_| scan_adware())); } return melding; }
                if let Some(k) = self.ak.clone() { if let Some(r) = k.uit.lock().unwrap().take() { self.adware = Some(r); self.ak = None; } else { wacht_even(ui, t("Zoeken (ongeveer een halve minuut)...", "Searching (about half a minute)...")); return melding; } }
                if knop(ui, t("Opnieuw zoeken", "Search again"), false).clicked() { self.adware = None; self.ak = Some(klus(|_| scan_adware())); return melding; }
                let v = self.adware.clone().unwrap();
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.lijst(ui, &v, t("Niets ongewensts gevonden. 👍", "Nothing unwanted found. 👍")));
            }
            1 => {
                ui.label(RichText::new(t("Controleert extensies, startpagina en zoekmachine van je browsers, en browser-beleid, proxy en het hosts-bestand.", "Checks your browsers' extensions, start page and search engine, plus browser policy, proxy and the hosts file.")).size(17.0).color(TEKST));
                if self.browsers.is_none() && self.bk.is_none() { if knop(ui, t("Controleer browsers", "Check browsers"), true).clicked() { self.bk = Some(klus(|_| scan_browsers())); } return melding; }
                if let Some(k) = self.bk.clone() { if let Some(r) = k.uit.lock().unwrap().take() { self.browsers = Some(r); self.bk = None; } else { wacht_even(ui, t("Browsers bekijken...", "Checking browsers...")); return melding; } }
                if knop(ui, t("Opnieuw controleren", "Check again"), false).clicked() { self.browsers = None; self.bk = Some(klus(|_| scan_browsers())); return melding; }
                let (v, n) = self.browsers.clone().unwrap();
                ui.label(RichText::new(format!("{} {}", n, t("extensies bekeken.", "extensions checked."))).size(15.0).color(ZACHT));
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.lijst(ui, &v, t("Alles ziet er goed uit. 👍", "Everything looks fine. 👍")));
            }
            2 => {
                if self.schijf.is_none() && self.sk.is_none() { self.sk = Some(klus(|_| { let (_, w) = windows_old(); (schijven(), herstelpunten(), w) })); }
                if let Some(k) = self.sk.clone() { if let Some(r) = k.uit.lock().unwrap().take() { self.schijf = Some(r); self.sk = None; } else { wacht_even(ui, t("Schijven en herstelpunten bekijken...", "Checking drives and restore points...")); return melding; } }
                let (s, h, w) = self.schijf.clone().unwrap();
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(RichText::new(t("Schijven", "Drives")).size(20.0).strong().color(ACCENT2));
                    for x in &s { kaart(ui, x.0, &x.1, &x.2, &x.3); }
                    ui.add_space(8.0);
                    ui.label(RichText::new(t("Herstelpunt", "Restore point")).size(20.0).strong().color(ACCENT2));
                    ui.label(RichText::new(t("Een herstelpunt is een 'terug-knop' voor Windows. Maak er een vóór grote veranderingen.", "A restore point is an 'undo button' for Windows. Make one before big changes.")).size(16.0).color(ZACHT));
                    ui.label(RichText::new(match h.first() { Some(x) => format!("{} {}  ({} {})", t("Laatste:", "Latest:"), x, h.len(), t("in totaal", "in total")), None => t("Er zijn nog geen herstelpunten.", "There are no restore points yet.").into() }).size(17.0).color(TEKST));
                    if knop(ui, t("Herstelpunt maken", "Create restore point"), true).clicked() { self.wil = Some(Wil::Herstelpunt); }
                    ui.add_space(8.0);
                    ui.label(RichText::new(t("Windows repareren en opruimen", "Repair and clean Windows")).size(20.0).strong().color(ACCENT2));
                    ui.label(RichText::new(t("Deze klussen duren lang (10 tot 30 minuten). Je pc blijft gewoon bruikbaar.", "These jobs take long (10 to 30 minutes). You can keep using your PC.")).size(16.0).color(ZACHT));
                    let bezig = self.lang.as_ref().map_or(false, |l| !l.1.klaar.load(Ordering::Relaxed));
                    ui.horizontal_wrapped(|ui| {
                        for (sl, s) in [("sfc", t("Systeembestanden controleren (sfc)", "Check system files (sfc)")), ("dism", t("Windows-herstel (DISM)", "Windows repair (DISM)")), ("winsxs", t("Onderdelen-opslag opruimen", "Clean component store"))] {
                            if ui.add_enabled(!bezig, egui::Button::new(RichText::new(s).size(17.0).color(TEKST)).fill(PANEL2).corner_radius(10.0).min_size(Vec2::new(0.0, 42.0))).clicked() { self.wil = Some(Wil::Lang(sl)); }
                        }
                        if w > 0 && ui.add_enabled(!bezig, egui::Button::new(RichText::new(format!("{} ({})", t("Windows.old verwijderen", "Remove Windows.old"), mens(w))).size(17.0).color(TEKST)).fill(PANEL2).corner_radius(10.0).min_size(Vec2::new(0.0, 42.0))).clicked() { self.wil = Some(Wil::Lang("old")); }
                    });
                    self.lang_ui(ui);
                    if knop(ui, t("Opnieuw bekijken", "Check again"), false).clicked() { self.schijf = None; }
                });
            }
            _ => {
                ui.label(RichText::new(t("Zoekt nieuwere versies van je programma's via winget (van Microsoft). Bijwerken gebeurt pas als jij het kiest.", "Looks for newer versions of your programs via winget (from Microsoft). Updating only happens when you choose.")).size(17.0).color(TEKST));
                if self.updates.is_none() && self.uk.is_none() { if knop(ui, t("Zoek updates", "Find updates"), true).clicked() { self.uk = Some(klus(|_| updates_zoeken())); } return melding; }
                if let Some(k) = self.uk.clone() { if let Some(r) = k.uit.lock().unwrap().take() { if let Ok(l) = &r { self.upd_rij = l.clone(); } self.updates = Some(r); self.uk = None; } else { wacht_even(ui, t("Updates zoeken (kan een minuut duren)...", "Looking for updates (may take a minute)...")); return melding; } }
                let bezig = self.lang.as_ref().map_or(false, |l| !l.1.klaar.load(Ordering::Relaxed));
                ui.horizontal(|ui| {
                    if ui.add_enabled(!bezig, egui::Button::new(RichText::new(t("Opnieuw zoeken", "Search again")).size(17.0).color(TEKST)).fill(PANEL2).corner_radius(10.0).min_size(Vec2::new(0.0, 42.0))).clicked() { self.updates = None; self.uk = Some(klus(|_| updates_zoeken())); }
                    let n = self.upd_rij.iter().filter(|u| u.kies).count();
                    if n > 0 && ui.add_enabled(!bezig, egui::Button::new(RichText::new(format!("{} ({})", t("Gekozen bijwerken", "Update selected"), n)).size(17.0).strong().color(BG)).fill(ACCENT2).corner_radius(10.0).min_size(Vec2::new(0.0, 42.0))).clicked() { self.wil = Some(Wil::Updates); }
                });
                match self.updates.as_ref().unwrap() {
                    Err(e) => { ui.label(RichText::new(e).size(18.0).color(LETOP)); }
                    Ok(_) if self.upd_rij.is_empty() => { ui.label(RichText::new(t("Alles is bijgewerkt. 👍", "Everything is up to date. 👍")).size(18.0).color(GOED)); }
                    Ok(_) => {
                        egui::ScrollArea::vertical().max_height((ui.available_height() - 160.0).max(150.0)).auto_shrink([false, true]).show(ui, |ui| {
                            for u in self.upd_rij.iter_mut() {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut u.kies, RichText::new(&u.naam).size(17.0).color(TEKST));
                                    ui.label(RichText::new(format!("{}  >  {}", u.versie, u.nieuw)).size(16.0).color(ACCENT2));
                                });
                            }
                        });
                    }
                }
                self.lang_ui(ui);
            }
        }
        // ---- bevestigen
        if let Some(w) = self.wil.take() {
            let (tekst, ja) = match &w {
                Wil::Oplossen(o) => (format!("{}\n\n{}: {}", o.naam, t("Dit gaat DraveGuard doen", "DraveGuard will do this"), o.actie), t("Ja, doen", "Yes, do it")),
                Wil::Herstelpunt => (t("Een herstelpunt maken? Dat duurt ongeveer een minuut.", "Create a restore point? It takes about a minute.").to_string(), t("Ja, maken", "Yes, create")),
                Wil::Lang("old") => (t("Windows.old definitief verwijderen? Dan kun je niet meer terug naar je vorige Windows-versie.", "Remove Windows.old permanently? You can't go back to your previous Windows version after that.").to_string(), t("Ja, verwijderen", "Yes, remove")),
                Wil::Lang(_) => (t("Deze klus starten? Het duurt lang, maar je kunt gewoon doorwerken. Er wordt eerst niets kapot gemaakt: Windows repareert alleen wat stuk is.", "Start this job? It takes long, but you can keep working. Windows only repairs what is broken.").to_string(), t("Ja, starten", "Yes, start")),
                Wil::Updates => (format!("{} {}", self.upd_rij.iter().filter(|u| u.kies).count(), t("programma('s) bijwerken via winget? Sluit die programma's eerst af.", "program(s) to update via winget? Close those programs first.")), t("Ja, bijwerken", "Yes, update")),
            };
            match vraag(ctx, &tekst, ja) {
                None => self.wil = Some(w),
                Some(false) => {}
                Some(true) => match w {
                    Wil::Oplossen(o) => { self.gedaan.insert(format!("{}|{}|{}", o.soort, o.naam, o.detail)); log(&format!("onderhoud: {} - {}", o.naam, o.actie)); self.doe_k = Some(klus(move |_| doe(&o))); }
                    Wil::Herstelpunt => { self.doe_k = Some(klus(|_| herstelpunt_maken())); }
                    Wil::Lang(s) => {
                        if !is_admin() { melding = Some(t("Hiervoor moet DraveGuard als beheerder draaien (knop bovenaan).", "DraveGuard must run as administrator for this (button at the top).").into()); }
                        else { self.lang = Some(match s {
                            "sfc" => (t("Systeembestanden controleren", "Checking system files").into(), lang("sfc", vec!["/scannow".into()], "Klaar.")),
                            "dism" => (t("Windows-herstel", "Windows repair").into(), lang("DISM", ["/Online", "/Cleanup-Image", "/RestoreHealth"].map(String::from).to_vec(), "Klaar.")),
                            "winsxs" => (t("Onderdelen-opslag opruimen", "Cleaning component store").into(), lang("DISM", ["/Online", "/Cleanup-Image", "/StartComponentCleanup"].map(String::from).to_vec(), "Klaar.")),
                            _ => { let p = windows_old().0.to_string_lossy().to_string();
                                   (t("Windows.old verwijderen", "Removing Windows.old").into(), lang("cmd", vec!["/C".into(), format!("takeown /F \"{0}\" /R /A /D Y >nul & icacls \"{0}\" /grant *S-1-5-32-544:F /T /C /Q >nul & rd /s /q \"{0}\" & echo Windows.old verwijderd", p)], "Klaar.")) }
                        }); }
                    }
                    Wil::Updates => {
                        let ids: Vec<String> = self.upd_rij.iter().filter(|u| u.kies).map(|u| u.id.clone()).collect();
                        let mut script = String::new();
                        for id in &ids { script += &format!("echo === {} === & winget upgrade --id {} -e --silent --accept-package-agreements --accept-source-agreements --disable-interactivity & ", id, id); }
                        script += "echo === Klaar ===";
                        self.lang = Some((t("Programma's bijwerken", "Updating programs").into(), lang("cmd", vec!["/C".into(), script], "Klaar.")));
                        self.upd_rij.retain(|u| !u.kies);
                    }
                },
            }
        }
        melding
    }
    fn lang_ui(&mut self, ui: &mut egui::Ui) {
        let Some((naam, l)) = &self.lang else { return };
        egui::Frame::new().fill(Color32::from_rgb(0x10, 0x0d, 0x18)).stroke(Stroke::new(1.0_f32, RAND)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let klaar = l.klaar.load(Ordering::Relaxed);
            ui.horizontal(|ui| {
                if !klaar { ui.spinner(); }
                ui.label(RichText::new(naam).size(18.0).strong().color(TEKST));
                if let Some(p) = *l.pct.lock().unwrap() { ui.add(egui::ProgressBar::new(p as f32 / 100.0).fill(ACCENT).desired_width(260.0).text(format!("{}%", p))); }
            });
            for r in l.regels.lock().unwrap().iter().rev().take(6).collect::<Vec<_>>().into_iter().rev() { ui.label(RichText::new(r).size(14.0).monospace().color(ZACHT)); }
            if klaar { ui.label(RichText::new(l.uitslag.lock().unwrap().clone()).size(17.0).strong().color(GOED)); }
        });
    }
}
