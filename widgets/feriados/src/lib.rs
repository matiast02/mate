//! Widget: dias que faltan para el proximo feriado en Argentina.
//!
//! Datos: ArgentinaDatos (https://argentinadatos.com), de Enzo Notario.
//! `GET https://api.argentinadatos.com/v1/feriados/{anio}` -> [{ fecha, tipo, nombre }]

use std::any::Any;
use std::collections::{BTreeMap, HashMap, HashSet};

use widgets_core::color::*;
use widgets_core::util::{Date, cache_dir, now_hhmm};
use widgets_core::{BarContent, Cell, Ctx, OptionRow, PanelContent, Row, Tone, Value, Widget, json, net};

const ROTATE_OPTIONS: [u32; 4] = [3, 5, 10, 30]; // segundos
const KEY_ROTATE: u32 = 1;
const KEY_RETRY: u32 = 2;
const RETRY_MS: u32 = 15 * 60_000; // si fallo la descarga, reintenta cada 15 min
const SHOW: usize = 8; // feriados en el panel

#[derive(Clone)]
struct Holiday {
    date: Date,
    tipo: String, // inamovible | trasladable | puente
    nombre: String,
}

enum Msg {
    Year(i32, Option<String>), // cuerpo JSON crudo, o None si fallo
}

pub struct Feriados {
    by_year: HashMap<i32, Vec<Holiday>>,
    puentes: bool,
    rotate_seconds: u32,
    rot_idx: usize,
    pending: usize,
    status: String,
    status_err: bool,
}

impl Default for Feriados {
    fn default() -> Self {
        Feriados {
            by_year: HashMap::new(),
            puentes: true,
            rotate_seconds: 5,
            rot_idx: 0,
            pending: 0,
            status: String::new(),
            status_err: false,
        }
    }
}

fn parse(body: &str) -> Option<Vec<Holiday>> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let list: Vec<Holiday> = v
        .as_array()?
        .iter()
        .filter_map(|h| {
            Some(Holiday {
                date: Date::parse(h["fecha"].as_str()?)?,
                tipo: h["tipo"].as_str().unwrap_or("").to_string(),
                nombre: h["nombre"].as_str().unwrap_or("Feriado").to_string(),
            })
        })
        .collect();
    if list.is_empty() { None } else { Some(list) }
}

fn cache_file(year: i32) -> std::path::PathBuf {
    cache_dir().join(format!("feriados-{year}.json"))
}

fn days_text(n: i64) -> String {
    match n {
        0 => "hoy".into(),
        1 => "mañana".into(),
        n => format!("{n} días"),
    }
}

impl Feriados {
    pub fn new() -> Feriados {
        Feriados::default()
    }

    /// Feriados desde hoy, agrupados por fecha (respeta la opcion de puentes).
    fn upcoming(&self) -> Vec<(Date, Vec<&Holiday>)> {
        let today = Date::today();
        let mut map: BTreeMap<Date, Vec<&Holiday>> = BTreeMap::new();
        for list in self.by_year.values() {
            for h in list {
                if h.date >= today && (self.puentes || h.tipo != "puente") {
                    map.entry(h.date).or_default().push(h);
                }
            }
        }
        map.into_iter().collect()
    }

    fn off_days(&self) -> HashSet<Date> {
        self.by_year
            .values()
            .flatten()
            .filter(|h| self.puentes || h.tipo != "puente")
            .map(|h| h.date)
            .collect()
    }

    /// Bloque de dias no laborables (feriados + fines de semana) que incluye `d`.
    fn block(off: &HashSet<Date>, d: Date) -> (Date, Date) {
        let is_off = |x: Date| x.is_weekend() || off.contains(&x);
        let (mut a, mut b) = (d, d);
        while is_off(a.add_days(-1)) {
            a = a.add_days(-1);
        }
        while is_off(b.add_days(1)) {
            b = b.add_days(1);
        }
        (a, b)
    }

    fn fetch(&mut self, ctx: &mut Ctx) {
        if self.pending > 0 {
            return;
        }
        // anio actual y el siguiente (en diciembre ya hace falta el proximo)
        let y = Date::today().y;
        for year in [y, y + 1] {
            self.pending += 1;
            ctx.spawn(move || Msg::Year(year, net::get_ok("api.argentinadatos.com", &format!("/v1/feriados/{year}"))));
        }
    }

    fn load_cache(&mut self) {
        let y = Date::today().y;
        for year in [y, y + 1] {
            if let Some(list) = std::fs::read_to_string(cache_file(year)).ok().as_deref().and_then(parse) {
                self.by_year.insert(year, list);
            }
        }
        if !self.by_year.is_empty() {
            self.status = "caché".into();
        }
    }
}

