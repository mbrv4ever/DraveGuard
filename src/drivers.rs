// DraveGuard - Drivers: hardware herkennen, stuurprogramma's (oud?), apparaten met een fout.
// Wij installeren GEEN drivers (beruchte manier om een pc te slopen). We wijzen naar de officiële bron.
use crate::*;
use serde_json::Value;

pub struct Driver { pub apparaat: String, pub versie: String, pub datum: String, pub maker: String, pub dagen: i64 }
// 21-06-2006 is de vaste datum van de stuurprogramma's die standaard in Windows zitten: die zijn niet oud.
fn windows_standaard(d: &str) -> bool { d == "2006-06-21" }
fn nep_merk(s: &str) -> bool { let l = s.to_lowercase(); ["to be filled", "system product name", "system manufacturer", "default string", "o.e.m."].iter().any(|x| l.contains(x)) }
pub struct Probleem { pub naam: String, pub code: i64, pub pnp: String, pub onschuldig: bool }
#[derive(Default)]
pub struct Hardware { pub gpus: Vec<(String, String, String, String)>, pub cpu: (String, String), pub bord: (String, String), pub systeem: (String, String) }

fn norm(s: &str) -> String {
    let l = s.to_lowercase();
    if l.contains("nvidia") { return "nvidia".into(); }
    if l.contains("advanced micro") || l.starts_with("amd") || l.contains("authenticamd") || l == "ati" || l.contains(" ati ") { return "amd".into(); }
    if l.contains("intel") || l.contains("genuineintel") { return "intel".into(); }
    for m in ["dell", "hp", "hewlett", "lenovo", "asus", "acer", "msi", "gigabyte", "asrock", "medion", "microsoft"] { if l.contains(m) { return if m == "hewlett" { "hp".into() } else { m.into() }; } }
    String::new()
}
fn merk_url(v: &str) -> Option<(&'static str, &'static str)> {
    Some(match v {
        "nvidia" => ("NVIDIA", "https://www.nvidia.com/download/index.aspx"),
        "amd" => ("AMD", "https://www.amd.com/en/support"),
        "intel" => ("Intel", "https://www.intel.com/content/www/us/en/download-center/home.html"),
        "dell" => ("Dell", "https://www.dell.com/support/home"),
        "hp" => ("HP", "https://support.hp.com/us-en/drivers"),
        "lenovo" => ("Lenovo", "https://support.lenovo.com/"),
        "asus" => ("ASUS", "https://www.asus.com/support/"),
        "acer" => ("Acer", "https://www.acer.com/us-en/support"),
        "msi" => ("MSI", "https://www.msi.com/support"),
        "gigabyte" => ("Gigabyte", "https://www.gigabyte.com/Support"),
        "asrock" => ("ASRock", "https://www.asrock.com/support/"),
        "medion" => ("Medion", "https://www.medion.com/nl/service/"),
        "microsoft" => ("Microsoft Surface", "https://support.microsoft.com/surface"),
        _ => return None,
    })
}
// Foutcodes uit Apparaatbeheer in gewone taal (nl, en, tip nl, tip en)
fn code_uitleg(c: i64) -> (&'static str, &'static str) {
    let r = |a, b, c, d| if nl() { (a, c) } else { (b, d) };
    let nieuw = ("Installeer de nieuwste driver van de officiële fabrikant.", "Install the latest driver from the official maker.");
    match c {
        1 => r("niet goed ingesteld", "not configured correctly", "Installeer de driver opnieuw van de officiële fabrikant.", "Reinstall the driver from the official maker."),
        3 | 10 => r(if c == 3 { "driver kapot of te weinig geheugen" } else { "kan niet starten" }, if c == 3 { "driver corrupt or low memory" } else { "cannot start" },
                    "Herstart de pc; helpt dat niet: nieuwste driver van de officiële fabrikant.", "Restart; if that fails: latest driver from the official maker."),
        12 => r("te weinig vrije middelen", "not enough free resources", "Vaak na een nieuw apparaat. Kijk in Apparaatbeheer of iets anders hetzelfde gebruikt.", "Often after new hardware. Check Device Manager for conflicts."),
        14 | 21 => r(if c == 14 { "pc moet opnieuw opstarten" } else { "wordt verwijderd" }, if c == 14 { "needs a restart" } else { "is being removed" }, "Start de pc opnieuw op.", "Restart the pc."),
        18 | 19 | 37 | 39 => r(match c { 18 => "driver moet opnieuw worden geïnstalleerd", 19 => "instelling in het register klopt niet", 37 => "driver kon niet beginnen", _ => "driver is kapot of ontbreekt" },
                               match c { 18 => "driver must be reinstalled", 19 => "registry setting is wrong", 37 => "driver could not start", _ => "driver is corrupt or missing" }, nieuw.0, nieuw.1),
        22 => r("uitgeschakeld", "disabled", "In Apparaatbeheer kun je het weer inschakelen als je het nodig hebt.", "You can enable it again in Device Manager if you need it."),
        24 => r("niet aanwezig of werkt niet goed", "not present or not working", "Controleer of het goed aangesloten is.", "Check that it is connected properly."),
        28 => r("er is GEEN driver geïnstalleerd", "NO driver installed", "Kijk bij Windows Update (optionele updates) of bij de officiële fabrikant.", "Check Windows Update (optional updates) or the official maker."),
        31 => r("werkt niet goed: de driver laadt niet", "not working: the driver does not load", "Installeer de nieuwste driver van de officiële fabrikant, met de oude eruit (schone installatie).", "Install the latest driver from the official maker, removing the old one (clean install)."),
        32 => r("driver is uitgeschakeld", "driver is disabled", "Installeer de driver opnieuw van de officiële fabrikant.", "Reinstall the driver from the official maker."),
        43 => r("Windows heeft het apparaat gestopt (het meldde een fout)", "Windows stopped the device (it reported a problem)", "Probeer eerst de nieuwste driver; blijft het, dan kan de hardware stuk zijn.", "Try the latest driver first; if it stays, the hardware may be faulty."),
        45 => r("niet aangesloten", "not connected", "Sluit het apparaat aan als je het nodig hebt.", "Connect the device if you need it."),
        52 => r("handtekening van de driver klopt niet", "driver signature not valid", "Gebruik alleen een driver van de officiële fabrikant.", "Only use a driver from the official maker."),
        _ => r("onbekende fout", "unknown problem", "Kijk in Apparaatbeheer voor details.", "See Device Manager for details."),
    }
}
fn onschuldig(pnp: &str) -> Option<&'static str> {
    let p = pnp.to_uppercase();
    if p.contains("ACPI\\INT33A0") { return Some(t("Intel Smart Connect (onderdeel van het moederbord)", "Intel Smart Connect (motherboard part)")); }
    if ["VEN_8086&DEV_8C22", "VEN_8086&DEV_9C22", "VEN_8086&DEV_8CA2"].iter().any(|k| p.contains(k)) { return Some(t("Intel SM-buscontroller (onderdeel van het moederbord)", "Intel SM bus controller (motherboard part)")); }
    None
}
fn dagen_sinds(d: &str) -> i64 {
    chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().map(|x| (chrono::Local::now().date_naive() - x).num_days()).unwrap_or(-1)
}
const DATUM: &str = "@{n='D';e={if($_.DriverDate){([datetime]$_.DriverDate).ToString('yyyy-MM-dd')}}}";
pub fn drivers() -> Vec<Driver> {
    let mut v: Vec<Driver> = ps_json(&format!("Get-CimInstance Win32_PnPSignedDriver | Where-Object {{ $_.DeviceName }} | Select-Object DeviceName,DriverVersion,Manufacturer,{}", DATUM), 90000)
        .iter().map(|r| { let d = js(r, "D"); Driver { apparaat: js(r, "DeviceName"), versie: js(r, "DriverVersion"), maker: js(r, "Manufacturer"), dagen: if windows_standaard(&d) { -1 } else { dagen_sinds(&d) }, datum: d } }).collect();
    v.sort_by_key(|d| std::cmp::Reverse(d.dagen));
    v
}
pub fn problemen() -> Vec<Probleem> {
    let mut v: Vec<Probleem> = ps_json("Get-CimInstance Win32_PnPEntity | Where-Object { $_.ConfigManagerErrorCode -ne 0 } | Select-Object Name,ConfigManagerErrorCode,PNPDeviceID", 60000)
        .iter().map(|r| {
            let pnp = js(r, "PNPDeviceID");
            let ons = onschuldig(&pnp);
            let mut naam = js(r, "Name");
            if naam.is_empty() { naam = ons.map(String::from).unwrap_or_else(|| format!("{} ({})", t("Onbekend apparaat", "Unknown device"), pnp.split('\\').nth(1).unwrap_or(&pnp))); }
            Probleem { naam, code: r.get("ConfigManagerErrorCode").and_then(|x| x.as_i64()).unwrap_or(0), onschuldig: ons.is_some(), pnp }
        }).collect();
    v.sort_by_key(|p| (p.onschuldig, p.naam.to_lowercase()));
    v
}
pub fn hardware() -> Hardware {
    let mut h = Hardware::default();
    for r in ps_json(&format!("Get-CimInstance Win32_VideoController | Select-Object Name,AdapterCompatibility,DriverVersion,{}", DATUM), 40000) {
        let n = js(&r, "Name"); if n.is_empty() { continue; }
        let m = js(&r, "AdapterCompatibility");
        h.gpus.push((n.clone(), norm(if m.is_empty() { &n } else { &m }), js(&r, "DriverVersion"), js(&r, "D")));
    }
    let een = |cmd: &str| ps_json(cmd, 30000).into_iter().next().unwrap_or(Value::Null);
    let c = een("Get-CimInstance Win32_Processor | Select-Object Name,Manufacturer");
    h.cpu = (js(&c, "Name"), norm(&format!("{} {}", js(&c, "Manufacturer"), js(&c, "Name"))));
    let b = een("Get-CimInstance Win32_BaseBoard | Select-Object Manufacturer,Product");
    h.bord = (format!("{} {}", js(&b, "Manufacturer"), js(&b, "Product")).trim().to_string(), norm(&js(&b, "Manufacturer")));
    let s = een("Get-CimInstance Win32_ComputerSystem | Select-Object Manufacturer,Model");
    h.systeem = (format!("{} {}", js(&s, "Manufacturer"), js(&s, "Model")).trim().to_string(), norm(&js(&s, "Manufacturer")));
    h
}

