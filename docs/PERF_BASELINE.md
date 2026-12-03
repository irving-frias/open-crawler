# Línea base de rendimiento (T10)

Medición inicial, 2026-11-24. Entorno: VM de trabajo (4 CPU, 8 GB RAM, disco
local), binario release `open-crawler-mcp`, sitios de prueba locales
(generador en `scripts/perf/gen-site.py`, 10k y 100k páginas, servidos con
`python3 -m http.server`). Repetir tras T13/T14/T19 con los mismos comandos.

Objetivo (UI_UX_PLAN §3.6): con 100k URLs, la UI responde en menos de 100 ms
por interacción y el scroll no baja de 60 fps.

## Cómo reproducir

```sh
# 1. Generar el sitio y servirlo
python3 scripts/perf/gen-site.py /tmp/perf-site-10k 10000 8899
cd /tmp/perf-site-10k && python3 -m http.server 8899 --bind 127.0.0.1 &
# 2. Crawlear (config en /tmp: seed_urls, max_depth 30, delay 0)
open-crawler-mcp crawl --config crawl-10k.json --db perf-10k.db
# 3. Consultas calientes (mediana de 3 corridas)
perf-baseline --db perf-10k.db
# 4. Coste JS de la tabla
bun scripts/perf/measure-table-js.ts
```

## B1/B2. Crawl y base de datos

|                                    | 10k URLs                               | 100k URLs                                       |
| ---------------------------------- | -------------------------------------- | ----------------------------------------------- |
| Páginas crawleadas                 | 10 002 (10 000 + índice + 1 404)       | 100 002 (100 000 + índice + 1 404)              |
| Tiempo total (crawl)               | 64,8 s                                 | 2059,9 s (34,3 min)                             |
| Páginas/s                          | ~154                                   | ~48,6                                           |
| Tiempo total del comando           | 327 s (crawl + snapshot + clusters)    | no aplica: proceso matado tras "CRAWL COMPLETE" |
| Tamaño .db                         | 664 498 176 B (~634 MB, ~66 KB/página) | 6 438 391 808 B (~6,0 GiB, ~64 KB/página)       |
| Post-crawl: `compute_seo_clusters` | ~247 s (1 CPU al 83%)                  | 138,6 s con T13 (antes: ~7 h extrapoladas)      |

Hallazgo: tras el crawl, `compute_seo_clusters` (Jaccard cuadrático, T13)
domina el tiempo total a 10k páginas (247 s de 327 s). El sitio sintético es
el peor caso (todas las páginas comparten el mismo vocabulario de ~40
palabras → un solo bucket gigante, 1 cluster con 10 002 páginas), pero el
comportamiento cuadrático es real y es el objetivo de T13. A 100k el
clustering con el código viejo no se deja terminar en la sesión
(extrapolación ~7 h); se mide el crawl y las consultas matando el proceso
tras el "CRAWL COMPLETE".

Interino 100k (19:15 CST): 30 095 páginas en ~13 min (~38 págs/s, frente a
154 págs/s a 10k) — el rendimiento cae a medida que crece la base (1,9 GB).
La caída es en sí un dato para T14.

Cierre 100k (19:42 CST): el crawl terminó con 100 002 páginas, 0 errores,
en 2059,9 s (~48,6 págs/s). El proceso se mató tras el "CRAWL COMPLETE"
antes de que arrancara el clustering viejo; el snapshot no llegó a crearse
(la tarea es asíncrona y murió con el proceso), así que esta base tiene 0
snapshots y `compare_page` queda sin dato también a 100k. La base creció a
6,0 GiB; el WAL del proceso matado (68 MB) se dejó tal cual.

T13 (medido 2026-11-24 con `perf-baseline --clusters`, sobre copia de la
base): a 10k, 247 s → **8,5 s**; a 100k, ~7 h extrapoladas → **138,6 s**.
En ambos casos el resultado es 0 clusters: con el límite de 400 páginas por
bucket, todos los buckets del sitio sintético se saltan porque su
vocabulario es genérico (compartido por todas las páginas). El mega-cluster
de 10 002 páginas del código viejo no era señal, era ruido; en un sitio
real los clusters se forman por keywords específicas (buckets pequeños) y
los tests de T13 verifican que eso sigue funcionando.

## B3. Consultas calientes (ms, mediana de 3)

