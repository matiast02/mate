//! Widget: cotizacion del dolar en Argentina.
//!
//! - Precios actuales: DolarApi (https://dolarapi.com), de Enzo Notario.
//! - Historial (tendencia y graficos): ArgentinaDatos (https://argentinadatos.com), de Enzo Notario.

use std::any::Any;
use std::collections::HashMap;

use widgets_core::color::*;
use widgets_core::util::{Date, cache_dir, fmt_ars, now_hhmm};
use widgets_core::{BarContent, Cell, Chart, Ctx, OptionRow, PanelContent, Row, Tone, Value, Widget, json, net};

// casas que rotan en la barra / que aparecen en el detalle
const ROT: [(&str, &str); 3] = [("oficial", "Oficial"), ("blue", "Blue"), ("bolsa", "MEP")];
const DET: [(&str, &str); 6] = [
    ("oficial", "Oficial"),
    ("blue", "Blue"),
    ("bolsa", "MEP"),
    ("contadoconliqui", "CCL"),
    ("cripto", "Cripto"),
    ("tarjeta", "Tarjeta"),
];
const ROTATE_OPTIONS: [u32; 4] = [3, 5, 10, 30]; // segundos
const REFRESH_OPTIONS: [u32; 4] = [1, 5, 15, 30]; // minutos
const CHART_OPTIONS: [u32; 2] = [7, 30]; // dias del grafico
const HISTORY_KEEP: usize = 40; // puntos guardados por casa (alcanza para 30 dias con datos)

const KEY_ROTATE: u32 = 1;
const KEY_REFRESH: u32 = 2;

const ARROW_UP: &str = "\u{25B2}";
const ARROW_DOWN: &str = "\u{25BC}";

type Quotes = HashMap<String, (f64, f64)>; // casa -> (compra, venta)
type History = HashMap<String, Vec<(Date, f64)>>; // casa -> [(fecha, venta de cierre)], de mas viejo a mas nuevo

enum Msg {
    Now(Option<Quotes>),
    History(Date, History),
}

pub struct Dolar {
    data: Quotes,
    history: History,
    history_for: Option<Date>,
    loading: bool,
    loading_hist: bool,
    status: String,
    status_err: bool,
    rot_idx: usize,
    rotate_seconds: u32,
    refresh_minutes: u32,
    chart_days: u32,
}

impl Default for Dolar {
    fn default() -> Self {
        Dolar {
            data: HashMap::new(),
            history: HashMap::new(),
            history_for: None,
            loading: false,
            loading_hist: false,
            status: String::new(),
            status_err: false,
            rot_idx: 0,
            rotate_seconds: 4,
            refresh_minutes: 5,
            chart_days: 7,
        }
    }
}

fn arrow(dir: i32) -> &'static str {
    match dir {
        1 => ARROW_UP,
        -1 => ARROW_DOWN,
        _ => "=",
    }
}

fn dir_color(dir: i32) -> u32 {
    match dir {
        1 => UP,
        -1 => DOWN,
        _ => HEADER,
    }
}

fn direction(from: f64, to: f64) -> i32 {
    if (to - from).abs() < 0.005 {
        0
    } else if to > from {
        1
    } else {
        -1
    }
}

impl Dolar {
    pub fn new() -> Dolar {
        Dolar::default()
    }

    /// Ultimo cierre anterior a hoy: (venta, fecha).
    fn prev_close(&self, casa: &str) -> Option<(f64, Date)> {
        let today = Date::today();
        self.history.get(casa)?.iter().rev().find(|(d, _)| *d < today).map(|(d, v)| (*v, *d))
    }

    /// (direccion: -1 baja / 0 igual / 1 sube, porcentaje)
    fn trend(&self, casa: &str, now: f64) -> Option<(i32, f64)> {
        let (prev, _) = self.prev_close(casa)?;
        if prev <= 0.0 {
            return None;
        }
        Some((direction(prev, now), (now - prev) / prev * 100.0))
    }

    fn fetch(&mut self, ctx: &mut Ctx) {
        if self.loading {
            return;
        }
        self.loading = true;
        ctx.spawn(|| Msg::Now(fetch_now()));
    }

    /// El historial se descarga una vez por dia.
    fn load_history(&mut self, ctx: &mut Ctx) {
        let today = Date::today();
        if self.history_for == Some(today) || self.loading_hist {
            return;
        }
        self.loading_hist = true;
        ctx.spawn(move || {
            let casas: Vec<&str> = DET.iter().map(|(k, _)| *k).collect();
            Msg::History(today, fetch_history(&casas))
        });
    }

