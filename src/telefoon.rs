// DraveGuard - Telefoon (DraveCare, pc-kant): onderhoud en back-up van een Android-telefoon via adb (draadloze foutopsporing).
// Niets wordt zonder jouw klik veranderd. Bij back-up en ophalen wordt NIETS van de telefoon verwijderd.
use crate::*;
use std::collections::HashSet;

// ---------------------------------------------------------------- adb
fn zoek_adb(eigen: &str) -> String {
    let mut kand: Vec<PathBuf> = Vec::new();
    if !eigen.is_empty() { kand.push(PathBuf::from(eigen)); }
    let b = exe_map();
    kand.push(b.join(r"platform-tools\adb.exe"));
    kand.push(b.join(r"assets\platform-tools\adb.exe"));
    kand.push(PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Android\Sdk\platform-tools\adb.exe"));
    if let Some(k) = kand.iter().find(|k| k.is_file()) { return k.to_string_lossy().to_string(); }
    for d in ['C', 'D', 'E', 'F', 'G'] {
        let wortel = PathBuf::from(format!("{}:\\", d));
        if !wortel.is_dir() { continue; }
        if wortel.join(r"platform-tools\adb.exe").is_file() { return wortel.join(r"platform-tools\adb.exe").to_string_lossy().to_string(); }
        if let Ok(l) = std::fs::read_dir(&wortel) { for e in l.flatten() {
            let p = e.path();
            for sub in [r"Tools\platform-tools\adb.exe", r"platform-tools\adb.exe"] { if p.join(sub).is_file() { return p.join(sub).to_string_lossy().to_string(); } }
        }}
    }
    opdracht("where", &["adb"], 5000).lines().next().unwrap_or("").trim().to_string()
}
fn lees_alles<R: Read + Send + 'static>(r: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || { let mut b = Vec::new(); if let Some(mut r) = r { let _ = r.read_to_end(&mut b); } b })
}
#[derive(Clone)]
pub struct Adb { pub pad: String, pub adres: String }
impl Adb {
    fn run(&self, args: &[&str], sec: u64, serial: bool) -> Result<(i32, String, String), String> {
        if self.pad.is_empty() { return Err(t("adb.exe niet gevonden. Kies de plek van adb.exe bij '1 · Verbinden'.", "adb.exe not found. Choose its location under '1 · Connect'.").into()); }
        let mut c = std::process::Command::new(&self.pad);
        if serial && !self.adres.is_empty() { c.args(["-s", &self.adres]); }
        c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
        let mut k = c.spawn().map_err(|e| e.to_string())?;
        let (o, e) = (lees_alles(k.stdout.take()), lees_alles(k.stderr.take()));
        let start = Instant::now();
        let rc = loop {
            match k.try_wait() { Ok(Some(s)) => break s.code().unwrap_or(-1), Ok(None) if start.elapsed().as_secs() > sec => { let _ = k.kill(); break -2; }
                                 Ok(None) => std::thread::sleep(Duration::from_millis(30)), Err(_) => break -1 }
        };
        Ok((rc, String::from_utf8_lossy(&o.join().unwrap_or_default()).to_string(), String::from_utf8_lossy(&e.join().unwrap_or_default()).to_string()))
    }
    pub fn sh(&self, op: &str, sec: u64) -> Result<String, String> { let (_, o, e) = self.run(&["shell", op], sec, true)?; Ok(if o.trim().is_empty() { e } else { o }) }
    pub fn verbind(&mut self, adres: &str) -> String { self.adres = adres.trim().to_string(); self.run(&["connect", &self.adres.clone()], 20, false).map(|(_, o, e)| format!("{}{}", o, e).trim().to_string()).unwrap_or_else(|e| e) }
    pub fn koppel(&self, adres: &str, code: &str) -> String { self.run(&["pair", adres.trim(), code.trim()], 30, false).map(|(_, o, e)| format!("{}{}", o, e).trim().to_string()).unwrap_or_else(|e| e) }
    pub fn apparaten(&self) -> Vec<(String, String)> {
        self.run(&["devices"], 15, false).map(|(_, o, _)| o.lines().skip(1).filter_map(|r| { let d: Vec<&str> = r.split_whitespace().collect(); if d.len() >= 2 { Some((d[0].to_string(), d[1].to_string())) } else { None } }).collect()).unwrap_or_default()
    }
    pub fn verbonden(&mut self) -> bool {
        for (s, st) in self.apparaten() { if st == "device" && (self.adres.is_empty() || s == self.adres) { if self.adres.is_empty() { self.adres = s; } return true; } }
        false
    }
    /// De poort van Draadloze foutopsporing verandert na een herstart: eerst mDNS, anders alle poorten 30000-49999 op dat ip nalopen.
    pub fn zoek_poort(&mut self, ip: &str, say: &dyn Fn(String)) -> String {
        if let Ok((_, o, _)) = self.run(&["mdns", "services"], 10, false) {
            for r in o.lines() { if r.contains("connect") { if let Some(w) = r.split_whitespace().find(|w| w.starts_with(&format!("{}:", ip))) { return w.to_string(); } } }
        }
        say(format!("{} {} {}", t("Nieuwe poort zoeken op", "Looking for the new port on"), ip, t("(duurt ongeveer een halve minuut)...", "(takes about half a minute)...")));
        let Ok(ipa) = ip.parse::<std::net::IpAddr>() else { return String::new() };
        let open = Arc::new(Mutex::new(Vec::new()));
        let draden: Vec<_> = (0..400u16).map(|i| { let open = open.clone(); std::thread::spawn(move || {
            let mut p = 30000 + i; while p < 50000 { if std::net::TcpStream::connect_timeout(&std::net::SocketAddr::new(ipa, p), Duration::from_millis(400)).is_ok() { open.lock().unwrap().push(p); } p += 400; }
        }) }).collect();
        for d in draden { let _ = d.join(); }
        let mut poorten = open.lock().unwrap().clone(); poorten.sort();
        for p in poorten { let a = format!("{}:{}", ip, p); let u = self.verbind(&a); if u.to_lowercase().contains("connected") && self.verbonden() { return a; } }
        String::new()
    }
    pub fn verbind_slim(&mut self, say: &dyn Fn(String)) -> bool {
        if self.adres.is_empty() { return false; }
        if self.verbonden() { return true; }
        let a = self.adres.clone(); self.verbind(&a);
        if self.verbonden() { return true; }
        let ip = a.split(':').next().unwrap_or("").to_string();
        let n = self.zoek_poort(&ip, say);
        if !n.is_empty() { self.adres = n; return true; }
        self.adres = a; false
    }
    pub fn info(&self) -> (String, String, String, String) {
        let g = |k: &str| self.sh(&format!("getprop {}", k), 20).unwrap_or_default().trim().to_string();
        (g("ro.product.manufacturer"), g("ro.product.model"), g("ro.build.version.release"), g("ro.build.version.security_patch"))
    }
    pub fn opslag(&self) -> (u64, u64) {
        for r in self.sh("df -k /data", 30).unwrap_or_default().lines().skip(1) {
            let d: Vec<&str> = r.split_whitespace().collect();
            if d.len() >= 4 { if let (Ok(a), Ok(b)) = (d[1].parse::<u64>(), d[2].parse::<u64>()) { return (a * 1024, b * 1024); } }
        }
        (0, 0)
    }
    pub fn batterij(&self) -> Bat {
        let mut v = HashMap::new();
        for r in self.sh("dumpsys battery", 30).unwrap_or_default().lines() { if let Some((k, w)) = r.trim().split_once(':') { v.insert(k.trim().to_string(), w.trim().to_string()); } }
        let g = |k: &str| v.get(k).cloned().unwrap_or_default();
        let gez = match g("health").as_str() { "2" => t("goed", "good"), "3" => t("te warm", "overheating"), "4" => t("versleten", "worn"), "5" => t("te hoge spanning", "over voltage"), "6" => t("fout", "failure"), "7" => t("te koud", "too cold"), _ => t("onbekend", "unknown") };
        Bat { niveau: g("level"), goed: g("health") == "2", gezondheid: gez.into(), temp: g("temperature").parse::<f32>().ok().map(|x| x / 10.0),
              laadt: ["AC powered", "USB powered", "Wireless powered"].iter().any(|k| g(k) == "true") }
    }
    fn uid_map(&self) -> HashMap<String, Vec<String>> {
        let mut m: HashMap<String, Vec<String>> = HashMap::new();
        for r in self.sh("cmd package list packages -U", 60).unwrap_or_default().lines() {
            let r = r.trim();
            if let Some(rest) = r.strip_prefix("package:") { if let Some((p, u)) = rest.split_once(" uid:") { m.entry(u.trim().to_string()).or_default().push(p.trim().to_string()); } }
        }
        m
    }
    pub fn gebruikers_apps(&self) -> Vec<String> {
        let mut v: Vec<String> = self.sh("pm list packages -3", 60).unwrap_or_default().lines().filter_map(|r| r.trim().strip_prefix("package:").map(|x| x.trim().to_string())).collect();
        v.sort(); v
    }
    pub fn app_groottes(&self) -> HashMap<String, u64> {
        let out = self.sh("dumpsys diskstats", 90).unwrap_or_default();
        let lijst = |naam: &str| -> Vec<String> {
            let Some(i) = out.find(&format!("{}:", naam)) else { return vec![] };
            let rest = &out[i..];
            let (Some(a), Some(b)) = (rest.find('['), rest.find(']')) else { return vec![] };
            rest[a + 1..b].split(',').map(|x| x.trim().trim_matches('"').to_string()).filter(|x| !x.is_empty()).collect()
        };
        let (n, a, d, c) = (lijst("Package Names"), lijst("App Sizes"), lijst("App Data Sizes"), lijst("Cache Sizes"));
        let mut m = HashMap::new();
        for (i, p) in n.iter().enumerate() {
            let g = |v: &Vec<String>| v.get(i).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
            m.insert(p.clone(), g(&a) + g(&d) + g(&c));
        }
        m
    }
    pub fn laatst_gebruikt(&self) -> HashMap<String, i64> {
        let mut m: HashMap<String, i64> = HashMap::new();
        for r in self.sh("dumpsys usagestats", 120).unwrap_or_default().lines() {
            let Some(i) = r.find("package=") else { continue };
            let p: String = r[i + 8..].chars().take_while(|c| !c.is_whitespace()).collect();
            for k in ["lastTimeUsed=\"", "lastTimeVisible=\"", "lastTimeFS=\""] {
                let mut rest = r;
                while let Some(j) = rest.find(k) {
                    let w = &rest[j + k.len()..];
                    let tijd: String = w.chars().take(19).collect();
                    if !tijd.starts_with("1970") { if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(&tijd, "%Y-%m-%d %H:%M:%S") {
                        use chrono::TimeZone;
                        if let Some(l) = chrono::Local.from_local_datetime(&dt).single() { let e = m.entry(p.clone()).or_insert(0); *e = (*e).max(l.timestamp()); }
                    }}
                    rest = &w[w.len().min(1)..];
                }
            }
        }
        m
    }
    pub fn apps_met_recht(&self, op: &str) -> Vec<String> {
        for vorm in [op.to_string(), format!("android:{}", op.to_lowercase())] {
            let out = self.sh(&format!("cmd appops query-op {} allow", vorm), 60).unwrap_or_default();
            if !out.contains("Unknown") && !out.to_lowercase().contains("error") {
                return out.lines().map(|r| r.trim().to_string()).filter(|r| !r.is_empty() && r.contains('.') && !r.contains(' ')).collect();
            }
        }
        vec![]
    }
    pub fn verwijder_app(&self, pakket: &str, backup: &Path, say: &dyn Fn(String)) -> bool {
        let _ = std::fs::create_dir_all(backup);
        for r in self.sh(&format!("pm path {}", pakket), 30).unwrap_or_default().lines() {
            if let Some(p) = r.trim().strip_prefix("package:") {
                let doel = backup.join(format!("{}_{}", pakket, p.rsplit('/').next().unwrap_or("base.apk")));
                let _ = self.run(&["pull", p.trim(), &doel.to_string_lossy()], 300, true);
            }
        }
        say(format!("  {} {}", t("reservekopie (apk) gemaakt:", "backup (apk) made:"), pakket));
        let ok = self.run(&["uninstall", pakket], 120, true).map(|(_, o, _)| o.contains("Success")).unwrap_or(false);
        say(format!("  {} {}", if ok { t("verwijderd:", "removed:") } else { t("NIET verwijderd:", "NOT removed:") }, pakket));
        ok
    }
    pub fn stroomvreters(&self, top: usize) -> Vec<(String, f64)> {
        let out = self.sh("dumpsys batterystats --checkin", 120).unwrap_or_default();
        let um = self.uid_map();
        let mut per: HashMap<String, f64> = HashMap::new();
        for r in out.lines() {
            let d: Vec<&str> = r.split(',').collect();
            if d.len() > 5 && d[3] == "pwi" && d[4] == "uid" {
                let (Ok(uid), Ok(mah)) = (d[1].parse::<u32>(), d[5].parse::<f64>()) else { continue };
                let pk = um.get(d[1]).cloned().unwrap_or_default();
                let naam = if pk.is_empty() || pk.len() > 3 || uid < 10000 { t("Android-systeem", "Android system").to_string() } else { pk.join(", ") };
                *per.entry(naam).or_insert(0.0) += mah;
            }
        }
        let mut v: Vec<(String, f64)> = per.into_iter().collect();
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)); v.truncate(top); v
    }
    pub fn map_grootte(&self, pad: &str) -> i64 {
        self.sh(&format!("du -sk \"{}\" 2>/dev/null", pad), 120).unwrap_or_default().split_whitespace().next().and_then(|x| x.parse::<i64>().ok()).map(|k| k * 1024).unwrap_or(-1)
    }
    fn stat_lijst(&self, op: &str, sec: u64) -> Vec<(String, u64)> {
        self.sh(op, sec).unwrap_or_default().lines().filter_map(|r| { let (g, n) = r.split_once('|')?; Some((n.to_string(), g.trim().parse::<u64>().ok()?)) }).filter(|(n, _)| !n.is_empty()).collect()
    }
    pub fn bestanden(&self, pad: &str) -> Vec<(String, u64)> { self.stat_lijst(&format!("find \"{}\" -type f -exec stat -c \"%s|%n\" {{}} + 2>/dev/null", pad), 600) }
    pub fn bestanden_alles(&self, pad: &str) -> Vec<(String, u64)> {
        let p = pad.trim_end_matches('/');
        self.stat_lijst(&format!("find \"{0}\" -path \"{0}/Android/data\" -prune -o -path \"{0}/Android/obb\" -prune -o -name \".thumbnails\" -prune -o -name \"DraveCare_prullenbak\" -prune -o -type f -exec stat -c \"%s|%n\" {{}} + 2>/dev/null", p), 1800)
    }
    pub fn grote_bestanden(&self, min_mb: u32) -> Vec<(String, u64)> {
        let mut v = self.stat_lijst(&format!("find /sdcard -type f -size +{}M -exec stat -c \"%s|%n\" {{}} + 2>/dev/null", min_mb), 600);
        v.sort_by_key(|x| std::cmp::Reverse(x.1)); v
    }
    /// Haalt alleen NIEUWE bestanden op (zelfde naam + grootte = overslaan). (nieuw, overgeslagen, bytes, mislukt)
    pub fn ophalen_lijst(&self, pad: &str, lijst: &[(String, u64)], doelmap: &Path, say: &dyn Fn(String), stop: &AtomicBool) -> (usize, usize, u64, usize) {
        let (mut nieuw, mut over, mut byt, mut fout) = (0, 0, 0u64, 0);
        let p = pad.trim_end_matches('/');
        for (i, (n, g)) in lijst.iter().enumerate() {
            if stop.load(Ordering::Relaxed) { say(t("Gestopt.", "Stopped.").into()); break; }
            let rel = n.strip_prefix(p).unwrap_or(n).trim_start_matches('/');
            let doel = rel.split('/').fold(doelmap.to_path_buf(), |a, b| a.join(b));
            if std::fs::metadata(&doel).map(|m| m.len() == *g).unwrap_or(false) { over += 1; continue; }
            if let Some(m) = doel.parent() { let _ = std::fs::create_dir_all(m); }
            let ok = self.run(&["pull", "-a", n, &doel.to_string_lossy()], 1800, true).map(|r| r.0 == 0).unwrap_or(false);
            if ok && doel.is_file() { nieuw += 1; byt += g; if nieuw % 25 == 1 { say(format!("  {}/{}  {}", i + 1, lijst.len(), rel)); } } else { fout += 1; }
        }
        (nieuw, over, byt, fout)
    }
    /// Zet alleen terug wat op de telefoon ONTBREEKT. (gezet, stonden er al, bytes, mislukt)
    pub fn terug_bestanden(&self, pc_map: &Path, pad: &str, say: &dyn Fn(String), stop: &AtomicBool) -> (usize, usize, u64, usize) {
        let p = pad.trim_end_matches('/');
        say(t("Kijken wat er al op de telefoon staat...", "Checking what's already on the phone...").into());
        let op_tel: HashSet<String> = self.bestanden_alles(p).into_iter().map(|(n, _)| n.strip_prefix(p).unwrap_or(&n).trim_start_matches('/').to_string()).collect();
        let (mut gezet, mut al, mut byt, mut fout) = (0, 0, 0u64, 0);
        let mut stapel = vec![pc_map.to_path_buf()];
        while let Some(m) = stapel.pop() {
            let Ok(l) = std::fs::read_dir(&m) else { continue };
            for e in l.flatten() {
                if stop.load(Ordering::Relaxed) { say(t("Gestopt.", "Stopped.").into()); return (gezet, al, byt, fout); }
                let bron = e.path();
                if bron.is_dir() { stapel.push(bron); continue; }
                let rel = bron.strip_prefix(pc_map).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                if op_tel.contains(&rel) { al += 1; continue; }
                let ok = self.run(&["push", &bron.to_string_lossy(), &format!("{}/{}", p, rel)], 1800, true).map(|r| r.0 == 0).unwrap_or(false);
                if ok { gezet += 1; byt += e.metadata().map(|m| m.len()).unwrap_or(0); if gezet % 25 == 1 { say(format!("  {} {}", t("terug:", "restored:"), rel)); } } else { fout += 1; }
            }
        }
        let _ = self.sh("content call --method scan_volume --uri content://media --arg external_primary", 120);
        (gezet, al, byt, fout)
    }
    /// Leest een Android-databank (contacten, sms) via 'content query'.
    pub fn content(&self, uri: &str, kol: &[&str]) -> Vec<HashMap<String, String>> {
        let out = self.sh(&format!("content query --uri {} --projection {}", uri, kol.join(":")), 180).unwrap_or_default();
        let mut rijen: Vec<String> = Vec::new();
        for r in out.lines() {
            let rij = r.strip_prefix("Row: ").and_then(|x| x.split_once(' ')).filter(|(n, _)| n.chars().all(|c| c.is_ascii_digit()));
            match rij { Some((_, rest)) => rijen.push(rest.to_string()), None => if let Some(l) = rijen.last_mut() { l.push('\n'); l.push_str(r); } }
        }
        let mut uit = Vec::new();
        for tekst in rijen {
            let (mut d, mut rest) = (HashMap::new(), tekst.as_str());
            for (i, k) in kol.iter().enumerate() {
                let Some(r) = rest.strip_prefix(&format!("{}=", k)) else { break };
                let (w, r2) = if i + 1 < kol.len() { match r.find(&format!(", {}=", kol[i + 1])) { Some(j) => (&r[..j], &r[j + 2..]), None => (r, "") } } else { (r, "") };
                if w != "NULL" { d.insert(k.to_string(), w.to_string()); }
                rest = r2;
            }
            if !d.is_empty() { uit.push(d); }
        }
        uit
    }
    pub fn contacten(&self) -> Vec<Contact> {
        let rijen = self.content("content://com.android.contacts/data", &["contact_id", "mimetype", "display_name", "data1", "data2", "data3", "data4", "data5", "data6"]);
        let mut per: Vec<(String, Contact)> = Vec::new();
        for r in rijen {
            let g = |k: &str| r.get(k).cloned().unwrap_or_default();
            let cid = g("contact_id"); if cid.is_empty() { continue; }
            let idx = match per.iter().position(|(c, _)| *c == cid) { Some(i) => i, None => { per.push((cid.clone(), Contact { naam: g("display_name"), ..Default::default() })); per.len() - 1 } };
            let c = &mut per[idx].1;
            let mt = g("mimetype").rsplit('/').next().unwrap_or("").to_string();
            let d1 = g("data1").trim().to_string();
            match mt.as_str() {
                "name" => { c.n = Some([g("data3"), g("data2"), g("data5"), g("data4"), g("data6")]); if c.naam.is_empty() { c.naam = d1; } }
                "phone_v2" if !d1.is_empty() => { let soort = match g("data2").as_str() { "1" => "HOME", "2" => "CELL", "3" => "WORK", _ => "VOICE" };
                    if c.tel.iter().all(|(t2, _)| cijfers(t2) != cijfers(&d1)) { c.tel.push((d1, soort.into())); } }
                "email_v2" if !d1.is_empty() && !c.mail.contains(&d1) => c.mail.push(d1),
                "postal-address_v2" if !d1.is_empty() && !c.adres.contains(&d1) => c.adres.push(d1),
                "organization" => { if c.org.is_empty() { c.org = d1; } if c.titel.is_empty() { c.titel = g("data4"); } }
                "contact_event" if g("data2") == "3" => c.verjaardag = d1,
                "note" if !d1.is_empty() => c.notitie = d1,
                "website" if !d1.is_empty() && !c.web.contains(&d1) => c.web.push(d1),
                "nickname" if !d1.is_empty() => c.bijnaam = d1,
                _ => {}
            }
        }
        let mut v: Vec<Contact> = per.into_iter().map(|(_, c)| c).filter(|c| !c.naam.is_empty() || !c.tel.is_empty() || !c.mail.is_empty()).collect();
        v.sort_by_key(|c| c.naam.to_lowercase()); v
    }
    pub fn berichten(&self) -> Vec<HashMap<String, String>> { self.content("content://sms", &["address", "date", "type", "body"]) }
    pub fn sd_kaarten(&self) -> Vec<String> {
        self.sh("ls /storage 2>/dev/null", 20).unwrap_or_default().split_whitespace().filter(|n| *n != "emulated" && *n != "self").map(|n| format!("/storage/{}", n)).collect()
    }
}
#[derive(Clone, Default)]
pub struct Bat { pub niveau: String, pub gezondheid: String, pub goed: bool, pub temp: Option<f32>, pub laadt: bool }
#[derive(Clone, Default)]
pub struct Contact { naam: String, n: Option<[String; 5]>, tel: Vec<(String, String)>, mail: Vec<String>, adres: Vec<String>, org: String, titel: String, verjaardag: String, notitie: String, web: Vec<String>, bijnaam: String }
fn cijfers(t: &str) -> String { let c: String = t.chars().filter(|x| x.is_ascii_digit()).collect(); c.chars().rev().take(9).collect::<Vec<_>>().into_iter().rev().collect() }
fn v(t: &str) -> String { t.replace('\\', "\\\\").replace('\n', "\\n").replace(',', "\\,").replace(';', "\\;") }
/// vCard 3.0 - werkt met elke telefoon (Contacten -> Importeren) en met Outlook/Gmail.
pub fn maak_vcf(cs: &[Contact]) -> String {
    let mut r: Vec<String> = Vec::new();
    for c in cs {
        r.push("BEGIN:VCARD".into()); r.push("VERSION:3.0".into());
        r.push(format!("FN:{}", v(if c.naam.is_empty() { c.tel.first().map(|x| x.0.as_str()).unwrap_or("") } else { &c.naam })));
        r.push(match &c.n { Some(n) => format!("N:{}", n.iter().map(|x| v(x)).collect::<Vec<_>>().join(";")), None => format!("N:;{};;;", v(&c.naam)) });
        if !c.bijnaam.is_empty() { r.push(format!("NICKNAME:{}", v(&c.bijnaam))); }
        for (t2, s) in &c.tel { r.push(format!("TEL;TYPE={}:{}", s, t2)); }
        for m in &c.mail { r.push(format!("EMAIL;TYPE=INTERNET:{}", m)); }
        for a in &c.adres { r.push(format!("ADR:;;{};;;;", v(a))); }
        if !c.org.is_empty() { r.push(format!("ORG:{}", v(&c.org))); }
        if !c.titel.is_empty() { r.push(format!("TITLE:{}", v(&c.titel))); }
        if !c.verjaardag.is_empty() { r.push(format!("BDAY:{}", c.verjaardag)); }
        for w in &c.web { r.push(format!("URL:{}", w)); }
        if !c.notitie.is_empty() { r.push(format!("NOTE:{}", v(&c.notitie))); }
        r.push("END:VCARD".into());
    }
    r.join("\r\n") + "\r\n"
}
fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
fn ms_tijd(ms: &str) -> String { use chrono::TimeZone; ms.parse::<i64>().ok().and_then(|m| chrono::Local.timestamp_millis_opt(m).single()).map(|d| d.format("%d-%m-%Y %H:%M").to_string()).unwrap_or_default() }
pub fn berichten_html(b: &[HashMap<String, String>], cs: &[Contact], pad: &Path) -> std::io::Result<()> {
    let mut namen = HashMap::new();
    for c in cs { for (t2, _) in &c.tel { namen.insert(cijfers(t2), c.naam.clone()); } }
    let mut per: HashMap<String, Vec<&HashMap<String, String>>> = HashMap::new();
    for x in b { per.entry(x.get("address").cloned().unwrap_or("?".into())).or_default().push(x); }
    let datum = |x: &HashMap<String, String>| x.get("date").and_then(|d| d.parse::<i64>().ok()).unwrap_or(0);
    let mut groepen: Vec<(String, Vec<&HashMap<String, String>>)> = per.into_iter().collect();
    groepen.sort_by_key(|(_, l)| std::cmp::Reverse(l.iter().map(|x| datum(x)).max().unwrap_or(0)));
    let mut h = vec![format!("<html><head><meta charset='utf-8'><title>{}</title><style>body{{background:#16121f;color:#eee;font:20px Segoe UI,Arial;margin:30px}}h1{{color:#b59cff}}h2{{color:#ffd166;margin-top:34px}}.in,.uit{{padding:10px 14px;border-radius:12px;margin:8px 0;max-width:780px;white-space:pre-wrap}}.in{{background:#2a2340}}.uit{{background:#1f3b2c;margin-left:120px}}.t{{font-size:15px;color:#aaa}}</style></head><body>", t("Berichten", "Messages")),
        format!("<h1>📱 {} — {} {}</h1>", t("Berichten (sms)", "Text messages (SMS)"), t("back-up van", "backup of"), chrono::Local::now().format("%d-%m-%Y %H:%M")),
        format!("<p>{} {} {} {}.</p>", b.len(), t("berichten met", "messages with"), groepen.len(), t("personen", "people"))];
    for (adres, mut l) in groepen {
        let naam = namen.get(&cijfers(&adres)).cloned().unwrap_or_default();
        h.push(format!("<h2>{}</h2>", esc(&if naam.is_empty() { adres.clone() } else { format!("{}  ·  {}", naam, adres) })));
        l.sort_by_key(|x| datum(x));
        for x in l {
            let uit = x.get("type").map(|s| s == "2").unwrap_or(false);
            h.push(format!("<div class='{}'><div class='t'>{} · {}</div>{}</div>", if uit { "uit" } else { "in" }, if uit { t("ik", "me") } else { t("binnen", "received") },
                ms_tijd(x.get("date").map(|s| s.as_str()).unwrap_or("")), esc(x.get("body").map(|s| s.as_str()).unwrap_or(""))));
        }
    }
    h.push("</body></html>".into());
    if let Some(m) = pad.parent() { std::fs::create_dir_all(m)?; }
    std::fs::write(pad, h.join("\n"))
}
fn patch_maanden(p: &str) -> i64 {
    use chrono::Datelike;
    let (Some(j), Some(m)) = (p.get(..4).and_then(|x| x.parse::<i64>().ok()), p.get(5..7).and_then(|x| x.parse::<i64>().ok())) else { return -1 };
    let nu = chrono::Local::now(); (nu.year() as i64 - j) * 12 + (nu.month() as i64 - m)
}
#[derive(Clone, Default)]
pub struct Controle { info: (String, String, String, String), opslag: (u64, u64), bat: Bat, apps: Vec<String>, installeren: Vec<String>, camera: Vec<String>, microfoon: Vec<String>, locatie: Vec<String>, groot: Vec<(String, u64)>, stroom: Vec<(String, f64)> }
pub fn oordeel(r: &Controle) -> Vec<(Lamp, String)> {
    let mut u = Vec::new();
    let (tot, geb) = r.opslag;
    if tot > 0 { let pct = 100 * geb / tot; u.push((if pct > 90 { Lamp::Rood } else if pct > 75 { Lamp::Geel } else { Lamp::Groen }, format!("{} {}% {} ({} {} {}).", t("Opslag:", "Storage:"), pct, t("vol", "full"), mens(geb), t("van", "of"), mens(tot)))); }
    let b = &r.bat;
    let mut k = if b.goed { Lamp::Groen } else { Lamp::Geel };
    let mut s = format!("{} {}%, {} {}", t("Batterij:", "Battery:"), b.niveau, t("gezondheid", "health"), b.gezondheid);
    if let Some(tp) = b.temp { s += &format!(", {:.1} °C", tp); if tp > 42.0 { k = Lamp::Rood; } }
    u.push((k, s + "."));
    let m = patch_maanden(&r.info.3);
    if m >= 0 { u.push((if m > 12 { Lamp::Rood } else if m > 4 { Lamp::Geel } else { Lamp::Groen }, format!("{} {} ({} {}).", t("Beveiligingsupdate:", "Security patch:"), r.info.3, m, t("maanden oud", "months old")))); }
    let n = r.installeren.len();
    u.push((if n > 0 { Lamp::Geel } else { Lamp::Groen }, format!("{} {}{}", t("Apps die zelf apps mogen installeren:", "Apps allowed to install apps:"), n, if n > 0 { format!(" — {}", r.installeren.join(", ")) } else { String::new() })));
    for (s2, l) in [(t("camera", "camera"), &r.camera), (t("microfoon", "microphone"), &r.microfoon), (t("locatie", "location"), &r.locatie)] { u.push((Lamp::Groen, format!("{} {}: {}", t("Eigen apps met toegang tot", "Own apps with access to"), s2, l.len()))); }
    if !r.groot.is_empty() { u.push((Lamp::Geel, format!("{} {}, {} {}.", t("Grote bestanden (>100 MB):", "Large files (>100 MB):"), r.groot.len(), t("samen", "together"), mens(r.groot.iter().map(|x| x.1).sum())))); }
    u
}
fn rapport_html(r: &Controle, pad: &Path) -> std::io::Result<()> {
    let kl = |l: Lamp| match l { Lamp::Groen => "#57d98a", Lamp::Geel => "#ffd166", Lamp::Rood => "#ff6b6b", Lamp::Grijs => "#9d96b5" };
    let rijen: String = oordeel(r).iter().map(|(l, s)| format!("<li style=\"color:{}\">{}</li>", kl(*l), esc(s))).collect();
    let groot: String = r.groot.iter().take(30).map(|(n, g)| format!("<tr><td>{}</td><td>{}</td></tr>", esc(n), mens(*g))).collect();
    let stroom: String = r.stroom.iter().map(|(n, m)| format!("<tr><td>{}</td><td>{:.0} mAh</td></tr>", esc(n), m)).collect();
    let lijst = |x: &Vec<String>| if x.is_empty() { t("geen", "none").to_string() } else { x.iter().map(|a| esc(a)).collect::<Vec<_>>().join(", ") };
    let geen = format!("<tr><td>{}</td></tr>", t("geen", "none"));
    let doc = format!("<!doctype html><html><meta charset=\"utf-8\"><title>DraveCare</title><style>body{{background:#16131f;color:#eee;font:20px/1.5 Segoe UI,sans-serif;margin:30px}}h1,h2{{color:#b59cff}}h2{{margin-top:30px}}td{{padding:4px 14px;border-bottom:1px solid #333}}li{{margin:6px 0}}</style>
<h1>🐉 DraveCare — {}</h1><p>{} {} · Android {} · {}</p><h2>{}</h2><ul>{}</ul><h2>{}</h2><table>{}</table><h2>{}</h2><table>{}</table>
<h2>{}</h2><p><b>{}</b> {}</p><p><b>{}</b> {}</p><p><b>{}</b> {}</p><p><b>{}</b> {}</p><h2>{} ({})</h2><p>{}</p><p style=\"color:#9c94c0;font-size:16px\">DraveGuard · Dravenlock</p></html>",
        t("telefoonrapport", "phone report"), esc(&r.info.0), esc(&r.info.1), esc(&r.info.2), chrono::Local::now().format("%d-%m-%Y %H:%M"),
        t("Samenvatting", "Summary"), rijen, t("Grote bestanden", "Large files"), if groot.is_empty() { geen.clone() } else { groot },
        t("Stroomverbruik per app (sinds laatste keer opladen)", "Power use per app (since last charge)"), if stroom.is_empty() { format!("<tr><td>{}</td></tr>", t("niet beschikbaar op dit toestel", "not available on this device")) } else { stroom },
        t("Rechten", "Permissions"), t("Mag apps installeren:", "May install apps:"), lijst(&r.installeren), t("Camera:", "Camera:"), lijst(&r.camera), t("Microfoon:", "Microphone:"), lijst(&r.microfoon), t("Locatie:", "Location:"), lijst(&r.locatie),
        t("Eigen apps", "Own apps"), r.apps.len(), lijst(&r.apps));
    if let Some(m) = pad.parent() { std::fs::create_dir_all(m)?; }
    std::fs::write(pad, doc)
}