| Consulta                        | 10k                        | 100k                   |
| ------------------------------- | -------------------------- | ---------------------- |
| `get_results` pág. 1 (50)       | 1 ms                       | 138 ms *               |
| `get_results` pág. 100 (50)     | 1 ms                       | 339 ms *               |
| `get_results` búsqueda "pagina" | 41 ms                      | 145 255 ms *           |
| `get_filter_options`            | 33 ms                      | 29 288 ms *            |
| `count_seo_rows`                | 146 ms                     | 151 973 ms *           |
| `get_page_detail`               | < 1 ms                     | 11 ms *                |
| `compare_page` (2 snapshots)    | sin dato (1 solo snapshot) | sin dato (0 snapshots) |

\* 100k medido con 1 sola corrida (no mediana de 3): la mediana habría
tardado ~45 min por el I/O. Los números incluyen el coste de leer en frío
una base de 6,0 GiB a ~27 MB/s en este entorno (la caché del SO no retiene
el archivo entero). La lectura correcta es el orden de magnitud, no el
milisegundo: a 100k, la búsqueda de texto (145 s), `count_seo_rows` (152 s)
y las opciones de filtro (29 s) hacen un escaneo completo de la tabla y sus
JSON por llamada. Incluso el listado paginado (138/339 ms) supera el
presupuesto de 100 ms en frío. Es el mandato de T14: estas consultas
necesitan agregados materializados o índices, no más escaneos.

Lectura a 10k: el listado paginado es instantáneo (1 ms, proyección ligera

- índices), pero `count_seo_rows` (146 ms, agregación `json_each` sobre todo
  el `seo_audit_json`) ya supera el presupuesto de 100 ms por interacción: es
  el objetivo de T14. La búsqueda de texto (41 ms) y las opciones de filtro
  (33 ms) son el siguiente coste.

## F1. Bundle de producción

Medido con `bun run build` (2026-11-24):

|                | Bytes                         |
| -------------- | ----------------------------- |
| Build total    | 1 529 692 (~1,46 MB)          |
| JS total       | 1 371 850 (~1,31 MB)          |
| CSS total      | 149 722 (~146 KB)             |
| Chunk JS mayor | 333 KB (`chunks/DcWtQeLG.js`) |
| Archivos       | 95                            |

## F2. Tiempo a interactivo

No medible en este entorno: el Chromium del sandbox está bloqueado por
política (solo lo maneja el runtime) y webkit2gtk no expone CDP. Para medirlo
en la máquina objetivo: abrir la app, DevTools → Performance, recargar con
caché vacía y anotar LCP + "tiempo a interactivo" (long tasks < 50 ms).
Criterio del plan (§3.4): por debajo de 2 s.

## F3. Coste JS de la tabla (bun, módulos reales, 50 filas × 8 issues)

Mediana de 21 corridas, 2026-11-24:

| Operación                         | ms    |
| --------------------------------- | ----- |
| `parseIssues` frío (50 filas)     | 0,262 |
| `parseIssues` caliente (50 filas) | 0,007 |
| `getIssueCounts` (50 filas)       | 0,008 |
| Variantes de score (50 filas)     | 0,026 |
| Mapeo completo de filas (50)      | 0,014 |

Conclusión: los hot paths JS de la tabla son despreciables (< 0,3 ms por
página de 50 filas); la memoización de `issue-cache.ts` funciona. El coste
por interacción lo dominan las consultas del backend (B3) y el render DOM.
El FPS de scroll en navegador real se mide con el profiler en la máquina
objetivo (DevTools → Performance, scroll de 10 s en la tabla de resultados,
anotar FPS medio y mínimo).

## T14. Después de la auditoría + índices (100k, 1 corrida, en frío)

Migración 021 (`project_seo_counts` materializado + 3 índices de cobertura)
y `INDEXED BY idx_pages_search` en `get_results` con búsqueda. Medido sobre
copia de la base 100k con la migración aplicada (la migración tarda 469 s
en esta base: backfill de los contadores + 3 índices; coste único).

