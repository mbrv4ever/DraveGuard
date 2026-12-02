// DraveGuard 2.0 (stap 1) - beveiliging en opschonen voor Windows (Dravenlock, Roger & Claudio, in Rust)
// Stap 1: Overzicht (beveiligingsstatus), Scannen (handtekeningen + eigen regels + heuristiek + ClamAV),
//         Quarantaine en Opschonen (rommel, dubbele, grote bestanden, oude downloads).
// Defensief: downloadt NOOIT malware, alleen hashes (tekst). Verwijderen gaat naar de Prullenbak.
// Alles portable in de map cache naast het programma (zelfde database-indeling als DraveGuard 1.x).
#![windows_subsystem = "windows"]

use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

mod systeem;
mod drivers;
mod wachter;
mod onderhoud;
mod telefoon;

const VERSIE: &str = "2.0.1";
const DONEER: &str = "https://paypal.me/roger076";
const MAIL: &str = "service@dravenlock.nl";

const BG: Color32 = Color32::from_rgb(0x16, 0x13, 0x1f);
const PANEL: Color32 = Color32::from_rgb(0x21, 0x1b, 0x30);
const PANEL2: Color32 = Color32::from_rgb(0x2c, 0x25, 0x40);
const RAND: Color32 = Color32::from_rgb(0x4a, 0x3d, 0x66);
const ACCENT: Color32 = Color32::from_rgb(0x7f, 0x77, 0xdd);
const ACCENT2: Color32 = Color32::from_rgb(0xb5, 0x9c, 0xff);
const TEKST: Color32 = Color32::from_rgb(0xec, 0xe7, 0xff);
const ZACHT: Color32 = Color32::from_rgb(0x9d, 0x96, 0xb5);
const GOED: Color32 = Color32::from_rgb(0x57, 0xd9, 0x8a);
const LETOP: Color32 = Color32::from_rgb(0xff, 0xd1, 0x66);
const FOUT: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);

fn nl() -> bool {
    static NL: OnceLock<bool> = OnceLock::new();
    *NL.get_or_init(|| sys_locale::get_locale().unwrap_or_default().to_lowercase().starts_with("nl"))
}
fn t(n: &'static str, e: &'static str) -> &'static str { if nl() { n } else { e } }

fn mens(n: u64) -> String {
    let mut f = n as f64;
    for u in ["B", "KB", "MB", "GB", "TB"] { if f < 1024.0 || u == "TB" { return if u == "B" { format!("{} B", n) } else { format!("{:.1} {}", f, u) }; } f /= 1024.0; }
    String::new()
}

// ---------------------------------------------------------------- paden (portable)
fn exe_map() -> PathBuf { std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())).unwrap_or_default() }
fn cache() -> PathBuf { let p = exe_map().join("cache"); let _ = std::fs::create_dir_all(&p); p }
fn quar_map() -> PathBuf { let p = cache().join("quarantaine"); let _ = std::fs::create_dir_all(&p); p }
fn log(s: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(cache().join("scan.log")) {
        let _ = writeln!(f, "{}  {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), s);
    }
}
fn thuis() -> PathBuf { PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into())) }

// ---------------------------------------------------------------- verborgen opdrachten (geen zwart venster)
fn opdracht_rc(prog: &str, args: &[&str], ms: u64) -> (String, i32) {
    let mut c = std::process::Command::new(prog);
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    let Ok(mut kind) = c.spawn() else { return (String::new(), -1) };
    let mut out = kind.stdout.take().unwrap();
    let lezer = std::thread::spawn(move || { let mut b = Vec::new(); let _ = out.read_to_end(&mut b); b });
    let start = Instant::now();
    let rc = loop {
        match kind.try_wait() {
            Ok(Some(st)) => break st.code().unwrap_or(-1),
            Ok(None) if start.elapsed() > Duration::from_millis(ms) => { let _ = kind.kill(); break -2; }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => break -1,
        }
    };
    let b = lezer.join().unwrap_or_default();
    (String::from_utf8_lossy(&b).trim().to_string(), rc)
}
fn opdracht(prog: &str, args: &[&str], ms: u64) -> String { let (s, rc) = opdracht_rc(prog, args, ms); if rc == -2 { String::new() } else { s } }
fn ps_json(cmd: &str, ms: u64) -> Vec<serde_json::Value> {
    let s = opdracht("powershell", &["-NoProfile", "-NonInteractive", "-Command", &format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; $ProgressPreference='SilentlyContinue'; {} | ConvertTo-Json -Depth 4 -Compress", cmd)], ms);
    match serde_json::from_str::<serde_json::Value>(s.trim_start_matches('\u{feff}')) { Ok(serde_json::Value::Array(a)) => a, Ok(v @ serde_json::Value::Object(_)) => vec![v], _ => vec![] }
}
fn js(v: &serde_json::Value, k: &str) -> String { match v.get(k) { Some(serde_json::Value::String(s)) => s.trim().to_string(), None | Some(serde_json::Value::Null) => String::new(), Some(x) => x.to_string() } }
/// Opent een adres, bestand of Windows-onderdeel (ms-settings:, devmgmt.msc) zonder zwart venster.
fn open_ding(s: &str) { let _ = opdracht_start("cmd", &["/C", "start", "", s]); }
fn open_met(exe: &str, arg: &str) { let _ = opdracht_start("cmd", &["/C", "start", "", exe, arg]); }
fn opdracht_start(prog: &str, args: &[&str]) -> std::io::Result<std::process::Child> {
    let mut c = std::process::Command::new(prog);
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    c.spawn()
}
#[cfg(windows)]
mod win {
    #[link(name = "user32")] extern "system" {
        pub fn ShowWindow(h: isize, n: i32) -> i32;
        pub fn SetForegroundWindow(h: isize) -> i32;
        pub fn FindWindowW(c: *const u16, n: *const u16) -> isize;
    }
    #[link(name = "kernel32")] extern "system" { pub fn CreateMutexW(a: *const u8, o: i32, n: *const u16) -> isize; pub fn GetLastError() -> u32; }
    #[link(name = "shell32")] extern "system" {
        pub fn IsUserAnAdmin() -> i32;
        pub fn ShellExecuteW(h: isize, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
    }
    pub fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
}
fn is_admin() -> bool {
    static A: OnceLock<bool> = OnceLock::new();
    *A.get_or_init(|| { #[cfg(windows)] { return unsafe { win::IsUserAnAdmin() } != 0; } #[allow(unreachable_code)] false })
}
/// Start DraveGuard opnieuw met beheerdersrechten (Windows vraagt om toestemming). true = gelukt (dit exemplaar stopt).
fn herstart_beheerder(tab: &str) -> bool {
    #[cfg(windows)] {
        let exe = std::env::current_exe().unwrap_or_default();
        let (op, f, a) = (win::w("runas"), win::w(&exe.to_string_lossy()), win::w(&format!("--beheerder --tab={}", tab)));
        let r = unsafe { win::ShellExecuteW(0, op.as_ptr(), f.as_ptr(), a.as_ptr(), std::ptr::null(), 1) };
        if r > 32 { std::process::exit(0); }
    }
    false
}
static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static AFSLUITEN: AtomicBool = AtomicBool::new(false);
fn toon_venster() {
    #[cfg(windows)] unsafe { let h = HWND.load(Ordering::Relaxed); if h != 0 { win::ShowWindow(h, 5); win::ShowWindow(h, 9); win::SetForegroundWindow(h); } }
}
fn verberg_venster() { #[cfg(windows)] unsafe { let h = HWND.load(Ordering::Relaxed); if h != 0 { win::ShowWindow(h, 0); } } }
thread_local! { static TRAY: std::cell::RefCell<Option<tray_icon::TrayIcon>> = const { std::cell::RefCell::new(None) }; }
fn maak_tray() {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    let Ok(img) = image::load_from_memory(include_bytes!("../icon.png")) else { return };
    let img = image::imageops::resize(&img.to_rgba8(), 32, 32, image::imageops::FilterType::Triangle);
    let Ok(icoon) = tray_icon::Icon::from_rgba(img.into_raw(), 32, 32) else { return };
    let menu = Menu::new();
    let open = MenuItem::new(t("DraveGuard openen", "Open DraveGuard"), true, None);
    let uit = MenuItem::new(t("Afsluiten (wacht stopt)", "Quit (watch stops)"), true, None);
    let _ = menu.append_items(&[&open, &PredefinedMenuItem::separator(), &uit]);
    let (io, iu) = (open.id().clone(), uit.id().clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        if e.id == io { toon_venster(); } else if e.id == iu { AFSLUITEN.store(true, Ordering::Relaxed); std::process::exit(0); }
    })));
    tray_icon::TrayIconEvent::set_event_handler(Some(|e: tray_icon::TrayIconEvent| {
        if let tray_icon::TrayIconEvent::Click { button: tray_icon::MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, .. } = e { toon_venster(); }
    }));
    let tray = tray_icon::TrayIconBuilder::new().with_menu(Box::new(menu)).with_menu_on_left_click(false).with_tooltip("DraveGuard").with_icon(icoon).build().ok();
    TRAY.with(|t| *t.borrow_mut() = tray);
}

// ---------------------------------------------------------------- gedeelde knoppen en kaarten
fn knop(ui: &mut egui::Ui, s: &str, hoofd: bool) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(s).size(19.0).strong().color(if hoofd { BG } else { TEKST }))
        .fill(if hoofd { ACCENT2 } else { PANEL2 }).stroke(Stroke::new(1.0_f32, RAND)).corner_radius(10.0).min_size(Vec2::new(0.0, 46.0)))
}
fn sub_knop(ui: &mut egui::Ui, s: &str, aan: bool) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(s).size(18.0).color(if aan { BG } else { TEKST })).fill(if aan { ACCENT2 } else { PANEL2 }).corner_radius(10.0).min_size(Vec2::new(0.0, 42.0)))
}
fn lamp_kleur(l: Lamp) -> Color32 { match l { Lamp::Groen => GOED, Lamp::Geel => LETOP, Lamp::Rood => FOUT, Lamp::Grijs => ZACHT } }
fn kaart(ui: &mut egui::Ui, lamp: Lamp, titel: &str, uitleg: &str, advies: &str) {
    egui::Frame::new().fill(PANEL).corner_radius(10.0).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 10.0, lamp_kleur(lamp));
            ui.label(RichText::new(titel).size(18.0).strong().color(TEKST));
        });
        if !uitleg.is_empty() { ui.label(RichText::new(uitleg).size(16.0).color(TEKST)); }
        if !advies.is_empty() { ui.label(RichText::new(advies).size(16.0).color(ACCENT2)); }
    });
    ui.add_space(4.0);
}
/// Vraagvenster: None = nog geen antwoord, Some(true) = ja, Some(false) = nee.
fn vraag(ctx: &egui::Context, tekst: &str, ja: &str) -> Option<bool> {
    let mut r = None;
    egui::Window::new(RichText::new(t("Weet je het zeker?", "Are you sure?")).size(22.0).strong().color(ACCENT2)).id(egui::Id::new("vraag")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(egui::Frame::window(&ctx.style()).fill(PANEL).inner_margin(18.0).stroke(Stroke::new(2.0_f32, ACCENT2)))
        .show(ctx, |ui| {
            ui.set_min_width(520.0); ui.set_max_width(720.0);
            ui.label(RichText::new(tekst).size(18.0).color(TEKST));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if knop(ui, ja, true).clicked() { r = Some(true); }
                if knop(ui, t("Nee", "No"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) { r = Some(false); }
            });
        });
    r
}
fn ps(cmd: &str) -> String { opdracht("powershell", &["-NoProfile", "-NonInteractive", "-Command", &format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; $ProgressPreference='SilentlyContinue'; {}", cmd)], 60000) }
fn reg(pad: &str, waarde: &str) -> String { opdracht("reg", &["query", pad, "/v", waarde], 8000) }

// ---------------------------------------------------------------- hashes
fn hash_bestand(p: &Path) -> std::io::Result<(String, String)> {
    use md5::Digest as _;
    let mut f = std::fs::File::open(p)?;
    let mut s = sha2::Sha256::new();
    let mut m = md5::Md5::new();
    let mut buf = vec![0u8; 1 << 20];
    loop { let n = f.read(&mut buf)?; if n == 0 { break; } s.update(&buf[..n]); m.update(&buf[..n]); }
    Ok((hex(&s.finalize()), hex(&m.finalize())))
}
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{:02x}", x)).collect() }
fn entropie(d: &[u8]) -> f64 {
    if d.is_empty() { return 0.0; }
    let mut c = [0usize; 256];
    for &b in d { c[b as usize] += 1; }
    let n = d.len() as f64;
    c.iter().filter(|&&x| x > 0).map(|&x| { let p = x as f64 / n; -p * p.log2() }).sum()
}

// ---------------------------------------------------------------- handtekening-database (SQLite, zelfde indeling als 1.x)
const EICAR_SHA256: &str = "275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f";
const EICAR_MD5: &str = "44d88612fea8a8f36de82e1278abb02f";
const TEST_TEKST: &[u8] = b"DRAVEGUARD-TESTBESTAND-GEEN-VIRUS-ALLEEN-OM-DE-SCANNER-TE-TESTEN\n";

struct Db { c: Mutex<rusqlite::Connection> }
impl Db {
    fn open() -> Result<Db, String> {
        let c = rusqlite::Connection::open(cache().join("signatures.db")).map_err(|e| e.to_string())?;
        let _ = c.pragma_update(None, "journal_mode", "WAL");
        c.execute_batch("CREATE TABLE IF NOT EXISTS sigs (sha256 TEXT PRIMARY KEY, md5 TEXT, name TEXT, added TEXT);
            CREATE INDEX IF NOT EXISTS idx_md5 ON sigs(md5);
            CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT);
            CREATE TABLE IF NOT EXISTS quarantine (id INTEGER PRIMARY KEY AUTOINCREMENT, orig_path TEXT, stored TEXT, sha256 TEXT, detection TEXT, ts TEXT, size INTEGER);").map_err(|e| e.to_string())?;
        let db = Db { c: Mutex::new(c) };
        let test_sha = { use sha2::Digest; hex(&sha2::Sha256::digest(TEST_TEKST)) };
        db.voeg_toe(&[(EICAR_SHA256.into(), EICAR_MD5.into(), "EICAR-Test-File (onschadelijk)".into()),
                      (test_sha, String::new(), "DraveGuard-Testbestand (onschadelijk)".into())]);
        Ok(db)
    }
    fn voeg_toe(&self, rijen: &[(String, String, String)]) -> usize {
        let mut c = self.c.lock().unwrap();
        let nu = chrono::Local::now().format("%Y-%m-%d").to_string();
        let Ok(tx) = c.transaction() else { return 0 };
        let mut n = 0;
        {
            let Ok(mut st) = tx.prepare("INSERT OR IGNORE INTO sigs (sha256, md5, name, added) VALUES (?1,?2,?3,?4)") else { return 0 };
            for (s, m, naam) in rijen { if let Ok(k) = st.execute(rusqlite::params![s.to_lowercase(), m.to_lowercase(), naam, nu]) { n += k; } }
        }
        let _ = tx.commit();
        n
    }
    fn tel(&self) -> i64 { self.c.lock().unwrap().query_row("SELECT COUNT(*) FROM sigs", [], |r| r.get(0)).unwrap_or(0) }
    fn zoek(&self, sha: &str, md5: &str) -> Option<String> {
        let c = self.c.lock().unwrap();
        c.query_row("SELECT name FROM sigs WHERE sha256=?1", [sha], |r| r.get::<_, String>(0)).ok()
            .or_else(|| if md5.is_empty() { None } else { c.query_row("SELECT name FROM sigs WHERE md5=?1", [md5], |r| r.get::<_, String>(0)).ok() })
    }
    fn meta(&self, k: &str) -> String { self.c.lock().unwrap().query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0)).unwrap_or_default() }
    fn zet_meta(&self, k: &str, v: &str) { let _ = self.c.lock().unwrap().execute("INSERT OR REPLACE INTO meta (k,v) VALUES (?1,?2)", [k, v]); }
    fn quar_lijst(&self) -> Vec<QRij> {
        let c = self.c.lock().unwrap();
        let Ok(mut st) = c.prepare("SELECT id,orig_path,stored,detection,ts,size FROM quarantine ORDER BY id DESC") else { return vec![] };
        st.query_map([], |r| Ok(QRij { id: r.get(0)?, orig: r.get(1)?, opslag: r.get(2)?, detectie: r.get(3)?, wanneer: r.get(4)?, grootte: r.get::<_, Option<i64>>(5)?.unwrap_or(0) }))
            .map(|it| it.flatten().collect()).unwrap_or_default()
    }
    fn quar_toevoegen(&self, orig: &str, opslag: &str, sha: &str, det: &str, size: u64) {
        let _ = self.c.lock().unwrap().execute("INSERT INTO quarantine (orig_path,stored,sha256,detection,ts,size) VALUES (?1,?2,?3,?4,?5,?6)",
            rusqlite::params![orig, opslag, sha, det, chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), size as i64]);
    }
    fn quar_weg(&self, id: i64) { let _ = self.c.lock().unwrap().execute("DELETE FROM quarantine WHERE id=?1", [id]); }
}
#[derive(Clone)]
struct QRij { id: i64, orig: String, opslag: String, detectie: String, wanneer: String, grootte: i64 }

