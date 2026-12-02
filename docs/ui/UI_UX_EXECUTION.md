# Ejecución UI/UX — Open Crawler

Documento de trabajo vivo. Guarda el análisis del repo, las decisiones, el backlog
y el estado de cada tarea para poder retomar el trabajo en cualquier sesión.

- **Rama:** `main`
- **Base:** v1.0.1
- **Alcance:** refactor de navegación (sidebar), maestro–detalle, wizard de crawl,
  "Problemas" en dos columnas, sistema de tokens/densidad y accesibilidad.
- **Regla:** cada tarea deja el repo funcional (`bun run check`, `bun run lint`,
  `bun run test`, `bun run build`, `cargo test --lib` si se toca Rust).

---

## 1. Análisis del repo (hecho)

### 1.1 Rutas y vistas

La app **no tiene router**. Solo `src/routes/+page.svelte`, `+layout.svelte`,
`+layout.ts` y `src/routes/repro/+page.svelte`. Las "vistas" son tabs de un store.

| Ruta                 | Vista lógica                  | Implementación                                                              |
| -------------------- | ----------------------------- | --------------------------------------------------------------------------- |
| `/` (sin `?project`) | Launcher de proyectos         | `features/project/ProjectLauncher.svelte`                                   |
| `/?project=<id>`     | Ventana de proyecto (desktop) | `+page.svelte` + `setAppShell(projectId)`                                   |
| `/` en móvil         | App de ventana única          | `mobileUA` en `+page.svelte`                                                |
| `/repro`             | Página de experimento         | `src/routes/repro/+page.svelte`                                             |
| tab `results`        | Tabla de resultados           | `features/results/ResultsView.svelte` + `ResultsTable.svelte`               |
| tab `overview`       | Resumen (KPIs + gráficas)     | `features/dashboard/Dashboard.svelte`                                       |
| tab `dashboard`      | Problemas (grid de tipos)     | `features/semantic/SemanticDashboard.svelte`                                |
| tab `site_tree`      | Árbol                         | `features/site-tree/SiteTree.svelte` (1 040 l.)                             |
| tab `comparator`     | Comparador                    | `features/comparator/Comparador.svelte`                                     |
| tab `duplicates`     | Duplicados                    | `features/duplicates/Duplicates.svelte`                                     |
| tab `keywords`       | Keywords                      | `features/keywords/Keywords.svelte`                                         |
| tab `schedule`       | Crawls programados            | `features/schedule/SchedulePanel.svelte`                                    |
| tab `seo`            | Auditoría SEO                 | `features/seo/SiteSeoPanel.svelte` (1 037 l.)                               |
| tab `links`          | Enlaces                       | `features/links/LinkAnalysisPanel.svelte`                                   |
| tab `extraction`     | Extracción                    | `features/extraction/ExtractionPanel.svelte`                                |
| modal                | Ajustes                       | `features/settings/SettingsModal.svelte`                                    |
| overlay              | Inspector                     | `features/page-detail/PageDetailPanel.svelte` (2 080 l., `position: fixed`) |

### 1.2 Componentes del plan vs. realidad

| Plan           | Estado                                            | Evidencia                             |
| -------------- | ------------------------------------------------- | ------------------------------------- |
| AppShell       | ❌ No existe. `AppShell` es el **tipo del store** | `src/lib/app.svelte.ts`               |
| Sidebar        | ❌ Navegación = `Tabs.Root` horizontal            | `ResultsView.svelte`, `tabs.ts`       |
| KpiCard        | ❌ `.stat-card` ad-hoc ×8                         | `Dashboard.svelte:107-143`            |
| DataTable      | ⚠️ Grid de `<div>` específico                     | `ResultsTable.svelte`                 |
| InspectorPanel | ⚠️ `PageDetailPanel` full-screen                  | `PageDetailPanel.svelte:1269`         |
| FilterDrawer   | ❌ Popover de chips                               | `FilterBar.svelte`                    |
| CrawlProgress  | ✅ Existe y escucha eventos                       | `CrawlProgress.svelte`                |
| EmptyState     | ❌ Inline                                         | `+page.svelte`, `ResultsTable.svelte` |
| Wizard         | ❌ Formulario único con `<details>`               | `CrawlControls.svelte:243`            |
| Sheet          | ❌ No instalado (bits-ui Dialog sí)               | `ui/dialog`                           |
| Virtualización | ❌ Innecesaria (paginación de servidor 25–200)    | `app.svelte.ts`, `ResultsView.svelte` |

### 1.3 Tokens

