// DraveGuard - Systeem: geheugen, processor, schijf, processen (met lek-wacht) en opstartitems (omkeerbaar).
// Eerlijk: we "boosten" geen RAM. Ongebruikt geheugen is cache, geen verspilling.
use crate::*;
use std::collections::{HashMap, VecDeque};
use winreg::enums::*;
use winreg::types::FromRegValue;
use winreg::RegKey;

// Deze raken we NOOIT aan: Windows valt om als je ze afsluit.
const BESCHERMD: &[&str] = &["system", "system idle process", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe",
    "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe", "memory compression", "sihost.exe",
    "ctfmon.exe", "explorer.exe", "msmpeng.exe", "drave_guard.exe", "draveguard.exe"];

pub struct Proc { pub pid: u32, pub naam: String, pub mem: u64, pub cpu: f32 }
impl Proc { pub fn beschermd(&self) -> bool { self.naam.is_empty() || self.pid <= 4 || BESCHERMD.contains(&self.naam.to_lowercase().as_str()) } }

// ---------------------------------------------------------------- register-hulp (ook voor Wachter en Onderhoud)
pub fn hive(n: &str) -> RegKey { RegKey::predef(if n.eq_ignore_ascii_case("HKLM") { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }) }
pub fn reg_tekst(k: &RegKey, naam: &str) -> Option<String> {
    let v = k.get_raw_value(naam).ok()?;
    match v.vtype {
        REG_DWORD => u32::from_reg_value(&v).ok().map(|x| x.to_string()),
        REG_QWORD => u64::from_reg_value(&v).ok().map(|x| x.to_string()),
        REG_SZ | REG_EXPAND_SZ | REG_MULTI_SZ => String::from_reg_value(&v).ok(),
        _ => None,
    }
}
/// "HKCU\Software\...|Waarde" -> getal (DWORD of tekst-getal)
pub fn reg_getal(pad: &str) -> Option<i64> {
    let (sleutel, naam) = pad.split_once('|')?;
    let (h, rest) = sleutel.split_once('\\')?;
    let vlag = if h == "HKLM" { KEY_READ | KEY_WOW64_64KEY } else { KEY_READ };
    let k = hive(h).open_subkey_with_flags(rest, vlag).ok()?;
    reg_tekst(&k, naam)?.trim().parse().ok()
}
pub fn reg_waarden(h: &str, sub: &str) -> Vec<(String, String)> {
    let Ok(k) = hive(h).open_subkey_with_flags(sub, KEY_READ) else { return vec![] };
    k.enum_values().flatten().map(|(n, _)| n).collect::<Vec<_>>().into_iter().map(|n| { let w = reg_tekst(&k, &n).unwrap_or_default(); (n, w) }).collect()
}

// ---------------------------------------------------------------- opstartitems (zelfde backup-indeling als DraveGuard 1.x)
#[derive(Clone)]
pub struct StartItem { pub naam: String, pub waarde: String, pub bron: String, pub scope: String, pub pad: String, pub subkey: String, pub uit: bool, pub keep: String }
impl StartItem { pub fn id(&self) -> String { format!("{}|{}|{}", self.bron, self.subkey, self.naam) } }
const RUN: &[(&str, &str, (&str, &str))] = &[
    ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", ("Gebruiker", "User")),
    ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", ("Systeem", "System")),
    ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", ("Systeem (32-bit)", "System (32-bit)")),
];
const KEEP: &[(&str, (&str, &str))] = &[("defender", ("Beveiliging", "Security")), ("msmpeng", ("Beveiliging", "Security")), ("securityhealth", ("Beveiliging", "Security")),
    ("avast", ("Beveiliging", "Security")), ("avg", ("Beveiliging", "Security")), ("kaspersky", ("Beveiliging", "Security")), ("bitdefender", ("Beveiliging", "Security")),
    ("norton", ("Beveiliging", "Security")), ("eset", ("Beveiliging", "Security")), ("malwarebytes", ("Beveiliging", "Security")),
    ("realtek", ("Geluid/driver", "Sound/driver")), ("audio", ("Geluid/driver", "Sound/driver")), ("nvidia", ("Grafische driver", "Graphics driver")),
    ("igfx", ("Grafische driver", "Graphics driver")), ("amd", ("Grafische driver", "Graphics driver")), ("radeon", ("Grafische driver", "Graphics driver")),
    ("synaptics", ("Touchpad", "Touchpad")), ("elan", ("Touchpad", "Touchpad")), ("onedrive", ("Cloud-synchronisatie", "Cloud sync")),
    ("dropbox", ("Cloud-synchronisatie", "Cloud sync")), ("google drive", ("Cloud-synchronisatie", "Cloud sync")), ("nextcloud", ("Cloud-synchronisatie", "Cloud sync")),
    ("bluetooth", ("Bluetooth", "Bluetooth")), ("intel", ("Driver", "Driver"))];