// ---------------------------------------------------------------- handtekeningen bijwerken (MalwareBazaar, alleen hashes)
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
    ureq::Agent::new_with_config(ureq::Agent::config_builder().tls_config(tls).timeout_global(Some(Duration::from_secs(300))).http_status_as_error(false).build())
}
fn rijen_uit_csv(mut raw: Vec<u8>) -> Vec<(String, String, String)> {
    if raw.starts_with(b"PK") {
        if let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(raw.clone())) {
            let naam = (0..z.len()).filter_map(|i| z.by_index(i).ok().map(|f| f.name().to_string())).find(|n| n.to_lowercase().ends_with(".csv"));
            let mut uit = Vec::new();
            let gelukt = match naam { Some(n) => z.by_name(&n).ok().map(|mut f| f.read_to_end(&mut uit).is_ok()), None => z.by_index(0).ok().map(|mut f| f.read_to_end(&mut uit).is_ok()) };
            if gelukt == Some(true) { raw = uit; }
        }
    }
    let tekst = String::from_utf8_lossy(&raw);
    let mut uit = Vec::new();
    for regel in tekst.lines() {
        let r = regel.trim_start();
        if r.is_empty() || r.starts_with('#') { continue; }
        let k: Vec<String> = r.split(',').map(|x| x.trim().trim_matches('"').to_string()).collect();
        if k.len() < 3 || k[1].len() != 64 { continue; }
        let fam = k.get(8).filter(|x| !x.is_empty() && x.as_str() != "n/a").cloned().unwrap_or_else(|| "Malware (MalwareBazaar)".into());
        uit.push((k[1].clone(), k[2].clone(), fam));
    }
    uit
}
fn werk_bij(db: &Db, sleutel: &str, volledig: bool) -> Result<usize, String> {
    let sleutel = sleutel.trim();
    if sleutel.is_empty() { return Err("geen-sleutel".into()); }
    let urls: Vec<String> = if volledig {
        vec![format!("https://mb-api.abuse.ch/v2/files/exports/{}/full.csv", sleutel), format!("https://bazaar.abuse.ch/export/csv/full/?auth-key={}", sleutel)]
    } else {
        vec![format!("https://mb-api.abuse.ch/v2/files/exports/{}/recent.csv", sleutel), format!("https://bazaar.abuse.ch/export/csv/recent/?auth-key={}", sleutel)]
    };
    let mut laatste = String::new();
    for u in urls {
        match agent().get(&u).header("User-Agent", "DraveGuard/2.0 (defensive scanner)").header("Auth-Key", sleutel).call() {
            Ok(mut r) => {
                let st = r.status().as_u16();
                if st == 401 || st == 403 { return Err("sleutel".into()); }
                if st != 200 { laatste = format!("HTTP {}", st); continue; }
                let mut raw = Vec::new();
                if r.body_mut().as_reader().read_to_end(&mut raw).is_err() { laatste = "lezen mislukt".into(); continue; }
                let rijen = rijen_uit_csv(raw);
                if rijen.is_empty() { laatste = "leeg antwoord".into(); continue; }
                let voor = db.tel();
                db.voeg_toe(&rijen);
                let nieuw = (db.tel() - voor).max(0) as usize;
                db.zet_meta("last_update", &chrono::Local::now().format("%Y-%m-%d %H:%M").to_string());
                db.zet_meta("sig_count", &db.tel().to_string());
                log(&format!("handtekeningen bijgewerkt: +{} (totaal {})", nieuw, db.tel()));
                return Ok(nieuw);
            }
            Err(e) => laatste = e.to_string(),
        }
    }
    log(&format!("bijwerken mislukt: {}", laatste));
    Err(laatste)
}

// ---------------------------------------------------------------- eigen regels (zoals de YARA-regels van 1.x, defensief)
struct Regel { naam: (&'static str, &'static str), woorden: &'static [&'static str], nodig: fn(&[bool]) -> bool }
fn aantal(v: &[bool]) -> usize { v.iter().filter(|x| **x).count() }
const REGELS: &[Regel] = &[
    Regel { naam: ("Verdacht versluierd script", "Suspicious obfuscated script"), woorden: &["frombase64string", "iex", "invoke-expression", "-enc ", "powershell -w hidden", "eval(", "activexobject"], nodig: |v| aantal(v) >= 2 },
    Regel { naam: ("Downloader-gedrag", "Downloader behaviour"), woorden: &["urldownloadtofile", "winhttprequest", "certutil -urlcache", "bitsadmin /transfer", "downloadstring", "webclient"], nodig: |v| aantal(v) >= 1 },
    Regel { naam: ("Nestelt zich in het systeem", "Persistence"), woorden: &["currentversion\\run", "schtasks /create", "reg add hkcu", "sc create", "startup\\"], nodig: |v| aantal(v) >= 2 },
    Regel { naam: ("Mogelijke ransomware", "Possible ransomware"), woorden: &["your files have been encrypted", "bitcoin", "decrypt", "vssadmin delete shadows", "wbadmin delete catalog", "cipher /w", "read_me"],
            nodig: |v| v[3] || v[4] || aantal(&[v[0], v[1], v[2], v[5], v[6]]) >= 2 },
    Regel { naam: ("Mogelijke wachtwoord-dief", "Possible password stealer"), woorden: &["login data", "logins.json", "key3.db", "wallet.dat", "sqlite3", "cookies.sqlite", "local state"], nodig: |v| aantal(v) >= 3 },
    Regel { naam: ("Spyware / keylogger-kenmerken", "Spyware / keylogger traits"), woorden: &["setwindowshookex", "getasynckeystate", "getforegroundwindow", "keylog", "bitblt", "getclipboarddata"], nodig: |v| aantal(v) >= 2 },
    Regel { naam: ("Probeert beveiliging uit te schakelen", "Tries to disable security"), woorden: &["set-mppreference", "disablerealtimemonitoring", "netsh advfirewall set", "taskkill /f /im msmpeng", "add-mppreference -exclusionpath"], nodig: |v| aantal(v) >= 1 },
];
fn bevat(hooi: &[u8], naald: &[u8]) -> bool {
    if naald.is_empty() || hooi.len() < naald.len() { return false; }
    let eerste = naald[0];
    let mut i = 0;
    let eind = hooi.len() - naald.len();
    while i <= eind {
        match hooi[i..=eind].iter().position(|&b| b == eerste) {
            Some(p) => { let j = i + p; if &hooi[j..j + naald.len()] == naald { return true; } i = j + 1; }
            None => return false,
        }
    }
    false
}
fn regels_toetsen(inhoud: &[u8]) -> Vec<&'static Regel> {
    let laag: Vec<u8> = inhoud.iter().map(|b| b.to_ascii_lowercase()).collect();
    REGELS.iter().filter(|r| { let v: Vec<bool> = r.woorden.iter().map(|w| bevat(&laag, w.as_bytes())).collect(); (r.nodig)(&v) }).collect()
}

