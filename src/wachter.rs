// DraveGuard - Wachter: realtime wacht (nieuwe bestanden), geplande scan, privacy-controle,
// wat is er nieuw bij opstarten, en wie heeft verbinding met internet. Kijken = alleen lezen.
use crate::systeem::{opstartmappen, reg_getal, reg_waarden};
use crate::*;
use serde_json::{json, Map, Value};

// ---------------------------------------------------------------- gedeelde wacht (draait ook als het venster verborgen is)
pub struct Wacht { pub vondsten: Mutex<Vec<Vondst>>, pub bekeken: AtomicUsize, pub laatste: Mutex<String> }
pub fn wacht() -> &'static Wacht {
    static W: OnceLock<Wacht> = OnceLock::new();
    W.get_or_init(|| Wacht { vondsten: Mutex::new(vec![]), bekeken: AtomicUsize::new(0), laatste: Mutex::new(String::new()) })
}
pub static EGUI_CTX: OnceLock<egui::Context> = OnceLock::new();
const WACHT_EXT: &[&str] = &["exe", "dll", "scr", "com", "pif", "bat", "cmd", "vbs", "vbe", "js", "jse", "ps1", "jar", "hta", "msi", "lnk", "wsf", "reg",
    "zip", "rar", "7z", "iso", "docm", "xlsm", "pptm", "pdf", "txt"];
pub fn wacht_mappen() -> Vec<PathBuf> {
    let h = thuis();
    let mut v = vec![h.join("Downloads"), h.join("Desktop")];
    if let Ok(t) = std::env::var("TEMP") { v.push(PathBuf::from(t)); }
    v.into_iter().filter(|p| p.is_dir()).collect()
}
fn momentopname() -> HashMap<PathBuf, SystemTime> {
    let mut nu = HashMap::new();
    for m in wacht_mappen() {
        let mut stapel = vec![(m, 0)];
        while let Some((d, diep)) = stapel.pop() {
            let Ok(l) = std::fs::read_dir(&d) else { continue };
            for e in l.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() { if diep < 2 && !ft.is_symlink() { stapel.push((e.path(), diep + 1)); } continue; }
                let p = e.path();
                if !WACHT_EXT.contains(&ext_van(&p).as_str()) { continue; }
                if let Ok(md) = e.metadata() { if md.len() <= 200 << 20 { if let Ok(t) = md.modified() { nu.insert(p, t); } } }
            }
        }
    }
    nu
}
fn meld_gevonden(v: Vec<Vondst>) {
    if v.is_empty() { return; }
    for x in &v { log(&format!("wacht: {} - {}", x.pad.display(), x.naam)); }
    wacht().vondsten.lock().unwrap().extend(v);
    toon_venster();
    if let Some(c) = EGUI_CTX.get() { c.request_repaint(); }
}
/// Eén draad voor de realtime wacht en de geplande scan.
pub fn start_bewaker(db: Arc<Db>) {
    std::thread::spawn(move || {
        let mut gezien: Option<HashMap<PathBuf, SystemTime>> = None;
        let clam = zoek_clamscan();
        loop {
            if db.meta("rt_on") == "1" {
                let nu = momentopname();
                if let Some(oud) = &gezien {
                    let nieuw: Vec<PathBuf> = nu.iter().filter(|(p, t)| oud.get(*p) != Some(*t)).map(|(p, _)| p.clone()).collect();
                    let mut v = Vec::new();
                    for p in nieuw {
                        std::thread::sleep(Duration::from_millis(300)); // even wachten tot een download klaar is met schrijven
                        wacht().bekeken.fetch_add(1, Ordering::Relaxed);
                        *wacht().laatste.lock().unwrap() = p.to_string_lossy().to_string();
                        v.extend(scan_bestand(&p, &db, &clam).into_iter().filter(|x| x.ernst >= Ernst::Verdacht));
                    }
                    meld_gevonden(v);
                }
                gezien = Some(nu);
            } else { gezien = None; }
            if plan_due(&db) {
                db.zet_meta("sched_last", &chrono::Local::now().timestamp().to_string());
                log("geplande snelscan gestart");
                let z = Scan::default();
                let mut v = Vec::new();
                for p in verzamel(&snel_plekken(), true, &z) { v.extend(scan_bestand(&p, &db, &clam).into_iter().filter(|x| x.ernst >= Ernst::Verdacht)); }
                db.zet_meta("sched_result", &format!("{}  -  {} {}", chrono::Local::now().format("%d-%m-%Y %H:%M"), v.len(), t("meldingen", "warnings")));
                meld_gevonden(v);
            }
            std::thread::sleep(Duration::from_secs(15));
        }
    });
}
fn plan_due(db: &Db) -> bool {
    use chrono::{Datelike, TimeZone};
    if db.meta("sched_on") != "1" { return false; }
    let nu = chrono::Local::now();
    let getal = |k: &str, d: u32, max: u32| db.meta(k).parse::<u32>().unwrap_or(d).min(max);
    let (uur, min, dag) = (getal("sched_hour", 10, 23), getal("sched_min", 0, 59), getal("sched_day", 6, 6));
    if db.meta("sched_mode") != "dag" && nu.weekday().num_days_from_monday() != dag { return false; }
    let Some(moment) = chrono::Local.with_ymd_and_hms(nu.year(), nu.month(), nu.day(), uur, min, 0).single() else { return false };
    let laatst = db.meta("sched_last").parse::<f64>().unwrap_or(0.0) as i64;
    nu >= moment && laatst < moment.timestamp()
}

