# UI/UX — ejecución desktop y móvil

Rama: `feat/mobile-desktop-ui`. Alcance aprobado: 72 tareas implementables,
sin reescribir la arquitectura de navegación ni añadir otra librería visual.
Los breakpoints se refieren al espacio disponible, no al user agent. Android
usa una sola ventana; desktop conserva launcher y ventanas por proyecto.

Leyenda: `[x]` implementado y comprobado estáticamente; `[ ]` pendiente.
La validación en dispositivo físico se registra por separado: emular Chromium
no demuestra el comportamiento de los insets de Android.

## Fundación compartida (12)

- [ ] UX-001 Permitir zoom del navegador/webview; eliminar `maximum-scale` y `user-scalable=no`.
- [ ] UX-002 Declarar `interactive-widget=resizes-content` para el teclado virtual.
- [ ] UX-003 Centralizar `env(safe-area-inset-{top,right,bottom,left})` con fallback.
- [ ] UX-004 Usar `100dvh` con fallback y evitar alturas rígidas en el contenido.
- [ ] UX-005 Introducir `MediaQuery` de `svelte/reactivity` para phone/tablet/puntero.
- [ ] UX-006 Unificar breakpoints phone (<768), tablet (768–1023) y desktop (≥1024).
- [ ] UX-007 Garantizar objetivos táctiles de 44×44 px en controles interactivos móviles.
- [ ] UX-008 Evitar auto-zoom de formularios y usar atributos de teclado apropiados.
- [ ] UX-009 Desactivar animaciones/transiciones no esenciales con `prefers-reduced-motion`.
- [ ] UX-010 Normalizar foco visible, sin recorte en contenedores con overflow.
- [ ] UX-011 Evitar overflow horizontal con URLs, código, badges y textos largos.
- [ ] UX-012 Mantener un único scroll principal por contexto y contener scroll anidado.

## Desktop y tablet (12)

- [ ] UX-013 Conservar sidebar completo/rail persistente solo cuando hay espacio.
- [ ] UX-014 Convertir el rail de tablet en navegación con nombres accesibles y targets adecuados.
- [ ] UX-015 Mantener el header de proyecto compacto en ventanas dedicadas.
- [ ] UX-016 Hacer el switcher de proyectos desplazable sin comprimir el título ni acciones.
- [ ] UX-017 Aprovechar pantallas anchas sin líneas de texto excesivamente largas.
- [ ] UX-018 Mantener headers de resultados sticky y columnas estables.
- [ ] UX-019 Conservar densidad compacta en desktop sin aplicarla a controles táctiles.
- [ ] UX-020 Ofrecer paginación completa con primera/última página en desktop.
- [ ] UX-021 Conservar detalle como inspector lateral y permitir que su contenido se adapte.
- [ ] UX-022 Organizar formularios de crawl en columnas solo cuando quepan dos campos.
- [ ] UX-023 Hacer gráficas y visualizaciones redimensionables con su contenedor.
- [ ] UX-024 Mantener launcher, paleta y ayuda de teclado optimizados para puntero/teclado.

## Navegación y shell móvil (16)

- [ ] UX-025 Sustituir el rail permanente de teléfono por un drawer lateral modal.
- [ ] UX-026 Añadir botón de menú de 44 px y título de la sección activa en la top bar.
- [ ] UX-027 Cerrar el drawer al elegir destino, nuevo crawl o ajustes.
- [ ] UX-028 Usar Dialog/Sheet para focus trap, Escape, overlay y retorno de foco.
- [ ] UX-029 Aplicar insets superior, inferior y laterales al drawer y sus acciones.
- [ ] UX-030 Añadir barra inferior para Resultados, Resumen, SEO y Menú.
- [ ] UX-031 Marcar el destino activo con `aria-current` y mantener etiquetas visibles.
- [ ] UX-032 Reservar espacio para la barra inferior sin tapar contenido ni paginación.
- [ ] UX-033 Compactar el header móvil a proyecto actual, cambiar proyecto y ajustes.
- [ ] UX-034 Mover selector y creación de proyectos a un bottom sheet accesible.
- [ ] UX-035 Eliminar la doble cabecera repetida de proyecto en teléfono.
- [ ] UX-036 Enfocar el campo URL al iniciar un nuevo crawl desde navegación.
- [ ] UX-037 Restaurar scroll al contenido al cambiar de sección en móvil.
- [ ] UX-038 Manejar retroceso del sistema para cerrar drawer/detalle antes de salir.
- [ ] UX-039 Respetar cutouts laterales y home indicator en portrait y landscape.
- [ ] UX-040 Mantener acciones visibles cuando aparece el teclado virtual.