impl Widget for Feriados {
    fn id(&self) -> &'static str {
        "feriados"
    }
    fn name(&self) -> &'static str {
        "Feriados"
    }
    fn bar_width(&self) -> f32 {
        120.0
    }

    fn load_config(&mut self, cfg: &Value) {
        if let Some(x) = cfg["Puentes"].as_bool() {
            self.puentes = x;
        }
        if let Some(x) = cfg["RotateSeconds"].as_u64() {
            self.rotate_seconds = x.max(1) as u32;
        }
    }
    fn config(&self) -> Value {
        json!({ "Puentes": self.puentes, "RotateSeconds": self.rotate_seconds })
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.load_cache(); // muestra algo enseguida, aun sin conexion
        ctx.set_timer(KEY_ROTATE, self.rotate_seconds * 1000);
        self.fetch(ctx);
        ctx.redraw();
    }

    fn on_timer(&mut self, key: u32, ctx: &mut Ctx) {
        match key {
            KEY_ROTATE => {
                self.rot_idx += 1;
                ctx.fade();
            }
            KEY_RETRY => self.fetch(ctx),
            _ => {}
        }
    }

    fn on_result(&mut self, result: Box<dyn Any + Send>, ctx: &mut Ctx) {
        let Ok(msg) = result.downcast::<Msg>() else { return };
        let Msg::Year(year, body) = *msg;
        self.pending = self.pending.saturating_sub(1);
        match body.as_deref().and_then(parse) {
            Some(list) => {
                let _ = std::fs::write(cache_file(year), body.unwrap_or_default());
                self.by_year.insert(year, list);
                if year == Date::today().y {
                    self.status = format!("act. {}", now_hhmm());
                    self.status_err = false;
                    ctx.kill_timer(KEY_RETRY);
                }
            }
            // el anio siguiente puede no estar publicado todavia: solo importa el actual
            None if year == Date::today().y => {
                self.status = if self.by_year.is_empty() { "sin conexion".into() } else { "sin conexion (caché)".into() };
                self.status_err = true;
                ctx.set_timer(KEY_RETRY, RETRY_MS);
            }
            None => {}
        }
        ctx.redraw();
    }

    fn on_new_day(&mut self, ctx: &mut Ctx) {
        self.fetch(ctx); // los datos cambian poco: se actualizan una vez por dia
        ctx.redraw();
    }

    fn refresh(&mut self, ctx: &mut Ctx) {
        self.fetch(ctx);
    }

    fn bar(&self) -> BarContent {
        let up = self.upcoming();
        let Some((date, hs)) = up.first() else {
            let p = if self.status_err { "sin datos" } else { "..." };
            return BarContent { top: "Feriados".into(), bottom: p.into(), ..Default::default() };
        };
        let n = Date::today().days_until(*date);
        if self.rot_idx % 2 == 0 {
            let (bottom, tone) = match n {
                0 => ("¡Hoy!".to_string(), Tone::Accent),
                1 => ("mañana".to_string(), Tone::Accent),
                n => (format!("en {n} días"), Tone::Normal),
            };
            BarContent { top: "Próx. feriado".into(), bottom, bottom_tone: tone, suffix: None }
        } else {
            let nombre = hs.iter().map(|h| h.nombre.as_str()).collect::<Vec<_>>().join(" / ");
            BarContent { top: date.short(), bottom: nombre, bottom_tone: Tone::Normal, suffix: None }
        }
    }

    fn panel(&self) -> PanelContent {
        let today = Date::today();
        let up = self.upcoming();
        let off = self.off_days();
        let mut rows = Vec::new();
        let mut shown_blocks: HashSet<Date> = HashSet::new();
        let mut any_puente = false;

        for (date, hs) in up.iter().take(SHOW) {
            let (a, b) = Feriados::block(&off, *date);
            let len = a.days_until(b) + 1;
            if len >= 3 && shown_blocks.insert(a) {
                if !rows.is_empty() {
                    rows.push(Row::Space(4.0));
                }
                rows.push(Row::Note(Cell::new(format!("Fin de semana largo: {} al {} ({len} días)", a.short(), b.short()), ACCENT)));
            }
            let puente = hs.iter().all(|h| h.tipo == "puente");
            any_puente |= puente;
            let nombre = hs.iter().map(|h| h.nombre.as_str()).collect::<Vec<_>>().join(" / ");
            let n = today.days_until(*date);
            rows.push(Row::Cells(vec![
                Cell::new(date.short(), NAME),
                Cell::new(nombre, if puente { HEADER } else { TEXT }).max(250.0),
                Cell::new(days_text(n), if n <= 1 { ACCENT } else { MUTED }).right(),
            ]));
        }
        if rows.is_empty() && !self.by_year.is_empty() {
            rows.push(Row::Note(Cell::new("No hay feriados cargados para lo que queda del año.", HEADER)));
        }
        let mut footer = Vec::new();
        if any_puente {
            footer.push("En gris: días puente (no laborables, a criterio del empleador en el sector privado)".into());
        }
        PanelContent { title: "Feriados".into(), status: self.status.clone(), status_err: self.status_err, rows, footer }
    }

    fn options(&self) -> Vec<OptionRow> {
        vec![
            OptionRow {
                caption: "Puentes".into(),
                choices: vec![("Incluir".into(), 1), ("Ocultar".into(), 0)],
                selected: self.puentes as u32,
            },
            OptionRow {
                caption: "Rotar cada".into(),
                choices: ROTATE_OPTIONS.iter().map(|v| (format!("{v}s"), *v)).collect(),
                selected: self.rotate_seconds,
            },
        ]
    }

    fn set_option(&mut self, row: usize, value: u32, ctx: &mut Ctx) {
        match row {
            0 => self.puentes = value == 1,
            1 => {
                self.rotate_seconds = value;
                ctx.set_timer(KEY_ROTATE, value * 1000);
            }
            _ => return,
        }
        ctx.save();
        ctx.redraw();
    }
}