| Consulta                        | Antes (100k) | Después (100k)                                                                                                                                           |
| ------------------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `count_seo_rows`                | 151 973 ms   | **7 ms** (lectura de 1 fila; backfill verificado: 1 100 022 + 4 721 058 + 1 200 024 = 7 021 104)                                                         |
| `get_results` búsqueda "pagina" | 145 255 ms   | **328 ms** (COUNT desde el índice; la página con `INDEXED BY`, antes 126 s solo la página)                                                               |
| `get_filter_options`            | 29 288 ms    | 18 831 ms (el DISTINCT de estados ya es rápido; quedan los DISTINCT de severidad/tipo sobre el índice de 4,7 M de `page_issues`, ~10 s cada uno en frío) |
| `get_results` p1 / p100         | 138 / 339 ms | 147 / 365 ms (sin cambio, dentro del ruido)                                                                                                              |

Residual T14: `get_filter_options` sigue por encima del presupuesto en
frío por los escaneos del índice de `page_issues`; hacerlos instantáneos
exigiría materializar los valores distintos por proyecto (misma técnica
que los contadores SEO). En caliente / SSD local son < 0,5 s.

## R0. Re-medición 2026-12-02 (post-T54)

Re-ejecución del harness de T10 sobre el main actual (T54 en main), con el
binario release `open-crawler-mcp` (21 MB) + `perf-baseline`, mismos sitios
sintéticos 10k/100k y misma configuración (concurrencia 10, `delay_ms` 0).
Entorno: VM de trabajo (1,5 CPU compartidas, ~8 GB RAM).

| Métrica                         | 10k (T10)   | 10k (2026-12-02)                                   | 100k (T10)                  | 100k (2026-12-02, parcial)                                           |
| ------------------------------- | ----------- | -------------------------------------------------- | --------------------------- | -------------------------------------------------------------------- |
| Crawl (tiempo total)            | 64,8 s      | **55 s** (10.002 págs)                             | 2059,9 s                    | interrumpido a las ~27.100 págs fetcheadas (26.506 en DB), ~1.088 s  |
| Págs/s                          | ~154        | **~182**                                           | ~48,6                       | ~31,5 a las 21,6k; **~14 en el último tramo** (21,6k→27,1k en 402 s) |
| Tamaño .db                      | 634 MB      | **658 MB** (689.709.056 B)                         | 6,0 GiB                     | **1,65 GB** a las 26,5k págs (~64 KB/pág)                            |
| RSS pico del crawl              | n/d         | **603 MB** (617.424 KB)                            | n/d                         | n/d (el wrapper no llegó a escribirlo)                               |
| `get_results` p1 / p100         | n/d         | **<1 ms / <1 ms** (mediana de 3)                   | 138 / 339 ms                | n/d                                                                  |
| `get_results` búsqueda "pagina" | n/d         | **6 ms**                                           | 145.255 ms → 328 ms (T14)   | n/d                                                                  |
| `count_seo_rows`                | n/d         | **<1 ms**                                          | 151.973 ms → 7 ms (T14)     | n/d                                                                  |
| `get_filter_options`            | n/d         | **16 ms**                                          | 29.288 ms → 18.831 ms (T14) | n/d                                                                  |
| `get_page_detail`               | n/d         | **<1 ms**                                          | n/d                         | n/d                                                                  |
| Comparación entre snapshots     | n/d         | n/d (necesita 2 snapshots; el crawl fresco crea 1) | n/d                         | n/d                                                                  |
| `compute_seo_clusters`          | 8,5 s (T13) | **38,2 s** (0 clusters; ver nota)                  | 138,6 s (T13)               | n/d                                                                  |

Nota SPK-1 (2026-12-02): el 38,2 s NO es una regresión. La función es
byte-idéntica a T13 y los datos también (20,0 keywords/pág, 45 distintas);
re-medido: 38,2 / 20,4 / 17,3 s según el momento. La dispersión es el
entorno (caché fría + disco compartido). Dentro del crawl cuesta ~0,1 s
(caché caliente). El número standalone es un peor caso con caché fría.

### Hallazgos R0

1. **La velocidad se desploma con el tamaño de la DB (confirmado por
   SPK-1).** A 10k el crawl va a 208 págs/s (fetch+guardado); a 100k el
   ritmo cae a ~31 págs/s a las 21,6k páginas y a ~14 págs/s en el último
   tramo medido. La latencia de fetch es plana (mediana 5–7 ms, p95
   ~40 ms, todos los minutos): la caída es post-fetch. Mecanismo: el
   `DbWriter` vacía cada 50 págs / 2 s con pragmas SQLite por defecto
   (caché ~8 MB, `synchronous` FULL, journal delete); al crecer la DB
   cada lote (SELECT de ids + DELETE de normalizadas + INSERTs +
   índices) falla más la caché → I/O aleatorio por lote. Palanca
   recomendada: pragmas (`cache_size` 64–256 MB, WAL +
   `synchronous` NORMAL) + lote 50 → 500; si no basta, R6 (spool
   de HTML a disco).
