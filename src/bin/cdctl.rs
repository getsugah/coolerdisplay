//! cdctl — outil en ligne de commande pour les afficheurs Thermalright « Digital » (0416:8001).

use coolerdisplay::config::{Config, DigitColor, Effect, Mode};
use coolerdisplay::model::Model;
use coolerdisplay::render::render;
use coolerdisplay::sensors::Metrics;
use coolerdisplay::{parse_color, state_dir, Device, Identity, SYSTEM_STATE_DIR};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const DEFAULT_SCALE: f32 = 0.4;

fn usage() -> ! {
    eprintln!(
        "cdctl {} — afficheurs Thermalright Digital (USB 0416:8001)

Pilotage du service coolerdisplayd (CD_URL, défaut 127.0.0.1:8740) :
  cdctl status                   mesures, modèle, état de l'afficheur et réglages
  cdctl set clé=valeur …         ex. cdctl set mode=gpu brightness=60 decoration=rainbow

Outils matériels (arrêter d'abord le service : sudo systemctl stop coolerdisplay) :
  cdctl info                     afficheur détecté et identification en cache
  cdctl probe                    négociation : identifie le modèle (1 réponse par mise sous tension)
  cdctl demo [cpu|gpu|clock]     affiche des valeurs d'exemple et décrit le résultat attendu
  cdctl fill <RRGGBB> [N]        allume tout d'une couleur
  cdctl off [N]                  éteint tout
  cdctl rgb [N]                  rouge, vert, bleu, blanc (3 s chacun)
  cdctl walk [N] [RRGGBB]        allume les LED une par une (cartographie)

Options : --model lf12|lf8|pa120 (sinon : identification en cache)
          CD_SCALE=0.4 (puissance des LED, 1.0 = maximum)",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(2)
}

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("erreur : {msg}");
    std::process::exit(1)
}

fn scale() -> f32 {
    std::env::var("CD_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_SCALE)
}

fn user_cache() -> PathBuf {
    state_dir().join("device.json")
}

fn system_cache() -> PathBuf {
    PathBuf::from(SYSTEM_STATE_DIR).join("device.json")
}

fn cached_identity() -> Option<(Identity, PathBuf)> {
    [user_cache(), system_cache()]
        .into_iter()
        .find_map(|p| Identity::load(&p).map(|i| (i, p)))
}

fn resolve_model(forced: Option<Model>) -> Model {
    if let Some(m) = forced {
        return m;
    }
    match cached_identity() {
        Some((id, _)) => id.model().unwrap_or_else(|| {
            fail(format!("modèle non pris en charge (PM={}) ; forcer avec --model", id.pm))
        }),
        None => fail("modèle inconnu : lancer « cdctl probe » ou préciser --model lf12|lf8|pa120"),
    }
}

fn open() -> Device {
    Device::open().unwrap_or_else(|e| {
        eprintln!("erreur : {e}");
        if e.kind() == io::ErrorKind::PermissionDenied {
            eprintln!("→ ajouter l'utilisateur au groupe coolerdisplay (puis se reconnecter) ou lancer en root");
        }
        std::process::exit(1)
    })
}

fn main() {
    let mut forced: Option<Model> = None;
    let mut args: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--model" {
            let v = it.next().unwrap_or_else(|| usage());
            forced = Some(Model::parse(&v).unwrap_or_else(|| fail(format!("modèle inconnu : {v}"))));
        } else if a == "--version" {
            println!("cdctl {}", env!("CARGO_PKG_VERSION"));
            return;
        } else {
            args.push(a);
        }
    }
    let n_arg = |i: usize| -> usize {
        match args.get(i) {
            Some(s) => s.parse().unwrap_or_else(|_| usage()),
            None => resolve_model(forced).wire_count(),
        }
    };
    match args.first().map(String::as_str) {
        Some("status") => status(),
        Some("set") => set(&args[1..]),
        Some("info") => info(),
        Some("probe") => probe(),
        Some("demo") => demo(resolve_model(forced), args.get(1).map(String::as_str).unwrap_or("cpu")),
        Some("fill") => {
            let c = args.get(1).and_then(|s| parse_color(s)).unwrap_or_else(|| usage());
            send_static(&vec![c; n_arg(2)]);
        }
        Some("off") => send_static(&vec![[0; 3]; n_arg(1)]),
        Some("rgb") => rgb(n_arg(1)),
        Some("walk") => {
            let c = args
                .get(2)
                .map(|s| parse_color(s).unwrap_or_else(|| usage()))
                .unwrap_or([255, 255, 255]);
            walk(n_arg(1), c);
        }
        _ => usage(),
    }
}

// ── Service API ───────────────────────────────────────────────────────