- `src/lib/tokens.css` (320 l.): **1 estilo** (flat + utilidades neumórficas en
  `ui.css`), **2 temas** (`dark`, `light`) + `system` por media query.
- 112 variables definidas; 92 usadas.
- Huecos detectados: `--text-primary` (×2), `--border-strong`, `--surface-blur`
  (×5), `--bg`, `--bg-background`, `--accent-foreground`. Inline legítimas:
  `--ring-size`, `--score-color`, `--seo-color`, `--tree-depth`.
- Densidad: `data-density` en `+layout.svelte`; solo afecta a `<table>`,
  `.tree-row` y `.card` → **la tabla principal es grid de divs y no cambia**.
- `--sidebar-width` existe (300/320 px) pero **no se usa**.

### 1.4 Crawl / resultados parciales

- Eventos Tauri en `app.svelte.ts:470-545`: `crawl-started`, `crawl-progress`,
  `crawl-batch`, `crawl-complete`, `crawl-error`, `crawl-stopped`,
  `sitemap-discovered`.
- `crawl-batch` → `scheduleResultsRefresh()` (debounce 1 s) → `loadResults(..., {silent:true})`:
  **los resultados parciales ya funcionan**.
- `CrawlProgress.svelte` escucha `crawl-progress` por su cuenta para no
  re-renderizar la tabla.
- `aria-live`: solo en `ExportProgressBar.svelte:14` (falta en crawl).

### 1.5 Filtros

- `FilterState`: `statusCodes[]`, `severities[]`, `depth`, `missingTitle`,
  `duplicateTitle`, `noindexOnly`, `is404`, `issueType`.
- Backend `get_results` ya filtra por todos (incluido `semantic_issue_type` vía
  `page_issues`): **no hace falta Rust nuevo**.
- Navegación persistida en `localStorage` (`oc-nav:<projectId>`), historial de 50.
  `buildLink`/`parseLink` existen pero **no se usan** (sin router).
- Filtros **no** están en la URL.

### 1.6 Dependencias

- ✅ `bits-ui`, `shadcn-svelte` (20 componentes), `chart.js`, `tailwindcss 4`,
  `paraglide` (741 claves en `en.json`), `vitest` (4 tests, sin tests de componente).
- ❌ `tanstack-table`, virtualizadores, testing-library, `axe-core`, `playwright`.
  **Regla:** no añadirlos sin justificación; Sheet se construye sobre bits-ui.

### 1.7 Riesgos de regresión

| Archivo                                  | Riesgo                                                            |
| ---------------------------------------- | ----------------------------------------------------------------- |
| `src/routes/+page.svelte`                | Alto — compone todo (header, crawl, resultados, modales, splash)  |
| `ResultsView.svelte`                     | Alto — tabs + toolbar + filtros + tabla + paginación + keep-alive |
| `PageDetailPanel.svelte`                 | Muy alto — 2 080 l., full-screen, tabs internos                   |
| `tabs.ts` / `shortcuts.ts`               | Medio — `TAB_IDS` y atajos `g+tecla`                              |
| `navigation.svelte.ts`                   | Medio — persistencia de contexto                                  |
| `SiteTree.svelte`, `SiteSeoPanel.svelte` | Medio — ~1 000 l. cada uno                                        |

---

## 2. Decisiones y conflictos plan ↔ código

| ID  | Conflicto                                                                      | Decisión                                                                                                             | Estado                   |
| --- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------- | ------------------------ |
| C1  | Plan: "5 estilos × 2–3 temas". Real: 1 estilo, 2 temas + system                | Congelar **1 estilo × 2 temas × 2 densidades**; tokens agnósticos de estilo. Ver `docs/adr/0001-estilos-visuales.md` | Provisional (reversible) |
| C2  | Sidebar omite `seo`, `links`, `extraction`, `schedule`; "Exportar" no es vista | ANALIZAR incluye SEO, Enlaces, Extracción; AVANZADO incluye Comparar y Programados; Exportar = acción                | Pendiente confirmar      |
| C3  | No hay router ni pestañas de primer nivel                                      | Trabajo en `tabs.ts` + `navigation.svelte.ts` + `ResultsView.svelte`                                                 | Aceptado                 |
| C4  | No hay Sheet                                                                   | Crear `ui/sheet` sobre `bits-ui` (0 deps nuevas)                                                                     | Aceptado                 |
| C5  | Densidad ya existe pero no cubre la tabla                                      | Completar, no crear                                                                                                  | Aceptado                 |
| C6  | `AppShell` ya es un tipo del store                                             | El componente se llamará **AppFrame**                                                                                | Aceptado                 |
| C7  | "DataTable virtualizada"                                                       | No virtualizar (paginación de servidor); `DataTable` reutilizable                                                    | Aceptado                 |
| C8  | Inspector al 30 % vs panel full-screen                                         | Prop `variant: 'panel' \| 'full'`; mantener acceso a pantalla completa                                               | Aceptado                 |