// ---------------------------------------------------------------- privacy (zelfde controles als Drave Wachter 1.0)
#[derive(Clone)]
pub struct Bevinding { pub lamp: Lamp, pub titel: String, pub uitleg: String, pub advies: String, pub sleutel: String }
const INST: (&str, &str) = ("Instellingen > Privacy en beveiliging", "Settings > Privacy & security");
struct Ctrl { s: &'static str, t: (&'static str, &'static str), u: (&'static str, &'static str), a: (String, String), paden: &'static [(&'static str, &'static [i64])], zonder: Option<Lamp> }
fn controles() -> Vec<Ctrl> {
    let i = |nl: &str, en: &str| (format!("{} > {}", INST.0, nl), format!("{} > {}", INST.1, en));
    let z = |nl: &str, en: &str| (nl.to_string(), en.to_string());
    vec![
        Ctrl { s: "reclame", t: ("Reclame-ID", "Advertising ID"), u: ("Met een reclame-ID volgen apps wat je doet, voor reclame op maat.", "Apps use an advertising ID to show you targeted ads."),
            a: i("Algemeen > 'Apps gepersonaliseerde advertenties laten tonen' uit.", "General > 'Let apps show me personalized ads' off."),
            paden: &[(r"HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo|Enabled", &[0])], zonder: Some(Lamp::Geel) },
        Ctrl { s: "tips_diagnose", t: ("Tips op basis van je gegevens", "Tailored experiences"), u: ("Microsoft gebruikt je diagnosegegevens voor tips en reclame.", "Microsoft uses your diagnostic data for tips and ads."),
            a: i("Diagnose en feedback > 'Afgestemde ervaringen' uit.", "Diagnostics & feedback > 'Tailored experiences' off."),
            paden: &[(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Privacy|TailoredExperiencesWithDiagnosticDataEnabled", &[0])], zonder: Some(Lamp::Geel) },
        Ctrl { s: "telemetrie", t: ("Gegevens naar Microsoft (telemetrie)", "Data to Microsoft (telemetry)"), u: ("Hoeveel gegevens Windows over je pc naar Microsoft stuurt.", "How much data Windows sends about your pc to Microsoft."),
            a: i("Diagnose en feedback > 'Optionele diagnosegegevens verzenden' uit.", "Diagnostics & feedback > 'Send optional diagnostic data' off."),
            paden: &[(r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection|AllowTelemetry", &[0, 1]), (r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection|AllowTelemetry", &[0, 1])], zonder: Some(Lamp::Grijs) },
        Ctrl { s: "copilot", t: ("Copilot (AI van Microsoft)", "Copilot (Microsoft AI)"), u: ("Copilot is de AI van Microsoft in Windows. Wat je erin typt gaat naar Microsoft.", "Copilot is Microsoft's AI in Windows. What you type goes to Microsoft."),
            a: z("Verwijder de Copilot-app via Instellingen > Apps, of zet het beleid 'Windows Copilot uitschakelen' aan.", "Remove the Copilot app via Settings > Apps, or enable the policy 'Turn off Windows Copilot'."),
            paden: &[(r"HKCU\Software\Policies\Microsoft\Windows\WindowsCopilot|TurnOffWindowsCopilot", &[1]), (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot|TurnOffWindowsCopilot", &[1])], zonder: None },
        Ctrl { s: "recall", t: ("Recall (schermfoto's van alles)", "Recall (snapshots of everything)"), u: ("Recall maakt steeds schermfoto's van wat je doet. Het bestaat alleen op Copilot+ pc's.", "Recall keeps taking snapshots of what you do. It only exists on Copilot+ PCs."),
            a: i("Recall en momentopnamen > uit.", "Recall & snapshots > off."),
            paden: &[(r"HKCU\Software\Policies\Microsoft\Windows\WindowsAI|DisableAIDataAnalysis", &[1]), (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI|DisableAIDataAnalysis", &[1])], zonder: None },
        Ctrl { s: "suggesties", t: ("Suggesties en reclame in Start", "Suggestions and ads in Start"), u: ("Windows laat 'suggesties' zien: dat is vaak reclame voor apps.", "Windows shows 'suggestions': often ads for apps."),
            a: z("Instellingen > Persoonlijke instellingen > Start > 'Aanbevelingen voor tips, snelkoppelingen, nieuwe apps' uit.", "Settings > Personalization > Start > 'Show recommendations for tips, shortcuts, new apps' off."),
            paden: &[(r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager|SubscribedContent-338388Enabled", &[0]), (r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager|SubscribedContent-338389Enabled", &[0]),
                     (r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager|SystemPaneSuggestionsEnabled", &[0])], zonder: Some(Lamp::Geel) },
        Ctrl { s: "stil_installeren", t: ("Stiekem apps installeren", "Silently installing apps"), u: ("Windows mag dan zelf apps (zoals spelletjes) installeren zonder het te vragen.", "Windows may then install apps (like games) without asking."),
            a: z("Dit staat niet in Instellingen. Een privacy-programma kan het uitzetten.", "Not in Settings. A privacy tool can switch it off."),
            paden: &[(r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager|SilentInstalledAppsEnabled", &[0])], zonder: Some(Lamp::Geel) },
        Ctrl { s: "welkom", t: ("Reclame na updates ('Welkom'-scherm)", "Ads after updates ('Welcome' screen)"), u: ("Na een update laat Windows een welkomstscherm zien met aanbiedingen.", "After an update Windows shows a welcome screen with offers."),
            a: z("Instellingen > Systeem > Meldingen > Aanvullende instellingen > alle vinkjes uit.", "Settings > System > Notifications > Additional settings > untick all."),
            paden: &[(r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager|SubscribedContent-310093Enabled", &[0]), (r"HKCU\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement|ScoobeSystemSettingEnabled", &[0])], zonder: Some(Lamp::Geel) },
        Ctrl { s: "bing", t: ("Internet-zoeken (Bing) in het Startmenu", "Web search (Bing) in Start"), u: ("Wat je in het Startmenu typt, gaat ook naar Bing op internet.", "What you type in Start also goes to Bing on the internet."),
            a: i("Zoekmachtigingen > 'Zoekmarkeringen' en 'Cloud-inhoud zoeken' uit.", "Search permissions > 'Search highlights' and cloud content search off."),
            paden: &[(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Search|BingSearchEnabled", &[0]), (r"HKCU\Software\Policies\Microsoft\Windows\Explorer|DisableSearchBoxSuggestions", &[1])], zonder: Some(Lamp::Geel) },
        Ctrl { s: "activiteit", t: ("Activiteitengeschiedenis", "Activity history"), u: ("Windows houdt bij welke programma's en bestanden je opent.", "Windows keeps track of which programs and files you open."),
            a: i("Activiteitengeschiedenis > uit.", "Activity history > off."),
            paden: &[(r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System|PublishUserActivities", &[0]), (r"HKCU\Software\Microsoft\Windows\CurrentVersion\Privacy|PublishUserActivities", &[0])], zonder: Some(Lamp::Grijs) },
        Ctrl { s: "spraak", t: ("Online spraakherkenning", "Online speech recognition"), u: ("Wat je inspreekt gaat naar Microsoft om het te herkennen.", "What you say goes to Microsoft to be recognised."),
            a: i("Spraak > 'Online spraakherkenning' uit.", "Speech > 'Online speech recognition' off."),
            paden: &[(r"HKCU\Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy|HasAccepted", &[0])], zonder: Some(Lamp::Groen) },
        Ctrl { s: "typen", t: ("Typen en schrijven leren", "Inking & typing personalization"), u: ("Windows leert van wat je typt en schrijft, voor een eigen woordenlijst.", "Windows learns from what you type and write."),
            a: i("Persoonlijk woordenboek voor handschrift en typen > uit.", "Inking & typing personalization > off."),
            paden: &[(r"HKCU\Software\Microsoft\InputPersonalization|RestrictImplicitTextCollection", &[1])], zonder: Some(Lamp::Grijs) },
        Ctrl { s: "widgets", t: ("Nieuws en widgets op de taakbalk", "News and widgets on the taskbar"), u: ("De widgetknop haalt nieuws en reclame van internet.", "The widgets button fetches news and ads from the internet."),
            a: z("Instellingen > Persoonlijke instellingen > Taakbalk > Widgets uit.", "Settings > Personalization > Taskbar > Widgets off."),
            paden: &[(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced|TaskbarDa", &[0])], zonder: Some(Lamp::Geel) },
    ]
}
fn app_aanwezig(w: &str) -> bool { !ps(&format!("(Get-AppxPackage -Name '*{}*' -ErrorAction SilentlyContinue | Select-Object -First 1).Name", w)).is_empty() }
pub fn privacy() -> Vec<Bevinding> {
    let mut uit = Vec::new();
    for c in controles() {
        let oordeel: Vec<(bool, Option<bool>)> = c.paden.iter().map(|(p, goed)| (p.contains("\\Policies\\"), reg_getal(p).map(|w| goed.contains(&w)))).collect();
        let goed_een = oordeel.iter().any(|o| o.1 == Some(true));
        let fout_een = oordeel.iter().any(|o| o.1 == Some(false));
        let (lamp, extra) = match c.s {
            "copilot" => { let app = app_aanwezig("Copilot");
                if app { (Lamp::Geel, t("De Copilot-app staat op je pc.", "The Copilot app is on your pc.")) }
                else if goed_een { (Lamp::Groen, t("Copilot is uitgezet.", "Copilot is switched off.")) }
                else { (Lamp::Groen, t("Geen Copilot-app gevonden.", "No Copilot app found.")) } }
            "recall" => if !app_aanwezig("Client.AIX") { (Lamp::Groen, t("Recall staat niet op deze pc.", "Recall is not on this pc.")) }
                else if goed_een { (Lamp::Groen, t("Recall is uitgezet.", "Recall is switched off.")) }
                else { (Lamp::Geel, t("Recall staat op deze pc en is niet uitgezet.", "Recall is on this pc and not switched off.")) },
            _ => if oordeel.iter().any(|o| o.0 && o.1 == Some(true)) || (goed_een && !fout_een) { (Lamp::Groen, t("Staat uit.", "Is off.")) }
                else if fout_een && goed_een { (Lamp::Geel, t("Staat deels AAN.", "Is partly ON.")) }
                else if fout_een { (Lamp::Geel, t("Staat AAN.", "Is ON.")) }
                else { (c.zonder.unwrap_or(Lamp::Grijs), t("Niet vastgezet: Windows gebruikt zijn eigen standaard.", "Not set: Windows uses its own default.")) },
        };
        uit.push(Bevinding { lamp, titel: t(c.t.0, c.t.1).into(), uitleg: format!("{} {}", t(c.u.0, c.u.1), extra),
            advies: if lamp == Lamp::Groen { String::new() } else if nl() { c.a.0.clone() } else { c.a.1.clone() }, sleutel: c.s.into() });
    }
    uit.push(Bevinding { lamp: Lamp::Grijs, titel: t("AI in Kladblok en Paint", "AI in Notepad and Paint").into(), sleutel: "kladblok".into(),
        uitleg: t("Kladblok en Paint kunnen AI-knoppen (Copilot) hebben. Die stand kan ik niet uitlezen. In Paint werkt Copilot alleen als je inlogt met een Microsoft-account.",
                  "Notepad and Paint may have AI (Copilot) buttons. I can't read that setting. In Paint, Copilot only works when you sign in with a Microsoft account.").into(),
        advies: t("Kijk zelf: Kladblok > tandwiel (Instellingen) > Copilot/AI uit, als die er staat. In Paint: niet inloggen met je Microsoft-account.",
                  "Check yourself: Notepad > gear (Settings) > Copilot/AI off, if present. In Paint: don't sign in with your Microsoft account.").into() });
    uit
}
fn lees_json(n: &str) -> Option<Value> { std::fs::read_to_string(cache().join(n)).ok().and_then(|s| serde_json::from_str(&s).ok()) }
fn schrijf_json(n: &str, v: &Value) { let p = cache().join(n); let tmp = p.with_extension("tmp"); if std::fs::write(&tmp, serde_json::to_string_pretty(v).unwrap_or_default()).is_ok() { let _ = std::fs::rename(&tmp, &p); } }
fn lamp_str(l: Lamp) -> &'static str { match l { Lamp::Groen => "goed", Lamp::Geel => "let_op", Lamp::Rood => "slecht", Lamp::Grijs => "onbekend" } }
/// (nu, veranderd sinds vorige keer, vorige tijd)
pub fn privacy_veranderd() -> (Vec<Bevinding>, Vec<Bevinding>, Option<String>) {
    let oud = lees_json("wachter_privacy.json");
    let nu = privacy();
    let mut veranderd = vec![];
    if let Some(o) = &oud { for b in &nu { if o["stand"][&b.sleutel].as_str() == Some("goed") && b.lamp != Lamp::Groen { veranderd.push(b.clone()); } } }
    let stand: Map<String, Value> = nu.iter().map(|b| (b.sleutel.clone(), json!(lamp_str(b.lamp)))).collect();
    schrijf_json("wachter_privacy.json", &json!({"tijd": chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), "stand": stand}));
    (nu, veranderd, oud.and_then(|o| o["tijd"].as_str().map(String::from)))
}

// ---------------------------------------------------------------- wat start er nieuw mee?
#[derive(Clone)]
pub struct Item { pub soort: String, pub naam: String, pub wat: String }
fn alle_opstart() -> Map<String, Value> {
    let mut m = Map::new();
    for pad in [r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce", r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
                r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce", r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"] {
        let (h, rest) = pad.split_once('\\').unwrap();
        for (n, w) in reg_waarden(h, rest) { m.insert(format!("run|{}|{}", pad, n), json!({"soort": "opstart", "naam": n, "wat": w.chars().take(300).collect::<String>(), "waar": pad})); }
    }
    for (map, _) in opstartmappen() {
        if let Ok(l) = std::fs::read_dir(&map) { for e in l.flatten() {
            let f = e.file_name().to_string_lossy().to_string();
            if f.eq_ignore_ascii_case("desktop.ini") { continue; }
            let stam = Path::new(&f).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(f.clone());
            m.insert(format!("map|{}|{}", map.display(), f), json!({"soort": "opstart", "naam": stam, "wat": e.path().to_string_lossy(), "waar": map.to_string_lossy()}));
        }}
    }
    for tk in ps_json("Get-ScheduledTask | Where-Object { $_.TaskPath -notlike '\\Microsoft\\*' } | Select-Object TaskName, TaskPath, @{n='Doet';e={($_.Actions | ForEach-Object { $_.Execute + ' ' + $_.Arguments }) -join ' ; '}}", 60000) {
        let n = js(&tk, "TaskName"); if n.is_empty() { continue; }
        m.insert(format!("taak|{}{}", js(&tk, "TaskPath"), n), json!({"soort": "taak", "naam": n, "wat": js(&tk, "Doet").chars().take(300).collect::<String>(), "waar": js(&tk, "TaskPath")}));
    }
    for s in ps_json("Get-CimInstance Win32_Service | Where-Object { $_.StartMode -eq 'Auto' -and $_.PathName -and $_.PathName -notmatch '\\\\Windows\\\\(System32|SysWOW64|servicing|Microsoft.NET)' } | Select-Object Name, DisplayName, PathName", 60000) {
        let n = js(&s, "Name"); if n.is_empty() { continue; }
        let d = js(&s, "DisplayName");
        m.insert(format!("dienst|{}", n), json!({"soort": "dienst", "naam": if d.is_empty() { n.clone() } else { d }, "wat": js(&s, "PathName").chars().take(300).collect::<String>(), "waar": "Windows-diensten"}));
    }
    m
}
fn item(v: &Value) -> Item { Item { soort: v["soort"].as_str().unwrap_or("").into(), naam: v["naam"].as_str().unwrap_or("").into(), wat: v["wat"].as_str().unwrap_or("").into() } }
/// (nieuw, weg, aantal, vorige tijd of None = eerste keer)
pub fn opstart_nieuw() -> (Vec<Item>, Vec<Item>, usize, Option<String>) {
    let oud = lees_json("wachter_opstart.json");
    let nu = alle_opstart();
    let (mut nieuw, mut weg) = (vec![], vec![]);
    if let Some(o) = &oud { if let Some(oi) = o["items"].as_object() {
        for (k, v) in &nu { if !oi.contains_key(k) { nieuw.push(item(v)); } }
        for (k, v) in oi { if !nu.contains_key(k) { weg.push(item(v)); } }
    }}
    let n = nu.len();
    schrijf_json("wachter_opstart.json", &json!({"tijd": chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), "items": nu}));
    (nieuw, weg, n, oud.and_then(|o| o["tijd"].as_str().map(String::from)))
}

// ---------------------------------------------------------------- wie heeft verbinding met internet?
fn publiek(ip: &str) -> bool {
    match ip.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(a)) => !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_multicast() || a.is_unspecified() || a.is_broadcast()),
        Ok(std::net::IpAddr::V6(a)) => { let s = a.segments()[0]; !(a.is_loopback() || a.is_multicast() || a.is_unspecified() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80) }
        Err(_) => false,
    }
}
pub struct Buiten { pub naam: String, pub pad: String, pub aantal: usize, pub lamp: Lamp }
pub fn naar_buiten() -> Vec<Buiten> {
    let d = ps_json("$p=@{}; Get-Process | ForEach-Object { $p[$_.Id] = @($_.ProcessName, $_.Path) }; Get-NetTCPConnection -State Established -ErrorAction SilentlyContinue | ForEach-Object { [pscustomobject]@{ Ip=$_.RemoteAddress; Naam=$p[[int]$_.OwningProcess][0]; Pad=$p[[int]$_.OwningProcess][1] } }", 60000);
    let mut g: HashMap<String, Buiten> = HashMap::new();
    for c in d {
        if !publiek(&js(&c, "Ip")) { continue; }
        let n = { let x = js(&c, "Naam"); if x.is_empty() { "?".to_string() } else { x } };
        let e = g.entry(n.clone()).or_insert(Buiten { naam: n, pad: js(&c, "Pad"), aantal: 0, lamp: Lamp::Grijs });
        e.aantal += 1;
    }
    let mut v: Vec<Buiten> = g.into_values().map(|mut b| {
        let l = b.pad.to_lowercase();
        b.lamp = if l.is_empty() { Lamp::Grijs } else if ["\\windows\\", "\\program files\\", "\\program files (x86)\\"].iter().any(|x| l.contains(x)) { Lamp::Groen }
                 else if ["\\appdata\\local\\temp\\", "\\downloads\\", "\\temp\\"].iter().any(|x| l.contains(x)) { Lamp::Rood } else { Lamp::Geel };
        b
    }).collect();
    v.sort_by_key(|b| (std::cmp::Reverse(match b.lamp { Lamp::Rood => 3, Lamp::Geel => 2, Lamp::Grijs => 1, Lamp::Groen => 0 }), std::cmp::Reverse(b.aantal)));
    v
}

// ---------------------------------------------------------------- het tabblad
pub struct WachterTab {
    sub: u8,
    pk: Option<Arc<Klus<(Vec<Bevinding>, Vec<Bevinding>, Option<String>)>>>, privacy: Option<(Vec<Bevinding>, Vec<Bevinding>, Option<String>)>,
    ok: Option<Arc<Klus<(Vec<Item>, Vec<Item>, usize, Option<String>)>>>, opstart: Option<(Vec<Item>, Vec<Item>, usize, Option<String>)>,
    bk: Option<Arc<Klus<Vec<Buiten>>>>, buiten: Option<Vec<Buiten>>,
}
impl WachterTab {
    pub fn new() -> Self { WachterTab { sub: 0, pk: None, privacy: None, ok: None, opstart: None, bk: None, buiten: None } }
    pub fn voorbeeld(&mut self, sub: u8) {
        self.sub = sub;
        if sub == 1 {
            let mut p = privacy();
            for b in p.iter_mut() {
                let eerste = b.uitleg.split(". ").next().unwrap_or("").trim_end_matches('.').to_string();
                if b.sleutel == "bing" { b.lamp = Lamp::Geel; b.uitleg = format!("{}. {}", eerste, t("Staat AAN.", "Is ON.")); b.advies = t("Instellingen > Privacy en beveiliging > Zoekmachtigingen > 'Zoekmarkeringen' en 'Cloud-inhoud zoeken' uit.", "Settings > Privacy & security > Search permissions > 'Search highlights' and cloud content search off.").into(); }
                if b.sleutel == "widgets" { b.lamp = Lamp::Geel; b.uitleg = format!("{}. {}", eerste, t("Staat AAN.", "Is ON.")); b.advies = t("Instellingen > Persoonlijke instellingen > Taakbalk > Widgets uit.", "Settings > Personalization > Taskbar > Widgets off.").into(); }
            }
            let v: Vec<Bevinding> = p.iter().filter(|b| b.sleutel == "bing").cloned().collect();
            self.privacy = Some((p, v, Some("2026-11-24 09:12".into())));
        }
        if sub == 3 {
            self.buiten = Some(vec![Buiten { naam: "chrome".into(), pad: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(), aantal: 14, lamp: Lamp::Groen },
                Buiten { naam: "update_helper".into(), pad: r"C:\Users\Gebruiker\AppData\Local\Temp\update_helper.exe".into(), aantal: 2, lamp: Lamp::Rood },
                Buiten { naam: "Spotify".into(), pad: r"C:\Users\Gebruiker\AppData\Roaming\Spotify\Spotify.exe".into(), aantal: 3, lamp: Lamp::Geel },
                Buiten { naam: "OneDrive".into(), pad: r"C:\Program Files\Microsoft OneDrive\OneDrive.exe".into(), aantal: 2, lamp: Lamp::Groen }]);
        }
    }
    pub fn ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, db: &Db) {
        ui.horizontal_wrapped(|ui| {
            for (i, s) in [t("Wacht en planning", "Watch and schedule"), t("Privacy", "Privacy"), t("Nieuw bij opstarten", "New at startup"), t("Verbinding met internet", "Internet connections")].iter().enumerate() {
                if sub_knop(ui, s, self.sub == i as u8).clicked() { self.sub = i as u8; }
            }
        });
        ui.add_space(8.0);
        let wacht_even = |ui: &mut egui::Ui, s: &str| { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new(s).size(18.0).color(TEKST)); }); ctx.request_repaint_after(Duration::from_millis(300)); };
        match self.sub {
            0 => self.wacht_ui(ui, db),
            1 => {
                if self.privacy.is_none() && self.pk.is_none() { self.pk = Some(klus(|_| privacy_veranderd())); }
                if let Some(k) = self.pk.clone() { if let Some(r) = k.uit.lock().unwrap().take() { self.privacy = Some(r); self.pk = None; } else { wacht_even(ui, t("Privacy-instellingen bekijken...", "Checking privacy settings...")); return; } }
                let (nu, veranderd, vorige) = self.privacy.as_ref().unwrap();
                ui.label(RichText::new(t("Heeft Windows (na een update) iets weer aangezet? DraveGuard kijkt alleen en vertelt waar je het zelf uitzet.", "Did Windows (after an update) switch something back on? DraveGuard only looks and tells you where to switch it off.")).size(17.0).color(TEKST));
                match vorige { Some(v) => ui.label(RichText::new(format!("{} {}", t("Vorige keer gekeken:", "Last checked:"), v)).size(15.0).color(ZACHT)), None => ui.label(RichText::new(t("Eerste keer kijken: volgende keer zie je wat er veranderd is.", "First look: next time you'll see what changed.")).size(15.0).color(ZACHT)) };
                if knop(ui, t("Opnieuw kijken", "Check again"), false).clicked() { self.privacy = None; return; }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if !veranderd.is_empty() { ui.label(RichText::new(format!("{} {}", t("Sinds de vorige keer weer AAN gezet:", "Switched back ON since last time:"), veranderd.iter().map(|b| b.titel.as_str()).collect::<Vec<_>>().join(", "))).size(18.0).strong().color(FOUT)); }
                    for b in nu { kaart(ui, b.lamp, &b.titel, &b.uitleg, &b.advies); }
                });
            }
            2 => {
                if self.opstart.is_none() && self.ok.is_none() { self.ok = Some(klus(|_| opstart_nieuw())); }
                if let Some(k) = self.ok.clone() { if let Some(r) = k.uit.lock().unwrap().take() { self.opstart = Some(r); self.ok = None; } else { wacht_even(ui, t("Kijken wat er meestart (taken en diensten ook)...", "Checking what starts (tasks and services too)...")); return; } }
                let (nieuw, weg, n, vorige) = self.opstart.as_ref().unwrap();
                if knop(ui, t("Opnieuw kijken", "Check again"), false).clicked() { self.opstart = None; return; }
                match vorige {
                    None => kaart(ui, Lamp::Groen, t("Eerste keer kijken", "First look"), &format!("{} ({}). {}", t("Ik heb opgeschreven wat er nu meestart", "I noted what starts now"), n, t("Volgende keer zie je wat er nieuw is.", "Next time you'll see what's new.")), ""),
                    Some(v) if nieuw.is_empty() => kaart(ui, Lamp::Groen, t("Niets nieuws", "Nothing new"), &format!("{} ({}) {}", t("Sinds de vorige keer", "Since last time"), v, t("is er niets bijgekomen dat meestart.", "nothing new starts with Windows.")), ""),
                    Some(v) => kaart(ui, Lamp::Geel, &format!("{} {}", nieuw.len(), t("nieuw", "new")), &format!("{} {} {}", t("Sinds", "Since"), v, t("start er iets nieuws mee:", "something new starts:")),
                                     t("Ken je het niet? Kijk het na bij Systeem > Opstarten of Onderhoud > Adware.", "Don't recognise it? Check it under System > Startup or Maintenance > Adware.")),
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (lijst, kop, kl) in [(nieuw, t("Nieuw", "New"), LETOP), (weg, t("Verdwenen", "Gone"), ZACHT)] {
                        if lijst.is_empty() { continue; }
                        ui.label(RichText::new(kop).size(19.0).strong().color(kl));
                        for i in lijst {
                            let soort = match i.soort.as_str() { "taak" => t("Geplande taak", "Scheduled task"), "dienst" => t("Dienst", "Service"), _ => t("Start mee", "Startup") };
                            ui.horizontal(|ui| { ui.label(RichText::new(format!("{}  ", soort)).size(15.0).color(ZACHT)); ui.label(RichText::new(&i.naam).size(17.0).strong().color(TEKST)); });
                            ui.label(RichText::new(&i.wat).size(14.0).color(ZACHT));
                        }
                    }
                });
            }
            _ => {
                if self.buiten.is_none() && self.bk.is_none() { self.bk = Some(klus(|_| naar_buiten())); }
                if let Some(k) = self.bk.clone() { if let Some(r) = k.uit.lock().unwrap().take() { self.buiten = Some(r); self.bk = None; } else { wacht_even(ui, t("Verbindingen bekijken...", "Checking connections...")); return; } }
                ui.label(RichText::new(t("Programma's die op dit moment verbinding hebben met internet. Groen = gewone plek, geel = ongewone plek, rood = uit Temp of Downloads.",
                    "Programs connected to the internet right now. Green = normal place, yellow = unusual place, red = from Temp or Downloads.")).size(17.0).color(TEKST));
                if knop(ui, t("Opnieuw kijken", "Check again"), false).clicked() { self.buiten = None; return; }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let b = self.buiten.as_ref().unwrap();
                    if b.is_empty() { ui.label(RichText::new(t("Geen verbindingen gevonden.", "No connections found.")).size(18.0).color(ZACHT)); }
                    for x in b {
                        let pad = if x.pad.is_empty() { t("onbekende plek (systeem of beveiligd)", "unknown location (system or protected)").to_string() } else { x.pad.clone() };
                        kaart(ui, x.lamp, &x.naam, &format!("{} {}. {} {}", x.aantal, t("verbinding(en)", "connection(s)"), t("Staat in:", "Located in:"), pad),
                              if x.lamp == Lamp::Groen { "" } else { t("Ken je dit programma? Zo niet: scan het met DraveGuard of blokkeer het in je firewall.", "Do you know this program? If not: scan it with DraveGuard or block it in your firewall.") });
                    }
                });
            }
        }
    }
    fn wacht_ui(&mut self, ui: &mut egui::Ui, db: &Db) {
        egui::Frame::new().fill(PANEL).corner_radius(10.0).inner_margin(14.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut aan = db.meta("rt_on") == "1";
            if ui.checkbox(&mut aan, RichText::new(t("Realtime wacht aan", "Real-time watch on")).size(21.0).strong().color(TEKST)).changed() {
                db.zet_meta("rt_on", if aan { "1" } else { "0" });
                log(if aan { "realtime wacht aan" } else { "realtime wacht uit" });
            }
            ui.label(RichText::new(t("DraveGuard kijkt elke 15 seconden of er nieuwe bestanden zijn in Downloads, Bureaublad en Temp, en scant ze meteen. Vindt hij iets, dan springt hij naar voren.",
                "Every 15 seconds DraveGuard checks Downloads, Desktop and Temp for new files and scans them right away. If it finds something, it pops up.")).size(16.0).color(ZACHT));
            ui.label(RichText::new(t("Sluit je het venster terwijl de wacht aan staat, dan blijft DraveGuard in het systeemvak (rechts onderin).",
                "If you close the window while the watch is on, DraveGuard stays in the system tray (bottom right).")).size(16.0).color(ZACHT));
            if aan { ui.label(RichText::new(format!("{} {}", wacht().bekeken.load(Ordering::Relaxed), t("nieuwe bestanden bekeken sinds de start.", "new files checked since start."))).size(16.0).color(GOED)); }
        });
        ui.add_space(10.0);
        egui::Frame::new().fill(PANEL).corner_radius(10.0).inner_margin(14.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut aan = db.meta("sched_on") == "1";
            if ui.checkbox(&mut aan, RichText::new(t("Geplande snelscan", "Scheduled quick scan")).size(21.0).strong().color(TEKST)).changed() { db.zet_meta("sched_on", if aan { "1" } else { "0" }); }
            let dag_modus = db.meta("sched_mode") == "dag";
            ui.horizontal(|ui| {
                if sub_knop(ui, t("Elke week", "Every week"), !dag_modus).clicked() { db.zet_meta("sched_mode", "week"); }
                if sub_knop(ui, t("Elke dag", "Every day"), dag_modus).clicked() { db.zet_meta("sched_mode", "dag"); }
            });
            if !dag_modus {
                let dag = db.meta("sched_day").parse::<usize>().unwrap_or(6).min(6);
                let namen = if nl() { ["ma", "di", "wo", "do", "vr", "za", "zo"] } else { ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] };
                ui.horizontal(|ui| { for (i, n) in namen.iter().enumerate() { if sub_knop(ui, n, dag == i).clicked() { db.zet_meta("sched_day", &i.to_string()); } } });
            }
            ui.scope(|ui| {
                ui.style_mut().override_font_id = Some(egui::FontId::proportional(22.0));
                ui.spacing_mut().interact_size = Vec2::new(64.0, 38.0);
                ui.horizontal(|ui| {
                let mut u = db.meta("sched_hour").parse::<u32>().unwrap_or(10).min(23);
                let mut m = db.meta("sched_min").parse::<u32>().unwrap_or(0).min(59);
                ui.label(RichText::new(t("Tijd:", "Time:")).size(18.0).color(TEKST));
                if ui.add(egui::DragValue::new(&mut u).range(0..=23).custom_formatter(|n, _| format!("{:02}", n as u32))).changed() { db.zet_meta("sched_hour", &u.to_string()); }
                ui.label(RichText::new(":").size(18.0));
                if ui.add(egui::DragValue::new(&mut m).range(0..=59).speed(0.3).custom_formatter(|n, _| format!("{:02}", n as u32))).changed() { db.zet_meta("sched_min", &m.to_string()); }
                ui.label(RichText::new(t("(slepen of klikken en typen)", "(drag, or click and type)")).size(15.0).color(ZACHT));
                });
            });
            ui.label(RichText::new(t("De scan draait alleen als DraveGuard open staat of in het systeemvak zit. Gemist? Dan doet hij hem zodra hij weer draait (op dezelfde dag).",
                "The scan only runs while DraveGuard is open or in the tray. Missed? It runs as soon as it's running again (same day).")).size(15.0).color(ZACHT));
            let r = db.meta("sched_result");
            if !r.is_empty() { ui.label(RichText::new(format!("{} {}", t("Laatste geplande scan:", "Last scheduled scan:"), r)).size(16.0).color(TEKST)); }
        });
    }
}