    fn load_cache(&mut self) {
        let Some(v) = std::fs::read_to_string(cache_file()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
            return;
        };
        let Some(obj) = v["casas"].as_object() else { return };
        for (casa, list) in obj {
            let pts: Vec<(Date, f64)> = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| Some((Date::parse(p[0].as_str()?)?, p[1].as_f64()?)))
                .collect();
            self.history.insert(casa.clone(), pts);
        }
        self.history_for = v["fecha"].as_str().and_then(Date::parse);
    }

    fn save_cache(&self) {
        let fecha = self.history_for.map(|d| format!("{:04}-{:02}-{:02}", d.y, d.m, d.d));
        let casas: serde_json::Map<String, Value> = self
            .history
            .iter()
            .map(|(k, pts)| {
                let list: Vec<Value> = pts.iter().map(|(d, v)| json!([format!("{:04}-{:02}-{:02}", d.y, d.m, d.d), v])).collect();
                (k.clone(), Value::Array(list))
            })
            .collect();
        let _ = std::fs::write(cache_file(), json!({ "fecha": fecha, "casas": casas }).to_string());
    }
}

fn cache_file() -> std::path::PathBuf {
    cache_dir().join("dolar-historial.json")
}

impl Widget for Dolar {
    fn id(&self) -> &'static str {
        "dolar"
    }
    fn name(&self) -> &'static str {
        "Dólar"
    }
    fn bar_width(&self) -> f32 {
        106.0
    }

    fn load_config(&mut self, cfg: &Value) {
        if let Some(x) = cfg["RotateSeconds"].as_u64() {
            self.rotate_seconds = x.max(1) as u32;
        }
        if let Some(x) = cfg["RefreshMinutes"].as_u64() {
            self.refresh_minutes = x.max(1) as u32;
        }
        if let Some(x) = cfg["ChartDays"].as_u64() {
            self.chart_days = (x as u32).clamp(2, HISTORY_KEEP as u32);
        }
    }
    fn config(&self) -> Value {
        json!({ "RotateSeconds": self.rotate_seconds, "RefreshMinutes": self.refresh_minutes, "ChartDays": self.chart_days })
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.load_cache(); // tendencia y graficos disponibles enseguida
        ctx.set_timer(KEY_ROTATE, self.rotate_seconds * 1000);
        ctx.set_timer(KEY_REFRESH, self.refresh_minutes * 60_000);
        self.fetch(ctx);
    }

    fn on_timer(&mut self, key: u32, ctx: &mut Ctx) {
        match key {
            KEY_ROTATE => {
                self.rot_idx += 1;
                ctx.fade();
            }
            KEY_REFRESH => self.fetch(ctx),
            _ => {}
        }
    }

    fn on_result(&mut self, result: Box<dyn Any + Send>, ctx: &mut Ctx) {
        let Ok(msg) = result.downcast::<Msg>() else { return };
        match *msg {
            Msg::Now(Some(map)) => {
                self.loading = false;
                self.data = map;
                self.status = format!("act. {}", now_hhmm());
                self.status_err = false;
                self.load_history(ctx);
            }
            Msg::Now(None) => {
                self.loading = false;
                self.status = "sin conexion".into();
                self.status_err = true;
            }
            Msg::History(today, hist) => {
                self.loading_hist = false;
                if !hist.is_empty() {
                    // conserva las casas que no se pudieron bajar esta vez
                    self.history.extend(hist);
                    self.history_for = Some(today);
                    self.save_cache();
                } // si vino vacio se reintenta en la proxima actualizacion
            }
        }
        ctx.redraw();
    }

    fn on_new_day(&mut self, ctx: &mut Ctx) {
        self.fetch(ctx); // trae precios y, con ellos, el historial del nuevo dia
    }

    fn refresh(&mut self, ctx: &mut Ctx) {
        self.fetch(ctx);
    }

    fn bar(&self) -> BarContent {
        if self.data.is_empty() {
            let p = if self.status_err { "sin datos" } else { "..." };
            return BarContent { top: "Dolar".into(), bottom: p.into(), ..Default::default() };
        }
        let (key, name) = ROT[self.rot_idx % ROT.len()];
        let Some(&(_, venta)) = self.data.get(key) else {
            return BarContent { top: name.into(), bottom: "-".into(), ..Default::default() };
        };
        let suffix = self.trend(key, venta).map(|(dir, _)| {
            let tone = match dir {
                1 => Tone::Up,
                -1 => Tone::Down,
                _ => Tone::Sub,
            };
            (arrow(dir).to_string(), tone)
        });
        BarContent { top: name.into(), bottom: format!("$ {}", fmt_ars(venta, 0)), bottom_tone: Tone::Normal, suffix }
    }

    fn panel(&self) -> PanelContent {
        let mut rows = vec![Row::Cells(vec![
            Cell::new("", HEADER),
            Cell::new("Compra", HEADER).right(),
            Cell::new("Venta", HEADER).right(),
            Cell::new("Var.", HEADER).right(),
        ])];
        let mut ref_date: Option<Date> = None;
        for (idx, (key, name)) in DET.iter().enumerate() {
            let Some(&(compra, venta)) = self.data.get(*key) else { continue };
            let var = match self.trend(key, venta) {
                Some((dir, pct)) => {
                    if let Some((_, d)) = self.prev_close(key) {
                        if ref_date.is_none_or(|r| d > r) {
                            ref_date = Some(d);
                        }
                    }
                    Cell::new(format!("{} {}%", arrow(dir), fmt_ars(pct.abs(), 1)), dir_color(dir)).right()
                }
                None => Cell::new("\u{2013}", HEADER).right(),
            };
            rows.push(Row::HoverCells(
                idx as u32,
                vec![
                    Cell::new(*name, NAME),
                    Cell::new(format!("$ {}", fmt_ars(compra, 2)), MUTED).right(),
                    Cell::new(format!("$ {}", fmt_ars(venta, 2)), TEXT).bold().right(),
                    var,
                ],
            ));
        }
        let mut footer = match ref_date {
            Some(d) => vec![format!("Var.: contra el cierre del {}", d.ddmm())],
            None if self.data.is_empty() => vec![],
            None => vec!["Var.: sin datos del cierre anterior".into()],
        };
        if !self.history.is_empty() && !self.data.is_empty() {
            footer.push("Pasá el mouse por una cotización para ver su gráfico".into());
        }
        PanelContent { title: "USD / ARS".into(), status: self.status.clone(), status_err: self.status_err, rows, footer }
    }

    fn options(&self) -> Vec<OptionRow> {
        vec![
            OptionRow {
                caption: "Rotar cada".into(),
                choices: ROTATE_OPTIONS.iter().map(|v| (format!("{v}s"), *v)).collect(),
                selected: self.rotate_seconds,
            },
            OptionRow {
                caption: "Actualizar cada".into(),
                choices: REFRESH_OPTIONS.iter().map(|v| (format!("{v} min"), *v)).collect(),
                selected: self.refresh_minutes,
            },
            OptionRow {
                caption: "Gráfico".into(),
                choices: CHART_OPTIONS.iter().map(|v| (format!("{v}d"), *v)).collect(),
                selected: self.chart_days,
            },
        ]
    }

    fn set_option(&mut self, row: usize, value: u32, ctx: &mut Ctx) {
        match row {
            0 => {
                self.rotate_seconds = value;
                ctx.set_timer(KEY_ROTATE, value * 1000);
            }
            1 => {
                self.refresh_minutes = value;
                ctx.set_timer(KEY_REFRESH, value * 60_000);
            }
            2 => self.chart_days = value,
            _ => return,
        }
        ctx.save();
        ctx.redraw();
    }

    /// Grafico de los ultimos N dias con datos (cierres anteriores + precio actual).
    fn hover(&self, id: u32) -> Option<Chart> {
        let (key, name) = *DET.get(id as usize)?;
        let today = Date::today();
        let hist = self.history.get(key)?;
        let past: Vec<&(Date, f64)> = hist.iter().filter(|(d, _)| *d < today).collect();
        let n = self.chart_days as usize;
        let mut points: Vec<(String, f64)> = past.iter().skip(past.len().saturating_sub(n - 1)).map(|(d, v)| (d.ddmm(), *v)).collect();
        if let Some(&(_, venta)) = self.data.get(key) {
            points.push(("hoy".into(), venta));
        }
        if points.len() < 2 {
            return None;
        }
        let (first, last) = (points[0].1, points[points.len() - 1].1);
        let dir = direction(first, last);
        let pct = if first > 0.0 { (last - first) / first * 100.0 } else { 0.0 };
        Some(Chart {
            title: format!("{name} · últimos {} días", points.len()),
            badge: Some((format!("{} {}%", arrow(dir), fmt_ars(pct.abs(), 1)), dir_color(dir))),
            points,
            prefix: "$ ".into(),
            decimals: 0,
            color: if dir == 0 { NAME } else { dir_color(dir) },
        })
    }
}

