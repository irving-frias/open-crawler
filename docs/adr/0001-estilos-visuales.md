# ADR-0001 — Sistema de estilos visuales

- **Estado:** Aceptado (provisional, reversible)
- **Fecha:** 2026-12-02
- **Contexto:** plan de mejora UI/UX 2026
- **Decisión relacionada:** UI-005, UI-002, UI-004, UI-045

## Contexto

El plan de UI/UX aprobado asume "5 estilos visuales × 2–3 temas" y pide
"validar cualquier cambio de tokens contra los 5 estilos".

El repositorio **no tiene 5 estilos**. `src/lib/tokens.css` define un único
estilo (flat + elevación sutil, con utilidades neumórficas en `src/lib/ui.css`),
y dos temas (`dark`, `light`) más `system` resuelto por `prefers-color-scheme`.
El sistema de 5 estilos (Classic / Neumorph / Clay / Glass / Brutalism) se
eliminó en el commit `52945f7` ("feat: project launcher with per-project
windows, border/theme refactor").

Además ya existe una dimensión de densidad (`comfortable` / `compact`) en
`src/lib/theme.ts`, `+layout.svelte` y `SettingsModal.svelte`, aunque su
aplicación es parcial (no cubre la tabla principal).

## Decisión

Se congela el contrato visual en:

**1 estilo × 2 temas × 2 densidades**

- Estilo: único (flat + elevación sutil). Los nombres de tokens son
  agnósticos de estilo para permitir añadir variantes en el futuro sin
  renombrar nada.
- Temas: `dark`, `light` y `system` (alias de los dos primeros).
- Densidades: `comfortable`, `compact`.

Los tokens se organizan en 6 grupos semánticos:

1. Superficies: `--bg-deep`, `--bg-card`, `--bg-hover`, `--bg-input`, `--bg-sidebar`.
2. Bordes: `--border`, `--border-muted`, `--border-strong`, `--border-focus`.
3. Texto: `--text`, `--text-primary` (alias), `--text-secondary`, `--text-muted`,
   `--text-inverse`.
4. Acento: `--accent` (texto/links, AA), `--accent-solid` (rellenos con texto
   blanco), `--accent-hover`, `--accent-subtle`, `--accent-gradient`.
5. Estado: `--success`, `--warning`, `--danger`, `--info`, `--purple` (+ `-subtle`).
6. Layout/densidad: `--sidebar-width-*`, `--inspector-width`, `--row-height`,
   `--header-height`, `--space-*`, `--radius-*`, `--text-*`, `--z-*`.

## Consecuencias

### Positivas

- El plan se puede ejecutar sin una fase de rediseño de 8–12 d.
- Un único contrato verificable por test (UI-002): `var(--x)` sin definir rompe CI.
- La densidad y el contraste se pueden medir objetivamente.

### Negativas / riesgos

- Si más adelante se quieren 5 estilos, hay que reintroducir la dimensión
  `data-style` y duplicar el bloque de tokens por estilo. El trabajo hecho
  (aliases, densidades, contraste) se reutiliza.
- `--accent` cambia de valor para cumplir AA (ver `docs/ui/ACCESSIBILITY.md`):
  el relleno de botones primarios pasa a `--accent-solid` para no perder
  contraste con texto blanco.

## Alternativas descartadas

- **Reintroducir los 5 estilos ahora:** +8–12 d y rediseño de componentes;
  no resuelve el objetivo de "reducir tiempo hasta el primer insight".
- **Dejar los tokens como están:** mantiene 6 variables sin definir
  (`--text-primary`, `--border-strong`, `--surface-blur`, `--bg`,
  `--bg-background`, `--accent-foreground`) y textos por debajo de AA.

## Cómo revertir

1. Restaurar los valores originales de `--accent` y `--text-muted` en
   `src/lib/tokens.css`.
2. Volver a mapear `--primary` a `var(--accent)`.
3. Eliminar las entradas de `docs/ui/ACCESSIBILITY.md` afectadas.