2. **Los clusters NO son el problema (corrección SPK-1).** El 38,2 s
   frente a 8,5 s en T13 no es una regresión: función byte-idéntica, datos
   idénticos, y re-medido varía 17–38 s por el entorno (caché fría + disco
   compartido). Dentro del crawl el clustering cuesta ~0,1 s. El crawl de
   10k son 48,6 s de fetch+guardado + 1,4 s snapshot + ~4,9 s detección de
   duplicados + ~0,1 s clusters. Lo que pesa es el punto 1 (escritura).
3. **El binario headless enlaza libwebkit2gtk.** `open-crawler-mcp` no
   arranca sin `libwebkit2gtk-4.1.so.0` (exit 127) aunque no tenga GUI.
   Sin esas libs no hay medición ni crawl headless.
4. **Incidentes durante la medición.** El primer intento del 100k murió a
   los ~57 s por un reemplazo de la VM (~15:31) que mató todos los procesos
   en segundo plano y borró las libs Tauri (hasta los `.so.0` de runtime);
   el segundo intento falló al arrancar por las libs. La medición se
   completó tras restaurar las libs y correr en primer plano. La columna
   100k queda parcial por decisión de Irving ("corta con esto"): el crawl
   se detuvo a las ~27.100 páginas.

### Procedimiento (repetible por tarea)

`~/workspace/.tmp/r0-run.sh` (10k completo + 100k en segundo plano) y
`~/workspace/.tmp/r0-100k-run.sh` (100k en primer plano, con `set -e`).
Servidores: `python3 -m http.server 8899` en `site-10k`,
`8900` en `site-100k` (usar `--directory` con ruta absoluta; un `cd` en
subshell deja el segundo servidor sirviendo el directorio equivocado).
Medición de RSS: `~/workspace/.tmp/rss_run.py` (poll de `VmHWM` cada 0,2 s;
`/usr/bin/time` no existe en la VM). Logs y DBs en
`~/workspace/.tmp/perf/` (`perf-10k-r0.db`, `perf-100k-r0.db` parcial,
`r0-*-crawl.log`, `r0-*-queries.log`, `r0-*-clusters.log`).

## R8. Ajuste SQLite: lote 500 + intervalo 10 s + caché 128 MB (2026-12-02)

Medido con el mismo harness R0 (sitios y configs idénticos), binario release
con el cambio. El 100k se midió como ventana de 10 min exactos (600 s) por
`timeout`, no como crawl completo.

| Métrica                                            | R0                                       | R8                                       | Cambio                                |
| -------------------------------------------------- | ---------------------------------------- | ---------------------------------------- | ------------------------------------- |
| Crawl 10k (fetch+guardado)                         | 48,6 s                                   | **46,2 s**                               | −5%                                   |
| Crawl 10k total (con snapshot+duplicados+clusters) | 55,1 s                                   | n/d (mismo post-proceso)                 | —                                     |
| 100k, páginas en los primeros 10 min               | ~18.600                                  | **52.297**                               | **×2,8**                              |
| 100k, ritmo medio en la ventana                    | ~31 págs/s                               | **~87 págs/s**                           | ×2,8                                  |
| 100k, mejor minuto                                 | 4.876 (81/s)                             | **13.698 (228/s)**                       | ×2,8                                  |
| 100k, último minuto de la ventana                  | ~500–1.000                               | **4.997 (83/s)**                         | ×5–10                                 |
| DB 10k                                             | 689.709.056 B                            | 689.336.320 B                            | ~igual                                |
| RSS pico 10k                                       | 603 MB                                   | **656 MB**                               | +53 MB (lotes mayores + caché 128 MB) |
| Consultas 10k (mediana de 3)                       | <1 ms salvo búsqueda 6 ms, filtros 16 ms | **idénticas** (p100 1 ms vs 0 ms, ruido) | sin cambio                            |
| Latencia de fetch 100k (mediana)                   | 5–7 ms                                   | **4–6 ms**                               | plana                                 |