// ---------------------------------------------------------------- vondsten en heuristiek
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Ernst { Laag = 1, Verdacht = 2, Kwaad = 3 }
#[derive(Clone)]
struct Vondst { pad: PathBuf, ernst: Ernst, naam: String, bron: &'static str, uitleg: String, grootte: u64, gekozen: bool }

const RISKANT: &[&str] = &["exe", "dll", "scr", "com", "pif", "bat", "cmd", "vbs", "vbe", "js", "jse", "ps1", "jar", "hta", "msi", "lnk", "wsf", "reg"];
const DOCUMENT: &[&str] = &["pdf", "doc", "docx", "xls", "xlsx", "txt", "jpg", "jpeg", "png", "gif", "mp3", "mp4", "zip", "rar"];
fn ext_van(p: &Path) -> String { p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }
fn in_temp(laag: &str) -> bool { ["\\temp\\", "\\tmp\\", "\\appdata\\local\\temp\\", "\\downloads\\", "\\windows\\temp\\"].iter().any(|m| laag.contains(m)) }
fn is_uitpakmap(laag: &str) -> bool {
    laag.split('\\').any(|d| d.len() > 4 && d.starts_with("_mei") && d[4..].chars().all(|c| c.is_ascii_digit()))
}
fn heuristiek(p: &Path, grootte: u64) -> Vec<(Ernst, String, String)> {
    let mut uit = Vec::new();
    let laag = p.to_string_lossy().to_lowercase();
    let naam = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let ext = ext_van(p);
    let risk = RISKANT.contains(&ext.as_str());
    let stam = Path::new(&naam).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let tweede = ext_van(Path::new(&stam));
    if risk && DOCUMENT.contains(&tweede.as_str()) {
        uit.push((Ernst::Kwaad, t("Dubbele extensie", "Double extension").into(),
                  format!("{} '.{}' {} .{}.", t("Doet zich voor als", "Pretends to be"), tweede, t("maar is een", "but is a"), ext)));
    }
    if risk && in_temp(&laag) {
        uit.push((Ernst::Verdacht, t("Uitvoerbaar bestand op tijdelijke plek", "Executable in a temporary place").into(),
                  t("Uitvoerbare bestanden horen zelden in Temp of Downloads.", "Executables rarely belong in Temp or Downloads.").into()));
    }
    #[cfg(windows)]
    if risk {
        use std::os::windows::fs::MetadataExt;
        if let Ok(m) = std::fs::metadata(p) { let a = m.file_attributes(); if a & 0x2 != 0 && a & 0x4 != 0 {
            uit.push((Ernst::Verdacht, t("Verborgen systeembestand", "Hidden system file").into(), t("Verborgen én als systeembestand gemarkeerd: typisch verstopgedrag.", "Hidden and marked as system file: typical hiding behaviour.").into()));
        }}
    }
    if naam.contains('\u{202e}') {
        uit.push((Ernst::Kwaad, t("Verborgen omgekeerde bestandsnaam", "Hidden reversed file name").into(), t("Gebruikt een omkeer-teken om de echte extensie te verbergen.", "Uses a right-to-left character to hide the real extension.").into()));
    }
    if naam.matches(' ').count() > 12 {
        uit.push((Ernst::Verdacht, t("Misleidende bestandsnaam", "Misleading file name").into(), t("Heel veel spaties in de naam: verbergt vaak de echte extensie.", "Lots of spaces in the name: often hides the real extension.").into()));
    }
    if ["exe", "dll", "scr"].contains(&ext.as_str()) && grootte > 4096 && grootte < 64 * 1024 * 1024 {
        if let Ok(mut f) = std::fs::File::open(p) {
            use std::io::Seek;
            let _ = f.seek(std::io::SeekFrom::Start(grootte / 2));
            let mut b = vec![0u8; 65536];
            let n = f.read(&mut b).unwrap_or(0);
            let e = entropie(&b[..n]);
            if e > 7.4 { uit.push((Ernst::Laag, t("Sterk ingepakt of versleuteld", "Heavily packed or encrypted").into(), format!("{} {:.2}. {}", t("Entropie", "Entropy"), e, t("Vaak een packer; kan legitiem zijn.", "Often a packer; can be legitimate.")))); }
        }
    }
    if risk && laag.contains("\\start menu\\programs\\startup") {
        uit.push((Ernst::Verdacht, t("Item in opstartmap", "Item in startup folder").into(), t("Dit bestand start automatisch mee met Windows.", "This file starts automatically with Windows.").into()));
    }
    uit
}

fn zoek_clamscan() -> Option<PathBuf> {
    [r"C:\Program Files\ClamAV\clamscan.exe", r"C:\Program Files (x86)\ClamAV\clamscan.exe"].iter().map(PathBuf::from).find(|p| p.is_file())
}
fn clamav(clam: &Path, p: &Path) -> Option<String> {
    let uit = opdracht(&clam.to_string_lossy(), &["--no-summary", "--stdout", &p.to_string_lossy()], 90000);
    uit.lines().find(|l| l.trim_end().ends_with("FOUND")).map(|l| l.rsplit(':').next().unwrap_or("").replace("FOUND", "").trim().to_string())
        .map(|n| if n.is_empty() { "ClamAV".into() } else { n })
}

// ---------------------------------------------------------------- scanner
#[derive(Default)]
struct Scan {
    totaal: AtomicUsize, gedaan: AtomicUsize, dreigingen: AtomicUsize,
    huidig: Mutex<String>, vondsten: Mutex<Vec<Vondst>>, klaar: AtomicBool, stop: AtomicBool, verzamelen: AtomicBool,
    start: Mutex<Option<Instant>>, duur: Mutex<f32>,
}
const SLA_OVER: &[&str] = &["$recycle.bin", "system volume information", "windows\\winsxs", "windowsapps", "node_modules"];
fn verzamel(wortels: &[PathBuf], diep: bool, z: &Scan) -> Vec<PathBuf> {
    let mut uit = Vec::new();
    for w in wortels {
        if w.is_file() { uit.push(w.clone()); continue; }
        let mut stapel = vec![w.clone()];
        while let Some(m) = stapel.pop() {
            if z.stop.load(Ordering::Relaxed) { return uit; }
            let laag = m.to_string_lossy().to_lowercase();
            if SLA_OVER.iter().any(|s| laag.contains(s)) || is_uitpakmap(&laag) { continue; }
            let Ok(lijst) = std::fs::read_dir(&m) else { continue };
            for e in lijst.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() && !ft.is_symlink() { if diep { stapel.push(e.path()); } } else if ft.is_file() { uit.push(e.path()); }
            }
            z.totaal.store(uit.len(), Ordering::Relaxed);
        }
    }
    uit
}
fn scan_bestand(p: &Path, db: &Db, clam: &Option<PathBuf>) -> Vec<Vondst> {
    let mut v = Vec::new();
    let Ok(md) = std::fs::metadata(p) else { return v };
    let grootte = md.len();
    let ext = ext_van(p);
    let mk = |ernst, naam: String, bron, uitleg: String| Vondst { pad: p.to_path_buf(), ernst, naam, bron, uitleg, grootte, gekozen: ernst == Ernst::Kwaad };
    if grootte <= 300 * 1024 * 1024 {
        match hash_bestand(p) {
            Ok((sha, md5)) => if let Some(naam) = db.zoek(&sha, &md5) {
                v.push(mk(Ernst::Kwaad, naam, "hash", t("Precies gelijk aan een bekend schadelijk bestand.", "Exact match with a known malicious file.").into()));
                return v;
            },
            Err(_) => return v,
        }
    }
    if (RISKANT.contains(&ext.as_str()) || ["", "txt", "dat"].contains(&ext.as_str())) && grootte <= 40 * 1024 * 1024 {
        if let Ok(inhoud) = std::fs::read(p) {
            for r in regels_toetsen(&inhoud) { v.push(mk(Ernst::Verdacht, t(r.naam.0, r.naam.1).into(), "regel", t("Patroon uit de regels van DraveGuard.", "Pattern from DraveGuard's rules.").into())); }
        }
    }
    for (e, n, u) in heuristiek(p, grootte) { v.push(mk(e, n, "heuristiek", u)); }
    if let Some(c) = clam { if RISKANT.contains(&ext.as_str()) && grootte <= 100 * 1024 * 1024 {
        if let Some(n) = clamav(c, p) { v.push(mk(Ernst::Kwaad, n, "clamav", t("Gevonden door ClamAV.", "Found by ClamAV.").into())); }
    }}
    v
}
fn start_scan(wortels: Vec<PathBuf>, diep: bool, db: Arc<Db>) -> Arc<Scan> {
    let z = Arc::new(Scan::default());
    *z.start.lock().unwrap() = Some(Instant::now());
    z.verzamelen.store(true, Ordering::Relaxed);
    let z2 = z.clone();
    std::thread::spawn(move || {
        let clam = zoek_clamscan();
        let lijst = verzamel(&wortels, diep, &z2);
        z2.verzamelen.store(false, Ordering::Relaxed);
        z2.totaal.store(lijst.len(), Ordering::Relaxed);
        for p in lijst {
            if z2.stop.load(Ordering::Relaxed) { break; }
            *z2.huidig.lock().unwrap() = p.to_string_lossy().to_string();
            let v = scan_bestand(&p, &db, &clam);
            if v.iter().any(|x| x.ernst >= Ernst::Verdacht) { z2.dreigingen.fetch_add(1, Ordering::Relaxed); }
            if !v.is_empty() { z2.vondsten.lock().unwrap().extend(v); }
            z2.gedaan.fetch_add(1, Ordering::Relaxed);
        }
        *z2.duur.lock().unwrap() = z2.start.lock().unwrap().map(|s| s.elapsed().as_secs_f32()).unwrap_or(0.0);
        log(&format!("scan klaar: {} bestanden, {} met een melding", z2.gedaan.load(Ordering::Relaxed), z2.dreigingen.load(Ordering::Relaxed)));
        z2.klaar.store(true, Ordering::Relaxed);
    });
    z
}
fn snel_plekken() -> Vec<PathBuf> {
    let h = thuis();
    let mut v = vec![h.join("Downloads"), h.join("Desktop"), h.join("AppData\\Local\\Temp"),
        h.join("AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup"), PathBuf::from(r"C:\Windows\Temp"),
        PathBuf::from(std::env::var("PROGRAMDATA").unwrap_or(r"C:\ProgramData".into())).join("Microsoft\\Windows\\Start Menu\\Programs\\StartUp")];
    if let Ok(tmp) = std::env::var("TEMP") { v.push(PathBuf::from(tmp)); }
    let mut gezien = std::collections::HashSet::new();
    v.into_iter().filter(|p| p.is_dir() && gezien.insert(p.to_string_lossy().to_lowercase())).collect()
}

// ---------------------------------------------------------------- quarantaine (XOR: kan niet meer draaien)
const QSLEUTEL: u8 = 0x5A;
fn xor_kopie(van: &Path, naar: &Path) -> std::io::Result<()> {
    let mut i = std::fs::File::open(van)?;
    let mut o = std::fs::File::create(naar)?;
    let mut b = vec![0u8; 1 << 20];
    loop { let n = i.read(&mut b)?; if n == 0 { break; } for x in &mut b[..n] { *x ^= QSLEUTEL; } std::io::Write::write_all(&mut o, &b[..n])?; }
    Ok(())
}
fn in_quarantaine(db: &Db, p: &Path, det: &str) -> Result<(), String> {
    let grootte = std::fs::metadata(p).map(|m| m.len()).map_err(|e| e.to_string())?;
    let (sha, _) = hash_bestand(p).map_err(|e| e.to_string())?;
    let stam: String = p.file_name().map(|n| n.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '_' }).take(60).collect()).unwrap_or_default();
    let opslag = quar_map().join(format!("{}_{}.quar", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0), stam));
    xor_kopie(p, &opslag).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::remove_file(p) { let _ = std::fs::remove_file(&opslag); return Err(format!("{} ({})", e, t("misschien in gebruik of geen rechten", "maybe in use or no rights"))); }
    db.quar_toevoegen(&p.to_string_lossy(), &opslag.to_string_lossy(), &sha, det, grootte);
    log(&format!("quarantaine: {} ({})", p.display(), det));
    Ok(())
}
fn terugzetten(db: &Db, r: &QRij) -> Result<(), String> {
    let doel = PathBuf::from(&r.orig);
    if doel.exists() { return Err(t("Op die plek staat al een bestand met dezelfde naam.", "A file with that name already exists there.").into()); }
    if let Some(m) = doel.parent() { let _ = std::fs::create_dir_all(m); }
    xor_kopie(Path::new(&r.opslag), &doel).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&r.opslag);
    db.quar_weg(r.id);
    log(&format!("teruggezet: {}", r.orig));
    Ok(())
}
fn quar_verwijderen(db: &Db, r: &QRij) { let _ = std::fs::remove_file(&r.opslag); db.quar_weg(r.id); log(&format!("definitief verwijderd uit quarantaine: {}", r.orig)); }