// ---------------------------------------------------------------- gedeelde stand (klussen draaien in een eigen draad)
const MAPPEN: &[((&str, &str), &str)] = &[(("Camera (foto's en video's)", "Camera (photos and videos)"), "/sdcard/DCIM/Camera"), (("Schermafbeeldingen", "Screenshots"), "/sdcard/Pictures/Screenshots"),
    (("Afbeeldingen", "Pictures"), "/sdcard/Pictures"), (("Downloads", "Downloads"), "/sdcard/Download"), (("Documenten", "Documents"), "/sdcard/Documents"), (("Video's", "Videos"), "/sdcard/Movies"),
    (("Muziek", "Music"), "/sdcard/Music"), (("Opnames", "Recordings"), "/sdcard/Recordings"), (("WhatsApp-media", "WhatsApp media"), "/sdcard/Android/media/com.whatsapp/WhatsApp/Media"),
    (("DraveCare-prullenbak", "DraveCare trash"), "/sdcard/DraveCare_prullenbak")];
#[derive(Clone)]
pub struct AppRij { pakket: String, grootte: u64, laatst: i64, kies: bool }
#[derive(Default)]
pub struct Stand {
    log: Mutex<Vec<String>>, bezig: AtomicBool, stop: AtomicBool, backup_bezig: AtomicBool,
    adb: Mutex<Option<Adb>>, verbonden: Mutex<Option<bool>>, toestel: Mutex<String>,
    opslag: Mutex<Option<(u64, u64)>>, groot: Mutex<Option<Vec<(String, u64)>>>, bat: Mutex<Option<(Bat, Vec<(String, f64)>)>>,
    apps: Mutex<Option<Vec<AppRij>>>, controle: Mutex<Option<(Vec<(Lamp, String)>, PathBuf)>>, laatste_backup: Mutex<String>, verzoek: AtomicBool,
}
impl Stand {
    fn say(&self, s: impl Into<String>) { let mut l = self.log.lock().unwrap(); l.push(s.into()); let n = l.len(); if n > 400 { l.drain(..n - 400); } if let Some(c) = wachter::EGUI_CTX.get() { c.request_repaint(); } }
    fn adb(&self) -> Adb { self.adb.lock().unwrap().clone().unwrap_or(Adb { pad: String::new(), adres: String::new() }) }
}
fn stand() -> Arc<Stand> { static S: OnceLock<Arc<Stand>> = OnceLock::new(); S.get_or_init(|| Arc::new(Stand::default())).clone() }
/// Start een klus in een eigen draad (maar één tegelijk).
fn klus_t(f: impl FnOnce(&Arc<Stand>) -> Result<(), String> + Send + 'static) -> bool {
    let s = stand();
    if s.bezig.swap(true, Ordering::SeqCst) { s.say(t("⏳ Even wachten: er loopt nog een klus.", "⏳ Please wait: a job is still running.")); return false; }
    s.stop.store(false, Ordering::Relaxed);
    std::thread::spawn(move || { if let Err(e) = f(&s) { s.say(format!("⚠ {}", e)); } s.bezig.store(false, Ordering::SeqCst); if let Some(c) = wachter::EGUI_CTX.get() { c.request_repaint(); } });
    true
}
fn std_doel() -> String {
    for d in ["D:\\", "F:\\", "E:\\"] { if Path::new(d).is_dir() { return format!("{}DraveCare\\Telefoon", d); } }
    thuis().join(r"DraveCare\Telefoon").to_string_lossy().to_string()
}
/// Bij het openen: stil verbinden met het laatst gebruikte adres, en elke halve minuut kijken of DraveCare op de telefoon om een back-up vraagt.
pub fn start(db: Arc<Db>) {
    let s = stand();
    *s.adb.lock().unwrap() = Some(Adb { pad: zoek_adb(&db.meta("tel_adb")), adres: db.meta("tel_adres") });
    *s.laatste_backup.lock().unwrap() = db.meta("tel_laatste_backup");
    if s.adb().adres.is_empty() || s.adb().pad.is_empty() { *s.verbonden.lock().unwrap() = Some(false); return; }
    let db2 = db.clone();
    klus_t(move |s| {
        let mut a = s.adb(); let oud = a.adres.clone();
        let ok = a.verbind_slim(&|x| s.say(x));
        if ok && a.adres != oud { db2.zet_meta("tel_adres", &a.adres); s.say(format!("{} {}", t("✔ Telefoon gevonden op de nieuwe poort:", "✔ Phone found on the new port:"), a.adres)); }
        *s.verbonden.lock().unwrap() = Some(ok);
        if ok { let i = a.info(); *s.toestel.lock().unwrap() = format!("📱 {} {} · Android {} · {} {}", i.0, i.1, i.2, t("beveiligingsupdate", "security patch"), i.3); }
        *s.adb.lock().unwrap() = Some(a);
        Ok(())
    });
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(30));
        let s = stand();
        if s.bezig.load(Ordering::Relaxed) || s.verbonden.lock().unwrap().unwrap_or(false) == false { continue; }
        let a = s.adb();
        let out = a.sh("ls /sdcard/DraveCare/backup_verzoek.txt 2>/dev/null", 15).unwrap_or_default();
        if out.contains("backup_verzoek.txt") && !out.contains("No such") {
            let _ = a.sh("rm -f /sdcard/DraveCare/backup_verzoek.txt", 15);
            s.verzoek.store(true, Ordering::Relaxed);
            toon_venster();
            if let Some(c) = wachter::EGUI_CTX.get() { c.request_repaint(); }
        }
    });
}