/// Minimal HTTP/1.0 client for the local service API.
fn api(method: &str, path: &str, body: Option<&str>) -> serde_json::Value {
    use std::io::Read;
    use std::net::TcpStream;
    let addr = std::env::var("CD_URL").unwrap_or_else(|_| "127.0.0.1:8740".into());
    let addr = addr.trim_start_matches("http://").trim_end_matches('/').to_string();
    let mut s = TcpStream::connect(&addr)
        .unwrap_or_else(|e| fail(format!("service injoignable sur {addr} : {e}")));
    let body = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.0\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut out = String::new();
    if let Err(e) = s.write_all(req.as_bytes()).and_then(|_| s.read_to_string(&mut out)) {
        fail(format!("erreur de communication : {e}"));
    }
    let (head, payload) = out.split_once("\r\n\r\n").unwrap_or((&out, ""));
    let ok = head.split_whitespace().nth(1) == Some("200");
    let v: serde_json::Value = serde_json::from_str(payload).unwrap_or(serde_json::Value::Null);
    if !ok {
        fail(v.get("error").and_then(|e| e.as_str()).unwrap_or(head));
    }
    v
}

fn status() {
    let s = api("GET", "/api/state", None);
    let dev = &s["device"];
    if dev["connected"].as_bool() == Some(true) {
        println!("afficheur : connecté ({})", dev["path"].as_str().unwrap_or("?"));
    } else {
        println!("afficheur : déconnecté");
    }
    if let Some(m) = dev["model"].as_object() {
        let tested = if m["tested"].as_bool() == Some(true) { "" } else { " — non testé sur matériel" };
        println!("modèle : {} ({}){tested}", m["label"].as_str().unwrap_or("?"), m["id"].as_str().unwrap_or("?"));
    }
    if let Some(e) = dev["error"].as_str() {
        println!("problème : {e}");
    }
    println!("à l'écran : {}", s["showing"].as_str().unwrap_or("--"));
    let m = &s["metrics"];
    let f = |k: &str, unit: &str| match m[k].as_f64() {
        Some(v) => format!("{v:.0}{unit}"),
        None => "--".into(),
    };
    for p in ["cpu", "gpu"] {
        println!(
            "{} : {:>6}  {:>5}  {:>9}  {:>6}",
            p.to_uppercase(),
            f(&format!("{p}_temp"), " °C"),
            f(&format!("{p}_usage"), " %"),
            f(&format!("{p}_mhz"), " MHz"),
            f(&format!("{p}_watt"), " W"),
        );
    }
    println!("réglages :");
    if let Some(obj) = s["config"].as_object() {
        for (k, v) in obj {
            println!("  {k} = {v}");
        }
    }
}

fn set(pairs: &[String]) {
    if pairs.is_empty() {
        usage();
    }
    let mut patch = serde_json::Map::new();
    for p in pairs {
        let (k, v) = p.split_once('=').unwrap_or_else(|| usage());
        let val = if let Ok(i) = v.parse::<i64>() {
            serde_json::json!(i)
        } else if let Ok(f) = v.parse::<f64>() {
            serde_json::json!(f)
        } else {
            serde_json::Value::String(v.to_string())
        };
        patch.insert(k.to_string(), val);
    }
    let cfg = api("POST", "/api/config", Some(&serde_json::Value::Object(patch).to_string()));
    let keys: Vec<String> = pairs
        .iter()
        .filter_map(|p| p.split_once('=').map(|(k, _)| format!("{k}={}", cfg[k])))
        .collect();
    println!("appliqué : {}", keys.join(" "));
}

// ── Hardware tools ────────────────────────────────────────────────────

fn info() {
    match coolerdisplay::find_hidraw() {
        Some(p) => println!("afficheur : {}", p.display()),
        None => println!("afficheur : non détecté"),
    }
    match cached_identity() {
        Some((id, p)) => {
            let m = id.model().map(|m| format!("{} ({})", m.label(), m.id()));
            println!(
                "identification ({}) : PM={} (0x{:02x}) SUB={} → {}",
                p.display(),
                id.pm,
                id.pm,
                id.sub,
                m.unwrap_or_else(|| "modèle non pris en charge".into())
            );
        }
        None => println!("aucune identification en cache (cdctl probe)"),
    }
}

fn probe() {
    let mut dev = open();
    println!("négociation sur {} …", dev.path.display());
    match dev.handshake(Duration::from_secs(2)) {
        Ok(Some(h)) => {
            println!("brut : {}", h.hex());
            let Some(id) = Identity::from_handshake(&h) else { fail("réponse trop courte") };
            match id.model() {
                Some(m) => println!(
                    "PM={} (0x{:02x}) SUB={} → {} ({}){}",
                    id.pm,
                    id.pm,
                    id.sub,
                    m.label(),
                    m.id(),
                    if m.tested() { "" } else { " — non testé : merci de valider avec « cdctl demo »" }
                ),
                None => println!(
                    "PM={} (0x{:02x}) SUB={} → modèle non pris en charge : merci de signaler cette ligne",
                    id.pm, id.pm, id.sub
                ),
            }
            match id.save(&user_cache()) {
                Ok(()) => println!("enregistré dans {}", user_cache().display()),
                Err(e) => eprintln!("impossible d'enregistrer : {e}"),
            }
        }
        Ok(None) => {
            println!("aucune réponse (déjà négocié depuis la mise sous tension ?)");
            println!("→ éteindre complètement le PC, puis relancer « cdctl probe » avant le service");
        }
        Err(e) => fail(e),
    }
}