// ---------------------------------------------------------------- beveiligingscontrole (alleen lezen)
#[derive(Clone, Copy, PartialEq)]
enum Lamp { Groen, Geel, Rood, Grijs }
#[derive(Clone)]
struct Check { titel: &'static str, lamp: Lamp, uitleg: String }
fn controles() -> Vec<Check> {
    let mut v = Vec::new();
    let s = ps("$s=Get-MpComputerStatus; \"$($s.RealTimeProtectionEnabled)|$($s.AntivirusSignatureAge)\"");
    let mut d = s.split('|');
    let (rt, leeftijd) = (d.next().unwrap_or("").to_lowercase(), d.next().unwrap_or("").trim().parse::<i64>().ok());
    v.push(Check { titel: t("Windows Defender (realtime)", "Windows Defender (real-time)"), lamp: if rt == "true" { Lamp::Groen } else if rt == "false" { Lamp::Rood } else { Lamp::Grijs },
        uitleg: if rt == "true" { t("Realtime-bescherming staat aan.", "Real-time protection is on.").into() } else if rt == "false" { t("Realtime-bescherming staat UIT. Zet Windows Defender aan.", "Real-time protection is OFF. Turn on Windows Defender.").into() } else { t("Kon de status niet lezen (misschien een andere virusscanner).", "Could not read the status (maybe another antivirus).").into() } });
    v.push(match leeftijd {
        Some(a) if a <= 3 => Check { titel: t("Virusdefinities", "Virus definitions"), lamp: Lamp::Groen, uitleg: format!("{} {} {}", t("Ze zijn", "They are"), a, t("dag(en) oud.", "day(s) old.")) },
        Some(a) if a <= 14 => Check { titel: t("Virusdefinities", "Virus definitions"), lamp: Lamp::Geel, uitleg: format!("{} {} {}", t("Ze zijn", "They are"), a, t("dagen oud: werk ze bij.", "days old: update them.")) },
        Some(a) => Check { titel: t("Virusdefinities", "Virus definitions"), lamp: Lamp::Rood, uitleg: format!("{} {} {}", t("Ze zijn", "They are"), a, t("dagen oud: flink verouderd.", "days old: badly outdated.")) },
        None => Check { titel: t("Virusdefinities", "Virus definitions"), lamp: Lamp::Grijs, uitleg: t("Kon de leeftijd niet lezen.", "Could not read their age.").into() },
    });
    let fw = ps("(Get-NetFirewallProfile | Select-Object -ExpandProperty Enabled) -join ','").to_lowercase();
    let vals: Vec<&str> = fw.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
    v.push(Check { titel: t("Firewall", "Firewall"),
        lamp: if !vals.is_empty() && vals.iter().all(|x| *x == "true") { Lamp::Groen } else if vals.iter().any(|x| *x == "false") { Lamp::Rood } else { Lamp::Grijs },
        uitleg: if !vals.is_empty() && vals.iter().all(|x| *x == "true") { t("Firewall staat aan voor alle profielen.", "Firewall is on for all profiles.").into() } else if vals.iter().any(|x| *x == "false") { t("Firewall staat (deels) UIT.", "Firewall is (partly) OFF.").into() } else { t("Kon de firewall niet lezen.", "Could not read the firewall.").into() } });
    let uac = reg(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System", "EnableLUA");
    v.push(Check { titel: t("Gebruikersaccountbeheer (UAC)", "User Account Control (UAC)"),
        lamp: if uac.contains("0x1") { Lamp::Groen } else if uac.contains("0x0") { Lamp::Rood } else { Lamp::Grijs },
        uitleg: if uac.contains("0x1") { t("UAC staat aan.", "UAC is on.").into() } else if uac.contains("0x0") { t("UAC staat UIT: programma's kunnen ongevraagd rechten krijgen.", "UAC is OFF: programs can get rights without asking.").into() } else { t("Kon UAC niet lezen.", "Could not read UAC.").into() } });
    let ss = reg(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer", "SmartScreenEnabled").to_lowercase();
    let pol = reg(r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System", "EnableSmartScreen").to_lowercase();
    let ss_uit = ss.contains("off") || pol.contains("0x0");
    v.push(Check { titel: "SmartScreen", lamp: if ss_uit { Lamp::Geel } else { Lamp::Groen },
        uitleg: if ss_uit { t("SmartScreen staat uit.", "SmartScreen is off.").into() } else if ss.contains("warn") || ss.contains("prompt") || ss.contains("requireadmin") || pol.contains("0x1") { t("SmartScreen is actief.", "SmartScreen is active.").into() } else { t("SmartScreen staat op de Windows-standaard (aan).", "SmartScreen is on the Windows default (on).").into() } });
    let wu = ps("$s=Get-Service -Name wuauserv; \"$($s.Status)|$($s.StartType)\"").to_lowercase();
    v.push(Check { titel: "Windows Update", lamp: if wu.contains("disabled") { Lamp::Rood } else if wu.contains("running") || wu.contains("manual") || wu.contains("automatic") { Lamp::Groen } else { Lamp::Grijs },
        uitleg: if wu.contains("disabled") { t("Windows Update is UITGESCHAKELD: je krijgt geen beveiligingsupdates.", "Windows Update is DISABLED: you get no security updates.").into() } else if wu.contains("running") { t("De Update-dienst draait.", "The update service is running.").into() } else if wu.contains("manual") || wu.contains("automatic") { t("Staat klaar: start vanzelf als er updates zijn.", "Ready: starts by itself when updates are available.").into() } else { t("Kon de Update-dienst niet lezen.", "Could not read the update service.").into() } });
    let bl = match ps("(New-Object -ComObject Shell.Application).NameSpace($env:SystemDrive + '\\').Self.ExtendedProperty('System.Volume.BitLockerProtection')").trim() { "1" | "3" => "on".to_string(), "2" => "off".to_string(), "5" => "pauze".to_string(), _ => ps("(Get-BitLockerVolume -MountPoint $env:SystemDrive -ErrorAction SilentlyContinue).ProtectionStatus").to_lowercase() };
    v.push(Check { titel: t("Schijfversleuteling (BitLocker)", "Disk encryption (BitLocker)"), lamp: if bl == "on" || bl == "1" { Lamp::Groen } else if bl == "off" || bl == "0" || bl == "pauze" { Lamp::Geel } else { Lamp::Grijs },
        uitleg: if bl == "pauze" { t("BitLocker is gepauzeerd.", "BitLocker is suspended.").into() } else if bl == "on" || bl == "1" { t("De systeemschijf is versleuteld.", "The system drive is encrypted.").into() } else if bl == "off" || bl == "0" { t("De systeemschijf is niet versleuteld (niet verplicht).", "The system drive is not encrypted (optional).").into() } else { t("Onbekend: niet elke Windows-versie heeft BitLocker, of er zijn beheerdersrechten nodig.", "Unknown: not every Windows edition has BitLocker, or admin rights are needed.").into() } });
    v
}

// ---------------------------------------------------------------- opschonen
struct Cat { naam: (&'static str, &'static str), mappen: Vec<PathBuf>, patronen: &'static [&'static str], diep: bool, min_dagen: u64, aan: bool, bestanden: Vec<PathBuf>, bytes: u64 }
fn categorieen() -> Vec<Cat> {
    let h = thuis();
    let temp = std::env::var("TEMP").map(PathBuf::from).unwrap_or_else(|_| h.join("AppData\\Local\\Temp"));
    let la = h.join("AppData\\Local");
    let c = |n: (&'static str, &'static str), m: Vec<PathBuf>, p: &'static [&'static str], d: bool, min: u64| Cat { naam: n, mappen: m, patronen: p, diep: d, min_dagen: min, aan: true, bestanden: vec![], bytes: 0 };
    vec![
        c(("Tijdelijke bestanden (gebruiker)", "User temp files"), vec![temp.clone(), h.join("AppData\\Local\\Temp")], &[], true, 1),
        c(("Windows tijdelijke bestanden", "Windows temp files"), vec![PathBuf::from(r"C:\Windows\Temp")], &[], true, 1),
        c(("Windows Prefetch (ouder dan 30 dagen)", "Windows Prefetch (30+ days)"), vec![PathBuf::from(r"C:\Windows\Prefetch")], &[".pf"], true, 30),
        c(("Crash-dumps", "Crash dumps"), vec![la.join("CrashDumps"), PathBuf::from(r"C:\Windows\Minidump")], &[], true, 0),
        c(("Miniatuur-cache", "Thumbnail cache"), vec![la.join("Microsoft\\Windows\\Explorer")], &["thumbcache_", "iconcache_"], false, 0),
        c(("Chrome-cache", "Chrome cache"), vec![la.join("Google\\Chrome\\User Data\\Default\\Cache")], &[], true, 0),
        c(("Edge-cache", "Edge cache"), vec![la.join("Microsoft\\Edge\\User Data\\Default\\Cache")], &[], true, 0),
        c(("NVIDIA shader-cache", "NVIDIA shader cache"), vec![la.join("NVIDIA\\DXCache"), la.join("D3DSCache")], &[], true, 0),
        c(("Windows Update-cache (ouder dan 7 dagen)", "Windows Update cache (7+ days)"), vec![PathBuf::from(r"C:\Windows\SoftwareDistribution\Download")], &[], true, 7),
        c(("Oude logbestanden (ouder dan 30 dagen)", "Old log files (30+ days)"), vec![PathBuf::from(r"C:\Windows\Logs")], &[".log"], true, 30),
    ]
}
fn leeftijd_dagen(p: &Path) -> u64 { std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs() / 86400).unwrap_or(0) }
fn scan_cat(c: &mut Cat, stop: &AtomicBool) {
    c.bestanden.clear(); c.bytes = 0;
    let mut gezien = std::collections::HashSet::new();
    for basis in c.mappen.clone() {
        if !basis.is_dir() || !gezien.insert(basis.to_string_lossy().to_lowercase()) { continue; }
        let mut stapel = vec![basis];
        while let Some(m) = stapel.pop() {
            if stop.load(Ordering::Relaxed) { return; }
            let Ok(l) = std::fs::read_dir(&m) else { continue };
            for e in l.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() { if c.diep && !ft.is_symlink() { stapel.push(e.path()); } continue; }
                let n = e.file_name().to_string_lossy().to_lowercase();
                if !c.patronen.is_empty() && !c.patronen.iter().any(|p| n.ends_with(p) || n.starts_with(p)) { continue; }
                let p = e.path();
                if c.min_dagen > 0 && leeftijd_dagen(&p) < c.min_dagen { continue; }
                if let Ok(md) = e.metadata() { c.bytes += md.len(); c.bestanden.push(p); }
            }
        }
    }
}
fn naar_prullenbak(paden: &[PathBuf]) -> (usize, u64, usize) {
    let (mut n, mut b, mut f) = (0, 0, 0);
    let mut los: Vec<PathBuf> = vec![];
    // eerst in porties van 200 tegelijk (veel sneller dan een voor een)
    for portie in paden.chunks(200) {
        let groot: Vec<u64> = portie.iter().map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).collect();
        let _ = trash::delete_all(portie);
        for (p, g) in portie.iter().zip(groot) { if p.exists() { los.push(p.clone()); } else { n += 1; b += g; } }
    }
    for p in &los {
        let g = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        match trash::delete(p) { Ok(_) if !p.exists() => { n += 1; b += g; } _ => {
            // tijdelijke bestanden die niet naar de Prullenbak kunnen (systeemmap): gewoon weg, alleen in tijdelijke mappen
            let laag = p.to_string_lossy().to_lowercase();
            if (laag.contains("\\temp\\") || laag.contains("\\cache\\") || laag.contains("dxcache") || laag.contains("d3dscache")) && std::fs::remove_file(p).is_ok() { n += 1; b += g; } else { f += 1; }
        } }
    }
    (n, b, f)
}
fn prullenbak_legen() -> bool {
    #[cfg(windows)] {
        #[link(name = "shell32")] extern "system" { fn SHEmptyRecycleBinW(h: isize, root: *const u16, flags: u32) -> i32; }
        let r = unsafe { SHEmptyRecycleBinW(0, std::ptr::null(), 0x1 | 0x2 | 0x4) };
        return r == 0 || r == -2147418113;
    }
    #[allow(unreachable_code)] false
}
fn eigen_mappen() -> Vec<PathBuf> { let h = thuis(); ["Downloads", "Documents", "Desktop", "Pictures", "Videos", "Music"].iter().map(|m| h.join(m)).filter(|p| p.is_dir()).collect() }
fn loop_door(wortels: &[PathBuf], min: u64, stop: &AtomicBool, mut f: impl FnMut(PathBuf, u64)) {
    let sla = ["\\windows", "\\program files", "\\programdata", "$recycle.bin", "\\appdata\\local\\temp"];
    for w in wortels {
        let mut stapel = vec![w.clone()];
        while let Some(m) = stapel.pop() {
            if stop.load(Ordering::Relaxed) { return; }
            let laag = m.to_string_lossy().to_lowercase();
            if sla.iter().any(|s| laag.contains(s)) { continue; }
            let Ok(l) = std::fs::read_dir(&m) else { continue };
            for e in l.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() { if !ft.is_symlink() { stapel.push(e.path()); } }
                else if let Ok(md) = e.metadata() { if md.len() >= min { f(e.path(), md.len()); } }
            }
        }
    }
}
fn snelle_hash(p: &Path, g: u64) -> Option<String> {
    use md5::Digest;
    use std::io::Seek;
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = md5::Md5::new();
    h.update(g.to_le_bytes());
    let mut b = vec![0u8; 65536];
    let n = f.read(&mut b).ok()?; h.update(&b[..n]);
    if g > 131072 { f.seek(std::io::SeekFrom::End(-65536)).ok()?; let n = f.read(&mut b).ok()?; h.update(&b[..n]); }
    Some(hex(&h.finalize()))
}
fn dubbele(stop: &AtomicBool) -> Vec<Vec<(PathBuf, u64)>> {
    let mut op_grootte: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    loop_door(&eigen_mappen(), 1024 * 1024, stop, |p, g| op_grootte.entry(g).or_default().push(p));
    let mut groepen = Vec::new();
    for (g, lijst) in op_grootte.into_iter().filter(|(_, l)| l.len() > 1) {
        let mut op_snel: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for p in lijst { if stop.load(Ordering::Relaxed) { return vec![]; } if let Some(h) = snelle_hash(&p, g) { op_snel.entry(h).or_default().push(p); } }
        for (_, l2) in op_snel.into_iter().filter(|(_, l)| l.len() > 1) {
            let mut op_vol: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for p in l2 { if let Ok((s, _)) = hash_bestand(&p) { op_vol.entry(s).or_default().push(p); } }
            for (_, mut l3) in op_vol.into_iter().filter(|(_, l)| l.len() > 1) { l3.sort(); groepen.push(l3.into_iter().map(|p| (p, g)).collect::<Vec<_>>()); }
        }
    }
    groepen.sort_by_key(|g: &Vec<(PathBuf, u64)>| std::cmp::Reverse(g[0].1 * (g.len() as u64 - 1)));
    groepen
}
fn grote(stop: &AtomicBool) -> Vec<(PathBuf, u64)> {
    let mut v = Vec::new();
    loop_door(&eigen_mappen(), 25 * 1024 * 1024, stop, |p, g| v.push((p, g)));
    v.sort_by_key(|x| std::cmp::Reverse(x.1)); v.truncate(60); v
}
fn oude_downloads(stop: &AtomicBool) -> Vec<(PathBuf, u64, u64)> {
    let mut v = Vec::new();
    loop_door(&[thuis().join("Downloads")], 0, stop, |p, g| {
        let e = ext_van(&p);
        if ["exe", "msi", "iso", "zip", "rar", "7z"].contains(&e.as_str()) { let d = leeftijd_dagen(&p); if d >= 180 { v.push((p, g, d)); } }
    });
    v.sort_by_key(|x| std::cmp::Reverse(x.1)); v
}

// ---------------------------------------------------------------- achtergrondklussen (algemeen)
struct Klus<T> { uit: Mutex<Option<T>>, stop: AtomicBool }
fn klus<T: Send + 'static>(f: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Arc<Klus<T>> {
    let k = Arc::new(Klus { uit: Mutex::new(None), stop: AtomicBool::new(false) });
    let k2 = k.clone();
    std::thread::spawn(move || { let r = f(&k2.stop); *k2.uit.lock().unwrap() = Some(r); });
    k
}

// ---------------------------------------------------------------- de app
#[derive(PartialEq, Clone, Copy)]
enum Tab { Overzicht, Scannen, Opschonen, Quarantaine, Systeem, Drivers, Wachter, Onderhoud, Telefoon }
#[derive(PartialEq, Clone, Copy)]
enum Extra { Rommel, Dubbel, Groot, Oud }

enum Vraag {
    Prullenbak,
    VerwijderSelectie,
    QuarWeg(QRij),
    Over,
}

