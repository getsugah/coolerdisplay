//! cdctl — outil en ligne de commande pour l'afficheur Thermalright Digital (0416:8001).

use coolerdisplay::{lf12, parse_color, state_dir, Device};
use std::io::{self, BufRead, Write};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const DEFAULT_LEDS: usize = lf12::WIRE_COUNT;
const DEFAULT_SCALE: f32 = 0.4;

fn usage() -> ! {
    eprintln!(
        "cdctl — afficheur Thermalright Digital (USB 0416:8001)

  cdctl info                     chemin hidraw et dernière négociation enregistrée
  cdctl probe                    négociation (1 seule réponse par mise sous tension !)
  cdctl fill <RRGGBB> [N]        allume N LED (défaut {DEFAULT_LEDS}) d'une couleur
  cdctl off [N]                  éteint tout
  cdctl walk [N] [RRGGBB]        allume les LED une par une (cartographie)
  cdctl rgb [N]                  rouge, vert, bleu, blanc (3 s chacun)
  cdctl show <temp> <W> <MHz> <%> [cpu|gpu] [RRGGBB]
                                 affiche des valeurs (disposition LF12, 141 LED physiques)

Variable d'environnement : CD_SCALE (défaut {DEFAULT_SCALE}, 1.0 = pleine puissance)"
    );
    std::process::exit(2)
}

fn scale() -> f32 {
    std::env::var("CD_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_SCALE)
}

fn open() -> Device {
    Device::open().unwrap_or_else(|e| {
        eprintln!("erreur : {e}");
        if e.kind() == io::ErrorKind::PermissionDenied {
            eprintln!("→ installer la règle udev (groupe plugdev) ou lancer en root");
        }
        std::process::exit(1)
    })
}

fn arg_usize(a: Option<&String>, default: usize) -> usize {
    a.map(|s| s.parse().unwrap_or_else(|_| usage())).unwrap_or(default)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("info") => info(),
        Some("probe") => probe(),
        Some("fill") => {
            let c = args.get(1).and_then(|s| parse_color(s)).unwrap_or_else(|| usage());
            let n = arg_usize(args.get(2), DEFAULT_LEDS);
            send_static(&vec![c; n]);
        }
        Some("off") => send_static(&vec![[0; 3]; arg_usize(args.get(1), DEFAULT_LEDS)]),
        Some("walk") => {
            let n = arg_usize(args.get(1), DEFAULT_LEDS);
            let c = args
                .get(2)
                .map(|s| parse_color(s).unwrap_or_else(|| usage()))
                .unwrap_or([255, 255, 255]);
            walk(n, c);
        }
        Some("rgb") => rgb(arg_usize(args.get(1), DEFAULT_LEDS)),
        Some("show") => show(&args[1..]),
        _ => usage(),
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
                eprintln!("erreur d'envoi : {e}");
                std::process::exit(1)
            }
            thread::sleep(Duration::from_millis(500));
        }
    }
    let _ = dev.send_frame(&vec![[0; 3]; n], s);
}

fn show(args: &[String]) {
    let num = |i: usize| -> i64 {
        args.get(i).and_then(|s| s.parse().ok()).unwrap_or_else(|| usage())
    };
    let (temp, watt, mhz, usage_pct) = (num(0), num(1), num(2), num(3));
    let gpu = args.get(4).map(|s| s == "gpu").unwrap_or(false);
    let color = args.get(5).map(|s| parse_color(s).unwrap_or_else(|| usage())).unwrap_or([255, 128, 0]);

    let mut m = lf12::Mask::default();
    m.set(if gpu { lf12::GPU } else { lf12::CPU });
    m.set(lf12::CELSIUS);
    m.set(lf12::WATT);
    m.set(lf12::MHZ);
    m.set(lf12::PERCENT);
    m.put_number(temp, &lf12::TEMP_DIGITS);
    m.put_number(watt, &lf12::WATT_DIGITS);
    m.put_number(mhz, &lf12::MHZ_DIGITS);
    m.put_usage(usage_pct);
    lf12::DECORATION.for_each(|i| m.set(i));
    send_static(&lf12::render(&m, color));
}

fn info() {
    match coolerdisplay::find_hidraw() {
        Some(p) => println!("afficheur : {}", p.display()),
        None => println!("afficheur : non détecté"),
    }
    let f = state_dir().join("handshake.txt");
    match std::fs::read_to_string(&f) {
        Ok(s) => print!("négociation enregistrée ({}):\n{s}", f.display()),
        Err(_) => println!("aucune négociation enregistrée"),
    }
}

fn probe() {
    let mut dev = open();
    println!("négociation sur {} …", dev.path.display());
    match dev.handshake(Duration::from_secs(2)) {
        Ok(Some(h)) => {
            let (pm, sub) = (h.pm().unwrap_or(0), h.sub().unwrap_or(0));
            let txt = format!("PM={pm} (0x{pm:02x})  SUB={sub} (0x{sub:02x})\nbrut: {}\n", h.hex());
            print!("{txt}");
            let dir = state_dir();
            let f = dir.join("handshake.txt");
            match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&f, &txt)) {
                Ok(()) => println!("enregistré dans {}", f.display()),
                Err(e) => eprintln!("impossible d'enregistrer : {e}"),
            }
        }
        Ok(None) => {
            println!("aucune réponse (déjà négocié depuis la mise sous tension ?)");
            println!("→ éteindre complètement le PC (ou débrancher le câble USB) puis relancer");
        }
        Err(e) => {
            eprintln!("erreur : {e}");
            std::process::exit(1)
        }
    }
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
            eprintln!("erreur d'envoi : {e}");
            std::process::exit(1)
        }
        if rx.recv_timeout(Duration::from_millis(500)).is_ok() {
            break;
        }
    }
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
                eprintln!("\nerreur d'envoi : {e}");
                std::process::exit(1)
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