// ---------------------------------------------------------------- het tabblad
pub struct Telefoon { sub: u8, adres: String, paar: String, code: String, doel: String, vink: Vec<bool>, bk: [bool; 4], vraag: Option<(String, u8)> }
impl Telefoon {
    pub fn new(db: &Db) -> Self {
        let doel = { let d = db.meta("tel_doel"); if d.is_empty() { std_doel() } else { d } };
        Telefoon { sub: 0, adres: db.meta("tel_adres"), paar: String::new(), code: String::new(), doel, vink: MAPPEN.iter().map(|(_, p)| p.contains("Camera") || p.contains("Screenshots")).collect(), bk: [true; 4], vraag: None }
    }
    pub fn voorbeeld(&mut self, sub: u8) {
        self.sub = sub; let s = stand();
        *s.verbonden.lock().unwrap() = Some(true);
        self.adres = "192.168.1.23:41235".into();
        *s.adb.lock().unwrap() = Some(Adb { pad: r"D:\platform-tools\adb.exe".into(), adres: self.adres.clone() });
        *s.toestel.lock().unwrap() = "📱 Samsung SM-A546B · Android 15 · beveiligingsupdate 2026-10-01".into();
        self.doel = r"D:\DraveCare\Telefoon".into();
        *s.laatste_backup.lock().unwrap() = "24-11-2026 20:41".into();
        let r = Controle { info: ("Samsung".into(), "SM-A546B".into(), "15".into(), "2026-10-01".into()), opslag: (128_000_000_000, 101_000_000_000),
            bat: Bat { niveau: "76".into(), gezondheid: t("goed", "good").into(), goed: true, temp: Some(29.4), laadt: false }, apps: vec!["a".into(); 64],
            installeren: vec!["com.android.chrome".into()], camera: vec!["x".into(); 7], microfoon: vec!["x".into(); 5], locatie: vec!["x".into(); 9],
            groot: vec![("/sdcard/Movies/vakantie.mp4".into(), 1_900_000_000), ("/sdcard/Download/kaart.zip".into(), 420_000_000)], stroom: vec![] };
        *s.controle.lock().unwrap() = Some((oordeel(&r), PathBuf::new()));
        *s.log.lock().unwrap() = vec![format!("{} 192.168.1.23:41235", t("✔ Telefoon verbonden:", "✔ Phone connected:")), t("Toestel uitlezen...", "Reading device...").into(), t("Klaar met kijken.", "Done checking.").into()];
    }
    pub fn ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, db: &Arc<Db>) -> Option<String> {
        let mut melding = None;
        let s = stand();
        if s.bezig.load(Ordering::Relaxed) { ctx.request_repaint_after(Duration::from_millis(300)); }
        if s.verzoek.swap(false, Ordering::Relaxed) { s.say(t("📱 DraveCare op je telefoon vraagt om een back-up — ik begin.", "📱 DraveCare on your phone asks for a backup — starting.")); self.sub = 2; self.backup(db.clone()); }
        // ---- status
        let (vb, adres) = (*s.verbonden.lock().unwrap(), s.adb().adres);
        let (tekst, kleur) = match vb {
            None => (t("Telefoon zoeken...", "Looking for phone...").to_string(), ZACHT),
            Some(true) => (format!("{} {}", t("✔ Telefoon verbonden:", "✔ Phone connected:"), adres), GOED),
            Some(false) => (t("✖ Geen telefoon verbonden — ga naar '1 · Verbinden'.", "✖ No phone connected — go to '1 · Connect'.").to_string(), LETOP),
        };
        ui.horizontal(|ui| { if s.bezig.load(Ordering::Relaxed) { ui.spinner(); } ui.label(RichText::new(tekst).size(19.0).strong().color(kleur)); });
        ui.horizontal_wrapped(|ui| {
            for (i, n) in [t("1 · Verbinden", "1 · Connect"), t("2 · Bestanden naar pc", "2 · Files to PC"), t("3 · Back-up", "3 · Backup"), t("4 · Opruimen", "4 · Clean up"),
                           t("5 · Batterij", "5 · Battery"), t("6 · Apps", "6 · Apps"), t("7 · Volledige controle", "7 · Full check")].iter().enumerate() {
                if sub_knop(ui, n, self.sub == i as u8).clicked() { self.sub = i as u8; }
            }
        });
        ui.add_space(6.0);
        let log_h = 150.0;
        let hoogte = (ui.available_height() - log_h - 20.0).max(200.0);
        let bezig = s.bezig.load(Ordering::Relaxed);
        let uitleg = |ui: &mut egui::Ui, a: &str| { ui.label(RichText::new(a).size(16.0).color(TEKST)); };
        egui::ScrollArea::vertical().id_salt("tel").max_height(hoogte).auto_shrink([false, false]).show(ui, |ui| {
            match self.sub {
                0 => {
                    uitleg(ui, t("Zet op je telefoon aan: Instellingen > Systeem > Ontwikkelaarsopties > Draadloze foutopsporing. Daar staat 'IP-adres en poort', bijvoorbeeld 192.168.2.4:39231. Verandert de poort na een herstart, dan zoekt DraveGuard hem zelf.",
                        "On your phone: Settings > System > Developer options > Wireless debugging. Use the 'IP address & port' shown there. If the port changes after a restart, DraveGuard finds it itself."));
                    uitleg(ui, t("Eerste keer? Tik daar op 'Apparaat koppelen met koppelingscode' en vul hieronder het koppel-adres en de code in.", "First time? Tap 'Pair device with pairing code' and fill in the pair address and code below."));
                    let veld = |ui: &mut egui::Ui, s: &mut String, w: f32, hint: &str| { ui.add(egui::TextEdit::singleline(s).desired_width(w).hint_text(hint).font(egui::FontId::proportional(20.0)).margin(Vec2::new(8.0, 8.0))); };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("Adres:poort", "Address:port")).size(18.0).color(TEKST));
                        veld(ui, &mut self.adres, 300.0, "192.168.2.4:39231");
                        if ui.add_enabled(!bezig, egui::Button::new(RichText::new(t("🔗 Verbinden", "🔗 Connect")).size(19.0).strong().color(BG)).fill(ACCENT2).corner_radius(10.0).min_size(Vec2::new(0.0, 44.0))).clicked() && !self.adres.trim().is_empty() {
                            let (a, db2) = (self.adres.trim().to_string(), db.clone());
                            klus_t(move |s| {
                                let mut ad = s.adb(); s.say(format!("{} {} ...", t("Verbinden met", "Connecting to"), a));
                                s.say(ad.verbind(&a)); std::thread::sleep(Duration::from_secs(1));
                                let ok = ad.verbonden();
                                *s.verbonden.lock().unwrap() = Some(ok);
                                if ok { db2.zet_meta("tel_adres", &ad.adres); let i = ad.info(); *s.toestel.lock().unwrap() = format!("📱 {} {} · Android {} · {} {}", i.0, i.1, i.2, t("beveiligingsupdate", "security patch"), i.3); }
                                *s.adb.lock().unwrap() = Some(ad); Ok(())
                            });
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("Koppel-adres", "Pair address")).size(18.0).color(TEKST));
                        veld(ui, &mut self.paar, 240.0, "192.168.2.4:37011");
                        ui.label(RichText::new(t("Code", "Code")).size(18.0).color(TEKST));
                        veld(ui, &mut self.code, 110.0, "123456");
                        if knop(ui, t("Koppelen", "Pair"), false).clicked() && !self.paar.trim().is_empty() && !self.code.trim().is_empty() {
                            let (a, c) = (self.paar.clone(), self.code.clone());
                            klus_t(move |s| { let r = s.adb().koppel(&a, &c); s.say(r); Ok(()) });
                        }
                    });
                    ui.horizontal(|ui| {
                        let p = s.adb().pad;
                        ui.label(RichText::new(format!("adb: {}", if p.is_empty() { t("niet gevonden", "not found").to_string() } else { p })).size(15.0).color(ACCENT2));
                        if knop(ui, t("adb.exe kiezen...", "Choose adb.exe..."), false).clicked() {
                            if let Some(f) = rfd::FileDialog::new().add_filter("adb.exe", &["exe"]).pick_file() {
                                db.zet_meta("tel_adb", &f.to_string_lossy());
                                if let Some(a) = s.adb.lock().unwrap().as_mut() { a.pad = f.to_string_lossy().to_string(); }
                            }
                        }
                    });
                    if s.adb().pad.is_empty() { ui.hyperlink_to(RichText::new(t("adb hoort bij de gratis 'SDK Platform-Tools' van Google (uitpakken, bijvoorbeeld naar D:\\platform-tools).", "adb comes with Google's free 'SDK Platform-Tools' (unzip, e.g. to D:\\platform-tools).")).size(15.0).color(ACCENT2), "https://developer.android.com/tools/releases/platform-tools"); }
                    let toe = s.toestel.lock().unwrap().clone();
                    if !toe.is_empty() { ui.label(RichText::new(toe).size(19.0).color(TEKST)); }
                }
                1 => {
                    uitleg(ui, t("Vink aan welke mappen je naar de pc wilt halen. Alleen NIEUWE bestanden worden gekopieerd; wat er al staat wordt overgeslagen. Er wordt NIETS van je telefoon verwijderd.",
                        "Tick the folders to copy to the PC. Only NEW files are copied. Nothing is removed from your phone."));
                    egui::Grid::new("mappen").num_columns(2).spacing([40.0, 6.0]).show(ui, |ui| {
                        for (i, ((n1, n2), p)) in MAPPEN.iter().enumerate() {
                            ui.checkbox(&mut self.vink[i], RichText::new(t(n1, n2)).size(18.0).color(TEKST)).on_hover_text(*p);
                            if i % 2 == 1 { ui.end_row(); }
                        }
                    });
                    self.doel_regel(ui, db, &mut melding);
                    ui.horizontal(|ui| {
                        if knop(ui, t("📏 Groottes bekijken", "📏 Show sizes"), false).clicked() {
                            klus_t(|s| { let a = s.adb(); s.say(t("Groottes op de telefoon:", "Sizes on the phone:"));
                                for ((n1, n2), p) in MAPPEN { let g = a.map_grootte(p); s.say(format!("  {}:  {}", t(n1, n2), if g >= 0 { mens(g as u64) } else { t("(bestaat niet)", "(missing)").into() })); } Ok(()) });
                        }
                        if knop(ui, t("⬇ Ophalen naar pc", "⬇ Copy to PC"), true).clicked() {
                            let keuze: Vec<(String, String)> = MAPPEN.iter().enumerate().filter(|(i, _)| self.vink[*i]).map(|(_, ((n1, n2), p))| (t(n1, n2).split(" (").next().unwrap_or("").to_string(), p.to_string())).collect();
                            let doel = PathBuf::from(&self.doel);
                            if !keuze.is_empty() { klus_t(move |s| {
                                let a = s.adb(); let (mut tn, mut tb) = (0, 0u64);
                                for (n, p) in keuze {
                                    s.say(format!("▶ {}", n));
                                    let l = a.bestanden(&p);
                                    let (x, y, z, f) = a.ophalen_lijst(&p, &l, &doel.join(&n), &|m| s.say(m), &s.stop);
                                    s.say(format!("  {} {}, {} {} ({}){}", x, t("nieuw", "new"), y, t("stonden er al", "already there"), mens(z), if f > 0 { format!(", {} {}", f, t("lukten niet", "failed")) } else { String::new() }));
                                    tn += x; tb += z; if s.stop.load(Ordering::Relaxed) { break; }
                                }
                                s.say(format!("✔ {} {} {} ({}) > {}", t("Klaar:", "Done:"), tn, t("nieuwe bestanden", "new files"), mens(tb), doel.display())); Ok(())
                            }); }
                        }
                        if bezig && knop(ui, t("■ Stop", "■ Stop"), false).clicked() { s.stop.store(true, Ordering::Relaxed); }
                    });
                }
                2 => {
                    uitleg(ui, t("Een back-up van je telefoon op de pc. Je telefoonnummers worden een contactenbestand (.vcf) dat je op elke telefoon weer kunt inlezen. Je sms'jes worden een leesbaar overzicht. Van je bestanden komt alleen wat NIEUW is. Er wordt NIETS van je telefoon verwijderd.",
                        "A backup of your phone on the PC. Contacts become a .vcf file you can import on any phone, text messages a readable overview, files only what is new. Nothing is removed."));
                    egui::Grid::new("bk").num_columns(2).spacing([40.0, 6.0]).show(ui, |ui| {
                        for (i, n) in [t("📇 Contacten (telefoonnummers)", "📇 Contacts (phone numbers)"), t("💬 Berichten (sms)", "💬 Text messages (SMS)"), t("📱 Alle bestanden op de telefoon", "📱 All files on the phone"), t("💾 SD-kaart (als die erin zit)", "💾 SD card (if present)")].iter().enumerate() {
                            ui.checkbox(&mut self.bk[i], RichText::new(*n).size(18.0).color(TEKST)); if i % 2 == 1 { ui.end_row(); }
                        }
                    });
                    let lb = s.laatste_backup.lock().unwrap().clone();
                    ui.label(RichText::new(format!("{} {}", t("Laatste back-up:", "Last backup:"), if lb.is_empty() { t("nog nooit", "never").to_string() } else { lb })).size(18.0).color(ACCENT2));
                    self.doel_regel(ui, db, &mut melding);
                    ui.horizontal(|ui| {
                        if knop(ui, t("Back-up maken", "Make backup"), true).clicked() {
                            if self.doel.to_uppercase().starts_with("C:") { melding = Some(t("De back-up gaat liever niet op C:. Kies een map op D:.", "Better not on C:. Choose a folder on D:.").into()); } else { self.backup(db.clone()); }
                        }
                        if knop(ui, t("Map openen", "Open folder"), false).clicked() { let p = PathBuf::from(&self.doel).join("Back-up"); let _ = std::fs::create_dir_all(&p); open_ding(&p.to_string_lossy()); }
                        if bezig && knop(ui, t("■ Stop", "■ Stop"), false).clicked() { s.stop.store(true, Ordering::Relaxed); }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new(t("↩ Terugzetten naar de telefoon", "↩ Restore to the phone")).size(20.0).strong().color(ACCENT2));
                    uitleg(ui, t("Bestanden: alleen wat op de telefoon ONTBREEKT wordt teruggezet. Contacten: het bestand komt in Download op je telefoon en de app Contacten gaat open; kies daar Importeren > .vcf-bestand. Sms'jes kunnen niet terug (dat mag alleen de berichten-app), maar het overzicht blijft leesbaar.",
                        "Files: only what is MISSING on the phone is restored. Contacts: the file goes to Download and Contacts opens; choose Import > .vcf file. Texts cannot be restored, but the overview stays readable."));
                    ui.horizontal(|ui| {
                        let basis = PathBuf::from(&self.doel).join("Back-up");
                        for (i, (n, kn)) in [("Telefoon", t("📱 Bestanden terugzetten (telefoon)", "📱 Restore files (phone)")), ("SD-kaart", t("💾 Terugzetten (SD-kaart)", "💾 Restore (SD card)"))].iter().enumerate() {
                            if basis.join(n).is_dir() && knop(ui, kn, false).clicked() { self.vraag = Some((format!("{} '{}' {}", t("Bestanden uit", "Restore files from"), n, t("terugzetten naar je telefoon? Alleen wat ontbreekt wordt gekopieerd. Er wordt niets overschreven of verwijderd.", "to your phone? Only missing files are copied. Nothing is overwritten or removed.")), i as u8)); }
                        }
                        if knop(ui, t("📇 Contacten terugzetten", "📇 Restore contacts"), false).clicked() {
                            if let Some(f) = rfd::FileDialog::new().set_directory(basis.join("Contacten")).add_filter(t("Contacten", "Contacts"), &["vcf"]).pick_file() {
                                klus_t(move |s| {
                                    let a = s.adb(); let naam = f.file_name().unwrap_or_default().to_string_lossy().to_string(); let doel = format!("/sdcard/Download/{}", naam);
                                    let (rc, o, e) = a.run(&["push", &f.to_string_lossy(), &doel], 120, true)?;
                                    if rc != 0 { return Err(format!("{}{}", o, e).trim().to_string()); }
                                    let _ = a.sh("am start -a android.intent.action.MAIN -c android.intent.category.APP_CONTACTS", 20);
                                    s.say(format!("✔ {} {} — {}", t("Op je telefoon gezet:", "Placed on your phone:"), doel, t("kies nu in Contacten: Importeren > .vcf-bestand. Let op: contacten die er al staan kunnen dubbel komen.", "now choose Import > .vcf in Contacts. Existing contacts may be doubled."))); Ok(())
                                });
                            }
                        }
                    });
                    uitleg(ui, t("De binnenkant van apps (zoals WhatsApp-gesprekken) laat Android door geen enkele app kopiëren; daarvoor heeft WhatsApp zijn eigen back-up.", "Android does not let any app copy the inside of other apps (like WhatsApp chats)."));
                }
                3 => {
                    uitleg(ui, t("Caches zijn tijdelijke bestanden die apps zelf weer aanmaken. Opruimen is veilig: je verliest geen foto's, berichten of instellingen. Apps kunnen daarna de eerste keer iets trager starten.", "Caches are temporary files apps recreate. Clearing is safe: no photos, messages or settings are lost."));
                    if let Some((tot, geb)) = *s.opslag.lock().unwrap() { if tot > 0 {
                        let pct = 100 * geb / tot;
                        ui.label(RichText::new(format!("{} {}% {} — {} {} {}, {} {}", t("Opslag:", "Storage:"), pct, t("vol", "full"), mens(geb), t("gebruikt van", "used of"), mens(tot), mens(tot - geb), t("vrij", "free"))).size(20.0).strong().color(if pct > 90 { FOUT } else if pct > 75 { LETOP } else { GOED }));
                    }}
                    ui.horizontal(|ui| {
                        if knop(ui, t("📊 Opslag bekijken", "📊 Show storage"), false).clicked() { klus_t(|s| { *s.opslag.lock().unwrap() = Some(s.adb().opslag()); Ok(()) }); }
                        if knop(ui, t("Alle caches opruimen", "Clear all caches"), true).clicked() { self.vraag = Some((t("Alle app-caches op de telefoon opruimen?", "Clear all app caches on the phone?").into(), 10)); }
                        if knop(ui, t("🔎 Grote bestanden zoeken", "🔎 Find large files"), false).clicked() { klus_t(|s| { s.say(t("Grote bestanden zoeken (groter dan 50 MB)...", "Searching large files (>50 MB)...")); let g = s.adb().grote_bestanden(50); s.say(format!("{} {}", g.len(), t("grote bestanden gevonden. Ophalen kan bij '2 · Bestanden'.", "large files found."))); *s.groot.lock().unwrap() = Some(g); Ok(()) }); }
                    });
                    if let Some(g) = s.groot.lock().unwrap().as_ref() { for (n, b) in g { ui.horizontal(|ui| { ui.label(RichText::new(mens(*b)).size(16.0).strong().color(ACCENT2)); ui.label(RichText::new(n).size(15.0).color(TEKST)); }); } }
                }
                4 => {
                    if knop(ui, t("🔋 Batterij bekijken", "🔋 Show battery"), true).clicked() { klus_t(|s| { let a = s.adb(); let b = a.batterij(); let v = a.stroomvreters(15); *s.bat.lock().unwrap() = Some((b, v)); Ok(()) }); }
                    if let Some((b, v)) = s.bat.lock().unwrap().as_ref() {
                        let mut tk = format!("{} {}% · {} {}", t("Batterij", "Battery"), b.niveau, t("gezondheid:", "health:"), b.gezondheid);
                        if let Some(tp) = b.temp { tk += &format!(" · {:.1} °C", tp); }
                        tk += if b.laadt { t(" · aan de lader", " · charging") } else { t(" · niet aan de lader", " · not charging") };
                        ui.label(RichText::new(tk).size(21.0).strong().color(if b.goed { GOED } else { LETOP }));
                        uitleg(ui, t("Stroomverbruik per app sinds de laatste keer volledig opladen (in mAh):", "Power use per app since last full charge (mAh):"));
                        if v.is_empty() { ui.label(RichText::new(t("(dit toestel geeft dat niet door)", "(this device doesn't report it)")).size(16.0).color(ZACHT)); }
                        for (n, m) in v { ui.horizontal(|ui| { ui.label(RichText::new(format!("{:.0} mAh", m)).size(16.0).strong().color(ACCENT2)); ui.label(RichText::new(n).size(16.0).color(TEKST)); }); }
                    }
                }
                5 => {
                    uitleg(ui, t("Jouw eigen geïnstalleerde apps. Bovenaan: het langst niet gebruikt. Vink aan wat weg mag. Er wordt eerst een reservekopie (apk) op de pc gemaakt. Je app-gegevens gaan wél verloren.", "Your own installed apps, longest unused at the top. Tick what may go. A backup (apk) is made on the PC first; app data is lost."));
                    let n_kies = s.apps.lock().unwrap().as_ref().map_or(0, |l| l.iter().filter(|a| a.kies).count());
                    ui.horizontal(|ui| {
                        if knop(ui, t("📋 Apps ophalen", "📋 Load apps"), false).clicked() { laad_apps(); }
                        if n_kies > 0 && knop(ui, &format!("{} ({})", t("🗑 Aangevinkte verwijderen", "🗑 Remove ticked"), n_kies), true).clicked() {
                            let l: Vec<String> = s.apps.lock().unwrap().as_ref().map(|l| l.iter().filter(|a| a.kies).map(|a| a.pakket.clone()).collect()).unwrap_or_default();
                            self.vraag = Some((format!("{} {} {}\n\n{}", t("Deze", "Remove these"), l.len(), t("app(s) verwijderen?", "app(s)?"), l.join("\n")), 20));
                        }
                    });
                    let nu = chrono::Local::now().timestamp();
                    if let Some(l) = s.apps.lock().unwrap().as_mut() {
                        egui::Grid::new("apps").striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
                            for a in l.iter_mut() {
                                ui.checkbox(&mut a.kies, RichText::new(&a.pakket).size(16.0).color(TEKST));
                                ui.label(RichText::new(if a.grootte > 0 { mens(a.grootte) } else { "?".into() }).size(15.0).color(ACCENT2));
                                if a.laatst > 0 { let d = (nu - a.laatst) / 86400; use chrono::TimeZone;
                                    ui.label(RichText::new(format!("{}  ({} {})", chrono::Local.timestamp_opt(a.laatst, 0).single().map(|x| x.format("%d-%m-%Y").to_string()).unwrap_or_default(), d, t("dagen", "days"))).size(15.0).color(if d > 90 { LETOP } else { TEKST })); }
                                else { ui.label(RichText::new(t("onbekend", "unknown")).size(15.0).color(ZACHT)); }
                                ui.end_row();
                            }
                        });
                    }
                }
                _ => {
                    uitleg(ui, t("Eén knop: opslag, batterij, beveiligingsupdate, apps die zelf apps mogen installeren, apps met camera/microfoon/locatie, grote bestanden en stroomverbruik. Je krijgt een rapport op de pc.", "One button: storage, battery, security patch, permissions, large files and power use. You get a report."));
                    let rap = s.controle.lock().unwrap().clone();
                    ui.horizontal(|ui| {
                        if knop(ui, t("Volledige controle starten", "Start full check"), true).clicked() {
                            let doel = PathBuf::from(&self.doel);
                            klus_t(move |s| {
                                let a = s.adb(); let say = |x: &str| s.say(x);
                                say(t("Toestel uitlezen...", "Reading device...")); let info = a.info();
                                say(t("Opslag meten...", "Measuring storage...")); let opslag = a.opslag();
                                say(t("Batterij bekijken...", "Checking battery...")); let bat = a.batterij();
                                say(t("Apps nalopen...", "Checking apps...")); let apps = a.gebruikers_apps();
                                say(t("Rechten controleren (installeren, camera, microfoon, locatie)...", "Checking permissions...")); let eigen: HashSet<&String> = apps.iter().collect();
                                let installeren = a.apps_met_recht("REQUEST_INSTALL_PACKAGES");
                                let f = |op: &str| a.apps_met_recht(op).into_iter().filter(|x| eigen.contains(x)).collect::<Vec<_>>();
                                let (camera, microfoon, locatie) = (f("CAMERA"), f("RECORD_AUDIO"), f("FINE_LOCATION"));
                                say(t("Grote bestanden zoeken (groter dan 100 MB)...", "Searching large files (>100 MB)...")); let groot = a.grote_bestanden(100);
                                say(t("Stroomverbruik per app...", "Power use per app...")); let stroom = a.stroomvreters(10);
                                say(t("Klaar met kijken.", "Done checking."));
                                let r = Controle { info, opslag, bat, apps: apps.clone(), installeren, camera, microfoon, locatie, groot, stroom };
                                let pad = doel.join("Rapporten").join(format!("DraveCare_rapport_{}.html", chrono::Local::now().format("%Y-%m-%d_%H%M")));
                                rapport_html(&r, &pad).map_err(|e| e.to_string())?;
                                s.say(format!("{} {}", t("Rapport opgeslagen:", "Report saved:"), pad.display()));
                                *s.controle.lock().unwrap() = Some((oordeel(&r), pad)); Ok(())
                            });
                        }
                        if let Some((_, p)) = &rap { if p.is_file() && knop(ui, t("Rapport openen", "Open report"), false).clicked() { open_ding(&p.to_string_lossy()); } }
                    });
                    if let Some((o, _)) = rap { for (l, tk) in o { ui.horizontal(|ui| { let (r, _) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover()); ui.painter().circle_filled(r.center(), 8.0, lamp_kleur(l)); ui.label(RichText::new(tk).size(19.0).color(TEKST)); }); } }
                }
            }
        });
        // ---- logboek
        egui::Frame::new().fill(Color32::from_rgb(0x10, 0x0d, 0x18)).stroke(Stroke::new(1.0_f32, RAND)).corner_radius(8.0).inner_margin(8.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("tellog").max_height(log_h).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                for r in s.log.lock().unwrap().iter() { ui.label(RichText::new(r).size(15.0).color(ZACHT)); }
            });
        });
        // ---- bevestigen
        if let Some((tekst, wat)) = self.vraag.clone() {
            match vraag(ctx, &tekst, t("Ja", "Yes")) {
                None => {}
                Some(false) => self.vraag = None,
                Some(true) => {
                    self.vraag = None;
                    match wat {
                        0 | 1 => { let n = if wat == 0 { "Telefoon" } else { "SD-kaart" }; let pc = PathBuf::from(&self.doel).join("Back-up").join(n);
                            klus_t(move |s| {
                                let a = s.adb(); s.backup_bezig.store(true, Ordering::Relaxed);
                                let pad = if n == "SD-kaart" { a.sd_kaarten().into_iter().next().ok_or_else(|| t("Er zit geen SD-kaart in de telefoon.", "No SD card in the phone.").to_string())? } else { "/storage/emulated/0".to_string() };
                                s.say(format!("▶ {} {}", t("Terugzetten naar", "Restoring to"), pad));
                                let (x, y, z, f) = a.terug_bestanden(&pc, &pad, &|m| s.say(m), &s.stop);
                                s.say(format!("✔ {} {} {} ({}), {} {}{}", t("Klaar:", "Done:"), x, t("teruggezet", "restored"), mens(z), y, t("stonden er al", "already there"), if f > 0 { format!(", {} {}", f, t("lukten niet", "failed")) } else { String::new() }));
                                s.backup_bezig.store(false, Ordering::Relaxed); Ok(())
                            }); }
                        10 => { klus_t(|s| { let a = s.adb(); let (_, g0) = a.opslag(); s.say(t("Caches van alle apps opruimen...", "Clearing all app caches...")); let _ = a.sh("pm trim-caches 9999G", 300); std::thread::sleep(Duration::from_secs(2));
                                let (tot, g1) = a.opslag(); s.say(format!("{} {}", t("Klaar. Vrijgekomen:", "Done. Freed:"), mens(g0.saturating_sub(g1)))); *s.opslag.lock().unwrap() = Some((tot, g1)); log("telefoon: caches opgeruimd"); Ok(()) }); }
                        20 => { let weg: Vec<String> = s.apps.lock().unwrap().as_ref().map(|l| l.iter().filter(|a| a.kies).map(|a| a.pakket.clone()).collect()).unwrap_or_default();
                            let bmap = PathBuf::from(&self.doel).join("App-reservekopie");
                            klus_t(move |s| { let a = s.adb(); for p in &weg { a.verwijder_app(p, &bmap, &|m| s.say(m)); log(&format!("telefoon: app verwijderd {}", p)); } s.say(format!("✔ {} {}", t("Klaar. Reservekopieën staan in", "Done. Backups in"), bmap.display())); Ok(()) });
                            *s.apps.lock().unwrap() = None; }
                        _ => {}
                    }
                }
            }
        }
        melding
    }
    fn doel_regel(&mut self, ui: &mut egui::Ui, db: &Db, melding: &mut Option<String>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} {}", t("Naar:", "To:"), self.doel)).size(17.0).color(TEKST));
            if knop(ui, t("Andere map...", "Other folder..."), false).clicked() {
                if let Some(d) = rfd::FileDialog::new().set_directory(&self.doel).pick_folder() {
                    let d = d.to_string_lossy().to_string();
                    if d.to_uppercase().starts_with("C:") { *melding = Some(t("Liever niet op C: — kies een map op D: of een andere schijf.", "Better not on C: — choose a folder on another drive.").into()); }
                    else { db.zet_meta("tel_doel", &d); self.doel = d; }
                }
            }
            if knop(ui, t("Map openen", "Open folder"), false).clicked() { let _ = std::fs::create_dir_all(&self.doel); open_ding(&self.doel); }
        });
    }
    fn backup(&mut self, db: Arc<Db>) {
        let wat = self.bk; let basis = PathBuf::from(&self.doel).join("Back-up");
        if !wat.iter().any(|x| *x) { return; }
        klus_t(move |s| {
            let a = s.adb(); s.backup_bezig.store(true, Ordering::Relaxed);
            let dag = chrono::Local::now().format("%Y-%m-%d").to_string();
            let mut sam: Vec<String> = Vec::new();
            let mut cs = Vec::new();
            if wat[0] || wat[1] { s.say(format!("▶ {}", t("Contacten lezen...", "Reading contacts..."))); cs = a.contacten(); }
            if wat[0] {
                if cs.is_empty() { s.say(t("  ⚠ Geen contacten gevonden.", "  ⚠ No contacts found.")); }
                else { let p = basis.join("Contacten").join(format!("contacten_{}.vcf", dag)); let _ = std::fs::create_dir_all(p.parent().unwrap());
                    std::fs::write(&p, maak_vcf(&cs)).map_err(|e| e.to_string())?;
                    s.say(format!("  ✔ {} {}, {} {} > {}", cs.len(), t("contacten", "contacts"), cs.iter().map(|c| c.tel.len()).sum::<usize>(), t("telefoonnummers", "numbers"), p.display()));
                    sam.push(format!("{} {}", cs.len(), t("contacten", "contacts"))); }
            }
            if wat[1] && !s.stop.load(Ordering::Relaxed) {
                s.say(format!("▶ {}", t("Berichten lezen...", "Reading messages...")));
                let b = a.berichten();
                if b.is_empty() { s.say(t("  (geen sms'jes gevonden of geen toegang)", "  (no messages or no access)")); }
                else { let p = basis.join("Berichten").join(format!("berichten_{}.html", dag)); berichten_html(&b, &cs, &p).map_err(|e| e.to_string())?;
                    s.say(format!("  ✔ {} {} > {}", b.len(), t("berichten", "messages"), p.display())); sam.push(format!("{} sms", b.len())); }
            }
            let mut plekken: Vec<(String, PathBuf)> = Vec::new();
            if wat[2] { plekken.push(("/storage/emulated/0".into(), basis.join("Telefoon"))); }
            if wat[3] { let k = a.sd_kaarten(); if k.is_empty() { s.say(t("  (geen SD-kaart in de telefoon)", "  (no SD card in the phone)")); }
                for (i, x) in k.into_iter().enumerate() { plekken.push((x, basis.join(if i == 0 { "SD-kaart".to_string() } else { format!("SD-kaart {}", i + 1) }))); } }
            for (pad, doel) in plekken {
                if s.stop.load(Ordering::Relaxed) { break; }
                s.say(format!("▶ {} {}", t("Bestanden op een rij zetten:", "Listing files:"), pad));
                let l = a.bestanden_alles(&pad);
                s.say(format!("  {} {} ({}). {}", l.len(), t("bestanden", "files"), mens(l.iter().map(|x| x.1).sum()), t("Alleen nieuwe worden gekopieerd...", "Copying new ones...")));
                let (x, y, z, f) = a.ophalen_lijst(&pad, &l, &doel, &|m| s.say(m), &s.stop);
                s.say(format!("  ✔ {} {} ({}), {} {}{}", x, t("nieuw", "new"), mens(z), y, t("stonden er al", "already there"), if f > 0 { format!(", {} {}", f, t("lukten niet", "failed")) } else { String::new() }));
                sam.push(format!("{} {}", x, t("nieuwe bestanden", "new files")));
            }
            s.backup_bezig.store(false, Ordering::Relaxed);
            if s.stop.load(Ordering::Relaxed) { s.say(t("Gestopt — wat al gekopieerd is, blijft staan.", "Stopped — copied files stay.")); return Ok(()); }
            let nu = chrono::Local::now().format("%d-%m-%Y %H:%M").to_string();
            let merk: String = format!("{} | {}", nu, sam.join(", ")).chars().filter(|c| !"\"$`\\".contains(*c)).collect();
            let _ = a.sh(&format!("mkdir -p /sdcard/DraveCare && echo \"{}\" > /sdcard/DraveCare/laatste_backup.txt", merk), 20);
            s.say(format!("✔ {} {}  >  {}", t("Back-up klaar:", "Backup done:"), sam.join(", "), basis.display()));
            db.zet_meta("tel_laatste_backup", &nu); *s.laatste_backup.lock().unwrap() = nu;
            log("telefoon: back-up gemaakt"); Ok(())
        });
    }
}
fn laad_apps() {
    klus_t(|s| {
        s.say(t("Apps ophalen (even geduld)...", "Loading apps..."));
        let a = s.adb(); let (l, g, lg) = (a.gebruikers_apps(), a.app_groottes(), a.laatst_gebruikt());
        let mut r: Vec<AppRij> = l.into_iter().map(|p| AppRij { grootte: g.get(&p).copied().unwrap_or(0), laatst: lg.get(&p).copied().unwrap_or(0), pakket: p, kies: false }).collect();
        r.sort_by_key(|x| x.laatst);
        s.say(format!("{} {}", r.len(), t("apps. Bovenaan: het langst niet gebruikt.", "apps. Top: unused longest.")));
        *s.apps.lock().unwrap() = Some(r); Ok(())
    });
}
// zelftest-hulp (zonder telefoon)
pub fn zelftest_vcf() -> bool {
    let c = Contact { naam: "Jan, de Vries".into(), tel: vec![("06-12345678".into(), "CELL".into())], ..Default::default() };
    let s = maak_vcf(&[c]); s.contains("FN:Jan\\, de Vries") && s.contains("TEL;TYPE=CELL:06-12345678") && cijfers("+31 6 12345678") == cijfers("06-12345678")
}
pub fn zelftest_content() -> bool { zoek_adb("").len() < 1000 && patch_maanden("2026-01-05") >= 0 }