struct App {
    db: Arc<Db>,
    tab: Tab,
    checks: Option<Vec<Check>>,
    check_klus: Option<Arc<Klus<Vec<Check>>>>,
    scan: Option<Arc<Scan>>,
    vondsten: Vec<Vondst>,
    gekozen_vondst: Option<usize>,
    sleutel: String,
    upd_klus: Option<Arc<Klus<Result<usize, String>>>>,
    cats: Vec<Cat>,
    cat_klus: Option<Arc<Klus<Vec<Cat>>>>,
    opruim_klus: Option<Arc<Klus<(usize, u64, usize)>>>,
    opruim_uitslag: Option<(String, bool)>,
    extra: Extra,
    dub_klus: Option<Arc<Klus<Vec<Vec<(PathBuf, u64)>>>>>,
    groot_klus: Option<Arc<Klus<Vec<(PathBuf, u64)>>>>,
    oud_klus: Option<Arc<Klus<Vec<(PathBuf, u64, u64)>>>>,
    lijst: Vec<(PathBuf, u64, String, bool)>,   // pad, grootte, toelichting, aangevinkt
    quar: Vec<QRij>,
    vraag: Option<Vraag>,
    melding: Option<(String, Instant)>,
    aantal_sigs: i64,
    clam: bool,
    systeem: systeem::Systeem,
    drivers: drivers::Drivers,
    wachter: wachter::WachterTab,
    onderhoud: onderhoud::Onderhoud,
    telefoon: telefoon::Telefoon,
    hwnd_gezet: bool,
    tray_gemeld: bool,
}

impl App {
    fn new(db: Arc<Db>) -> Self {
        let db2 = db.clone();
        let sleutel = db.meta("auth_key");
        let aantal_sigs = db.tel();
        let quar = db.quar_lijst();
        let mut a = App { db, tab: Tab::Overzicht, checks: None, check_klus: None, scan: None, vondsten: vec![], gekozen_vondst: None, sleutel, upd_klus: None,
            cats: categorieen(), cat_klus: None, opruim_klus: None, opruim_uitslag: None, extra: Extra::Rommel, dub_klus: None, groot_klus: None, oud_klus: None, lijst: vec![], quar, vraag: None, melding: None,
            aantal_sigs, clam: zoek_clamscan().is_some(), systeem: systeem::Systeem::new(), drivers: drivers::Drivers::new(), wachter: wachter::WachterTab::new(),
            onderhoud: onderhoud::Onderhoud::new(), telefoon: telefoon::Telefoon::new(&db2), hwnd_gezet: false, tray_gemeld: false };
        a.check_klus = Some(klus(|_| controles()));
        a
    }
    fn meld(&mut self, s: impl Into<String>) { self.melding = Some((s.into(), Instant::now())); }
    fn knop(ui: &mut egui::Ui, s: &str, hoofd: bool) -> egui::Response { knop(ui, s, hoofd) }
    fn groot_knop(ui: &mut egui::Ui, s: &str, breed: f32) -> egui::Response {
        ui.add(egui::Button::new(RichText::new(s).size(21.0).strong().color(BG)).fill(ACCENT2).corner_radius(12.0).min_size(Vec2::new(breed, 62.0)))
    }
    fn start_snelscan(&mut self) { self.tab = Tab::Scannen; self.begin_scan(snel_plekken(), true); }
    fn begin_scan(&mut self, wortels: Vec<PathBuf>, diep: bool) {
        if let Some(s) = &self.scan { s.stop.store(true, Ordering::Relaxed); }
        self.vondsten.clear(); self.gekozen_vondst = None;
        self.scan = Some(start_scan(wortels, diep, self.db.clone()));
    }
    fn lamp_kleur(l: Lamp) -> Color32 { lamp_kleur(l) }

