# ADR-0002 — Renderer del informe PDF: HTML → PDF con Chrome headless

- **Estado:** Aceptado (provisional, reversible; verificado por spike F0-T02)
- **Fecha:** 2026-12-02
- **Contexto:** rediseño del informe PDF (`TASKS_PDF_REPORT.md`, Fase 0)
- **Decisión relacionada:** F0-T02 (spike), F0-T03 (este ADR), F1–F3 del plan PDF

## Contexto

El generador actual (`src-tauri/src/features/report/pdf.rs`, 1061 líneas,
printpdf 0.8.2) dibuja el PDF a mano: solo 3 bloques (resumen, worklist y
peores URLs) y sin ninguna accesibilidad. El rediseño exige PDF etiquetado
(PDF/UA): estructura H1/H2/H3, P, Table, Figure, L, orden de lectura lógico,
alt text, tablas con cabeceras, idioma en metadatos y bookmarks jerárquicos.

El spike F0-T02 investigó tres enfoques (evidencia en `TASKS_PDF_REPORT.md`):

1. **printpdf 0.8.2 + post-paso con lopdf.** printpdf emite operadores de
   marcado de contenido (`BMC`/`BDC`/`EMC`, `serialize.rs:669-680`) y las
   properties son `Vec<DictItem>` (`ops.rs:374-377`), así que un MCID se
   puede pasar. Pero `PdfDocument` es de alto nivel (`{metadata, resources,
   bookmarks, pages}`, `lib.rs:237-246`) y NO expone el documento lopdf ni
   permite inyectar `StructTreeRoot`, `ParentTree`, `MarkInfo` ni `Lang`.
   lopdf 0.35.0 tampoco tiene helpers de estructura. El post-paso tendría
   que parsear el PDF guardado, asignar MCIDs coherentes por página y
   construir el árbol a mano: 1–2 semanas de trabajo delicado, alto riesgo
   de PDFs inválidos.
2. **HTML → PDF con Chrome headless.** Chrome genera PDF etiquetado por
   defecto (`pdfinfo` informa `Tagged: yes`): el árbol de estructura se
   construye desde el accessibility tree (Chromium
   `printing/common/metafile_utils.cc`, `RecursiveBuildStructureTree`).
   Flags: `--export-tagged-pdf` (etiquetado explícito) y
   `--generate-pdf-document-outline` (bookmarks desde los headings);
   Playwright `page.pdf({tagged: true, outline: true})` usa el mismo
   pipeline. Verificación empírica NO posible en este sandbox (el Chrome
   del entorno está bloqueado por la política Hatch: "WebGL domain policy
   is required for browser startup"); queda pendiente en CI o en la
   máquina de Irving (ver "Verificación" abajo).
3. **krilla** (crate Rust de laurenzv, la misma persona detrás de typst).
   MSRV 1.92 (por debajo del pin 1.94 del repo), tagged PDF y modo validado
   PDF/UA-1 (outline y título obligatorios, ToUnicode,
   `SerializeSettings.enable_tagging`), versión actual 0.8.2. Pero NO hace
   layout: sin text wrapping, tablas, paginación ni headers/footers. Habría
   que reescribir toda la capa de layout a mano sobre primitivas 2D (3–4
   semanas, alto riesgo de regresiones visuales). Licencia por verificar
   antes de adoptar (debe estar en la allow-list de `deny.toml`).

## Decisión

**Renderer principal: HTML → PDF con el Chrome del sistema
(`--print-to-pdf` + `--export-tagged-pdf` +
`--generate-pdf-document-outline`), con fallback a printpdf (el renderer
actual, sin etiquetado) cuando no haya Chrome disponible.**

El informe se genera como HTML semántico (`<h1>`/`<h2>`, `<table>` con
`<th>`, `<figure>` con `alt`, `<ul>`/`<li>`, `lang` del documento) + CSS de
impresión (`@page` A4, márgenes, cabeceras repetidas, saltos de página) y
Chrome produce el PDF etiquetado. Los datos siguen viniendo de `ReportData`
(que se amplía en F2 con enlaces, CWV, schema y seguridad); solo cambia la
última milla (HTML → PDF en vez de dibujo manual).

El `pdf.rs` actual se conserva como fallback: si `find_chrome()` no
encuentra navegador, la exportación sigue funcionando con el PDF actual
(degradado documentado: sin etiquetado, con una nota en el diálogo).

## Consecuencias

- **A favor:** PDF/UA real sin reescribir un motor de layout ni construir
  un árbol de estructura a mano; outline gratis desde los headings;
  layout con CSS (paginación, tablas, `@page`); el repo ya localiza el
  Chrome del sistema (`find_chrome()` en `crawler/screenshot.rs`) y ya
  lanza Chrome por proceso (`ChromiumFetcher`), así que el patrón existe.
- **En contra:** la exportación pasa a depender de Chrome (hoy funciona
  sin él); el control de píxeles es menor que dibujando a mano; el HTML +
  CSS de impresión es una pieza nueva a mantener; los niveles H1/H2/H3 en
  el PDF de Chrome tienen un TODO abierto en Chromium (crbug 1039816) —
  hay que verificar que la versión de Chrome objetivo los distingue.
- **Nuevas piezas (F1):** template HTML + CSS print en
  `src-tauri/src/features/report/` (o `assets/report/`), módulo
  `chrome_pdf.rs` que lanza Chrome (mismo patrón que `ChromiumFetcher`:
  timeout, `--headless --disable-gpu --no-sandbox
  --disable-dev-shm-usage`, salida a archivo temporal), y `ReportData` →
  HTML. `commands.rs` elige renderer según haya Chrome o no.
- **Lo que NO cambia:** `ReportData` como fuente de datos, `ReportOptions`
  (`locale` + issues localizadas), la marca blanca (agencia, color, logo),
  el diálogo de exportación (se amplía en F4, no se reescribe).

## Verificación (puerta de entrada a F1)

Antes de construir nada de F1, generar el PDF de prueba (el HTML del spike,
`~/workspace/.tmp/spike-pdf/report.html`, o su equivalente en el repo) con
un Chrome real — en CI (los runners ubuntu/macOS traen Chrome) o en la
máquina de Irving — y comprobar: `Tagged: yes`, presencia de
`StructTreeRoot`/`MarkInfo`/`Lang`, outline con las secciones, y niveles
H1/H2 distinguidos. Si el etiquetado de Chrome no pasa esa verificación,
se re-evalúa la opción (c) krilla antes de seguir.

## Alternativas descartadas

- **(a) printpdf + post-paso lopdf:** descartada por coste y fragilidad
  (construir el árbol de estructura a mano, sin helpers, con riesgo de
  PDFs inválidos). Se reconsidera solo si (b) falla la verificación y (c)
  no es viable.
- **(c) krilla:** descartada por ahora por el rewrite completo del layout
  que exige. Queda como segunda opción si (b) falla.