// ------------------------------------------------------------------ red

/// Cotizaciones actuales (DolarApi).
fn fetch_now() -> Option<Quotes> {
    let body = net::get_ok("dolarapi.com", "/v1/dolares")?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let mut map = HashMap::new();
    for item in v.as_array()? {
        if let (Some(casa), Some(c), Some(vta)) = (item["casa"].as_str(), item["compra"].as_f64(), item["venta"].as_f64()) {
            map.insert(casa.to_string(), (c, vta));
        }
    }
    if map.is_empty() { None } else { Some(map) }
}

/// Historial de cierres de cada casa (ArgentinaDatos). La API devuelve toda la serie
/// (~0,1 a 0,5 MB por casa); se guardan solo los ultimos `HISTORY_KEEP` puntos.
fn fetch_history(casas: &[&str]) -> History {
    let mut map = HashMap::new();
    for casa in casas {
        let Some(body) = net::get_ok("api.argentinadatos.com", &format!("/v1/cotizaciones/dolares/{casa}")) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else { continue };
        let mut pts: Vec<(Date, f64)> = v
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((Date::parse(p["fecha"].as_str()?)?, p["venta"].as_f64()?)))
            .collect();
        pts.sort_by_key(|(d, _)| *d);
        pts.dedup_by_key(|(d, _)| *d);
        let keep = pts.split_off(pts.len().saturating_sub(HISTORY_KEEP));
        if !keep.is_empty() {
            map.insert(casa.to_string(), keep);
        }
    }
    map
}
