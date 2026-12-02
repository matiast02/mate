# Widget: Dólar

Cotización del dólar en Argentina, dentro de [Mate](../../README.md).

- **En la barra:** rota entre **Oficial**, **Blue** y **MEP** (precio de venta), con la tendencia contra el cierre del día hábil anterior:
  - **▲ rojo** si sube;
  - **▼ verde** si baja;
  - **=** gris si no cambió.
- **En el panel:** Oficial, Blue, MEP, CCL, Cripto y Tarjeta, con compra, venta y variación %.
- **Gráfico:** al pasar el mouse por una cotización del panel aparece al costado un gráfico de línea con:
  - el precio de venta de los **últimos 7 o 30 días con datos**, terminando en el precio actual ("hoy");
  - el mínimo, el máximo y la variación del período (▲ rojo si subió, ▼ verde si bajó).

  Se usan días con datos porque, por ejemplo, el Oficial no tiene cotización los fines de semana; así el gráfico no tiene huecos.
- **Opciones:**
  - rotar cada 3 / 5 / 10 / 30 s;
  - actualizar cada 1 / 5 / 15 / 30 min;
  - gráfico de 7d / 30d.

## Fuentes de datos

Las dos APIs son de **[Enzo Notario](https://github.com/enzonotario)**:

| Dato | API | Endpoint |
|---|---|---|
| Cotizaciones actuales | [DolarApi](https://dolarapi.com/docs/argentina/) | `GET https://dolarapi.com/v1/dolares` |
| Historial: tendencia y gráficos | [ArgentinaDatos](https://argentinadatos.com) | `GET https://api.argentinadatos.com/v1/cotizaciones/dolares/{casa}` |

- **Precios:** se consultan al iniciar y después según el intervalo elegido.
- **Historial:**
  - Se descarga **una vez por día**, una consulta por cotización. La API devuelve la serie completa (entre 0,1 y 0,5 MB por cotización, ~2,2 MB en total) y se guardan solo los **últimos 40 cierres**.
  - Se guarda en `cache/dolar-historial.json` (~5 KB), así la tendencia y los gráficos están disponibles enseguida al abrir el programa, aunque no haya conexión.
  - La **tendencia** (flechas y columna Var.) compara el precio actual con el último cierre anterior a hoy de ese historial.
- **Sin conexión:** el panel muestra "sin conexion" en rojo y la barra mantiene los últimos precios.

## Configuración (`widgets.json` → `"dolar"`)

| Clave | Por defecto | Qué es |
|---|---|---|
| `RotateSeconds` | 4 | Cada cuánto rota la barra |
| `RefreshMinutes` | 5 | Cada cuánto se actualizan los precios |
| `ChartDays` | 7 | Días del gráfico (7 o 30) |

Para cambiar qué cotizaciones aparecen, editar `ROT` (barra) y `DET` (panel) en `src/lib.rs`. Valores de `casa`: `oficial`, `blue`, `bolsa` (MEP), `contadoconliqui` (CCL), `mayorista`, `cripto`, `tarjeta`.

## Versiones anteriores (`legacy/`)

Antes de Mate, este widget era un programa suelto. Esas versiones quedan como alternativa en [`legacy/`](legacy/README.md):

- `DolarWidgetRs.exe`: Rust standalone (código en `legacy/rust-standalone/`).
- `DolarWidget.exe`: C# / WPF.
- `iniciar.vbs` → `dolar-widget.ps1`: PowerShell.

Funcionan solas, con su propio `config.json`. No conviene usarlas al mismo tiempo que Mate, porque se superponen en la barra.