---

## 3. Backlog y estado

Estados: ⬜ pendiente · 🟨 en curso · ✅ hecho · ⏸️ bloqueado · 🔍 spike

### Fase 1 — Tokens (`design-system`)

| ID     | Tarea                                   | Est.    | Estado        |
| ------ | --------------------------------------- | ------- | ------------- |
| UI-005 | ADR: destino del sistema de estilos     | 0,5–1 d | ✅ (ADR-0001) |
| UI-001 | Cerrar huecos y duplicaciones de tokens | 1–2 d   | ✅            |
| UI-002 | Contrato de tokens + test de paridad    | 1–2 d   | ✅            |
| UI-003 | Densidad real en tabla e inspector      | 1–1,5 d | ✅            |
| UI-004 | Tokens de layout + contraste AA         | 1–2 d   | ✅            |

### Fase 2 — AppFrame y navegación

| ID     | Tarea                              | Est.    | Estado |
| ------ | ---------------------------------- | ------- | ------ |
| UI-010 | Crear AppFrame (shell)             | 2–3 d   | ⬜     |
| UI-011 | Sidebar primaria con 4 zonas       | 2–3 d   | ⬜     |
| UI-012 | Migrar navegación a sidebar        | 2–3 d   | ⬜     |
| UI-013 | Sidebar colapsable (rail)          | 1–1,5 d | ⬜     |
| UI-014 | i18n de navegación + paridad       | 0,5–1 d | ⬜     |
| UI-015 | Subnavegación de análisis profundo | 1–2 d   | ⬜     |

### Fase 3 — Maestro–detalle

| ID     | Tarea                                 | Est.      | Estado |
| ------ | ------------------------------------- | --------- | ------ |
| UI-020 | Split 65/30 en Resultados             | 2–3 d     | ⬜     |
| UI-021 | `PageDetailPanel` variante panel      | 3–5 d     | ⬜     |
| UI-022 | Componente Sheet (bottom/right)       | 1,5–2,5 d | ⬜     |
| UI-023 | Selección fila ↔ inspector (teclado)  | 1–2 d     | ⬜     |
| UI-024 | Persistencia del split + estado vacío | 1–1,5 d   | ⬜     |
| UI-025 | Aislar refresco en vivo del inspector | 1–2 d     | ⬜     |

### Fase 4 — Wizard de crawl

| ID     | Tarea                                    | Est.      | Estado |
| ------ | ---------------------------------------- | --------- | ------ |
| UI-030 | `CrawlWizard` 3 pasos                    | 2–3 d     | ⬜     |
| UI-031 | Presets de crawl                         | 1,5–2,5 d | ⬜     |
| UI-032 | Paso 2: avanzado colapsado               | 1–1,5 d   | ⬜     |
| UI-033 | Paso 3: progreso + parciales + aria-live | 2–3 d     | ⬜     |
| UI-034 | Validación por paso + teclado            | 1–2 d     | ⬜     |
| UI-035 | Ajustes: interfaz vs defaults de crawl   | 1–2 d     | ⬜     |

### Fase 5 — Problemas, responsive y componentes base

| ID     | Tarea                                    | Est.    | Estado |
| ------ | ---------------------------------------- | ------- | ------ |
| UI-040 | Problemas en dos columnas + severidad    | 2–3 d   | ⬜     |
| UI-041 | KpiCard reutilizable                     | 1–1,5 d | ⬜     |
| UI-042 | DataTable reutilizable (sin virtualizar) | 3–5 d   | ⬜     |
| UI-043 | FilterDrawer + chips de resumen          | 2–3 d   | ⬜     |
| UI-044 | EmptyState unificado                     | 1 d     | ⬜     |
| UI-045 | Responsive global (3 breakpoints)        | 2–3 d   | ⬜     |
| UI-046 | Densidad en componentes nuevos           | 0,5–1 d | ⬜     |

### Fase 6 — Calidad

| ID     | Tarea                     | Est.  | Estado |
| ------ | ------------------------- | ----- | ------ |
| UI-050 | Tests unitarios de UI     | 1–2 d | ⬜     |
| UI-051 | Auditoría a11y AA         | 1–2 d | ⬜     |
| UI-052 | Spike de regresión visual | 1–2 d | ⬜     |
| UI-053 | Documentación y changelog | 1 d   | ⬜     |

---

## 4. Orden de ejecución