fn demo_metrics() -> Metrics {
    Metrics {
        cpu_temp: Some(42.0),
        cpu_usage: Some(37.0),
        cpu_mhz: Some(4500.0),
        cpu_watt: Some(125.0),
        gpu_temp: Some(61.0),
        gpu_usage: Some(88.0),
        gpu_mhz: Some(2450.0),
        gpu_watt: Some(186.0),
    }
}

fn demo(model: Model, what: &str) {
    let mode = match what {
        "cpu" => Mode::Cpu,
        "gpu" => Mode::Gpu,
        "clock" => Mode::Clock,
        _ => usage(),
    };
    let cfg = Config {
        mode,
        digit_color_mode: DigitColor::Static,
        digit_color: "#ff8000".into(),
        decoration: Effect::Static,
        decoration_color: "#19d6d0".into(),
        ..Config::default()
    };
    let frame = render(model, &cfg, &demo_metrics(), 0.0, (20, 45));
    println!("modèle : {} ({})", model.label(), model.id());
    let expect = match (model.dual(), mode) {
        (true, Mode::Clock) => "CPU : « 20 »   GPU : « 45 »  (heure:minutes), icônes CPU et GPU".to_string(),
        (true, _) => "CPU : 42 °C et 37 %   GPU : 61 °C et 88 %, icônes CPU et GPU, unités °C et %".to_string(),
        (false, Mode::Clock) => "température 42 °C, « 2045 » à la place des MHz, icône CPU".to_string(),
        (false, Mode::Gpu) => "icône GPU, 61 °C, 186 W, 2450 MHz, 88 %".to_string(),
        (false, _) => "icône CPU, 42 °C, 125 W, 4500 MHz, 37 %".to_string(),
    };
    println!("attendu (chiffres orange) : {expect}");
    if model.has_decoration() {
        println!("            + bande décorative en turquoise");
    }
    send_static(&frame.wire);
}

/// The display goes dark without regular frames: keep refreshing until Enter.
fn send_static(frame: &[[u8; 3]]) {
    let mut dev = open();
    let s = scale();
    println!("{} LED envoyées ; Entrée pour quitter", frame.len());
    let (tx, rx) = mpsc::channel::<()>();
    thread::spawn(move || {
        let _ = io::stdin().lock().lines().next();
        let _ = tx.send(());
    });
    loop {
        if let Err(e) = dev.send_frame(frame, s) {
            fail(format!("envoi : {e}"));
        }
        if rx.recv_timeout(Duration::from_millis(500)).is_ok() {
            break;
        }
    }
}

fn rgb(n: usize) {
    let mut dev = open();
    let s = scale();
    for (name, c) in [
        ("rouge", [255, 0, 0]),
        ("vert", [0, 255, 0]),
        ("bleu", [0, 0, 255]),
        ("blanc", [255, 255, 255]),
    ] {
        println!("{name}");
        for _ in 0..6 {
            if let Err(e) = dev.send_frame(&vec![c; n], s) {
                fail(format!("envoi : {e}"));
            }
            thread::sleep(Duration::from_millis(500));
        }
    }
    let _ = dev.send_frame(&vec![[0; 3]; n], s);
}

fn walk(n: usize, color: [u8; 3]) {
    if n == 0 {
        usage();
    }
    let mut dev = open();
    let s = scale();
    println!("cartographie de {n} LED — Entrée = suivante, b = précédente, <nombre> = aller à, q = quitter");
    println!("note ce qui s'allume à chaque index (ex. « 12 = chiffre 1, segment haut »)");
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut i = 0usize;
    loop {
        let mut frame = vec![[0u8; 3]; n];
        frame[i] = color;
        print!("LED {i:3}/{} > ", n - 1);
        let _ = io::stdout().flush();
        let cmd = loop {
            if let Err(e) = dev.send_frame(&frame, s) {
                fail(format!("envoi : {e}"));
            }
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(l) => break l,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break "q".into(),
            }
        };
        match cmd.trim() {
            "q" => break,
            "b" => i = i.saturating_sub(1),
            "" => i = (i + 1) % n,
            t => match t.parse::<usize>() {
                Ok(j) if j < n => i = j,
                _ => println!("commande inconnue"),
            },
        }
    }
    let _ = dev.send_frame(&vec![[0; 3]; n], s);
}
