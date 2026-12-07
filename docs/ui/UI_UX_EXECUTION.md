# UI/UX — ejecución desktop y móvil

Rama: `feat/mobile-desktop-ui`. Alcance aprobado: 72 tareas implementables,
sin reescribir la arquitectura de navegación ni añadir otra librería visual.
Los breakpoints se refieren al espacio disponible, no al user agent. Android
usa una sola ventana; desktop conserva launcher y ventanas por proyecto.

Leyenda: `[x]` implementado y comprobado estáticamente; `[ ]` pendiente.
La validación en dispositivo físico se registra por separado: emular Chromium
no demuestra el comportamiento de los insets de Android.

## Fundación compartida (12)

- [x] UX-001 Permitir zoom del navegador/webview; eliminar `maximum-scale` y `user-scalable=no`.
- [x] UX-002 Declarar `interactive-widget=resizes-content` para el teclado virtual.
- [x] UX-003 Centralizar `env(safe-area-inset-{top,right,bottom,left})` con fallback.
- [x] UX-004 Usar `100dvh` con fallback y evitar alturas rígidas en el contenido.
- [x] UX-005 Introducir `MediaQuery` de `svelte/reactivity` para phone/tablet/puntero.
- [x] UX-006 Unificar breakpoints phone (<768), tablet (768–1023) y desktop (≥1024).
- [x] UX-007 Garantizar objetivos táctiles de 44×44 px en controles interactivos móviles.
- [x] UX-008 Evitar auto-zoom de formularios y usar atributos de teclado apropiados.
- [x] UX-009 Desactivar animaciones/transiciones no esenciales con `prefers-reduced-motion`.
- [x] UX-010 Normalizar foco visible, sin recorte en contenedores con overflow.
- [x] UX-011 Evitar overflow horizontal con URLs, código, badges y textos largos.
- [x] UX-012 Mantener un único scroll principal por contexto y contener scroll anidado.

## Desktop y tablet (12)

- [x] UX-013 Conservar sidebar completo/rail persistente solo cuando hay espacio.
- [x] UX-014 Convertir el rail de tablet en navegación con nombres accesibles y targets adecuados.
- [x] UX-015 Mantener el header de proyecto compacto en ventanas dedicadas.
- [x] UX-016 Hacer el switcher de proyectos desplazable sin comprimir el título ni acciones.
- [x] UX-017 Aprovechar pantallas anchas sin líneas de texto excesivamente largas.
- [x] UX-018 Mantener headers de resultados sticky y columnas estables.
- [x] UX-019 Conservar densidad compacta en desktop sin aplicarla a controles táctiles.
- [x] UX-020 Ofrecer paginación completa con primera/última página en desktop.
- [x] UX-021 Conservar detalle como inspector lateral y permitir que su contenido se adapte.
- [x] UX-022 Organizar formularios de crawl en columnas solo cuando quepan dos campos.
- [x] UX-023 Hacer gráficas y visualizaciones redimensionables con su contenedor.
- [x] UX-024 Mantener launcher, paleta y ayuda de teclado optimizados para puntero/teclado.

## Navegación y shell móvil (16)

- [x] UX-025 Sustituir el rail permanente de teléfono por un drawer lateral modal.
- [x] UX-026 Añadir botón de menú de 44 px y título de la sección activa en la top bar.
- [x] UX-027 Cerrar el drawer al elegir destino, nuevo crawl o ajustes.
- [x] UX-028 Usar Dialog/Sheet para focus trap, Escape, overlay y retorno de foco.
- [x] UX-029 Aplicar insets superior, inferior y laterales al drawer y sus acciones.
- [x] UX-030 Añadir barra inferior para Resultados, Resumen, SEO y Menú.
- [x] UX-031 Marcar el destino activo con `aria-current` y mantener etiquetas visibles.
- [x] UX-032 Reservar espacio para la barra inferior sin tapar contenido ni paginación.
- [x] UX-033 Compactar el header móvil a proyecto actual, cambiar proyecto y ajustes.
- [x] UX-034 Mover selector y creación de proyectos a un bottom sheet accesible.
- [x] UX-035 Eliminar la doble cabecera repetida de proyecto en teléfono.
- [x] UX-036 Enfocar el campo URL al iniciar un nuevo crawl desde navegación.
- [x] UX-037 Restaurar scroll al contenido al cambiar de sección en móvil.
- [x] UX-038 Manejar retroceso del sistema para cerrar drawer/detalle antes de salir.
- [x] UX-039 Respetar cutouts laterales y home indicator en portrait y landscape.
- [x] UX-040 Mantener acciones visibles cuando aparece el teclado virtual.

## Flujos móviles y desktop (16)