    // ---- tab: overzicht
    fn overzicht(&mut self, ui: &mut egui::Ui) {
        let (titel, kleur) = match &self.checks {
            None => (t("Even controleren...", "Checking...").to_string(), ZACHT),
            Some(c) if c.iter().any(|x| x.lamp == Lamp::Rood) => (t("Let op: er staat iets uit dat aan hoort", "Attention: something important is off").into(), FOUT),
            Some(c) if c.iter().any(|x| x.lamp == Lamp::Geel) => (t("Je pc is beschermd, met een paar tips", "Your PC is protected, with a few tips").into(), LETOP),
            Some(_) => (t("Je pc is goed beschermd", "Your PC is well protected").into(), GOED),
        };
        ui.label(RichText::new(format!("🛡  {}", titel)).size(30.0).strong().color(kleur));
        ui.add_space(4.0);
        ui.label(RichText::new(format!("{} {}   ·   {} {}   ·   {}",
            t("Handtekeningen:", "Signatures:"), self.aantal_sigs, t("laatst bijgewerkt:", "last updated:"),
            { let l = self.db.meta("last_update"); if l.is_empty() { t("nog nooit", "never").to_string() } else { l } },
            if self.clam { t("ClamAV gevonden (extra motor)", "ClamAV found (extra engine)") } else { t("ClamAV niet gevonden (niet nodig)", "ClamAV not found (not needed)") })).size(16.0).color(ZACHT));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let b = ((ui.available_width() - 24.0) / 3.0).max(200.0);
            if Self::groot_knop(ui, t("🔎  Snelscan", "🔎  Quick scan"), b).clicked() { self.start_snelscan(); }
            if Self::groot_knop(ui, t(" Rommel zoeken", " Find junk"), b).clicked() { self.tab = Tab::Opschonen; self.extra = Extra::Rommel; self.zoek_rommel(); }
            if Self::groot_knop(ui, t("🔒  Opnieuw controleren", "🔒  Check again"), b).clicked() { self.checks = None; self.check_klus = Some(klus(|_| controles())); }
        });
        ui.add_space(16.0);
        ui.label(RichText::new(t("Beveiliging van Windows", "Windows security")).size(20.0).strong().color(ACCENT2));
        ui.label(RichText::new(t("DraveGuard kijkt alleen; hij verandert zelf nooit iets aan je instellingen.", "DraveGuard only looks; it never changes your settings itself.")).size(15.0).color(ZACHT));
        ui.add_space(6.0);
        match self.checks.clone() {
            None => { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new(t("Bezig met controleren (een paar seconden)...", "Checking (a few seconds)...")).size(17.0).color(TEKST)); }); }
            Some(c) => for x in c {
                egui::Frame::new().fill(PANEL).corner_radius(10.0).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 11.0, Self::lamp_kleur(x.lamp));
                        ui.label(RichText::new(x.titel).size(19.0).strong().color(TEKST));
                        ui.label(RichText::new(&x.uitleg).size(17.0).color(ZACHT));
                    });
                });
                ui.add_space(4.0);
            }
        }
    }

    // ---- tab: scannen
    fn scannen(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let bezig = self.scan.as_ref().map_or(false, |s| !s.klaar.load(Ordering::Relaxed));
        ui.horizontal(|ui| {
            if Self::knop(ui, t("🔎 Snelscan (rommelplekken)", "🔎 Quick scan (common spots)"), true).clicked() && !bezig { self.begin_scan(snel_plekken(), true); }
            if Self::knop(ui, t("📁 Kies een map of schijf...", "📁 Choose folder or drive..."), false).clicked() && !bezig {
                if let Some(m) = rfd::FileDialog::new().set_title(t("Welke map wil je scannen?", "Which folder do you want to scan?")).pick_folder() { self.begin_scan(vec![m], true); }
            }
            if bezig && Self::knop(ui, t("■ Stoppen", "■ Stop"), false).clicked() { if let Some(s) = &self.scan { s.stop.store(true, Ordering::Relaxed); } }
            if Self::knop(ui, t("Testbestand maken", "Make test file"), false).on_hover_text(t("Maakt een onschadelijk testbestand in Downloads, om te zien of de scanner werkt.", "Creates a harmless test file in Downloads to check the scanner.")).clicked() {
                let p = thuis().join("Downloads").join("DraveGuard-TEST.txt");
                match std::fs::write(&p, TEST_TEKST) { Ok(_) => self.meld(format!("{} {}. {}", t("Testbestand gemaakt:", "Test file created:"), p.display(), t("Doe nu een snelscan.", "Now run a quick scan."))), Err(e) => self.meld(e.to_string()) }
            }
        });
        ui.add_space(8.0);
        if let Some(s) = self.scan.clone() {
            let (tot, ged, dr) = (s.totaal.load(Ordering::Relaxed), s.gedaan.load(Ordering::Relaxed), s.dreigingen.load(Ordering::Relaxed));
            if bezig {
                ctx.request_repaint_after(Duration::from_millis(150));
                if s.verzamelen.load(Ordering::Relaxed) { ui.label(RichText::new(format!("{} {}", t("Bestanden verzamelen...", "Collecting files..."), tot)).size(19.0).color(TEKST)); }
                else {
                    ui.add(egui::ProgressBar::new(if tot > 0 { ged as f32 / tot as f32 } else { 0.0 }).text(RichText::new(format!("{} / {}", ged, tot)).size(16.0)).desired_height(26.0).fill(ACCENT));
                    let h = s.huidig.lock().unwrap().clone();
                    ui.label(RichText::new(h).size(14.0).color(ZACHT));
                }
            } else {
                let duur = *s.duur.lock().unwrap();
                let kleur = if dr > 0 { LETOP } else { GOED };
                ui.label(RichText::new(format!("{}: {} {}, {} {} ({:.0} s){}", t("Scan klaar", "Scan complete"), ged, t("bestanden bekeken", "files checked"), dr, t("met een melding", "with a warning"), duur,
                    if s.stop.load(Ordering::Relaxed) { t("  - gestopt", "  - stopped") } else { "" })).size(20.0).strong().color(kleur));
                if dr == 0 && self.vondsten.is_empty() { ui.label(RichText::new(t("Niets gevonden. 👍", "Nothing found. 👍")).size(18.0).color(GOED)); }
            }
            // nieuwe vondsten overnemen
            let nieuw: Vec<Vondst> = { let v = s.vondsten.lock().unwrap(); v.iter().skip(self.vondsten.len()).cloned().collect() };
            self.vondsten.extend(nieuw);
        }
        ui.add_space(6.0);
        if !self.vondsten.is_empty() {
            ui.horizontal(|ui| {
                if Self::knop(ui, t("🔒 Gekozen in quarantaine", "🔒 Quarantine selected"), true).clicked() {
                    let (mut ok, mut fout) = (0, Vec::new());
                    let mut gedaan = std::collections::HashSet::new();
                    for v in self.vondsten.iter().filter(|v| v.gekozen) {
                        if !gedaan.insert(v.pad.clone()) { continue; }
                        match in_quarantaine(&self.db, &v.pad, &v.naam) { Ok(_) => ok += 1, Err(e) => fout.push(e) }
                    }
                    self.vondsten.retain(|v| !(v.gekozen && !v.pad.exists()));
                    self.quar = self.db.quar_lijst();
                    self.meld(format!("{} {}{}", ok, t("bestand(en) veilig in quarantaine.", "file(s) safely in quarantine."), if fout.is_empty() { String::new() } else { format!("  {} {}", t("Niet gelukt:", "Failed:"), fout.join("; ")) }));
                }
                if Self::knop(ui, t("Alles kiezen", "Select all"), false).clicked() { for v in self.vondsten.iter_mut() { v.gekozen = true; } }
                if Self::knop(ui, t("Alleen echt gevaarlijk", "Only truly dangerous"), false).clicked() { for v in self.vondsten.iter_mut() { v.gekozen = v.ernst == Ernst::Kwaad; } }
                if Self::knop(ui, t("Niets kiezen", "Select none"), false).clicked() { for v in self.vondsten.iter_mut() { v.gekozen = false; } }
            });
            ui.label(RichText::new(t("Rood = gevaarlijk (bekend virus). Geel = verdacht. Grijs = ter info. Klik op een regel voor uitleg en advies.", "Red = dangerous (known virus). Yellow = suspicious. Grey = info. Click a line for explanation and advice.")).size(15.0).color(ZACHT));
            egui::ScrollArea::vertical().max_height((ui.available_height() - 250.0).max(180.0)).auto_shrink([false, true]).show(ui, |ui| {
                for i in 0..self.vondsten.len() {
                    let v = &mut self.vondsten[i];
                    let kleur = match v.ernst { Ernst::Kwaad => FOUT, Ernst::Verdacht => LETOP, Ernst::Laag => ZACHT };
                    let aan = self.gekozen_vondst == Some(i);
                    egui::Frame::new().fill(if aan { PANEL2 } else { PANEL }).corner_radius(8.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let r = ui.horizontal(|ui| {
                            ui.checkbox(&mut v.gekozen, "");
                            ui.label(RichText::new(&v.naam).size(18.0).strong().color(kleur));
                            ui.label(RichText::new(v.pad.to_string_lossy()).size(15.0).color(TEKST));
                        }).response.interact(egui::Sense::click());
                        if r.clicked() { self.gekozen_vondst = Some(i); }
                    });
                    ui.add_space(3.0);
                }
            });
            if let Some(v) = self.gekozen_vondst.and_then(|i| self.vondsten.get(i)) {
                egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, RAND)).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("{}  ({}, {})", v.naam, v.bron, mens(v.grootte))).size(19.0).strong().color(TEKST));
                    ui.label(RichText::new(&v.uitleg).size(17.0).color(TEKST));
                    let advies = match v.ernst {
                        Ernst::Kwaad => t("Advies: zet dit in quarantaine. Je kunt het later altijd nog terugzetten.", "Advice: quarantine this. You can always restore it later."),
                        Ernst::Verdacht => t("Advies: ken je dit bestand niet, zet het dan in quarantaine. Ken je het wel (eigen script, bekend programma), laat het dan staan.", "Advice: if you don't know this file, quarantine it. If you do (own script, known program), leave it."),
                        Ernst::Laag => t("Ter info: meestal onschuldig. Alleen iets doen als je het bestand niet vertrouwt.", "For info: usually harmless. Only act if you don't trust the file."),
                    };
                    ui.label(RichText::new(advies).size(17.0).color(ACCENT2));
                });
            }
        }
        // ---- handtekeningen
        ui.add_space(10.0);
        egui::Frame::new().fill(PANEL).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(format!("{}  {}", t("Lijst met bekende virussen:", "List of known viruses:"), self.aantal_sigs)).size(18.0).strong().color(TEKST));
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Gratis sleutel van abuse.ch:", "Free abuse.ch key:")).size(16.0).color(ZACHT));
                ui.add(egui::TextEdit::singleline(&mut self.sleutel).password(true).desired_width(300.0).font(egui::FontId::proportional(17.0)));
                let bezig = self.upd_klus.is_some();
                for (tekst, vol) in [(t("Bijwerken (laatste 48 uur)", "Update (last 48 hours)"), false), (t("Volledige lijst (groot)", "Full list (large)"), true)] {
                    if ui.add_enabled(!bezig, egui::Button::new(RichText::new(tekst).size(16.0).color(TEKST)).fill(PANEL2).corner_radius(8.0)).clicked() {
                        self.db.zet_meta("auth_key", self.sleutel.trim());
                        let (db, k) = (self.db.clone(), self.sleutel.clone());
                        self.upd_klus = Some(klus(move |_| werk_bij(&db, &k, vol)));
                    }
                }
                if bezig { ui.spinner(); ctx.request_repaint_after(Duration::from_millis(200)); }
            });
            ui.hyperlink_to(RichText::new(t("Zo'n sleutel haal je gratis bij auth.abuse.ch", "Get such a key for free at auth.abuse.ch")).size(15.0).color(ACCENT2), "https://auth.abuse.ch/");
        });
    }

    // ---- tab: opschonen
    fn zoek_rommel(&mut self) {
        let mut cats = std::mem::take(&mut self.cats);
        if cats.is_empty() { cats = categorieen(); }
        self.cat_klus = Some(klus(move |stop| { for c in cats.iter_mut() { if c.aan { scan_cat(c, stop); } else { c.bestanden.clear(); c.bytes = 0; } } cats }));
    }
    fn opschonen(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (e, s) in [(Extra::Rommel, t("Rommel", "Junk")), (Extra::Dubbel, t("Dubbele bestanden", "Duplicates")), (Extra::Groot, t("Grote bestanden", "Large files")), (Extra::Oud, t("Oude downloads", "Old downloads"))] {
                let aan = self.extra == e;
                if ui.add(egui::Button::new(RichText::new(s).size(18.0).color(if aan { BG } else { TEKST })).fill(if aan { ACCENT2 } else { PANEL2 }).corner_radius(10.0).min_size(Vec2::new(0.0, 42.0))).clicked() { self.extra = e; self.lijst.clear(); }
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new(t("Alles wat je weghaalt gaat naar de Prullenbak: zo is het altijd terug te halen.", "Everything you remove goes to the Recycle Bin, so it can always be restored.")).size(16.0).color(ZACHT));
        ui.add_space(6.0);
        match self.extra {
            Extra::Rommel => {
                if let Some(k) = self.opruim_klus.clone() {
                    if let Some((n, b, f)) = k.uit.lock().unwrap().take() {
                        self.opruim_klus = None;
                        let mut tekst = format!("{} {} {} {}.", n, t("bestanden naar de Prullenbak,", "files moved to the Recycle Bin,"), mens(b), t("vrijgemaakt", "freed"));
                        if f > 0 { tekst.push_str(&format!(" {} {}", f, t("bestanden konden niet weg: ze zijn nog in gebruik of vragen beheerdersrechten. Dat is normaal.", "files could not be removed: they are in use or need administrator rights. That's normal."))); }
                        self.meld(tekst.clone());
                        self.opruim_uitslag = Some((tekst, n > 0));
                        self.zoek_rommel();
                    } else {
                        ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new(t("Bezig met opruimen... dit kan even duren.", "Cleaning up... this can take a moment.")).size(18.0)); });
                        ctx.request_repaint_after(Duration::from_millis(200)); return;
                    }
                }
                if let Some(k) = self.cat_klus.clone() {
                    if let Some(c) = k.uit.lock().unwrap().take() { self.cats = c; self.cat_klus = None; }
                    else { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new(t("Rommel zoeken...", "Looking for junk...")).size(18.0)); }); ctx.request_repaint_after(Duration::from_millis(200)); return; }
                }
                ui.horizontal(|ui| {
                    if Self::knop(ui, t("🔎 Zoek rommel", "🔎 Find junk"), true).clicked() { self.opruim_uitslag = None; self.zoek_rommel(); }
                    let totaal: u64 = self.cats.iter().filter(|c| c.aan).map(|c| c.bytes).sum();
                    if totaal > 0 && Self::knop(ui, &format!("{} ({})", t("Nu opschonen", "Clean now"), mens(totaal)), false).clicked() {
                        let paden: Vec<PathBuf> = self.cats.iter().filter(|c| c.aan).flat_map(|c| c.bestanden.clone()).collect();
                        self.opruim_uitslag = None;
                        self.opruim_klus = Some(klus(move |_| naar_prullenbak(&paden)));
                    }
                    if Self::knop(ui, t("🗑 Prullenbak legen", "🗑 Empty Recycle Bin"), false).clicked() { self.vraag = Some(Vraag::Prullenbak); }
                });
                if let Some((tekst, goed)) = &self.opruim_uitslag {
                    ui.add_space(6.0);
                    egui::Frame::new().fill(PANEL2).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("{}  {}", if *goed { t("Klaar!", "Done!") } else { t("Let op:", "Note:") }, tekst)).size(17.0).color(if *goed { ACCENT2 } else { LETOP }));
                        ui.label(RichText::new(t("Wat nu nog in de lijst staat, kon niet weg.", "What is still in the list could not be removed.")).size(15.0).color(ZACHT));
                    });
                }
                if !is_admin() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(t("Windows-mappen (Windows Temp, Prefetch, Update-cache, logbestanden) kunnen alleen als beheerder worden opgeruimd.", "Windows folders (Windows Temp, Prefetch, Update cache, logs) can only be cleaned as administrator.")).size(15.0).color(LETOP));
                        if ui.add(egui::Button::new(RichText::new(t("Herstart als beheerder", "Restart as administrator")).size(15.0).color(TEKST)).fill(PANEL2).corner_radius(8.0)).clicked() {
                            if !herstart_beheerder("schoon") { self.meld(t("Herstarten als beheerder is geannuleerd.", "Restart as administrator was cancelled.")); }
                        }
                    });
                }
                ui.add_space(6.0);
                for c in self.cats.iter_mut() {
                    egui::Frame::new().fill(PANEL).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut c.aan, RichText::new(t(c.naam.0, c.naam.1)).size(18.0).color(TEKST));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(if c.bytes > 0 { format!("{}  ({} {})", mens(c.bytes), c.bestanden.len(), t("bestanden", "files")) } else { "-".into() }).size(17.0).color(if c.bytes > 0 { ACCENT2 } else { ZACHT }));
                            });
                        });
                    });
                    ui.add_space(3.0);
                }
            }
            Extra::Dubbel | Extra::Groot | Extra::Oud => self.extra_lijst(ctx, ui),
        }
    }
    fn extra_lijst(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        // klaar?
        if let Some(k) = self.dub_klus.clone() { if let Some(g) = k.uit.lock().unwrap().take() {
            self.lijst = g.into_iter().flat_map(|groep| { let n = groep.len(); groep.into_iter().enumerate().map(move |(i, (p, s))| (p, s, if i == 0 { format!("{} ({}x)", t("origineel blijft", "original stays"), n) } else { t("dubbel", "duplicate").to_string() }, i > 0)) }).collect();
            self.dub_klus = None;
        }}
        if let Some(k) = self.groot_klus.clone() { if let Some(g) = k.uit.lock().unwrap().take() { self.lijst = g.into_iter().map(|(p, s)| (p, s, String::new(), false)).collect(); self.groot_klus = None; } }
        if let Some(k) = self.oud_klus.clone() { if let Some(g) = k.uit.lock().unwrap().take() { self.lijst = g.into_iter().map(|(p, s, d)| (p, s, format!("{} {}", d, t("dagen oud", "days old")), false)).collect(); self.oud_klus = None; } }
        let bezig = self.dub_klus.is_some() || self.groot_klus.is_some() || self.oud_klus.is_some();
        let uitleg = match self.extra {
            Extra::Dubbel => t("Echte dubbele bestanden (vanaf 1 MB) in je eigen mappen. Het eerste exemplaar blijft altijd staan.", "True duplicate files (1 MB and up) in your own folders. The first copy always stays."),
            Extra::Groot => t("De grootste bestanden (vanaf 25 MB) in je eigen mappen. Niets is aangevinkt: kies zelf.", "The largest files (25 MB and up) in your own folders. Nothing is ticked: you choose."),
            _ => t("Installatiebestanden en archieven in Downloads die al een half jaar niet gebruikt zijn.", "Installers and archives in Downloads unused for six months."),
        };
        ui.label(RichText::new(uitleg).size(17.0).color(TEKST));
        ui.horizontal(|ui| {
            if Self::knop(ui, t("🔎 Zoeken", "🔎 Search"), true).clicked() && !bezig {
                self.lijst.clear();
                match self.extra { Extra::Dubbel => self.dub_klus = Some(klus(dubbele)), Extra::Groot => self.groot_klus = Some(klus(grote)), _ => self.oud_klus = Some(klus(oude_downloads)) }
            }
            let gekozen: Vec<&(PathBuf, u64, String, bool)> = self.lijst.iter().filter(|x| x.3).collect();
            if !gekozen.is_empty() {
                let b: u64 = gekozen.iter().map(|x| x.1).sum();
                if Self::knop(ui, &format!("{} {} ({})", t("🗑 Naar Prullenbak:", "🗑 To Recycle Bin:"), gekozen.len(), mens(b)), false).clicked() { self.vraag = Some(Vraag::VerwijderSelectie); }
            }
            if bezig { ui.spinner(); ctx.request_repaint_after(Duration::from_millis(200)); }
        });
        if bezig { ui.label(RichText::new(t("Bezig met zoeken... dit kan even duren.", "Searching... this may take a while.")).size(17.0).color(ZACHT)); }
        else if self.lijst.is_empty() { ui.label(RichText::new(t("(nog niets gezocht, of niets gevonden)", "(not searched yet, or nothing found)")).size(16.0).color(ZACHT)); }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (p, s, tl, aan) in self.lijst.iter_mut() {
                ui.horizontal(|ui| {
                    ui.checkbox(aan, "");
                    ui.label(RichText::new(mens(*s)).size(16.0).strong().color(ACCENT2));
                    if !tl.is_empty() { ui.label(RichText::new(tl.as_str()).size(15.0).color(ZACHT)); }
                    ui.label(RichText::new(p.to_string_lossy()).size(15.0).color(TEKST));
                });
            }
        });
    }

    // ---- tab: quarantaine
    fn quarantaine(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(t("Bestanden in quarantaine kunnen niets meer doen: ze zijn onklaar gemaakt en apart gezet.", "Files in quarantine can't do anything: they are disabled and set aside.")).size(17.0).color(TEKST));
        ui.add_space(6.0);
        if self.quar.is_empty() { ui.label(RichText::new(t("De quarantaine is leeg. 👍", "Quarantine is empty. 👍")).size(19.0).color(GOED)); return; }
        let mut actie: Option<(bool, QRij)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for r in &self.quar {
                egui::Frame::new().fill(PANEL).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&r.detectie).size(18.0).strong().color(LETOP));
                    ui.label(RichText::new(&r.orig).size(15.0).color(TEKST));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}  ·  {}", r.wanneer, mens(r.grootte.max(0) as u64))).size(15.0).color(ZACHT));
                        if ui.add(egui::Button::new(RichText::new(t("↩ Terugzetten", "↩ Restore")).size(16.0).color(TEKST)).fill(PANEL2).corner_radius(8.0)).clicked() { actie = Some((true, r.clone())); }
                        if ui.add(egui::Button::new(RichText::new(t("✖ Definitief verwijderen", "✖ Delete permanently")).size(16.0).color(TEKST)).fill(PANEL2).corner_radius(8.0)).clicked() { actie = Some((false, r.clone())); }
                    });
                });
                ui.add_space(4.0);
            }
        });
        match actie {
            Some((true, r)) => { match terugzetten(&self.db, &r) { Ok(_) => self.meld(format!("{} {}", t("Teruggezet:", "Restored:"), r.orig)), Err(e) => self.meld(e) } self.quar = self.db.quar_lijst(); }
            Some((false, r)) => self.vraag = Some(Vraag::QuarWeg(r)),
            None => {}
        }
    }

    fn wacht_popup(&mut self, ctx: &egui::Context) {
        let v = wachter::wacht().vondsten.lock().unwrap().clone();
        if v.is_empty() { return; }
        let mut klaar = None;
        egui::Window::new(RichText::new(t("⚠ DraveGuard heeft iets gevonden", "⚠ DraveGuard found something")).size(24.0).strong().color(FOUT)).id(egui::Id::new("wacht")).collapsible(false).resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).frame(egui::Frame::window(&ctx.style()).fill(PANEL).inner_margin(18.0).stroke(Stroke::new(3.0_f32, FOUT)))
            .show(ctx, |ui| {
                ui.set_min_width(620.0);
                for x in &v {
                    ui.label(RichText::new(&x.naam).size(19.0).strong().color(if x.ernst == Ernst::Kwaad { FOUT } else { LETOP }));
                    ui.label(RichText::new(x.pad.to_string_lossy()).size(15.0).color(TEKST));
                    ui.label(RichText::new(&x.uitleg).size(15.0).color(ZACHT));
                    ui.add_space(4.0);
                }
                ui.label(RichText::new(t("Advies: zet het in quarantaine. Je kunt het later altijd terugzetten.", "Advice: quarantine it. You can always restore it later.")).size(17.0).color(ACCENT2));
                ui.horizontal(|ui| {
                    if knop(ui, t("In quarantaine", "Quarantine"), true).clicked() { klaar = Some(true); }
                    if knop(ui, t("Laten staan", "Leave it"), false).clicked() { klaar = Some(false); }
                });
            });
        if let Some(q) = klaar {
            wachter::wacht().vondsten.lock().unwrap().clear();
            if q {
                let (mut ok, mut fout) = (0, vec![]);
                let mut gedaan = std::collections::HashSet::new();
                for x in v { if gedaan.insert(x.pad.clone()) && x.pad.exists() { match in_quarantaine(&self.db, &x.pad, &x.naam) { Ok(_) => ok += 1, Err(e) => fout.push(e) } } }
                self.quar = self.db.quar_lijst();
                self.meld(format!("{} {}{}", ok, t("bestand(en) veilig in quarantaine.", "file(s) safely in quarantine."), if fout.is_empty() { String::new() } else { format!("  {} {}", t("Niet gelukt:", "Failed:"), fout.join("; ")) }));
            }
        }
    }
    fn vragen(&mut self, ctx: &egui::Context) {
        let Some(v) = self.vraag.take() else { return };
        let mut sluit = false;
        let titel = match &v { Vraag::Over => t("Over DraveGuard", "About DraveGuard"), _ => t("Weet je het zeker?", "Are you sure?") };
        egui::Window::new(RichText::new(titel).size(22.0).strong().color(ACCENT2)).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(egui::Frame::window(&ctx.style()).fill(PANEL).inner_margin(18.0).stroke(Stroke::new(2.0_f32, ACCENT2)))
            .show(ctx, |ui| {
                ui.set_min_width(520.0);
                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                match &v {
                    Vraag::Prullenbak => {
                        ui.label(RichText::new(t("De Prullenbak legen? Wat erin zit is daarna echt weg en niet meer terug te halen.", "Empty the Recycle Bin? Its contents will be gone for good.")).size(18.0).color(TEKST));
                        ui.horizontal(|ui| {
                            if Self::knop(ui, t("Ja, legen", "Yes, empty"), true).clicked() { let ok = prullenbak_legen(); self.meld(if ok { t("Prullenbak geleegd.", "Recycle Bin emptied.") } else { t("Legen lukte niet.", "Emptying failed.") }); sluit = true; }
                            if Self::knop(ui, t("Nee", "No"), false).clicked() || esc { sluit = true; }
                        });
                    }
                    Vraag::VerwijderSelectie => {
                        let n = self.lijst.iter().filter(|x| x.3).count();
                        ui.label(RichText::new(format!("{} {} {}", n, t("bestand(en) naar de Prullenbak?", "file(s) to the Recycle Bin?"), t("Je kunt ze daar nog terughalen.", "You can still get them back there."))).size(18.0).color(TEKST));
                        ui.horizontal(|ui| {
                            if Self::knop(ui, t("Ja, naar de Prullenbak", "Yes, to the Recycle Bin"), true).clicked() {
                                let paden: Vec<PathBuf> = self.lijst.iter().filter(|x| x.3).map(|x| x.0.clone()).collect();
                                let (k, b, f) = naar_prullenbak(&paden);
                                self.lijst.retain(|x| x.0.exists());
                                self.meld(format!("{} {} ({}).{}", k, t("naar de Prullenbak", "to the Recycle Bin"), mens(b), if f > 0 { format!(" {} {}", f, t("lukten niet.", "failed.")) } else { String::new() }));
                                sluit = true;
                            }
                            if Self::knop(ui, t("Nee", "No"), false).clicked() || esc { sluit = true; }
                        });
                    }
                    Vraag::QuarWeg(r) => {
                        ui.label(RichText::new(format!("{}\n{}", t("Dit bestand definitief verwijderen? Daarna is het niet meer terug te zetten.", "Delete this file permanently? It can't be restored after that."), r.orig)).size(18.0).color(TEKST));
                        ui.horizontal(|ui| {
                            if Self::knop(ui, t("Ja, verwijderen", "Yes, delete"), true).clicked() { quar_verwijderen(&self.db, r); self.quar = self.db.quar_lijst(); self.meld(t("Definitief verwijderd.", "Deleted permanently.")); sluit = true; }
                            if Self::knop(ui, t("Nee", "No"), false).clicked() || esc { sluit = true; }
                        });
                    }
                    Vraag::Over => {
                        ui.label(RichText::new(format!("DraveGuard {}", VERSIE)).size(26.0).strong().color(TEKST));
                        ui.label(RichText::new(t("Beveiliging en opschonen voor Windows, groot en duidelijk. Nu in Rust: snel en licht.", "Security and cleaning for Windows, big and clear. Now in Rust: fast and light.")).size(17.0).color(ZACHT));
                        ui.label(RichText::new(t("Defensief: DraveGuard downloadt nooit malware, alleen lijsten met kenmerken (hashes). Verwijderen gaat naar de Prullenbak.", "Defensive: DraveGuard never downloads malware, only lists of fingerprints (hashes). Deleting goes to the Recycle Bin.")).size(16.0).color(TEKST));
                        ui.label(RichText::new(t("Alles staat in de map cache naast het programma (draagbaar).", "Everything is stored in the cache folder next to the program (portable).")).size(16.0).color(TEKST));
                        ui.add_space(8.0);
                        ui.label(RichText::new(t("Gemaakt door Roger & Claudio - Dravenlock", "Made by Roger & Claudio - Dravenlock")).size(18.0).strong().color(ACCENT2));
                        ui.label(RichText::new(t("Dit programma is gratis. Vind je het fijn? Een kleine gift helpt ons verder te maken.", "This program is free. Like it? A small donation helps us make more.")).size(16.0).color(TEKST));
                        if Self::knop(ui, t("Doneren via PayPal", "Donate via PayPal"), true).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(DONEER)); }
                        ui.horizontal(|ui| { ui.label(RichText::new(t("Vragen of ideeën:", "Questions or ideas:")).size(16.0).color(ZACHT)); ui.hyperlink_to(RichText::new(MAIL).size(16.0).color(ACCENT2), format!("mailto:{}", MAIL)); });
                        if Self::knop(ui, t("Sluiten", "Close"), false).clicked() || esc { sluit = true; }
                    }
                }
            });
        if !sluit { self.vraag = Some(v); }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { egui::Rgba::from(BG).to_array() }
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.hwnd_gezet {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = frame.window_handle() { if let RawWindowHandle::Win32(w) = h.as_raw() { HWND.store(w.hwnd.get(), Ordering::Relaxed); } }
            self.hwnd_gezet = true;
        }
        let waakt = self.db.meta("rt_on") == "1" || self.db.meta("sched_on") == "1";
        if ctx.input(|i| i.viewport().close_requested()) && waakt && !AFSLUITEN.load(Ordering::Relaxed) && TRAY.with(|t| t.borrow().is_some()) && HWND.load(Ordering::Relaxed) != 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            verberg_venster();
            if !self.tray_gemeld { self.tray_gemeld = true; self.meld(t("DraveGuard waakt verder in het systeemvak (rechts onderin). Rechtsklik daar op het icoon om af te sluiten.", "DraveGuard keeps watching from the system tray. Right-click its icon to quit.")); }
        }
        self.wacht_popup(ctx);
        if let Some(k) = self.check_klus.clone() { if let Some(c) = k.uit.lock().unwrap().take() { self.checks = Some(c); self.check_klus = None; } else { ctx.request_repaint_after(Duration::from_millis(300)); } }
        if let Some(k) = self.upd_klus.clone() {
            if let Some(r) = k.uit.lock().unwrap().take() {
                self.upd_klus = None; self.aantal_sigs = self.db.tel();
                self.meld(match r { Ok(n) => format!("{} +{} {}", t("Lijst bijgewerkt:", "List updated:"), n, t("nieuwe kenmerken.", "new fingerprints.")),
                    Err(e) if e == "geen-sleutel" || e == "sleutel" => t("De sleutel ontbreekt of klopt niet. Haal een gratis sleutel bij auth.abuse.ch.", "The key is missing or wrong. Get a free key at auth.abuse.ch.").into(),
                    Err(e) => format!("{} {}", t("Bijwerken lukte niet:", "Update failed:"), e) });
            }
        }
        // ---- boven: tabbladen
        egui::TopBottomPanel::top("boven").frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin { left: 20, right: 20, top: 14, bottom: 8 })).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("DraveGuard").size(30.0).strong().color(ACCENT2));
                if is_admin() { ui.label(RichText::new(t("(beheerder)", "(administrator)")).size(15.0).color(ZACHT)); }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (tb, s) in [(Tab::Overzicht, t("Overzicht", "Overview")), (Tab::Scannen, t("Scannen", "Scan")), (Tab::Opschonen, t("Opschonen", "Clean")), (Tab::Quarantaine, t("Quarantaine", "Quarantine")),
                                (Tab::Systeem, t("Systeem", "System")), (Tab::Drivers, t("Drivers", "Drivers")), (Tab::Wachter, t("Wachter", "Watch")), (Tab::Onderhoud, t("Onderhoud", "Maintenance")), (Tab::Telefoon, t("Telefoon", "Phone"))] {
                    let aan = self.tab == tb;
                    let label = if tb == Tab::Quarantaine && !self.quar.is_empty() { format!("{} ({})", s, self.quar.len()) } else { s.to_string() };
                    if ui.add(egui::Button::new(RichText::new(label).size(20.0).strong().color(if aan { BG } else { TEKST })).fill(if aan { ACCENT2 } else { PANEL2 }).corner_radius(10.0).min_size(Vec2::new(112.0, 44.0))).clicked() {
                        self.tab = tb;
                        if tb == Tab::Quarantaine { self.quar = self.db.quar_lijst(); }
                    }
                }
            });
        });
        // ---- onder: melding + over/doneren
        egui::TopBottomPanel::bottom("onder").frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(20, 10))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some((m, s)) = &self.melding { if s.elapsed().as_secs() < 15 { ui.label(RichText::new(format!("✔  {}", m)).size(17.0).color(TEKST)); } }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t("♥ Doneren", "♥ Donate")).size(16.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(0x5b, 0x2a, 0x86)).corner_radius(8.0)).clicked() { ctx.open_url(egui::OpenUrl::new_tab(DONEER)); }
                    if ui.add(egui::Button::new(RichText::new(t("Over", "About")).size(16.0).color(TEKST)).fill(PANEL2).corner_radius(8.0)).clicked() { self.vraag = Some(Vraag::Over); }
                });
            });
            if self.melding.as_ref().map_or(false, |(_, s)| s.elapsed().as_secs() < 15) { ctx.request_repaint_after(Duration::from_secs(1)); }
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(20, 10))).show(ctx, |ui| {
            match self.tab {
                Tab::Overzicht => { egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.overzicht(ui)); }
                Tab::Scannen => self.scannen(ctx, ui),
                Tab::Opschonen => self.opschonen(ctx, ui),
                Tab::Quarantaine => self.quarantaine(ui),
                Tab::Systeem => { if let Some(m) = self.systeem.ui(ctx, ui) { self.meld(m); } }
                Tab::Drivers => self.drivers.ui(ctx, ui),
                Tab::Wachter => { let db = self.db.clone(); self.wachter.ui(ctx, ui, &db); }
                Tab::Onderhoud => { if let Some(m) = self.onderhoud.ui(ctx, ui) { self.meld(m); } }
                Tab::Telefoon => { let db = self.db.clone(); if let Some(m) = self.telefoon.ui(ctx, ui, &db) { self.meld(m); } }
            }
        });
        self.vragen(ctx);
    }
}

