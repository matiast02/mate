# Dólar widget (versiones anteriores)

> **Versiones anteriores, sueltas.** La versión actual del widget del dólar es parte de [Mate](../../../README.md) (`Mate.exe`). Estas versiones siguen funcionando solas como alternativa, pero no conviene usarlas a la vez que Mate, porque se superponen en la barra. Las instrucciones de inicio con Windows de más abajo ya no están configuradas: ahora arranca `Mate.exe`. Además, `rust/` ahora se llama `rust-standalone/`.

Widget para la barra de tareas de Windows que muestra la cotización del dólar en Argentina, usando [DolarApi](https://dolarapi.com/docs/argentina/) y [ArgentinaDatos](https://argentinadatos.com), dos APIs de **[Enzo Notario](https://github.com/enzonotario)**.

- En la barra rota entre **Oficial**, **Blue** y **MEP** (precio de venta).
- Muestra la **tendencia** contra el cierre del día hábil anterior: **▲ rojo** si sube, **▼ verde** si baja, **=** gris si no cambió.
- Con un click se abre un panel con todas las cotizaciones (compra, venta y variación %): Oficial, Blue, MEP, CCL, Cripto y Tarjeta.
- Desde ese panel se elige cada cuánto rota la barra y cada cuánto se actualizan los precios.

## Versiones

Hay tres implementaciones con el mismo comportamiento. Comparten `config.json` y no pueden correr dos a la vez; si ya hay una abierta, la otra no arranca. Las versiones de PowerShell no comparten este control.

| Versión | Archivo | RAM (Administrador de tareas) | Memoria reservada | Requiere |
|---|---|---|---|---|
| **Rust (recomendada)** | `DolarWidgetRs.exe` | **~4 MB** | **~6 MB** | Nada (el `.exe` es autónomo, 349 KB) |
| C# / WPF | `DolarWidget.exe` | ~6 MB | ~53 MB | .NET Framework 4.8 (viene con Windows) |
| PowerShell | `iniciar.vbs` → `dolar-widget.ps1` | ~140 MB | ~140 MB | Nada. **No tiene tendencia.** |

CPU: menos de 0,05 % en las tres.

## Archivos

| Archivo | Para qué sirve |
|---|---|
| `DolarWidgetRs.exe` | Versión Rust compilada. |
| `rust/` | Código fuente Rust (`src/main.rs`, `gfx.rs`, `net.rs`, `util.rs`) y `build.ps1`. |
| `DolarWidget.exe` | Versión C# compilada. |
| `DolarWidget.cs`, `build.ps1`, `DolarWidget.exe.config` | Código, script de compilación y ajustes de memoria de la versión C#. El `.config` tiene que estar al lado del `.exe`. |
| `dolar-widget.ps1`, `iniciar.vbs` | Versión PowerShell; `iniciar.vbs` la abre sin ventana de consola. |
| `config.json` | Configuración guardada (posición, intervalos). Se crea sola. Si se borra, vuelven los valores por defecto. |

## Uso

**Abrir:** doble clic en `DolarWidgetRs.exe`, o en `DolarWidget.exe` o `iniciar.vbs` para las alternativas.

| Acción | Resultado |
|---|---|
| Click en el widget de la barra | Abre / cierra el panel de detalle |
| Arrastrar el widget de la barra | Lo mueve horizontalmente (se recuerda la posición) |
| Click derecho en el widget de la barra | Menú: **Actualizar** / **Salir** |
| ✕ o `Esc` en el panel | Cierra el panel (el widget sigue en la barra) |
| Arrastrar el panel | Lo mueve |
| Opciones del panel | **Rotar cada** 3s · 5s · 10s · 30s / **Actualizar cada** 1 · 5 · 15 · 30 min |

Para cerrarlo del todo: click derecho en la barra → **Salir**. No aparece en Alt+Tab ni como ventana en la barra de tareas.

Si no hay conexión, el panel muestra "sin conexion" en rojo y la barra mantiene los últimos precios.

En la versión Rust, el pie del panel indica contra qué cierre se compara ("Var.: contra el cierre del 01/12"). Las versiones C# y PowerShell lo muestran como tooltip al pasar el mouse.

## Compilar

### Rust

Requiere [rustup](https://rustup.rs) con el toolchain GNU. No hace falta Visual Studio.

```powershell
winget install Rustlang.Rustup --source winget
```
```powershell
rustup default stable-x86_64-pc-windows-gnu
```

Después, desde la carpeta `rust`:

```powershell
.\build.ps1
```

Compila en modo release y copia `DolarWidgetRs.exe` a la carpeta `dolar-widget`. Antes hay que cerrar el widget (click derecho → Salir).

Notas:
- Usa el crate `windows` **0.58** a propósito. Las versiones más nuevas necesitan `dlltool` y un ensamblador (`as.exe`) de MinGW, que el toolchain GNU liviano no trae completo. La 0.58 incluye sus propias bibliotecas de importación.
- La carpeta `rust/target` (~200 MB) es caché de compilación. Se puede borrar con `cargo clean`; la próxima compilación tarda un poco más.

### C#

```powershell
.\build.ps1
```

Usa el compilador de C# que trae Windows (.NET Framework 4.x).

## Arranque automático con Windows

Se hace con un acceso directo en la carpeta de inicio, que hoy apunta a la versión Rust:

```
%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Dolar widget.lnk  →  <ruta>\dolar-widget\DolarWidgetRs.exe
```

Para crearlo o cambiar de versión, ejecutar desde la carpeta `dolar-widget` (cambiando el `.exe` si hace falta):

```powershell
$sc = (New-Object -ComObject WScript.Shell).CreateShortcut("$([Environment]::GetFolderPath('Startup'))\Dolar widget.lnk")
$sc.TargetPath = "$PWD\DolarWidgetRs.exe"
$sc.WorkingDirectory = "$PWD"
$sc.Save()
```

Para quitarlo:

```powershell
Remove-Item "$([Environment]::GetFolderPath('Startup'))\Dolar widget.lnk"
```

También se puede desactivar desde el Administrador de tareas → Aplicaciones de arranque.

> Si se mueve la carpeta `dolar-widget`, hay que volver a crear el acceso directo.

## Personalización

**Rust** (`rust/src/main.rs`, después recompilar):

| Constante | Qué controla |
|---|---|
| `ROT` | Cotizaciones que rotan en la barra (`casa` → etiqueta). |
| `DET` | Cotizaciones del panel de detalle. |
| `ROTATE_OPTIONS`, `REFRESH_OPTIONS` | Opciones de intervalo del panel. |
| `BAR_W` | Ancho del widget en la barra. |

**C#** (`DolarWidget.cs`): `RotKeys`/`RotNames`, `DetKeys`/`DetNames`, `RotateOptions`, `RefreshOptions`.

**PowerShell** (`dolar-widget.ps1`): `$Rotan`, `$Casas`, `$RotateOptions`, `$RefreshOptions`.

Valores de `casa` disponibles en la API: `oficial`, `blue`, `bolsa` (MEP), `contadoconliqui` (CCL), `mayorista`, `cripto`, `tarjeta`.

### config.json

```json
{
  "BarLeft": 2250,
  "RotateSeconds": 4,
  "RefreshMinutes": 5
}
```

`BarLeft` es la posición horizontal del widget en la barra, en píxeles lógicos (sin escalar por DPI). Si no existe, se usan 4 s de rotación y 5 min de actualización.

## Cómo funciona

- **Precios:** consulta `GET https://dolarapi.com/v1/dolares` al iniciar y después según el intervalo elegido, en segundo plano.
- **Tendencia:** una vez por día busca el cierre anterior de cada cotización en [ArgentinaDatos](https://argentinadatos.com) (`GET https://api.argentinadatos.com/v1/cotizaciones/dolares/{casa}/{yyyy}/{mm}/{dd}`, del mismo autor que DolarApi). Empieza por ayer y retrocede hasta 7 días por fines de semana y feriados. Compara el precio de **venta** actual contra ese cierre. Si ArgentinaDatos no responde, no muestra flecha y se reintenta en la próxima actualización.
- **Por qué está encima de la barra:** Windows 11 no permite que otros programas dibujen dentro de la barra de tareas. Por eso el widget es una ventana sin bordes, transparente y siempre visible, ubicada **encima** de la barra. Cada segundo se vuelve a poner adelante, porque la barra la tapa al hacerle click.
- **Versión Rust:**
  - Usa solo APIs de Windows: WinHTTP para las descargas (sin OpenSSL), Direct2D y DirectWrite **por software** para dibujar, y ventanas *layered* con transparencia por píxel (`UpdateLayeredWindow`).
  - Soporta DPI por monitor y ubica el widget según la posición real de la barra (`SHAppBarMessage`).
- **Versión C#:** WPF con dibujo por software y GC no concurrente para reducir memoria.

## Limitaciones

- Pensado para la barra de tareas **abajo** y en el **monitor principal**.
- Si se cambia el tema claro/oscuro, hay que reiniciar el widget para que tome los colores nuevos.
- Si se cambia la resolución o la escala, puede hacer falta volver a acomodarlo arrastrándolo.
- La versión PowerShell no tiene tendencia.
- El menú del click derecho de la versión Rust usa el estilo clásico de Windows.
- `DolarWidget.cs` tiene caracteres no ASCII, así que hay que guardarlo en **UTF-8 con BOM** para que `csc` los lea bien.

## Solución de problemas

- **No aparece:** verificar si está corriendo:
  ```powershell
  Get-Process DolarWidgetRs, DolarWidget -ErrorAction SilentlyContinue
  ```
- **No arranca:** puede que otra versión ya esté abierta. Cerrarla con click derecho → Salir.
- **Windows Defender o SmartScreen lo bloquea:** los `.exe` no están firmados. Se puede recompilar o usar otra versión.
- **Quedó en un lugar raro:** borrar `config.json` y reiniciar el widget.