fn keep(naam: &str, waarde: &str) -> String {
    let s = format!("{} {}", naam, waarde).to_lowercase();
    KEEP.iter().find(|(k, _)| s.contains(k)).map(|(_, r)| t(r.0, r.1).to_string()).unwrap_or_default()
}
pub fn opstartmappen() -> Vec<(PathBuf, (&'static str, &'static str))> {
    vec![(thuis().join(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup"), ("Opstartmap (gebruiker)", "Startup folder (user)")),
         (PathBuf::from(std::env::var("PROGRAMDATA").unwrap_or(r"C:\ProgramData".into())).join(r"Microsoft\Windows\Start Menu\Programs\StartUp"), ("Opstartmap (systeem)", "Startup folder (system)"))]
}
fn backup_pad() -> PathBuf { cache().join("startup_backup.json") }
fn lees_backup() -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(backup_pad()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn schrijf_backup(b: &serde_json::Map<String, serde_json::Value>) { let _ = std::fs::write(backup_pad(), serde_json::to_string_pretty(b).unwrap_or_default()); }
pub fn opstart_lijst() -> Vec<StartItem> {
    let mut v = Vec::new();
    for (h, sub, scope) in RUN {
        let bron = format!("{}{}", h, if sub.contains("WOW6432") { "32" } else { "" });
        for (n, w) in reg_waarden(h, sub) {
            let keep = keep(&n, &w);
            v.push(StartItem { naam: n, waarde: w, bron: bron.clone(), scope: t(scope.0, scope.1).into(), pad: String::new(), subkey: sub.to_string(), uit: false, keep });
        }
    }
    for (map, scope) in opstartmappen() {
        let Ok(l) = std::fs::read_dir(&map) else { continue };
        for e in l.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.eq_ignore_ascii_case("desktop.ini") || !e.path().is_file() { continue; }
            let p = e.path().to_string_lossy().to_string();
            v.push(StartItem { keep: keep(&n, &p), naam: n, waarde: p.clone(), bron: "map".into(), scope: t(scope.0, scope.1).into(), pad: p, subkey: String::new(), uit: false });
        }
    }
    for (_, r) in lees_backup() {
        let g = |k: &str| r.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        v.push(StartItem { keep: keep(&g("naam"), &g("waarde")), naam: g("naam"), waarde: g("waarde"), bron: g("bron"), scope: g("scope"), pad: g("pad"), subkey: g("subkey"), uit: true });
    }
    v.sort_by_key(|i| (i.uit, i.naam.to_lowercase()));
    v
}
fn rechten(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied { t("geen rechten: start DraveGuard als beheerder", "no rights: run DraveGuard as administrator").into() } else { e.to_string() }
}
pub fn uitzetten(it: &StartItem) -> Result<(), String> {
    let mut b = lees_backup();
    let mut rec = serde_json::Map::new();
    for (k, w) in [("naam", &it.naam), ("waarde", &it.waarde), ("bron", &it.bron), ("scope", &it.scope)] { rec.insert(k.into(), w.clone().into()); }
    if it.bron == "map" {
        let p = Path::new(&it.pad);
        if !p.is_file() { return Err(t("bestand niet gevonden", "file not found").into()); }
        let dm = cache().join("startup_disabled"); let _ = std::fs::create_dir_all(&dm);
        let mut doel = dm.join(p.file_name().unwrap_or_default());
        if doel.exists() { doel = dm.join(format!("{}_{}", chrono::Local::now().timestamp(), p.file_name().unwrap_or_default().to_string_lossy())); }
        if std::fs::rename(p, &doel).is_err() { std::fs::copy(p, &doel).map_err(rechten)?; std::fs::remove_file(p).map_err(rechten)?; }
        rec.insert("pad".into(), it.pad.clone().into()); rec.insert("opslag".into(), doel.to_string_lossy().to_string().into());
    } else {
        let h = if it.bron == "HKCU" { "HKCU" } else { "HKLM" };
        let k = hive(h).open_subkey_with_flags(&it.subkey, KEY_READ | KEY_WRITE).map_err(rechten)?;
        k.delete_value(&it.naam).map_err(rechten)?;
        rec.insert("subkey".into(), it.subkey.clone().into());
    }
    b.insert(it.id(), serde_json::Value::Object(rec));
    schrijf_backup(&b);
    log(&format!("opstart uitgezet: {}", it.naam));
    Ok(())
}
pub fn aanzetten(it: &StartItem) -> Result<(), String> {
    let mut b = lees_backup();
    let Some(r) = b.get(&it.id()).cloned() else { return Err(t("geen backup gevonden", "no backup found").into()) };
    let g = |k: &str| r.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    if g("bron") == "map" {
        let (opslag, terug) = (g("opslag"), g("pad"));
        if !Path::new(&opslag).is_file() { return Err(t("opgeslagen bestand is weg", "stored file is gone").into()); }
        if let Some(m) = Path::new(&terug).parent() { let _ = std::fs::create_dir_all(m); }
        if std::fs::rename(&opslag, &terug).is_err() { std::fs::copy(&opslag, &terug).map_err(rechten)?; let _ = std::fs::remove_file(&opslag); }
    } else {
        let h = if g("bron") == "HKCU" { "HKCU" } else { "HKLM" };
        let (k, _) = hive(h).create_subkey(g("subkey")).map_err(rechten)?;
        k.set_value(g("naam"), &g("waarde")).map_err(rechten)?;
    }
    b.remove(&it.id());
    schrijf_backup(&b);
    log(&format!("opstart teruggezet: {}", it.naam));
    Ok(())
}

// ---------------------------------------------------------------- schijf C:
fn schijf_c() -> (u64, u64) {
    #[cfg(windows)] {
        #[link(name = "kernel32")] extern "system" { fn GetDiskFreeSpaceExW(p: *const u16, a: *mut u64, t: *mut u64, f: *mut u64) -> i32; }
        let p: Vec<u16> = format!("{}\\", std::env::var("SystemDrive").unwrap_or("C:".into())).encode_utf16().chain([0]).collect();
        let (mut a, mut tot, mut v) = (0u64, 0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(p.as_ptr(), &mut a, &mut tot, &mut v) } != 0 { return (tot - v, tot); }
    }
    (0, 0)
}

// ---------------------------------------------------------------- het tabblad
pub struct Systeem {
    sys: sysinfo::System, laatst: Option<Instant>, pub procs: Vec<Proc>, mem: (u64, u64), cpu: f32, schijf: (u64, u64),
    hist: HashMap<u32, VecDeque<u64>>, meting: Option<Instant>, pub lekken: Vec<(String, u32, f64)>,
    sub: u8, items: Option<Vec<StartItem>>, kill: Option<(u32, String)>, pids: HashMap<String, Vec<u32>>,
}
impl Systeem {
    pub fn new() -> Self {
        Systeem { sys: sysinfo::System::new(), laatst: None, procs: vec![], mem: (0, 0), cpu: 0.0, schijf: (0, 0), hist: HashMap::new(), meting: None, lekken: vec![], sub: 0, items: None, kill: None, pids: HashMap::new() }
    }
    pub fn voorbeeld(&mut self, opstart: bool) {
        self.laatst = Some(Instant::now() + Duration::from_secs(3600));
        self.mem = (9_800_000_000, 17_100_000_000); self.cpu = 12.0; self.schijf = (148_000_000_000, 255_000_000_000);
        let v = [("chrome.exe", 14, 2_900_000_000u64, 3.1f32), ("explorer.exe", 1, 310_000_000, 0.4), ("MsMpEng.exe", 1, 260_000_000, 0.2), ("Spotify.exe", 5, 240_000_000, 0.9),
                 ("Teams.exe", 4, 220_000_000, 0.5), ("svchost.exe", 78, 980_000_000, 0.6), ("dwm.exe", 1, 160_000_000, 1.1), ("OneDrive.exe", 1, 110_000_000, 0.1),
                 ("Discord.exe", 6, 380_000_000, 0.3), ("SearchHost.exe", 1, 95_000_000, 0.0), ("DraveGuard.exe", 1, 80_000_000, 0.4)];
        let mut l: Vec<Proc> = v.iter().enumerate().map(|(i, (n, k, m, c))| { self.pids.insert(n.to_lowercase(), (0..*k as u32).map(|x| 1000 + i as u32 * 100 + x).collect()); Proc { pid: 1000 + i as u32 * 100, naam: n.to_string(), mem: *m, cpu: *c } }).collect();
        l.sort_by_key(|p| std::cmp::Reverse(p.mem));
        self.procs = l;
        self.lekken = vec![("Teams.exe".into(), 1400, 212.0)];
        if opstart {
            self.sub = 1;
            let it = |n: &str, w: &str, sc: &str, uit: bool, keep: &str| StartItem { naam: n.into(), waarde: w.into(), bron: "HKCU".into(), scope: sc.into(), pad: String::new(), subkey: String::new(), uit, keep: keep.into() };
            self.items = Some(vec![
                it("OneDrive", r#""C:\Program Files\Microsoft OneDrive\OneDrive.exe" /background"#, t("Gebruiker", "User"), false, t("Cloud-synchronisatie", "Cloud sync")),
                it("SecurityHealth", r"C:\Windows\system32\SecurityHealthSystray.exe", t("Systeem", "System"), false, t("Beveiliging", "Security")),
                it("Spotify", r#""C:\Users\Gebruiker\AppData\Roaming\Spotify\Spotify.exe" /minimized"#, t("Gebruiker", "User"), false, ""),
                it("Steam", r#""C:\Program Files (x86)\Steam\steam.exe" -silent"#, t("Gebruiker", "User"), false, ""),
                it("Discord", r"C:\Users\Gebruiker\AppData\Local\Discord\Update.exe --processStart Discord.exe", t("Gebruiker", "User"), true, ""),
            ]);
        }
    }
    fn ververs(&mut self) {
        self.sys.refresh_memory();
        self.sys.refresh_cpu_usage();
        self.sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        self.mem = (self.sys.used_memory(), self.sys.total_memory());
        self.cpu = self.sys.global_cpu_usage();
        self.schijf = schijf_c();
        let n = self.sys.cpus().len().max(1) as f32;
        let mut v: Vec<Proc> = self.sys.processes().iter().map(|(pid, p)| Proc { pid: pid.as_u32(), naam: p.name().to_string_lossy().to_string(), mem: p.memory(), cpu: p.cpu_usage() / n }).collect();
        v.sort_by_key(|p| std::cmp::Reverse(p.mem));
        // lek-wacht: elke minuut meten; groeit een proces boven 300 MB met 150 MB over 5 metingen, dan melden
        if self.meting.map_or(true, |m| m.elapsed().as_secs() >= 60) {
            self.meting = Some(Instant::now());
            let mut gezien = std::collections::HashSet::new();
            self.lekken.clear();
            for p in v.iter().take(40) {
                gezien.insert(p.pid);
                let h = self.hist.entry(p.pid).or_default();
                h.push_back(p.mem); if h.len() > 5 { h.pop_front(); }
                if h.len() >= 5 { let groei = (p.mem as f64 - h[0] as f64) / 1048576.0; if p.mem >= 300 << 20 && groei >= 150.0 { self.lekken.push((p.naam.clone(), p.pid, groei)); } }
            }
            self.hist.retain(|k, _| gezien.contains(k));
        }
        // per programma samenvoegen (chrome.exe 12x is één regel)
        let mut groep: Vec<Proc> = Vec::new();
        let mut pids: HashMap<String, Vec<u32>> = HashMap::new();
        for p in v { let k = p.naam.to_lowercase();
            pids.entry(k.clone()).or_default().push(p.pid);
            if let Some(g) = groep.iter_mut().find(|g| g.naam.to_lowercase() == k) { g.mem += p.mem; g.cpu += p.cpu; } else { groep.push(p); } }
        groep.sort_by_key(|p| std::cmp::Reverse(p.mem));
        groep.truncate(25);
        self.pids = pids;
        self.procs = groep;
        self.laatst = Some(Instant::now());
    }
    fn meter(ui: &mut egui::Ui, titel: &str, frac: f32, tekst: String) {
        let kleur = if frac > 0.9 { FOUT } else if frac > 0.75 { LETOP } else { GOED };
        ui.vertical(|ui| {
            ui.label(RichText::new(titel).size(18.0).strong().color(TEKST));
            ui.add(egui::ProgressBar::new(frac.clamp(0.0, 1.0)).fill(kleur).desired_height(28.0).desired_width(ui.available_width().min(360.0))
                .text(RichText::new(tekst).size(16.0).color(if frac > 0.3 { BG } else { TEKST }).strong()));
        });
    }
    pub fn ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) -> Option<String> {
        let mut melding = None;
        ui.horizontal(|ui| {
            for (i, s) in [t("Geheugen en processen", "Memory and processes"), t("Opstarten", "Startup")].iter().enumerate() {
                if sub_knop(ui, s, self.sub == i as u8).clicked() { self.sub = i as u8; }
            }
        });
        ui.add_space(8.0);
        if self.sub == 1 { return self.opstart_ui(ui); }
        if self.laatst.map_or(true, |l| l.elapsed().as_millis() > 2000) { self.ververs(); }
        ctx.request_repaint_after(Duration::from_millis(2000));
        ui.horizontal(|ui| {
            let w = (ui.available_width() / 3.0 - 12.0).max(200.0);
            ui.allocate_ui(Vec2::new(w, 70.0), |ui| Self::meter(ui, t("Geheugen", "Memory"), self.mem.0 as f32 / self.mem.1.max(1) as f32, format!("{} / {}", mens(self.mem.0), mens(self.mem.1))));
            ui.allocate_ui(Vec2::new(w, 70.0), |ui| Self::meter(ui, t("Processor", "Processor"), self.cpu / 100.0, format!("{:.0}%", self.cpu)));
            ui.allocate_ui(Vec2::new(w, 70.0), |ui| Self::meter(ui, t("Schijf C: (gebruikt)", "Drive C: (used)"), self.schijf.0 as f32 / self.schijf.1.max(1) as f32, format!("{} / {}", mens(self.schijf.0), mens(self.schijf.1))));
        });
        ui.label(RichText::new(t("Eerlijk: ongebruikt geheugen is geen verspilling, Windows gebruikt het als cache. DraveGuard 'boost' dus niets, maar laat zien wat veel gebruikt.",
            "Honestly: unused memory isn't wasted, Windows uses it as cache. So DraveGuard doesn't 'boost' anything, it shows what uses a lot.")).size(15.0).color(ZACHT));
        for (n, pid, g) in &self.lekken {
            kaart(ui, Lamp::Geel, &format!("{} {} (pid {})", t("Mogelijk geheugenlek:", "Possible memory leak:"), n, pid),
                  &format!("{} {:.0} MB {}", t("Groeide", "Grew"), g, t("in de laatste minuten.", "in the last minutes.")), t("Sluit het programma af en start het opnieuw als het traag wordt.", "Close and restart the program if things get slow."));
        }
        ui.add_space(6.0);
        ui.label(RichText::new(t("Grootste geheugengebruikers", "Biggest memory users")).size(20.0).strong().color(ACCENT2));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("procs").striped(true).spacing([18.0, 6.0]).show(ui, |ui| {
                for k in [t("Programma", "Program"), t("Geheugen", "Memory"), t("Processor", "CPU"), ""] { ui.label(RichText::new(k).size(16.0).strong().color(ZACHT)); }
                ui.end_row();
                for p in &self.procs {
                    let n = self.pids.get(&p.naam.to_lowercase()).map_or(1, |v| v.len());
                    ui.label(RichText::new(if n > 1 { format!("{}  ({}x)", p.naam, n) } else { p.naam.clone() }).size(17.0).color(TEKST));
                    ui.label(RichText::new(mens(p.mem)).size(17.0).color(ACCENT2));
                    ui.label(RichText::new(format!("{:.1}%", p.cpu)).size(17.0).color(TEKST));
                    if p.naam.to_lowercase().starts_with("draveguard") || p.naam.to_lowercase().starts_with("drave_guard") { ui.label(RichText::new(t("DraveGuard zelf", "DraveGuard itself")).size(15.0).color(ZACHT)); }
                    else if p.beschermd() { ui.label(RichText::new(t("Windows-onderdeel", "Windows part")).size(15.0).color(ZACHT)); }
                    else if ui.add(egui::Button::new(RichText::new(t("Afsluiten", "End")).size(15.0).color(TEKST)).fill(PANEL2).corner_radius(8.0)).clicked() { self.kill = Some((p.pid, p.naam.clone())); }
                    ui.end_row();
                }
            });
        });
        if let Some((pid, naam)) = self.kill.clone() {
            match vraag(ctx, &format!("{} '{}' {}", t("Wil je", "Do you want to end"), naam, t("afsluiten? Niet-opgeslagen werk in dat programma gaat verloren.", "? Unsaved work in that program will be lost.")), t("Ja, afsluiten", "Yes, end it")) {
                Some(true) => {
                    self.kill = None;
                    let lijst = self.pids.get(&naam.to_lowercase()).cloned().unwrap_or(vec![pid]);
                    let ok = lijst.iter().map(|x| self.sys.process(sysinfo::Pid::from_u32(*x)).map(|p| p.kill()).unwrap_or(true)).fold(true, |a, b| a && b);
                    melding = Some(if ok { log(&format!("proces afgesloten: {}", naam)); format!("{} {}", naam, t("is afgesloten.", "has been ended.")) }
                                   else { t("Afsluiten lukte niet (geen rechten? start als beheerder).", "Could not end it (no rights? run as administrator).").into() });
                    self.laatst = None;
                }
                Some(false) => self.kill = None,
                None => {}
            }
        }
        melding
    }
    fn opstart_ui(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let mut melding = None;
        if self.items.is_none() { self.items = Some(opstart_lijst()); }
        ui.label(RichText::new(t("Wat start er mee met Windows? Uitzetten is altijd terug te draaien. Geel = beter laten staan.", "What starts with Windows? Disabling can always be undone. Yellow = better leave it.")).size(17.0).color(TEKST));
        if !is_admin() { ui.label(RichText::new(t("Items van 'Systeem' uitzetten kan alleen als beheerder.", "Disabling 'System' items needs administrator rights.")).size(15.0).color(ZACHT)); }
        if knop(ui, t("Opnieuw laden", "Reload"), false).clicked() { self.items = None; return None; }
        let mut actie: Option<(bool, StartItem)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for it in self.items.as_ref().unwrap() {
                egui::Frame::new().fill(PANEL).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&it.naam).size(18.0).strong().color(if it.uit { ZACHT } else { TEKST }));
                        ui.label(RichText::new(format!("({})", it.scope)).size(15.0).color(ZACHT));
                        if it.uit { ui.label(RichText::new(t("staat UIT", "is OFF")).size(15.0).strong().color(LETOP)); }
                        if !it.keep.is_empty() { ui.label(RichText::new(format!("{} {}", t("Beter laten staan:", "Better leave on:"), it.keep)).size(15.0).color(LETOP)); }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let s = if it.uit { t("Weer aanzetten", "Turn on again") } else { t("Uitzetten", "Disable") };
                            if ui.add(egui::Button::new(RichText::new(s).size(16.0).color(TEKST)).fill(PANEL2).corner_radius(8.0)).clicked() { actie = Some((it.uit, it.clone())); }
                        });
                    });
                    ui.label(RichText::new(&it.waarde).size(14.0).color(ZACHT));
                });
                ui.add_space(3.0);
            }
        });
        if let Some((was_uit, it)) = actie {
            let r = if was_uit { aanzetten(&it) } else { uitzetten(&it) };
            melding = Some(match r { Ok(_) => format!("{}: {}", it.naam, if was_uit { t("weer aangezet.", "turned on again.") } else { t("uitgezet (kan terug).", "disabled (can be undone).") }), Err(e) => format!("{}: {}", it.naam, e) });
            self.items = None;
        }
        melding
    }
}