Lectura: el lote grande ayuda mucho más a 100k que a 10k (a 10k el ritmo
ya era alto y los lotes eran de 50 págs; a 100k el temporizador de 2 s
vaciaba lotes de ~28 págs y el coste fijo por transacción dominaba). El
ritmo SIGUE cayendo con el tamaño de la DB (228/s al inicio → ~40/s a
las 52k págs), así que el problema de fondo (escritura por página sobre
una DB creciente) no está resuelto: el siguiente paso es R6 (spool de
HTML a disco). Corrección a SPK-1: los pragmas WAL/NORMAL/caché 64 MB ya
estaban en `open_app_state` desde T6; R8 solo subió la caché a 128 MB y
el lote. Incidentes: el build release falló una vez por las libs Tauri
borradas de nuevo (restauradas en 8 s); los servidores HTTP estaban
caídos tras un reinicio del servicio (relanzados con `--directory`
absoluto). Logs: `r8-10k-crawl.log`, `r8-10k-queries.log`,
`r8-100k-window.log`; DBs `perf-10k-r8.db`, `perf-100k-r8.db` (parcial,
ventana).

## R6. Spool de HTML a disco (2026-12-02) — medido, SIN ganancia fiable

`html_body` sale de `crawled_pages` a archivos gzip en disco
(`<db_dir>/<db_stem>_html_spool/<project>/<page>.html.gz`, valor
`file:...` en la DB; lectura dual con el base64 legacy; barrido de
huérfanos al arranque; el export materializa en la copia). Validación:
298 tests (6 nuevos), clippy 0, fmt OK.

**Corrección de premisa (medido):** `html_body` legacy es solo **10,3 MB
de 689 MB (1,5%)** en la DB 10k — las páginas sintéticas son pequeñas
(~1 KB gzip+base64 por página), no 66 KB como se asumía al diseñar R6.
El grueso real es **`seo_audit_json`: 296,7 MB (43%)** + `seo_check_issues`
123,2 MB y sus índices ~71 MB + `page_keywords` 18,6 MB. R6 mueve ~10 MB
por cada 10k páginas: demasiado poco para mover la aguja, y la E/S de
archivo por página cuesta más de lo que ahorra a escala pequeña.

**Bug encontrado y corregido antes del push:** la primera versión usaba
un spool compartido por directorio (`<db_dir>/html_spool/`). El harness
abre dos DBs en el mismo directorio: al arrancar el crawl 100k, el
barrido borró los 10.002 archivos del proyecto 10k (sin filas en la DB
100k). La raíz pasó a ser **por archivo de DB** (`<db_stem>_html_spool/`);
verificado en la segunda medición: ambos spools intactos (10.002 y
46.745 archivos) y 100% de filas `file:` en las dos DBs.

| Métrica                              | R8                           | R6 (corrida 1)                      | R6 (corrida 2)               |
| ------------------------------------ | ---------------------------- | ----------------------------------- | ---------------------------- |
| Crawl 10k (fetch+guardado)           | 46,2 s                       | 49,7 s                              | 49,4 s                       |
| DB 10k                               | 689.336.320 B                | 684.179.456 B                       | 683.941.888 B                |
| Spool 10k (archivos en disco)        | —                            | 10.002 archivos                     | 10.002 archivos, 40 MB       |
| 100k, páginas en los primeros 10 min | 52.297                       | 56.800                              | 46.985                       |
| 100k, mejor minuto                   | 13.698 (228/s)               | n/d                                 | 13.093 (218/s)               |
| 100k, último minuto de la ventana    | 4.997 (83/s)                 | n/d                                 | 1.685 (28/s)                 |
| RSS pico 10k                         | 656 MB                       | 651 MB (666.768 KB)                 | 651 MB (667.012 KB)          |
| Consultas 10k (mediana de 3)         | búsqueda 6 ms, filtros 16 ms | **idénticas** (7 ms / 17 ms, ruido) | **idénticas** (6 ms / 15 ms) |

