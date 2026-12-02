//! Nucleo compartido de Mate (widgets para la barra de tareas).
//!
//! Un widget implementa [`Widget`]: dice QUE mostrar (en la barra y en su panel) y reacciona a
//! timers y resultados de tareas en segundo plano. El host (Mate.exe) se encarga de
//! COMO: ventanas, dibujo, ubicacion en la barra de tareas, panel, menus y configuracion.

pub mod gfx;
pub mod logo;
pub mod net;
pub mod util;

use std::any::Any;

pub use serde_json::{Value, json};

/// Paleta del panel (siempre oscuro).
pub mod color {
    pub const TEXT: u32 = 0xFFFFFF;
    pub const HEADER: u32 = 0x8A8F98;
    pub const NAME: u32 = 0xC9CDD4;
    pub const MUTED: u32 = 0xB8BCC4;
    pub const UP: u32 = 0xF87171; // rojo
    pub const DOWN: u32 = 0x4ADE80; // verde
    pub const ACCENT: u32 = 0xFBBF24; // ambar
}

/// Color semantico para la barra: el host lo adapta al tema claro/oscuro de Windows.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tone {
    #[default]
    Normal,
    Sub,
    Up,
    Down,
    Accent,
}

/// Contenido del widget en la barra: dos renglones, como el reloj de Windows.
#[derive(Clone, Default)]
pub struct BarContent {
    pub top: String,
    pub bottom: String,
    pub bottom_tone: Tone,
    /// Simbolo chico a la derecha del renglon de abajo (por ejemplo una flecha).
    pub suffix: Option<(String, Tone)>,
}

/// Celda de una fila del panel.
#[derive(Clone)]
pub struct Cell {
    pub text: String,
    pub color: u32,
    pub bold: bool,
    pub right: bool,
    /// Ancho maximo en DIP; si no entra se recorta con "…".
    pub max_w: Option<f32>,
}

impl Cell {
    pub fn new(text: impl Into<String>, color: u32) -> Cell {
        Cell { text: text.into(), color, bold: false, right: false, max_w: None }
    }
    pub fn bold(mut self) -> Cell {
        self.bold = true;
        self
    }
    pub fn right(mut self) -> Cell {
        self.right = true;
        self
    }
    pub fn max(mut self, w: f32) -> Cell {
        self.max_w = Some(w);
        self
    }
}

/// Fila del panel. Las filas `Cells` se alinean en columnas.
#[derive(Clone)]
pub enum Row {
    Cells(Vec<Cell>),
    /// Como `Cells`, pero al pasar el mouse el host pide [`Widget::hover`] con este id
    /// y muestra el grafico al costado del panel.
    HoverCells(u32, Vec<Cell>),
    /// Texto de ancho completo, mas chico (aclaraciones, separadores de grupo).
    Note(Cell),
    /// Espacio vertical en DIP.
    Space(f32),
}

/// Contenido del panel de detalle. El host agrega el marco, la ✕ y las opciones.
#[derive(Clone, Default)]
pub struct PanelContent {
    pub title: String,
    pub status: String,
    pub status_err: bool,
    pub rows: Vec<Row>,
    /// Lineas chicas al pie del panel.
    pub footer: Vec<String>,
}

/// Grafico de linea que el host muestra al pasar el mouse por una fila `HoverCells`.
#[derive(Clone, Default)]
pub struct Chart {
    pub title: String,
    /// Texto a la derecha del titulo (por ejemplo "▼ 0,9 %") y su color.
    pub badge: Option<(String, u32)>,
    /// (etiqueta del eje X, valor)
    pub points: Vec<(String, f64)>,
    /// Prefijo y decimales para los valores (por ejemplo "$ " y 0).
    pub prefix: String,
    pub decimals: usize,
    /// Color de la linea.
    pub color: u32,
}

/// Fila de opciones del panel: un titulo y botones; uno esta seleccionado.
#[derive(Clone)]
pub struct OptionRow {
    pub caption: String,
    pub choices: Vec<(String, u32)>,
    pub selected: u32,
}

/// Tarea en segundo plano; su resultado vuelve al widget en [`Widget::on_result`].
pub type Task = Box<dyn FnOnce() -> Box<dyn Any + Send> + Send>;

/// Pedidos del widget al host durante una llamada.
#[derive(Default)]
pub struct Ctx {
    pub timers: Vec<(u32, u32)>,
    pub kill: Vec<u32>,
    pub tasks: Vec<Task>,
    pub redraw: bool,
    pub fade: bool,
    pub save: bool,
}

impl Ctx {
    /// Timer periodico `key` cada `ms` milisegundos (reemplaza uno anterior con la misma key).
    pub fn set_timer(&mut self, key: u32, ms: u32) {
        self.timers.push((key, ms));
    }
    pub fn kill_timer(&mut self, key: u32) {
        self.kill.push(key);
    }
    /// Ejecuta `f` en otro hilo; el valor devuelto llega a `on_result`.
    pub fn spawn<T: Send + 'static>(&mut self, f: impl FnOnce() -> T + Send + 'static) {
        self.tasks.push(Box::new(move || Box::new(f()) as Box<dyn Any + Send>));
    }
    /// Redibujar barra (y panel si esta abierto).
    pub fn redraw(&mut self) {
        self.redraw = true;
    }
    /// Redibujar la barra con fundido (al rotar).
    pub fn fade(&mut self) {
        self.fade = true;
        self.redraw = true;
    }
    /// Guardar la configuracion del widget (`Widget::config`).
    pub fn save(&mut self) {
        self.save = true;
    }
}

/// Contrato de un widget.
pub trait Widget {
    /// Identificador estable (clave en widgets.json).
    fn id(&self) -> &'static str;
    /// Nombre visible en el menu.
    fn name(&self) -> &'static str;
    /// Ancho en la barra, en DIP.
    fn bar_width(&self) -> f32;

    fn load_config(&mut self, cfg: &Value);
    fn config(&self) -> Value;

    /// Se activo el widget: programar timers y pedir datos.
    fn start(&mut self, ctx: &mut Ctx);
    /// Se desactivo el widget (el host ya cancelo sus timers).
    fn stop(&mut self) {}
    fn on_timer(&mut self, key: u32, ctx: &mut Ctx);
    fn on_result(&mut self, result: Box<dyn Any + Send>, ctx: &mut Ctx);
    /// Cambio el dia (medianoche o vuelta de suspension).
    fn on_new_day(&mut self, _ctx: &mut Ctx) {}
    /// "Actualizar" desde el menu.
    fn refresh(&mut self, ctx: &mut Ctx);

    fn bar(&self) -> BarContent;
    fn panel(&self) -> PanelContent;
    fn options(&self) -> Vec<OptionRow> {
        Vec::new()
    }
    fn set_option(&mut self, _row: usize, _value: u32, _ctx: &mut Ctx) {}
    /// Grafico para la fila `HoverCells` con este id (o None para no mostrar nada).
    fn hover(&self, _id: u32) -> Option<Chart> {
        None
    }
}
