# Accesibilidad — contraste y foco

Última revisión automática: **5 de diciembre de 2026**, sobre la paleta slate +
teal. Los ratios se calculan con luminancia relativa WCAG 2.1. El umbral es
**4.5:1** para texto normal y **3:1** para foco, controles e indicadores no
textuales esenciales.

Estas pruebas verifican los tokens; no sustituyen la revisión de la interfaz
renderizada ni constituyen una certificación WCAG completa.

## Una sola fuente para el tema

`src/lib/tokens.css` define los colores, superficies, estados, overlays,
sombras, foco, aliases shadcn/Tailwind y series de gráficas. `ui.css` y los
componentes consumen esos tokens; no mantienen una segunda paleta.

Se conservan dos roles distintos del acento:

- `--accent`: texto, enlaces, iconos, selección y foco.
- `--accent-solid` / `--accent-solid-hover`: rellenos con texto
  `--accent-foreground` blanco.

Las variantes `link` de Button y Badge usan `--accent`, no el color oscuro de
relleno primario. Los estados de badges usan su par `--<estado>` /
`--<estado>-subtle`. Chart.js, el árbol y WebGL resuelven los colores del tema
activo mediante las utilidades de `src/lib/theme.ts`.

## Ratios actuales

Para texto y acento, la tabla muestra el **mínimo** entre `--bg-deep`,
`--bg-card`, `--bg-hover` y `--bg-sidebar`. `--bg-input` coincide con el fondo
general o la tarjeta según el tema.

| Par                                                    | Dark      | Light     | Umbral |
| ------------------------------------------------------ | --------- | --------- | ------ |
| `--text` sobre superficies base (mínimo)               | 13.36     | 13.83     | 4.5    |
| `--text-secondary` sobre superficies base (mínimo)     | 9.10      | 6.75      | 4.5    |
| `--text-muted` sobre superficies base (mínimo)         | 6.12      | 4.61      | 4.5    |
| `--accent` sobre superficies base (mínimo)             | 9.89      | 4.63      | 4.5    |
| `--accent` sobre `--accent-subtle`                     | 8.21      | 4.56      | 4.5    |
| `--text` sobre `--accent-subtle`                       | 11.08     | 13.62     | 4.5    |
| Blanco sobre `--accent-solid`                          | 5.47      | 5.47      | 4.5    |
| Blanco sobre `--accent-solid-hover`                    | 7.58      | 7.58      | 4.5    |
| Texto de estado sobre su superficie `*-subtle` (rango) | 7.46–8.78 | 4.68–6.10 | 4.5    |
| `--border` sobre fondos de controles (mínimo)          | 3.58      | 3.84      | 3.0    |
| `--border-strong` sobre fondos de controles (mínimo)   | 4.31      | 6.75      | 3.0    |
| `--border-focus` sobre fondos de controles (mínimo)    | 9.89      | 4.63      | 3.0    |

Detalle de texto sobre superficies de estado:

| Estado  | Dark | Light |
| ------- | ---- | ----- |
| success | 8.74 | 4.68  |
| warning | 8.78 | 6.10  |
| danger  | 7.48 | 5.21  |
| info    | 7.85 | 5.08  |
| purple  | 7.46 | 5.98  |

Reproducir:

```bash
bun run test -- src/lib/tokens.test.ts src/lib/theme.test.ts
```

`tokens.test.ts` lee los valores reales y comprueba además:

- variables usadas pero no definidas;
- aliases, densidad y tokens de layout;
- zoom permitido, safe areas, target táctil de 44 px y reduced motion;
- ausencia de literales hex/rgb/rgba fuera de `tokens.css`, salvo las dos
  excepciones explícitas: el fixture de reproducción y el color de informes
  configurable por el usuario en `SettingsModal.svelte`.

`theme.test.ts` comprueba la resolución de variables y la conversión de colores
hex/rgb/rgba para WebGL.

## Foco, teclado y movimiento

- `:focus-visible` global: outline de 2 px con `var(--ring)` y offset de 2 px.
- `.row-focused`: outline de 2 px con offset negativo para no recortarlo en la
  fila enfocada de la tabla.
- Inputs: borde `--border-focus` y ring visible.
- Se mantienen navegación por flechas/Enter en resultados, `aria-current` en
  navegación, targets coarse de 44 px e inputs móviles de 16 px.
- `prefers-reduced-motion` reduce transiciones y desactiva View Transitions.
- No se bloquea el zoom ni se eliminan las safe areas.

La presencia de estas reglas está comprobada estáticamente. Su comportamiento
real con teclado y lector de pantalla requiere validación manual.

## Validación pendiente de la interfaz renderizada

No se han marcado como completadas las siguientes comprobaciones:

- [ ] Shell, launcher, dashboard, resultados, SEO, inspector, extracción,
      ajustes y diálogos en light/dark/system.
- [ ] Desktop 1280/1440 px, tablet 768 px y móvil 360/390 px; portrait y
      landscape.
- [ ] Zoom 200%, contenido largo, tablas con scroll y foco sin recortes en
      sidebar, tablas, inspector y drawers.
- [ ] Recorrido completo solo con teclado; foco al abrir/cerrar diálogos;
      activación con Enter/Espacio y estados disabled.
- [ ] Reduced motion, safe areas, notch/home indicator y navegación inferior en
      un dispositivo físico.
- [ ] Gráficas, canvas/WebGL y cambio de tema en ejecución; estados comprensibles
      sin depender únicamente del color.
- [ ] Auditoría con lector de pantalla y anuncios `aria-live` de progreso.

Los problemas heredados de anuncios de progreso y revisión por vista permanecen
abiertos hasta ejecutar esa validación; el contraste de los tokens no los
cierra automáticamente.