Camino crítico:

`UI-005 → UI-001 → UI-004 → UI-010 → UI-011 → UI-012 → UI-020 → UI-021 → UI-022 → UI-045 → UI-051 → UI-053`

Paralelización (2 devs):

- **Dev A (shell):** UI-001, UI-002, UI-004, UI-010 → UI-013, UI-015, UI-020, UI-021, UI-023, UI-025, UI-042, UI-045.
- **Dev B (contenido):** UI-003, UI-041, UI-044, UI-022, UI-043, UI-030 → UI-034, UI-035, UI-040, UI-046, UI-050, UI-052.

Hitos demo-ables: H1 tokens → H2 sidebar → H3 split+inspector → H4 wizard →
H5 problemas/responsive → H6 a11y/docs.

---

## 5. Bitácora

### Sesión 2026-12-02

- Análisis del repo completado (rutas, componentes, tokens, crawl, filtros, deps,
  riesgos).
- Creado este documento + `docs/adr/0001-estilos-visuales.md` +
  `docs/ui/ACCESSIBILITY.md`.
- Fase 1 completada (UI-001..UI-004):
  - `tokens.css`: nuevos `--text-primary`, `--accent-foreground`,
    `--accent-solid`/`--accent-solid-hover`, `--border-strong`,
    `--surface-blur: none`; `--text-muted` corregido a AA (#9096a0 dark /
    #666e79 light); `--accent` pasa a rol texto AA y `--primary` mapea a
    `--accent-solid` para botones con texto blanco.
  - Eliminado el bloque muerto `[data-theme='system']` (65 líneas):
    `resolveTheme()` siempre resuelve a `dark`/`light`.
  - Tokens de layout/densidad: `--sidebar-width-rail|normal|wide`,
    `--inspector-width`, `--inspector-min-width`, `--row-height`,
    `--header-height`, `--panel-padding` (+ variantes compactas).
  - `app.css`: `html[data-density='compact']` sobreescribe los tokens de
    densidad; la tabla (grid de divs) ya cambia de alto.
  - `ResultsTable.svelte`: cabecera/filas usan `--header-height`/`--row-height`.
    `PageDetailPanel.svelte`: `.fullpage-body` usa `--panel-padding`.
  - `LinkAnalysisPanel.svelte` y `CrawlControls.svelte`: `var(--bg)` y
    `var(--bg-background)` → `var(--bg-input)`.
  - `src/lib/tokens.test.ts` (UI-002): contrato de tokens (0 `var()` sin
    definir), tokens de layout/densidad, ratio AA de los pares texto/fondo en
    ambos temas y ausencia del bloque `system`. Verificado que falla al añadir
    una variable fantasma.
  - `pretest` compila paraglide en modo standalone: `bun run test` ya no
    depende de si el último comando fue `build`/`dev` (el plugin Vite genera
    módulos virtuales que vitest en node no resuelve).
  - Gate completo en verde: `bun run test` (39), `bun run check` (0/0),
    `bun run lint`, `bun run format:check`, `bun run build`.
- UI-010 completada: `src/lib/components/layout/AppFrame.svelte` con snippets
  `header` / `sidebar` / `overlays` + `children` y `collapsed` para el rail.
  `+page.svelte` compone con `AppFrame` (launcher sigue sin montarlo); estilos
  de layout movidos al componente. Sin sidebar el resultado visual es idéntico.
  `PageDetailPanel` y `Splash` pasan al snippet `overlays` (siguen lazy).
- UI-044 completada: `src/lib/components/EmptyState.svelte` (icono opcional,
  título, descripción, snippet de acción, variante `compact`). Sustituye los
  estados vacíos inline de `ResultsTable` (sin resultados / sin coincidencias),
  `+page.svelte` (sin proyecto), `SemanticDashboard` (sin issues),
  `Duplicates` y `Keywords`.
- UI-041 completada: `src/lib/components/KpiCard.svelte` (label, value, tone
  default/warning/danger/success, `href` opcional, `hint`). `Dashboard.svelte`
  usa las 9 tarjetas con paridad visual y padding reducido en densidad compacta.
- UI-022 completada: `src/lib/components/ui/sheet/` (Root, Content con
  `side: 'right' | 'bottom'`, Overlay, Header, Footer, Title, Description,
  Close). Construido sobre `bits-ui` Dialog: foco atrapado, Esc y retorno de
  foco gratis; 0 dependencias nuevas. Bottom respeta
  `env(safe-area-inset-bottom)` y `max-h-[90dvh]`.

<!-- Añadir nuevas entradas al final con fecha y resumen de lo hecho/pendiente. -->