// ---------------------------------------------------------------- zelftest (zonder venster)
fn zelftest(db: &Db) {
    let mut uit: Vec<String> = Vec::new();
    let mut ok = |n: &str, g: bool| uit.push(format!("{} {}", if g { "OK  " } else { "FOUT" }, n));
    let w = cache().join("zelftest");
    let _ = std::fs::remove_dir_all(&w);
    let _ = std::fs::create_dir_all(&w);
    ok("database open + testhandtekeningen", db.tel() >= 2);
    let tp = w.join("DraveGuard-TEST.txt");
    let _ = std::fs::write(&tp, TEST_TEKST);
    let v = scan_bestand(&tp, db, &None);
    ok("testbestand herkend via hash", v.iter().any(|x| x.ernst == Ernst::Kwaad && x.bron == "hash"));
    let dub = w.join("factuur.pdf.exe");
    let _ = std::fs::write(&dub, b"MZ niets");
    ok("dubbele extensie herkend", heuristiek(&dub, 8).iter().any(|x| x.0 == Ernst::Kwaad));
    let sc = w.join("script.ps1");
    let _ = std::fs::write(&sc, b"$x = [Convert]::FromBase64String($a); IEX $x; (New-Object Net.WebClient).DownloadString('x')");
    let r = regels_toetsen(&std::fs::read(&sc).unwrap_or_default());
    ok(&format!("eigen regels: {} treffer(s)", r.len()), r.len() >= 2);
    ok("schoon bestand geeft niets", { let s = w.join("brief.txt"); let _ = std::fs::write(&s, "Lieve Meraldo, tot vanavond."); scan_bestand(&s, db, &None).is_empty() });
    let voor = db.quar_lijst().len();
    let q = in_quarantaine(db, &tp, "DraveGuard-Testbestand");
    let na = db.quar_lijst();
    ok("in quarantaine (origineel weg, onklaar gemaakt)", q.is_ok() && !tp.exists() && na.len() == voor + 1
        && std::fs::read(&na[0].opslag).map(|b| b != TEST_TEKST).unwrap_or(false));
    if let Some(r) = na.first().cloned() { ok("terugzetten (zelfde inhoud)", terugzetten(db, &r).is_ok() && std::fs::read(&tp).map(|b| b == TEST_TEKST).unwrap_or(false)); }
    ok("uitpakmap herkend", is_uitpakmap("c:\\users\\x\\appdata\\local\\temp\\_mei12345\\a.dll"));
    let csv = b"# kop\n\"2026-01-01\", \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\", \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\", \"c\", \"d\", \"e\", \"f\", \"g\", \"Familie\"\n".to_vec();
    ok("MalwareBazaar-CSV lezen", rijen_uit_csv(csv).first().map(|r| r.2 == "Familie").unwrap_or(false));
    let mut c = Cat { naam: ("t", "t"), mappen: vec![w.clone()], patronen: &[".txt"], diep: true, min_dagen: 0, aan: true, bestanden: vec![], bytes: 0 };
    scan_cat(&mut c, &AtomicBool::new(false));
    ok(&format!("opschoon-categorie: {} bestanden", c.bestanden.len()), c.bestanden.len() >= 2);
    let mut extra: Vec<String> = vec![];
    // ---- stap 2
    let pr = wachter::privacy();
    ok(&format!("privacy-controle: {} punten", pr.len()), pr.len() == 14);
    for b in &pr { extra.push(format!("     [{}] {}", match b.lamp { Lamp::Groen => "goed", Lamp::Geel => "let op", Lamp::Rood => "slecht", Lamp::Grijs => "?" }, b.titel)); }
    let os = systeem::opstart_lijst();
    ok(&format!("opstartitems gelezen: {}", os.len()), true);
    let mut sy = systeem::Systeem::new();
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |c| { egui::CentralPanel::default().show(c, |ui| { let _ = sy.ui(c, ui); }); });
    ok(&format!("processen gelezen: {}", sy.procs.len()), !sy.procs.is_empty());
    let hw = drivers::hardware();
    ok(&format!("hardware: {} / {}", hw.cpu.0, hw.gpus.first().map(|g| g.0.as_str()).unwrap_or("?")), !hw.cpu.0.is_empty());
    let dr = drivers::drivers();
    ok(&format!("stuurprogramma's: {} ({} ouder dan 3 jaar)", dr.len(), dr.iter().filter(|d| d.dagen > 1095).count()), dr.len() > 20);
    let pb = drivers::problemen();
    ok(&format!("apparaten met een fout: {}", pb.len()), true);
    for p in &pb { extra.push(format!("     {} (code {})", p.naam, p.code)); }
    let nb = wachter::naar_buiten();
    ok(&format!("verbinding met internet: {} programma's", nb.len()), true);
    let (bv, ne) = onderhoud::scan_browsers();
    ok(&format!("browsers: {} extensies, {} meldingen", ne, bv.len()), true);
    for b in &bv { extra.push(format!("     {} - {}", b.naam, b.reden)); }
    let ad = onderhoud::scan_adware();
    ok(&format!("adware-zoeker: {} meldingen", ad.len()), true);
    for b in &ad { extra.push(format!("     {} - {}", b.naam, b.reden)); }
    let sc = onderhoud::schijven();
    ok(&format!("schijven: {}", sc.len()), !sc.is_empty());
    for x in &sc { extra.push(format!("     {} - {} - {}", x.1, x.2, x.3)); }
    ok(&format!("beheerder: {}", is_admin()), true);
    ok("telefoon: contactenbestand (vcf) maken", telefoon::zelftest_vcf());
    ok("telefoon: adb zoeken", telefoon::zelftest_content());
    let checks = controles();
    ok(&format!("beveiligingscontrole: {} punten", checks.len()), checks.len() == 7);
    for x in &checks { uit.push(format!("     {} - {}", x.titel, x.uitleg)); }
    uit.extend(extra);
    let _ = std::fs::remove_dir_all(&w);
    let _ = std::fs::write(cache().join("zelftest.txt"), uit.join("\n") + "\n");
}


