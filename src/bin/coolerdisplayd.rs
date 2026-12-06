//! coolerdisplayd — service: renders metrics on a Thermalright "Digital" display
//! (USB 0416:8001) and serves a web GUI + JSON API.
//!
//!   coolerdisplayd [--listen 0.0.0.0:8740] [--state-dir /var/lib/coolerdisplay]

use chrono::Timelike;
use coolerdisplay::config::Config;
use coolerdisplay::model::Model;
use coolerdisplay::render::{render, Showing};
use coolerdisplay::sensors::{Metrics, Sensors};
use coolerdisplay::{state_dir, Device, Identity};
use serde::Serialize;
use serde_json::json;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Response, Server};

const INDEX_HTML: &str = include_str!("../../web/index.html");
const FRAME_INTERVAL: Duration = Duration::from_millis(100);
const SENSOR_INTERVAL: Duration = Duration::from_secs(1);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(2);
const MAX_BODY: u64 = 64 * 1024;

#[derive(Clone, Default, Serialize)]
struct ModelInfo {
    id: &'static str,
    label: &'static str,
    tested: bool,
    has_decoration: bool,
    dual: bool,
}

impl From<Model> for ModelInfo {
    fn from(m: Model) -> Self {
        Self { id: m.id(), label: m.label(), tested: m.tested(), has_decoration: m.has_decoration(), dual: m.dual() }
    }
}

#[derive(Clone, Default, Serialize)]
struct DeviceStatus {
    connected: bool,
    path: Option<String>,
    error: Option<String>,
    /// Handshake identity (live or cached).
    identity: Option<Identity>,
    /// Model in use (forced in settings, or from the identity).
    model: Option<ModelInfo>,
}

struct Shared {
    cfg: Config,
    cfg_path: PathBuf,
    metrics: Metrics,
    device: DeviceStatus,
    showing: Option<Showing>,
    preview: Vec<String>,
}

type State = Arc<Mutex<Shared>>;

fn main() {
    let mut listen = "0.0.0.0:8740".to_string();
    let mut dir = std::env::var_os("STATE_DIRECTORY").map(PathBuf::from).unwrap_or_else(state_dir);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--listen" => listen = args.next().unwrap_or_else(|| usage()),
            "--state-dir" => dir = PathBuf::from(args.next().unwrap_or_else(|| usage())),
            "--version" => {
                println!("coolerdisplayd {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            _ => usage(),
        }
    }

    let cfg_path = dir.join("config.json");
    let cfg = Config::load(&cfg_path);
    eprintln!("état : {}", dir.display());
    let state: State = Arc::new(Mutex::new(Shared {
        cfg,
        cfg_path,
        metrics: Metrics::default(),
        device: DeviceStatus::default(),
        showing: None,
        preview: Vec::new(),
    }));

    let s = state.clone();
    let id_path = dir.join("device.json");
    thread::spawn(move || render_loop(s, id_path));

    let server = Server::http(&listen).unwrap_or_else(|e| {
        eprintln!("impossible d'écouter sur {listen} : {e}");
        std::process::exit(1)
    });
    eprintln!("interface web : http://{listen}/");
    for req in server.incoming_requests() {
        handle(req, &state);
    }
}

fn usage() -> ! {
    eprintln!("usage : coolerdisplayd [--listen ADRESSE:PORT] [--state-dir DOSSIER] [--version]");
    std::process::exit(2)
}

/// Identify the display: live handshake (saved to cache), else the cached identity.
fn identify(dev: &mut Device, id_path: &PathBuf) -> Option<Identity> {
    match dev.handshake(Duration::from_secs(2)) {
        Ok(Some(h)) => {
            let id = Identity::from_handshake(&h)?;
            eprintln!("négociation : PM={} SUB={} ({})", id.pm, id.sub, h.hex());
            if let Err(e) = id.save(id_path) {
                eprintln!("cache {} non écrit : {e}", id_path.display());
            }
            Some(id)
        }
        Ok(None) => {
            let id = Identity::load(id_path);
            match id {
                Some(i) => eprintln!("pas de réponse à la négociation ; cache : PM={}", i.pm),
                None => eprintln!("pas de réponse à la négociation et pas de cache"),
            }
            id
        }
        Err(e) => {
            eprintln!("négociation impossible : {e}");
            Identity::load(id_path)
        }
    }
}

fn resolve_model(cfg: &Config, id: Option<Identity>) -> Result<Model, String> {
    if cfg.model != "auto" {
        return Model::parse(&cfg.model).ok_or_else(|| format!("modèle inconnu : {}", cfg.model));
    }
    match id {
        Some(i) => i.model().ok_or_else(|| {
            format!("modèle non pris en charge (PM={} / 0x{:02x}) : signaler le modèle exact", i.pm, i.pm)
        }),
        None => Err("modèle non identifié : éteindre/rallumer le PC, ou forcer « model » dans les réglages".into()),
    }
}