Lectura: a 10k R6 es **~7% más lento de forma consistente** (49,4–49,7 s
vs 46,2 s: la E/S de archivo por página domina cuando la DB aún es
pequeña); a 100k la ventana varía 46.985–56.800 entre corridas frente a
52.297 de R8 — **ruido del entorno, sin mejora fiable** — y la caída del
ritmo con el tamaño persiste (218/s al inicio → ~28–50/s al final). R6
NO resuelve el colapso. La palanca real para el tamaño y la escritura
es S2 (el audit JSON: ya está normalizado en `seo_check_issues`, así
que guardar el JSON completo por página es el coste a cuestionar).
**Recomendación: no pushear R6 por rendimiento** (el código es correcto
y el cambio es inocuo, pero no gana nada medible); decisión pendiente de
Irving. Logs: `r6-10k-crawl.log`, `r6-10k-queries.log`,
`r6-100k-window.log` (segunda medición; la primera quedó sobrescrita
por el re-run del script); DBs `perf-10k-r6.db`, `perf-100k-r6.db`
(parcial, ventana) + sus spools `<db_stem>_html_spool/`.

## S2. Esqueletos compactos en vez del audit JSON (2026-12-02)

Migración 024: filas nuevas guardan `seo_audit_json = NULL` + un esqueleto
compacto por check (`seo_audit_skeletons`, ~7,2 KB/pág) en el mismo INSERT;
la lectura reconstruye desde esqueletos + `seo_check_issues` +
`seo_category_scores` (dual-read legacy). El JSON solo se guarda verbatim
cuando no parsea como audit actual.

| Métrica             | R8                                | S2 (corrida A) | S2 (corrida B, tras el fix) |
| ------------------- | --------------------------------- | -------------- | --------------------------- |
| 10k crawl           | 46,2 s                            | 48,0 s         | 52,2 s                      |
| DB 10k              | 689 MB                            | 457 MB         | 432 MB                      |
| RSS 10k             | 656 MB                            | 627 MB         | 566 MB                      |
| 100k ventana 10 min | 52.297 págs                       | 39.800 págs    | 38.800 págs                 |
| Consultas 10k       | search 6 ms, filter_options 16 ms | idénticas      | idénticas                   |

**El ahorro de tamaño es real y grande: −34–37% de DB a 10k** (689 → ~440 MB),
con las consultas idénticas y el 10k dentro del ruido. **Pero la ventana del
100k cae ~25% en las tres corridas S2** (39.800 / 32.300 / 38.800 vs 52.297
R8 y 46.985/56.800 R6). La primera hipótesis (un segundo `UPDATE ... CASE`
por chunk para escribir los esqueletos) se descartó: tras mover los
esqueletos al INSERT (un solo parseo en `audit_to_store`, sin sentencia
extra), la ventana B quedó en 38.800 — sin recuperación. Hipótesis restante:
el entorno cambió con el reemplazo de VM de ~18:31 (el 10k también subió
de 46,2 a 52,2 s y el RSS bajó), no el código S2. **Control pendiente:**
binario pre-S2 (`f6a5f55`, worktree `~/workspace/.tmp/control-r8`) con el
mismo 10k + ventana 100k; si el control también cae a ~38k, el entorno es
el culpable y S2 queda exonerado; si vuelve a ~52k, S2 cuesta throughput
a gran escala y hay que buscar dónde (parseo + serialización por página
son el único coste añadido en el hot path). Logs: `s2-10k-crawl.log`,
`s2-10k-queries.log`, `s2-100k-window.log`, `s2-100k-window-b.log`; DBs
`perf-10k-s2.db`, `perf-100k-s2.db`, `perf-100k-s2b.db`.

**Veredicto del control (2026-12-02, ~20:00): S2 EXONERADO — el entorno
es el culpable.** El binario pre-S2 en la VM actual: 10k en 49,7 s, DB
652 MB (JSON completo, como R8) y **ventana 100k de 36.800 págs**, en la
misma banda que las tres corridas S2 (39.800 / 32.300 / 38.800) y ~25%
por debajo de las 52.297 de R8 en la VM anterior. El reemplazo de VM de
~18:31 ralentizó todo (el 10k también subió de 46,2 a ~50 s en ambos
binarios). **S2 es ganancia neta: −34–37% de DB, mismo tiempo, mismas
consultas.** Logs del control: `ctrl-10k-crawl.log`,
`ctrl-10k-queries.log`, `ctrl-100k-window.log`; DBs `perf-10k-ctrl.db`,
`perf-100k-ctrl.db`.
