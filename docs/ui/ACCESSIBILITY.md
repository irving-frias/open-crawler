# Accesibilidad — contraste y foco

Evidencia de la auditoría de contraste (UI-004 / UI-051). Ratios calculados con
la fórmula WCAG 2.1 (luminancia relativa). Umbral: **4.5:1** para texto normal,
3:1 para texto grande y elementos no textuales.

## Antes (v1.0.1)

| Tema  | Par                                      | Ratio | Resultado            |
| ----- | ---------------------------------------- | ----- | -------------------- |
| dark  | `--text-muted` sobre `--bg-card`         | 3.35  | ❌ solo texto grande |
| dark  | `--text-muted` sobre `--bg-deep`         | 3.64  | ❌ solo texto grande |
| dark  | blanco sobre `--accent` (botón primario) | 3.66  | ❌                   |
| light | `--text-muted` sobre `--bg-card`         | 2.58  | ❌                   |
| light | `--text-muted` sobre `--bg-deep`         | 2.34  | ❌                   |
| light | `--accent` como texto sobre `--bg-card`  | 4.32  | ❌                   |
| light | blanco sobre `--accent` (botón primario) | 4.32  | ❌                   |

## Después

Se separan dos roles del acento:

- `--accent`: texto, enlaces, bordes, foco, gráficas → cumple AA como texto.
- `--accent-solid`: relleno de botones primarios con texto blanco → cumple AA
  con `--primary-foreground: #ffffff`.

| Tema  | Par                                        | Ratio | Resultado |
| ----- | ------------------------------------------ | ----- | --------- |
| dark  | `--text-muted` (#9096a0) sobre `--bg-card` | 5.61  | ✅        |
| dark  | `--text-muted` sobre `--bg-hover`          | 4.95  | ✅        |
| dark  | `--accent` (#7c8ef0) sobre `--bg-card`     | 5.55  | ✅        |
| dark  | `--accent` sobre `--bg-hover`              | 4.90  | ✅        |
| dark  | blanco sobre `--accent-solid` (#5568d8)    | 4.82  | ✅        |
| light | `--text-muted` (#666e79) sobre `--bg-card` | 5.16  | ✅        |
| light | `--text-muted` sobre `--bg-deep`           | 4.68  | ✅        |
| light | `--accent` (#3b5bdb) sobre `--bg-card`     | 5.67  | ✅        |
| light | `--accent` sobre `--bg-deep`               | 5.14  | ✅        |
| light | blanco sobre `--accent-solid` (#4461cf)    | 5.45  | ✅        |

Reproducir (UI-002): el test `src/lib/tokens.test.ts` lee los valores reales
de `src/lib/tokens.css` y falla si algún par texto/fondo baja de 4.5:1 en
cualquiera de los dos temas.

```bash
bun run test -- src/lib/tokens.test.ts
```

## Foco visible

- Tokens: `--neu-focus` y `--shadow-focus` (ring de 3 px + borde de 1 px).
- Regla global: `.row-focused` (2 px) en tablas; `:focus-visible` en botones y
  enlaces de navegación.
- Pendiente UI-045/UI-051: verificar que el foco no se recorta dentro de
  contenedores con `overflow: hidden` (sidebar, inspector, drawer).

## Estado por vista

| Vista            | Contraste            | Foco visible      | Teclado            | `aria-live`       |
| ---------------- | -------------------- | ----------------- | ------------------ | ----------------- |
| Resultados       | ✅ (tokens)          | ✅ `.row-focused` | ✅ flechas + Enter | n/a               |
| Resumen          | ✅                   | ⬜                | ⬜                 | n/a               |
| Problemas        | ⬜ (rediseño UI-040) | ⬜                | ⬜                 | n/a               |
| Árbol            | ✅ (tokens)          | ⬜                | ⬜                 | n/a               |
| Comparador       | ✅                   | ⬜                | ⬜                 | n/a               |
| Duplicados       | ✅                   | ⬜                | ⬜                 | n/a               |
| Keywords         | ✅                   | ⬜                | ⬜                 | n/a               |
| Crawl (progreso) | ✅                   | n/a               | n/a                | ❌ falta (UI-033) |
| Exportación      | ✅                   | n/a               | n/a                | ✅                |
| Inspector        | ✅                   | ⬜                | ⬜                 | n/a               |
| Wizard           | ⬜ (UI-030)          | ⬜                | ⬜                 | ⬜ (UI-033)       |