// ---------------------------------------------------------------- voorbeeldstand voor de foto's in de snelgids (neutrale namen)
fn voorbeeld(a: &mut App, soort: &str) {
    let g = |x: &str| PathBuf::from(format!(r"C:\Users\Gebruiker\{}", x));
    match soort {
        "scan" => {
            let z = Scan::default();
            z.totaal.store(1243, Ordering::Relaxed); z.gedaan.store(1243, Ordering::Relaxed); z.dreigingen.store(3, Ordering::Relaxed);
            z.klaar.store(true, Ordering::Relaxed); *z.duur.lock().unwrap() = 38.0;
            let v = |p: PathBuf, e, n: &str, b, u: &str, gr| Vondst { pad: p, ernst: e, naam: n.into(), bron: b, uitleg: u.into(), grootte: gr, gekozen: e == Ernst::Kwaad };
            *z.vondsten.lock().unwrap() = vec![
                v(g("Downloads\\DraveGuard-TEST.txt"), Ernst::Kwaad, "DraveGuard-Testbestand (onschadelijk)", "hash", t("Precies gelijk aan een bekend schadelijk bestand.", "Exact match with a known malicious file."), 65),
                v(g("Downloads\\factuur-december.pdf.exe"), Ernst::Kwaad, t("Dubbele extensie", "Double extension"), "heuristiek", t("Doet zich voor als '.pdf' maar is een .exe.", "Pretends to be '.pdf' but is a .exe."), 412_000),
                v(g("AppData\\Local\\Temp\\update_helper.exe"), Ernst::Verdacht, t("Uitvoerbaar bestand op tijdelijke plek", "Executable in a temporary place"), "heuristiek", t("Uitvoerbare bestanden horen zelden in Temp of Downloads.", "Executables rarely belong in Temp or Downloads."), 1_830_000),
                v(g("Downloads\\setup_spel.exe"), Ernst::Laag, t("Sterk ingepakt of versleuteld", "Heavily packed or encrypted"), "heuristiek", t("Entropie 7.81. Vaak een packer; kan legitiem zijn.", "Entropy 7.81. Often a packer; can be legitimate."), 24_500_000),
            ];
            a.scan = Some(Arc::new(z)); a.tab = Tab::Scannen; a.gekozen_vondst = Some(1);
        }
        "schoon" => {
            let maten: [(u64, usize); 10] = [(812_000_000, 2140), (96_000_000, 311), (14_000_000, 182), (0, 0), (63_000_000, 9), (420_000_000, 5120), (233_000_000, 2870), (148_000_000, 64), (0, 0), (21_000_000, 40)];
            for (c, (b, n)) in a.cats.iter_mut().zip(maten) { c.bytes = b; c.bestanden = vec![PathBuf::new(); n]; }
            a.tab = Tab::Opschonen; a.extra = Extra::Rommel;
        }
        "dubbel" => {
            a.tab = Tab::Opschonen; a.extra = Extra::Dubbel;
            a.lijst = vec![
                (g("Pictures\\Vakantie\\strand_001.jpg"), 4_200_000, format!("{} (2x)", t("origineel blijft", "original stays")), false),
                (g("Downloads\\strand_001.jpg"), 4_200_000, t("dubbel", "duplicate").into(), true),
                (g("Videos\\verjaardag.mp4"), 310_000_000, format!("{} (3x)", t("origineel blijft", "original stays")), false),
                (g("Desktop\\verjaardag (1).mp4"), 310_000_000, t("dubbel", "duplicate").into(), true),
                (g("Downloads\\verjaardag.mp4"), 310_000_000, t("dubbel", "duplicate").into(), true),
                (g("Documents\\recepten.pdf"), 2_600_000, format!("{} (2x)", t("origineel blijft", "original stays")), false),
                (g("Downloads\\recepten.pdf"), 2_600_000, t("dubbel", "duplicate").into(), true),
            ];
        }
        "systeem" => { a.tab = Tab::Systeem; a.systeem.voorbeeld(false); }
        "opstart" => { a.tab = Tab::Systeem; a.systeem.voorbeeld(true); }
        "drivers" => { a.tab = Tab::Drivers; a.drivers.voorbeeld(); }
        "wacht" => { a.tab = Tab::Wachter; a.wachter.voorbeeld(0); }
        "privacy" => { a.tab = Tab::Wachter; a.wachter.voorbeeld(1); }
        "buiten" => { a.tab = Tab::Wachter; a.wachter.voorbeeld(3); }
        "adware" => { a.tab = Tab::Onderhoud; a.onderhoud.voorbeeld(0); }
        "schijf" => { a.tab = Tab::Onderhoud; a.onderhoud.voorbeeld(2); }
        "telefoon" => { a.tab = Tab::Telefoon; a.telefoon.voorbeeld(0); }
        "controle" => { a.tab = Tab::Telefoon; a.telefoon.voorbeeld(6); }
        "quar" => {
            a.tab = Tab::Quarantaine;
            a.quar = vec![
                QRij { id: -1, orig: g("Downloads\\factuur-december.pdf.exe").to_string_lossy().into(), opslag: String::new(), detectie: t("Dubbele extensie", "Double extension").into(), wanneer: "2026-12-01 10:42".into(), grootte: 412_000 },
                QRij { id: -2, orig: g("Downloads\\DraveGuard-TEST.txt").to_string_lossy().into(), opslag: String::new(), detectie: "DraveGuard-Testbestand (onschadelijk)".into(), wanneer: "2026-12-01 10:41".into(), grootte: 65 },
            ];
        }
        _ => {}
    }
}

fn main() -> eframe::Result<()> {
    let db = match Db::open() { Ok(d) => Arc::new(d), Err(e) => { log(&format!("database: {}", e)); std::process::exit(1); } };
    if std::env::args().any(|a| a == "--zelftest") { zelftest(&db); return Ok(()); }
    let foto_modus = std::env::args().any(|a| a.starts_with("--foto"));
    // maar één keer open: anders het open venster naar voren halen
    #[cfg(windows)] if !foto_modus && !std::env::args().any(|a| a == "--beheerder") { unsafe {
        let naam = win::w("Dravenlock-DraveGuard-een-keer");
        win::CreateMutexW(std::ptr::null(), 0, naam.as_ptr());
        if win::GetLastError() == 183 {
            let titel = win::w("DraveGuard");
            let h = win::FindWindowW(std::ptr::null(), titel.as_ptr());
            if h != 0 { win::ShowWindow(h, 5); win::ShowWindow(h, 9); win::SetForegroundWindow(h); }
            return Ok(());
        }
    } }
    let icoon = image::load_from_memory(include_bytes!("../icon.png")).ok().map(|i| { let i = i.to_rgba8(); let (w, h) = i.dimensions(); egui::IconData { rgba: i.into_raw(), width: w, height: h } });
    let mut v = egui::ViewportBuilder::default().with_title("DraveGuard").with_inner_size([1280.0, 900.0]).with_min_inner_size([980.0, 640.0]);
    if let Some(i) = icoon { v = v.with_icon(i); }
    let start_tab = std::env::args().find_map(|a| a.strip_prefix("--tab=").map(String::from));
    let foto = std::env::args().find_map(|a| a.strip_prefix("--foto=").map(String::from));
    eframe::run_native("DraveGuard", eframe::NativeOptions { viewport: v, ..Default::default() }, Box::new(move |cc| {
        let mut vis = egui::Visuals::dark();
        vis.widgets.inactive.bg_fill = PANEL2; vis.widgets.inactive.weak_bg_fill = PANEL2;
        vis.widgets.inactive.fg_stroke = Stroke::new(2.5_f32, ACCENT2);
        vis.widgets.inactive.bg_stroke = Stroke::new(1.5_f32, RAND);
        vis.widgets.hovered.fg_stroke = Stroke::new(2.5_f32, Color32::WHITE);
        vis.widgets.active.fg_stroke = Stroke::new(2.5_f32, Color32::WHITE);
        vis.selection.bg_fill = ACCENT; vis.selection.stroke = Stroke::new(1.5_f32, TEKST);
        cc.egui_ctx.set_visuals(vis);
        cc.egui_ctx.style_mut(|st| { st.spacing.icon_width = 24.0; st.spacing.icon_width_inner = 14.0; st.spacing.icon_spacing = 8.0; });
        let _ = wachter::EGUI_CTX.set(cc.egui_ctx.clone());
        if !foto_modus { maak_tray(); wachter::start_bewaker(db.clone()); telefoon::start(db.clone()); }
        let mut a = App::new(db);
        match start_tab.as_deref() { Some("scan") => a.start_snelscan(), Some("schoon") => { a.tab = Tab::Opschonen; a.zoek_rommel(); } Some("quar") => a.tab = Tab::Quarantaine, Some("systeem") => a.tab = Tab::Systeem,
            Some("drivers") => a.tab = Tab::Drivers, Some("wachter") => a.tab = Tab::Wachter, Some("onderhoud") => a.tab = Tab::Onderhoud, Some("telefoon") => a.tab = Tab::Telefoon, _ => {} }
        if let Some(f) = foto.as_deref() { voorbeeld(&mut a, f); }
        Ok(Box::new(a))
    }))
}
