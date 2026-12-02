# Widget: Feriados

Días que faltan para el próximo feriado en Argentina, dentro de [Mate](../../README.md).

- **En la barra:** rota entre:
  - **«Próx. feriado / en N días»**. El día anterior dice "mañana" y el mismo día "¡Hoy!", los dos en ámbar.
  - **La fecha y el nombre del feriado**, por ejemplo «lun 07/12 / Puente turístico…».
- **En el panel:** los próximos 8 feriados, con fecha, día de la semana, nombre y días que faltan. Arriba de cada grupo marca los **fines de semana largos**, es decir 3 o más días seguidos entre feriados y fin de semana: «Fin de semana largo: sáb 05/12 al mar 08/12 (4 días)».
- **Opciones:**
  - **Puentes:** Incluir (por defecto) / Ocultar.
  - **Rotar cada** 3 / 5 / 10 / 30 s.

Los **días puente** son no laborables: aplican a la administración pública, y en el sector privado los decide cada empleador. En el panel aparecen en gris.

## Fuente de datos

[ArgentinaDatos](https://argentinadatos.com/docs/operations/get-feriados.html), de **[Enzo Notario](https://github.com/enzonotario)**:

```
GET https://api.argentinadatos.com/v1/feriados/{año}
→ [{ "fecha": "2026-12-08", "tipo": "inamovible", "nombre": "Día de la Inmaculada Concepción de María" }, ...]
```

Los valores de `tipo` son `inamovible`, `trasladable` y `puente`.

- Pide el **año actual y el siguiente**. Así, en diciembre ya muestra los feriados de enero.
- Actualiza al iniciar y **una vez por día**, al cambiar la fecha.
- Guarda las respuestas en `cache/feriados-{año}.json`. Sin conexión sigue funcionando con esos datos, muestra "caché" en el estado y reintenta cada 15 minutos.
- Si el año siguiente todavía no está publicado, lo ignora.

## Configuración (`widgets.json` → `"feriados"`)

| Clave | Por defecto | Qué es |
|---|---|---|
| `Puentes` | `true` | Incluir los días puente |
| `RotateSeconds` | 5 | Cada cuánto rota la barra |