## Flujos móviles y desktop (16)

- [ ] UX-041 Convertir opciones avanzadas de crawl en secciones plegables con resumen claro.
- [ ] UX-042 Apilar acciones de crawl/exportación y hacer primaria la acción de inicio.
- [ ] UX-043 Presentar progreso, ETA, errores y URL actual sin overflow ni ruido.
- [ ] UX-044 Mover filtros avanzados a bottom sheet en teléfono, conservando Popover en desktop.
- [ ] UX-045 Mostrar contador y limpieza de filtros sin depender del color.
- [ ] UX-046 Convertir filas de resultados en tarjetas con URL, título, estado y métricas legibles.
- [ ] UX-047 Hacer explícita la acción de expandir issues con botón y `aria-controls`.
- [ ] UX-048 Simplificar paginación móvil a anterior, posición y siguiente.
- [ ] UX-049 Mostrar detalle de página a pantalla completa en teléfono.
- [ ] UX-050 Hacer tabs del detalle desplazables, con foco y selección visibles.
- [ ] UX-051 Mantener acciones sticky del detalle dentro de las safe areas.
- [ ] UX-052 Adaptar diálogos a bottom sheets móviles con altura y scroll acotados.
- [ ] UX-053 Posicionar toasts sobre navegación y home indicator.
- [ ] UX-054 Posicionar progreso de exportación sobre navegación y safe areas.
- [ ] UX-055 Adaptar launcher móvil a tarjetas de una columna y acciones táctiles.
- [ ] UX-056 Evitar que menús y popovers salgan del viewport con teclado abierto.

## Vistas de análisis (8)

- [ ] UX-057 Adaptar KPIs y categorías SEO a grids fluidos sin tarjetas microscópicas.
- [ ] UX-058 Hacer recomendaciones y oportunidades SEO legibles, con acciones que envuelven.
- [ ] UX-059 Adaptar dashboard semántico y listas de issues a una columna móvil.
- [ ] UX-060 Hacer árbol del sitio navegable por indentación progresiva y scroll horizontal local.
- [ ] UX-061 Apilar selectores y diferencias del comparador en pantallas estrechas.
- [ ] UX-062 Adaptar keywords, duplicados y enlaces a tarjetas/listas sin tablas desbordadas.
- [ ] UX-063 Adaptar extracción y programación con formularios de una columna móvil.
- [ ] UX-064 Ajustar settings, transferencia y reporte a contenido scrollable y acciones seguras.

## Accesibilidad y verificación (8)

- [ ] UX-065 Asociar labels, errores y ayudas de formularios con `aria-describedby`.
- [ ] UX-066 Anunciar progreso/estado sin lectura continua de cada evento de crawl.
- [ ] UX-067 Añadir nombres accesibles localizados a controles de paginación, sheets y menús.
- [ ] UX-068 Verificar landmarks, encabezados, `aria-current`, foco y navegación por teclado.
- [ ] UX-069 Añadir pruebas unitarias de helpers responsive y ausencia de zoom bloqueado.
- [ ] UX-070 Añadir pruebas de tokens para safe areas, targets táctiles y reduced motion.
- [ ] UX-071 Ejecutar check, lint, tests, formato y build de producción.
- [ ] UX-071b Coordinar View Transitions y animaciones de overlays con fallback y reduced motion.
- [ ] UX-072 Documentar matriz de verificación desktop, Android portrait/landscape y teclado.