pub struct Drivers { klus: Option<Arc<Klus<(Hardware, Vec<Probleem>, Vec<Driver>)>>>, data: Option<(Hardware, Vec<Probleem>, Vec<Driver>)>, alleen_oud: bool }
impl Drivers {
    pub fn new() -> Self { Drivers { klus: None, data: None, alleen_oud: false } }
    pub fn voorbeeld(&mut self) {
        let hw = Hardware { gpus: vec![("NVIDIA GeForce RTX 3060".into(), "nvidia".into(), "32.0.15.8266".into(), "2026-06-09".into())],
            cpu: ("Intel Core i5-12400".into(), "intel".into()), bord: ("MSI PRO B660M-A".into(), "msi".into()), systeem: (String::new(), String::new()) };
        let pr = vec![Probleem { naam: "USB Bluetooth Adapter".into(), code: 28, pnp: "USB".into(), onschuldig: false }];
        let d = |a: &str, v: &str, dt: &str, m: &str| Driver { apparaat: a.into(), versie: v.into(), datum: dt.into(), maker: m.into(), dagen: if dt == "2006-06-21" { -1 } else { dagen_sinds(dt) } };
        let dr = vec![d("Realtek PCIe GbE Family Controller", "10.38.1112.2019", "2019-11-12", "Realtek"), d("HP LaserJet Pro M15", "6.1.7600.16385", "2020-03-04", "HP"),
            d("Realtek High Definition Audio", "6.0.9235.1", "2021-08-27", "Realtek"), d("Intel(R) UHD Graphics 730", "31.0.101.4502", "2023-06-22", "Intel Corporation"),
            d("NVIDIA GeForce RTX 3060", "32.0.15.8266", "2026-06-09", "NVIDIA"), d("Generic software device", "10.0.26100.1", "2006-06-21", "Microsoft"), d("HID-toetsenbord", "10.0.26100.1", "2006-06-21", "Microsoft")];
        self.data = Some((hw, pr, dr));
    }
    pub fn ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        if self.data.is_none() && self.klus.is_none() { self.klus = Some(klus(|_| (hardware(), problemen(), drivers()))); }
        if let Some(k) = self.klus.clone() {
            if let Some(d) = k.uit.lock().unwrap().take() { self.data = Some(d); self.klus = None; }
            else { ui.horizontal(|ui| { ui.spinner(); ui.label(RichText::new(t("Hardware en stuurprogramma's bekijken (ongeveer 20 seconden)...", "Checking hardware and drivers (about 20 seconds)...")).size(18.0).color(TEKST)); });
                   ctx.request_repaint_after(Duration::from_millis(300)); return; }
        }
        let (hw, prob, drv) = self.data.as_ref().unwrap();
        ui.label(RichText::new(t("DraveGuard installeert zelf nooit drivers: dat maakt vaak meer stuk dan goed. Hij laat zien wat er is en wijst naar de officiële bron.",
            "DraveGuard never installs drivers itself: that often breaks more than it fixes. It shows what's there and points to the official source.")).size(16.0).color(ZACHT));
        let mut opnieuw = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // ---- hardware
            egui::Frame::new().fill(PANEL).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(t("Jouw pc", "Your PC")).size(20.0).strong().color(ACCENT2));
                let regel = |ui: &mut egui::Ui, a: &str, b: &str| { ui.horizontal(|ui| { ui.label(RichText::new(a).size(17.0).strong().color(TEKST)); ui.label(RichText::new(b).size(17.0).color(TEKST)); }); };
                for g in &hw.gpus { regel(ui, t("Videokaart:", "Graphics:"), &format!("{}   (driver {}, {})", g.0, g.2, g.3)); }
                regel(ui, t("Processor:", "Processor:"), &hw.cpu.0);
                if !hw.bord.0.is_empty() { regel(ui, t("Moederbord:", "Motherboard:"), &hw.bord.0); }
                if !hw.systeem.0.is_empty() && !nep_merk(&hw.systeem.0) { regel(ui, t("Merk/model:", "Brand/model:"), &hw.systeem.0); }
                ui.add_space(6.0);
                ui.label(RichText::new(t("Officiële, veilige bronnen voor deze pc:", "Official, safe sources for this PC:")).size(16.0).color(ZACHT));
                ui.horizontal_wrapped(|ui| {
                    if knop(ui, t("Windows Update (aanbevolen)", "Windows Update (recommended)"), true).clicked() { open_ding("ms-settings:windowsupdate"); }
                    let mut gezien = std::collections::HashSet::new();
                    for v in hw.gpus.iter().map(|g| g.1.clone()).chain([hw.cpu.1.clone(), hw.systeem.1.clone(), hw.bord.1.clone()]) {
                        if let Some((n, u)) = merk_url(&v) { if gezien.insert(v.clone()) && knop(ui, n, false).clicked() { ctx.open_url(egui::OpenUrl::new_tab(u)); } }
                    }
                    if knop(ui, t("Apparaatbeheer openen", "Open Device Manager"), false).clicked() { open_ding("devmgmt.msc"); }
                    if knop(ui, t("Opnieuw bekijken", "Check again"), false).clicked() { opnieuw = true; }
                });
            });
            ui.add_space(8.0);
            // ---- problemen
            ui.label(RichText::new(t("Apparaten met een probleem", "Devices with a problem")).size(20.0).strong().color(ACCENT2));
            if prob.is_empty() { ui.label(RichText::new(t("Geen enkel apparaat meldt een fout. 👍", "No device reports a problem. 👍")).size(18.0).color(GOED)); }
            for p in prob {
                let (u, tip) = code_uitleg(p.code);
                if p.onschuldig {
                    kaart(ui, Lamp::Grijs, &p.naam, &format!("{} (code {}). {}", u, p.code, t("Onschuldig: je pc werkt er gewoon mee.", "Harmless: your PC works fine with it.")), "");
                } else { kaart(ui, Lamp::Rood, &p.naam, &format!("{} (code {}).  {}", u, p.code, p.pnp.split('\\').next().unwrap_or("")), tip); }
            }
            ui.add_space(8.0);
            // ---- stuurprogramma's
            let oud = drv.iter().filter(|d| d.dagen > 365 * 3).count();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} ({})", t("Stuurprogramma's", "Drivers"), drv.len())).size(20.0).strong().color(ACCENT2));
                ui.checkbox(&mut self.alleen_oud, RichText::new(format!("{} ({})", t("alleen ouder dan 3 jaar", "only older than 3 years"), oud)).size(17.0).color(TEKST));
            });
            ui.label(RichText::new(t("Oud is niet meteen slecht: werkt een apparaat goed, laat het dan gerust zo.", "Old isn't automatically bad: if a device works fine, leave it be.")).size(15.0).color(ZACHT));
            egui::Grid::new("drv").striped(true).spacing([16.0, 5.0]).show(ui, |ui| {
                for k in [t("Apparaat", "Device"), t("Datum", "Date"), t("Versie", "Version"), t("Maker", "Maker")] { ui.label(RichText::new(k).size(16.0).strong().color(ZACHT)); }
                ui.end_row();
                for d in drv.iter().filter(|d| !self.alleen_oud || d.dagen > 365 * 3) {
                    ui.label(RichText::new(&d.apparaat).size(16.0).color(TEKST));
                    if windows_standaard(&d.datum) { ui.label(RichText::new(t("Windows-standaard", "Windows built-in")).size(16.0).color(ZACHT)); }
                    else { ui.label(RichText::new(&d.datum).size(16.0).color(if d.dagen > 365 * 3 { LETOP } else { TEKST })); }
                    ui.label(RichText::new(&d.versie).size(15.0).color(ZACHT));
                    ui.label(RichText::new(&d.maker).size(15.0).color(ZACHT));
                    ui.end_row();
                }
            });
        });
        if opnieuw { self.data = None; }
    }
}
