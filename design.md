# Diseño de MPMLauncher

MPMLauncher usa la estética pixelada de Minecraft como referencia. La ventana combina grises cálidos, bordes rectos y botones compactos. El panel derecho muestra las imágenes del modpack seleccionado.

## Ventana y distribución

- La ventana abre en **780 × 510** puntos lógicos y se puede reducir a **670 × 450**. Conserva la barra de título de Windows.
- La barra superior contiene la marca de MPMLauncher y un solo control con las banderas pixeladas de España y Reino Unido. Cada clic alterna el idioma y guarda la preferencia en `data/language.txt`. El bloque con la **M** identifica el encabezado, la barra de título y el ejecutable de Windows.
- La columna izquierda muestra **Instalados** con el logo y nombre de cada pack. **Catalogo** permite explorar e instalar otros packs. El botón de flechas circulares pixeladas está a la derecha de **Modpacks**. Si la biblioteca empieza vacía, se abre el catálogo. La lista tiene desplazamiento propio.
- El panel derecho muestra el carrusel y el estado del pack seleccionado. Las flechas pixeladas se superponen a los bordes de la galería, con un fondo transparente que se oscurece al pasar el cursor por ese lado. El carrusel avanza cada siete segundos mientras el cursor está fuera. La franja inferior reúne el logo, nombre, versión de Minecraft, cargador y versión del pack cuando está disponible.
- En esa franja se elige **No Premium** o **Premium**. El campo **Jugador** aparece en No Premium. El botón verde muestra una flecha hacia abajo para instalar, dos flechas circulares para actualizar o reparar, y el triángulo de **Jugar** cuando el pack está listo. Jugar se activa con un nombre válido en No Premium o al elegir Premium.
- El progreso y los avisos aparecen debajo de la selección de cuenta y a la izquierda del tacho, en la misma fila de los botones de acción. La barra, el porcentaje y el tiempo estimado representan la fase activa de descarga o extracción.
- Un tacho rojo a la izquierda de **Reinstalar** abre una confirmación centrada con bordes rectos y fondo oscurecido. **Cancelar** tiene el foco inicial. La confirmación advierte que se borrarán los mundos y pide guardarlos antes de seguir.
- Los tres puntos de un pack instalado abren un panel de RAM, tamaño de ventana y mods. Los dos extremos de la barra de RAM se arrastran o se editan en sus campos en MiB. El panel enumera los archivos externos con una advertencia de compatibilidad.
- Una instalación exitosa muestra **Listo para jugar!**. En Windows se reproduce un sonido del sistema y la barra de tareas solicita atención si la ventana está en segundo plano.

## Tipografía y color

La fuente principal es **Minecraft** de Craftron Gaming, distribuida como `Minecraft.ttf` en la página `minecraft.font`. El texto de la interfaz se muestra sin tildes para conservar los mismos glifos pixelados. **Pixelify Sans** queda disponible para otros caracteres que falten. La interfaz usa 16 puntos para texto, 24 para encabezados de sección y 32 para los nombres principales. El espaciado añade un cuarto de punto entre letras. [Minecraft en DaFont](https://www.dafont.com/minecraft.font) · [Pixelify Sans](https://fonts.google.com/specimen/Pixelify+Sans) · [Licencia OFL de Pixelify Sans](assets/fonts/PixelifySans-OFL.txt)

| Uso | Color |
| --- | --- |
| Fondo | `#171615` |
| Barra superior | `#262423` |
| Paneles | `#312D2C` |
| Campos y botones secundarios | `#393534` |
| Borde | `#5C5755` |
| Texto | `#F5F3F1` |
| Texto secundario | `#BEB9B6` |
| Indicador de selección | `#90D075` |
| Botón de juego | `#3C8527` |
| Luz y sombra del bisel del botón | `#6CC349` y `#2A641C` |
| Actualización | `#F5D38E` |
| Error | `#FFAA9B` |

El paisaje y el bloque de la marca usan escalado por vecino más cercano. Los marcos de paneles, campos y botones secundarios tienen 2 puntos de grosor. Las filas seleccionadas tienen borde verde y fondo propio. El foco de teclado tiene un borde visible, y los estados del pack se nombran con texto.

Los grises principales y los tres verdes del botón salen de la captura de referencia. El botón de juego conserva el nombre «Jugar» para el lector de pantalla y al pasar el cursor.

## Logos de modpacks

Para vincular un logo con `aventura.zip`, colocá `aventura.png` en la misma carpeta `modpacks/`. La convención funciona localmente y en la carpeta de GitHub. Un catálogo publicado también admite un campo opcional `logo` con una URL HTTPS de un PNG. Usá una imagen cuadrada de hasta 1 MiB y 1024 × 1024 píxeles. Si falta el PNG o falla la carga, MPMLauncher muestra su bloque pixelado.

El logo de COBBLEVERSE incluido en `modpacks/cobbleverse.png` proviene de la ficha del proyecto. [COBBLEVERSE en CurseForge](https://www.curseforge.com/minecraft/modpacks/cobbleverse-cobblemon)

## Ilustración

El carrusel de COBBLEVERSE usa capturas de su galería oficial. Las imágenes locales de `modpacks/gallery/<id>/` tienen prioridad sobre los enlaces del catálogo. El paisaje que se muestra cuando no hay un pack seleccionado se generó con la herramienta integrada ImageGen y se guarda en [assets/pixel-valley.png](assets/pixel-valley.png). [Galería oficial de COBBLEVERSE](https://www.curseforge.com/minecraft/modpacks/cobbleverse-cobblemon/gallery)

<details>
<summary>Instrucción de generación</summary>

> Create a single original widescreen pixel-art landscape raster asset for a compact desktop modpack launcher, not an interface mockup. Use a 2.75:1 composition or safe central band for that crop. Pixel-art, hard square pixels as if on a 320x116 canvas, clean limited clusters and a restrained palette. An original grassy, block-built valley at golden late afternoon, with rectangular terraced emerald cliffs, a small waterfall flowing down the right-center wall into a pale teal winding river, a few cubical pine trees in dark green foreground silhouettes, distant stepped stone peaks and chunky cream-colored clouds. Rich but calm, crafted and adventurous, with muted golden sunlight, olive greens, dark spruce, and gray sandstone. Let the terrain dominate, readable at 500 pixels wide. Original illustration, no exact game screenshots or assets, no typography, no UI, no symbols, no people or characters, no borders, no transparency. Horizontal image filled edge to edge.

</details>