- [x] UX-041 Convertir opciones avanzadas de crawl en secciones plegables con resumen claro.
- [x] UX-042 Apilar acciones de crawl/exportación y hacer primaria la acción de inicio.
- [x] UX-043 Presentar progreso, ETA, errores y URL actual sin overflow ni ruido.
- [x] UX-044 Mover filtros avanzados a bottom sheet en teléfono, conservando Popover en desktop.
- [x] UX-045 Mostrar contador y limpieza de filtros sin depender del color.
- [x] UX-046 Convertir filas de resultados en tarjetas con URL, título, estado y métricas legibles.
- [x] UX-047 Hacer explícita la acción de expandir issues con botón y `aria-controls`.
- [x] UX-048 Simplificar paginación móvil a anterior, posición y siguiente.
- [x] UX-049 Mostrar detalle de página a pantalla completa en teléfono.
- [x] UX-050 Hacer tabs del detalle desplazables, con foco y selección visibles.
- [x] UX-051 Mantener acciones sticky del detalle dentro de las safe areas.
- [x] UX-052 Adaptar diálogos a bottom sheets móviles con altura y scroll acotados.
- [x] UX-053 Posicionar toasts sobre navegación y home indicator.
- [x] UX-054 Posicionar progreso de exportación sobre navegación y safe areas.
- [x] UX-055 Adaptar launcher móvil a tarjetas de una columna y acciones táctiles.
- [x] UX-056 Evitar que menús y popovers salgan del viewport con teclado abierto.

## Vistas de análisis (8)

- [x] UX-057 Adaptar KPIs y categorías SEO a grids fluidos sin tarjetas microscópicas.
- [x] UX-058 Hacer recomendaciones y oportunidades SEO legibles, con acciones que envuelven.
- [x] UX-059 Adaptar dashboard semántico y listas de issues a una columna móvil.
- [x] UX-060 Hacer árbol del sitio navegable por indentación progresiva y scroll horizontal local.
- [x] UX-061 Apilar selectores y diferencias del comparador en pantallas estrechas.
- [x] UX-062 Adaptar keywords, duplicados y enlaces a tarjetas/listas sin tablas desbordadas.
- [x] UX-063 Adaptar extracción y programación con formularios de una columna móvil.
- [x] UX-064 Ajustar settings, transferencia y reporte a contenido scrollable y acciones seguras.

## Accesibilidad y verificación (8)

- [x] UX-065 Asociar labels, errores y ayudas de formularios con `aria-describedby`.
- [x] UX-066 Anunciar progreso/estado sin lectura continua de cada evento de crawl.
- [x] UX-067 Añadir nombres accesibles localizados a controles de paginación, sheets y menús.
- [x] UX-068 Verificar landmarks, encabezados, `aria-current`, foco y navegación por teclado.
- [x] UX-069 Añadir pruebas unitarias de helpers responsive y ausencia de zoom bloqueado.
- [x] UX-070 Añadir pruebas de tokens para safe areas, targets táctiles y reduced motion.
- [x] UX-071 Ejecutar check, lint, tests, formato y build de producción.
- [x] UX-071b Coordinar View Transitions y animaciones de overlays con fallback y reduced motion.
- [x] UX-072 Documentar matriz de verificación desktop, Android portrait/landscape y teclado.

## Matriz de validación

La columna «código» indica que la implementación está cubierta por revisión estática,
tests o build; no equivale a una aprobación visual o en hardware real.

| Entorno                        | Código | Validación visual/interactiva | Pendiente de comprobar                                                  |
| ------------------------------ | ------ | ----------------------------- | ----------------------------------------------------------------------- |
| Desktop ≥1440 px               | ✅     | ⏳                            | Ancho máximo de contenido, inspector, sidebar completo y densidades     |
| Desktop 1024–1439 px           | ✅     | ⏳                            | Columnas estables, tablas, paginación y navegación por teclado          |
| Tablet 768–1023 px             | ✅     | ⏳                            | Rail, títulos accesibles, formularios y cambio portrait/landscape       |
| Android phone portrait <768 px | ✅     | ⏳                            | Drawer, bottom nav, detalle, retroceso del sistema y targets de 44 px   |
| Android phone landscape        | ✅     | ⏳                            | Cutouts laterales, altura reducida, árbol y acciones de diálogos        |
| Android con teclado virtual    | ✅     | ⏳                            | Campo enfocado visible, selects/popovers acotados y acciones accesibles |
| `prefers-reduced-motion`       | ✅     | ⏳                            | Cambios de sección/detalle y overlays sin movimiento no esencial        |

### Validación automática ejecutada

- `bun run check`: 0 errores y 0 warnings.
- `bun run test`: 11 archivos, 60 tests.
- `bun run lint`: correcto.
- `bun run format:check`: correcto.
- `bun run build`: correcto.

### Recorrido manual pendiente

1. Recorrer todas las secciones con viewport desktop, tablet y teléfono, comprobando
   overflow horizontal, textos largos, foco y targets táctiles.
2. Abrir y cerrar rápidamente drawer, selector de proyectos, filtros, detalle, settings,
   transferencia y reporte; comprobar foco, overlay y animaciones de salida.
3. En Android físico, probar notch/cutout y home indicator en ambas orientaciones,
   retroceso del sistema y teclado con inputs, selects y popovers.
4. Recorrer el árbol virtualizado con ramas profundas, los resultados paginados y los
   paneles SEO, enlaces, duplicados, comparador, extracción y programación.
5. Repetir cambios de sección/detalle con View Transitions disponibles, sin la API y con
   reduced motion. El fallback se comprueba en tests; los dos últimos casos requieren
   también revisión visual.

**Estado:** las 72 tareas de implementación están completadas y verificadas
estáticamente. La aceptación visual y en dispositivo físico permanece pendiente.
