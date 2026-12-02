<p align="center"><img src="assets/mate.png" width="96" alt="Logo de Mate"></p>

# Mate

Mate pone **widgets argentinos en la barra de tareas** de Windows 11: el precio del dólar, cuánto falta para el próximo feriado, y lo que se agregue después. Es un solo programa, chico y liviano (~6 MB de RAM).

| Widget | Qué muestra |
|---|---|
| [Dólar](widgets/dolar/README.md) | Oficial, Blue y MEP rotando en la barra, con flecha de tendencia. En el panel: todas las cotizaciones y un gráfico de 7 o 30 días. |
| [Feriados](widgets/feriados/README.md) | Días que faltan para el próximo feriado, su nombre y los fines de semana largos. |

---

## Instalar

1. **Descargá `Mate.exe`** de la [última versión](https://github.com/matiast02/mate/releases/latest) y guardalo en una carpeta propia, por ejemplo `Documentos\Mate`. Es el único archivo que hace falta: la configuración y la caché las crea solo al lado.
2. **Abrí `Mate.exe`** con doble clic.
   - Si Windows muestra *"Windows protegió su PC"*, tocá **Más información → Ejecutar de todas formas**. Aparece porque el programa no está firmado digitalmente.
3. **Para que arranque con Windows:** click derecho sobre el widget → **Iniciar con Windows**.

Listo. No hace falta instalar nada más ni tener permisos de administrador.

> Si después movés o renombrás la carpeta, abrí `Mate.exe` desde el lugar nuevo: el inicio con Windows se corrige solo.

### Desinstalar

1. Click derecho sobre el widget → destildá **Iniciar con Windows** → **Salir**.
2. Borrá la carpeta donde guardaste `Mate.exe`.

---

## Usar

Los widgets aparecen en la barra de tareas, a la izquierda del reloj, y el logo del mate queda en la bandeja del sistema (puede estar dentro de la flechita **^**).

| Querés… | Hacé esto |
|---|---|
| Ver el detalle de un widget | **Click** sobre él. Se abre su panel. |
| Cerrar el panel | Click afuera, **Esc** o la **✕** |
| Cambiar opciones (cada cuánto rota, días del gráfico, etc.) | Están abajo de todo en el panel de cada widget |
| Ver el gráfico del dólar | Pasá el mouse sobre una cotización del panel |
| Mover los widgets en la barra | Arrastralos hacia los costados |
| Activar o desactivar widgets | Click derecho sobre un widget (o click en el mate de la bandeja) y tildá / destildá |
| Actualizar los datos ya | Menú → **Actualizar** |
| Cerrar el programa | Menú → **Salir** |

Si desactivás todos los widgets, la barra desaparece pero el mate de la bandeja queda para volver a activarlos.

---

## Créditos

Los datos vienen de dos APIs públicas y gratuitas creadas por **[Enzo Notario](https://github.com/enzonotario)**:

- **[DolarApi](https://dolarapi.com)**: cotizaciones actuales del dólar.
- **[ArgentinaDatos](https://argentinadatos.com)**: históricos de cotizaciones y feriados.

Gracias a Enzo por mantenerlas.

---

## Para desarrolladores

### Consumo

Con los dos widgets activos, medido en este equipo:

| CPU | Administrador de tareas | Memoria reservada | Tamaño del `.exe` |
|---|---|---|---|
| ~0,05 % | ~6 MB | ~8 MB | ~545 KB, no depende de nada |

### Estructura

```
mate/
├── Mate.exe                ← el programa (compilado)
├── widgets.json            ← configuración (se crea sola)
├── cache/                  ← datos guardados para usar sin conexión
├── assets/mate.ico         ← el logo (lo genera build.ps1)
├── build.ps1               ← compila, pone el icono y copia el .exe acá
├── Cargo.toml              ← workspace de Rust
├── core/                   ← núcleo compartido: contrato de widgets, dibujo, red, fechas, logo
├── host/                   ← el programa principal: barra, panel, bandeja, menú, configuración
├── tools/icono/            ← genera mate.ico y lo graba en el .exe
└── widgets/
    ├── dolar/              ← widget del dólar (+ legacy/: versiones anteriores sueltas)
    └── feriados/           ← widget de feriados
```

#### Cómo se reparte el trabajo

- **El widget** (`widgets/<nombre>`) implementa el trait `widgets_core::Widget`. Decide **qué** mostrar:
  - en la barra: dos renglones, con color y un símbolo opcional;
  - en el panel: título, estado, filas en columnas, notas y pie. Una fila `Row::HoverCells(id, …)` hace que, al pasar el mouse, el programa le pida `Widget::hover(id)` y muestre ese `Chart` (gráfico de línea) al costado del panel;
  - sus opciones del panel;
  - cómo reacciona a sus timers y a los resultados de tareas en segundo plano.
- **El programa principal** (`host/`) se encarga de **cómo**:
  - ventanas transparentes sobre la barra de tareas;
  - ubicar los widgets y redibujarlos con el fundido;
  - el marco del panel con la ✕ y los botones de opciones;
  - timers, hilos, el aviso de cambio de día, el menú, la bandeja y `widgets.json`.

#### Agregar un widget nuevo

1. Crear `widgets/<nombre>/` con un `Cargo.toml` (dependencias: `widgets-core` y `serde_json`) y un `src/lib.rs` que implemente `Widget`. Se puede copiar `widgets/feriados` como base.
2. Agregarlo a `members` y `[workspace.dependencies]` en `Cargo.toml`, y como dependencia en `host/Cargo.toml`.
3. Sumarlo en `all_widgets()` en `host/src/main.rs`. El orden de esa lista es el orden en la barra, de izquierda a derecha.
4. `.\build.ps1`.

### widgets.json

```json
{
  "BarRight": 2356.0,
  "Enabled": ["feriados", "dolar"],
  "dolar":    { "ChartDays": 7, "RefreshMinutes": 5, "RotateSeconds": 4 },
  "feriados": { "Puentes": true, "RotateSeconds": 5 }
}
```

- `BarRight` es el borde derecho del grupo, en píxeles lógicos. Así, al agregar un widget, el grupo crece hacia la izquierda sin tapar la bandeja.
- `Enabled` lista los widgets activos.
- Cada widget guarda sus opciones bajo su `id`.

### Compilar

Requiere [rustup](https://rustup.rs) con el toolchain GNU. No hace falta Visual Studio.

```powershell
winget install Rustlang.Rustup --source winget
```
```powershell
rustup default stable-x86_64-pc-windows-gnu
```

Después, desde esta carpeta (cerrando antes el programa con **Salir**):

```powershell
.\build.ps1
```

Notas:
- El crate `windows` está fijado en **0.58**: las versiones más nuevas necesitan `dlltool` y `as.exe` de MinGW, que el toolchain GNU liviano no trae completos.
- Ese toolchain tampoco trae compilador de recursos (`windres`). Por eso el icono del `.exe` lo agrega `tools/icono` después de compilar, con la API de Windows `UpdateResource`. El logo se dibuja con el mismo código (`core/src/logo.rs`) que el icono de la bandeja.
- `target/` (~200 MB) es caché de compilación; se puede borrar con `cargo clean`.

### Cómo funciona

- Windows 11 no permite que otros programas dibujen **dentro** de la barra de tareas. Por eso los widgets están en una ventana sin bordes, transparente por píxel y siempre visible, ubicada **encima** de la barra. Cada segundo se vuelve a poner adelante, porque la barra la tapa al hacerle click.
- Solo usa APIs de Windows:
  - WinHTTP para las descargas (sin OpenSSL);
  - Direct2D y DirectWrite **por software** para dibujar, sin cargar drivers de GPU;
  - `UpdateLayeredWindow` para la transparencia.
- Las descargas corren en hilos aparte; los resultados vuelven a la interfaz por mensajes de ventana.
- **Cerrar al hacer click afuera:** mientras el panel está abierto, el programa observa los clicks del mouse con un gancho `WH_MOUSE_LL`, igual que los menús desplegables. Si el click cae fuera del panel y de la barra, lo cierra. El gancho solo observa (siempre pasa el click a su destino) y se quita al cerrar el panel. No se usa el foco de la ventana porque Windows también se lo saca al panel cuando se hace click en la barra de tareas.
- **Tema claro/oscuro:** cuando Windows cambia de tema avisa a todas las ventanas (`WM_SETTINGCHANGE`). El programa vuelve a leer `SystemUsesLightTheme` y, si cambió, redibuja la barra con texto oscuro o claro para que se lea sobre la barra de tareas.
- **Inicio con Windows:** valor `Mate` en `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Al abrir, si ese valor apunta a otra ruta (se movió la carpeta) o existe el nombre anterior `WidgetsWindows`, lo actualiza.
- Cada minuto revisa si cambió el día y avisa a los widgets, por ejemplo para recalcular los días al feriado. Así también se entera al volver de una suspensión.

### Limitaciones

- Pensado para la barra de tareas **abajo** y en el **monitor principal**.
- Si se cambia la escala de pantalla, hay que reiniciar el programa. El tema claro/oscuro, en cambio, se aplica solo al momento.
- Las versiones anteriores del widget del dólar en `widgets/dolar/legacy/` son programas aparte y no se integran con Mate. En el repositorio está solo su código: los `.exe` se generan con el `build.ps1` de cada una.