fn render_loop(state: State, id_path: PathBuf) {
    let start = Instant::now();
    let mut sensors = Sensors::new();
    let mut dev: Option<Device> = None;
    let mut identity: Option<Identity> = None;
    let mut last_try = Instant::now() - RECONNECT_INTERVAL;
    let mut last_sample = Instant::now() - SENSOR_INTERVAL;
    sensors.sample(); // prime the delta-based counters

    loop {
        let tick = Instant::now();
        let cfg = state.lock().unwrap().cfg.clone();

        if last_sample.elapsed() >= SENSOR_INTERVAL {
            sensors.gpu_temp_label = cfg.gpu_temp_sensor.clone();
            let m = sensors.sample();
            state.lock().unwrap().metrics = m;
            last_sample = Instant::now();
        }

        if dev.is_none() && last_try.elapsed() >= RECONNECT_INTERVAL {
            last_try = Instant::now();
            match Device::open() {
                Ok(mut d) => {
                    eprintln!("afficheur branché : {}", d.path.display());
                    identity = identify(&mut d, &id_path);
                    let mut st = state.lock().unwrap();
                    st.device.connected = true;
                    st.device.path = Some(d.path.display().to_string());
                    st.device.identity = identity;
                    dev = Some(d);
                }
                Err(e) => {
                    let mut st = state.lock().unwrap();
                    if st.device.error.as_deref() != Some(&e.to_string()) {
                        eprintln!("afficheur indisponible : {e}");
                    }
                    st.device = DeviceStatus { error: Some(e.to_string()), ..DeviceStatus::default() };
                }
            }
        }

        let model = resolve_model(&cfg, identity);
        {
            let mut st = state.lock().unwrap();
            if st.device.connected {
                match &model {
                    Ok(m) => {
                        st.device.model = Some((*m).into());
                        st.device.error = None;
                    }
                    Err(e) => {
                        st.device.model = None;
                        st.device.error = Some(e.clone());
                    }
                }
            }
        }

        if let Ok(model) = model {
            let metrics = state.lock().unwrap().metrics.clone();
            let now = chrono::Local::now();
            let frame = render(model, &cfg, &metrics, start.elapsed().as_secs_f64(), (now.hour(), now.minute()));

            if let Some(d) = dev.as_mut() {
                let scale = 0.4 * cfg.brightness as f32 / 100.0;
                if let Err(e) = d.send_frame(&frame.wire, scale) {
                    eprintln!("afficheur perdu : {e}");
                    dev = None;
                    identity = None;
                    state.lock().unwrap().device =
                        DeviceStatus { error: Some(e.to_string()), ..DeviceStatus::default() };
                }
            }

            let mut st = state.lock().unwrap();
            st.showing = Some(frame.showing);
            st.preview = frame.logical.iter().map(|c| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])).collect();
        } else {
            let mut st = state.lock().unwrap();
            st.showing = None;
            st.preview.clear();
        }

        thread::sleep(FRAME_INTERVAL.saturating_sub(tick.elapsed()));
    }
}

fn json_response(code: u16, body: serde_json::Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(body.to_string().into_bytes())
        .with_status_code(code)
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
}

fn handle(mut req: tiny_http::Request, state: &State) {
    let path = req.url().split('?').next().unwrap_or("").to_string();
    let resp = match (req.method(), path.as_str()) {
        (Method::Get, "/") | (Method::Get, "/index.html") => Response::from_data(INDEX_HTML.as_bytes().to_vec())
            .with_header(Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap()),
        (Method::Get, "/api/state") => {
            let st = state.lock().unwrap();
            json_response(
                200,
                json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "config": st.cfg,
                    "metrics": st.metrics,
                    "device": st.device,
                    "showing": st.showing,
                    "preview": st.preview,
                }),
            )
        }
        (Method::Get, "/api/config") => json_response(200, json!(state.lock().unwrap().cfg)),
        (Method::Post, "/api/config") => {
            let mut body = String::new();
            let read = req.as_reader().take(MAX_BODY).read_to_string(&mut body);
            match read.map_err(|e| e.to_string()).and_then(|_| {
                serde_json::from_str::<serde_json::Value>(&body).map_err(|e| e.to_string())
            }) {
                Err(e) => json_response(400, json!({ "error": format!("JSON invalide : {e}") })),
                Ok(patch) => {
                    let mut st = state.lock().unwrap();
                    match st.cfg.merged(&patch) {
                        Err(e) => json_response(400, json!({ "error": e })),
                        Ok(cfg) => {
                            let saved = cfg.save(&st.cfg_path);
                            st.cfg = cfg;
                            match saved {
                                Ok(()) => json_response(200, json!(st.cfg)),
                                Err(e) => json_response(
                                    500,
                                    json!({ "error": format!("appliqué mais non enregistré : {e}") }),
                                ),
                            }
                        }
                    }
                }
            }
        }
        _ => json_response(404, json!({ "error": "introuvable" })),
    };
    let _ = req.respond(resp);
}
