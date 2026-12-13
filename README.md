# MPMLauncher

Launcher portátil en Rust para Minecraft Java en Windows y Linux de 64 bits (x86_64). Abrí `MPMLauncher.exe` en Windows o `MPMLauncher` en Linux desde una carpeta con permiso de escritura. Las instancias, las descargas, las copias de seguridad y los archivos de Prism quedan en `data/` junto al ejecutable.

En Linux, extraé el ejecutable a una carpeta de tu usuario. Desde esa carpeta ejecutá `chmod +x MPMLauncher` y `./MPMLauncher`. Hace falta un escritorio con Wayland o X11 y los controladores gráficos de tu distribución. El botón para abrir carpetas usa `xdg-open` de `xdg-utils`.

El binario compilado en Ubuntu 24.04 requiere glibc 2.39 o posterior y OpenSSL 3. Si tu distribución usa otras versiones, podés compilarlo desde el código fuente.

## Jugar desde MPMLauncher

1. Abre el ejecutable y selecciona un modpack.
2. Si hace falta instalar el modpack, pulsá la flecha hacia abajo. Cuando termine y aparezca **Listo para jugar!**, el botón muestra el triángulo. Elegí **No Premium**, escribí tu nombre de jugador y pulsá el triángulo. MPMLauncher guarda el nombre y abre Minecraft directamente con un perfil local. El motor consulta las versiones en línea y descarga Minecraft, Java y el cargador según lo que falte.
3. Pulsa **Reinstalar** para reconstruir la instancia. Si el pack se distribuye en línea, MPMLauncher vuelve a descargar su ZIP antes de reemplazar la instancia. Se conservan los mundos, las capturas, los ajustes de Minecraft y la lista de servidores. La copia completa anterior queda en `data/backups/`.

Cada pack vive en `data/prism/instances/<id>/minecraft/`. Para mover la instalación, cierra Minecraft y MPMLauncher y mueve la carpeta completa. Copia únicamente el ejecutable para compartir una edición limpia.

**Rosargenta** (`java.rosargenta.playit.plus`) se agrega a la lista de Multijugador al instalar el pack o al abrir una instancia existente desde el launcher. Se conservan los demás servidores guardados.

Al instalar un pack del catálogo remoto, su ZIP verificado se guarda en `data/downloads/`. El botón principal muestra **Actualizar modpack** si la revisión del catálogo cambió o si faltan mods requeridos o sus archivos difieren. Antes de jugar, el launcher vuelve a consultar la revisión de los packs de la VPS y verifica los archivos de mods de la instancia. La actualización usa el ZIP verificado de la revisión correspondiente y conserva los mundos, las capturas, los ajustes de Minecraft y la lista de servidores.

Los tres puntos de cada modpack instalado abren sus ajustes de RAM y tamaño de ventana. La barra de RAM permite arrastrar el valor inicial y el máximo. Los campos numéricos permiten escribir ambos valores en MiB. La configuración se guarda por modpack en `data/settings/` y se aplica a los dos modos de juego. El catálogo acepta `recommended_ram_mib` para publicar la cantidad recomendada por el autor. El panel muestra la cantidad de archivos de mods y enumera los agregados mediante una comparación de nombres con la lista original. Las instalaciones antiguas usan su ZIP local para recuperar la lista cuando el archivo incluye los mods.

**Create+** ajusta su RAM máxima predeterminada a 2600 MiB con 4 GiB de RAM, 4096 MiB con 8 GiB y 10240 MiB con 16 GiB o más. Se aplica el escalón inferior entre valores. La barra y los campos se limitan a la memoria utilizable del equipo. El panel avisa si queda 1 GiB o menos para el sistema.

**Desinstalar** borra la instancia y sus mundos al confirmar. Para conservarlos, copiá `minecraft/saves/` de esa instancia antes de desinstalar. **Reinstalar** conserva el flujo de respaldo que indica el punto 3.

**No Premium** sirve para mundos locales y servidores que aceptan perfiles sin autenticación. Para servidores que verifican cuentas Microsoft, elegí **Premium**. Ese modo descarga la edición portátil de Prism para tu sistema y la usa para iniciar sesión con una cuenta que tenga acceso a Minecraft Java.

### Solo modpacks

Abre el ejecutable con `--solo-modpacks` para instalar y reinstalar sin arrancar Prism ni descargar Minecraft. Puedes abrir la carpeta aislada o copiar su ruta. El catálogo se consulta en la VPS y en GitHub. Los mods que falten pueden venir de CurseForge, según el ZIP. `--local` omite los catálogos remotos.

## Agregar un modpack

1. Descargá el ZIP **de cliente** de CurseForge, con `manifest.json`. Para usarlo localmente, guardalo en `modpacks/` junto al ejecutable con un nombre en minúsculas, números y guiones, como `aventura.zip`.
2. Para distribuir el pack, alojá el ZIP en Cloudflare R2, en un servidor de archivos HTTPS o como adjunto de una GitHub Release. La dirección debe descargar el ZIP sin exigir una cuenta o una clave.
3. Generá los datos del catálogo en la carpeta local donde guardaste el ZIP. Copiá la entrada al catálogo de la VPS y agregá el enlace de descarga en el campo `url`. Conservá el `sha256` que genera el launcher.
4. Podés publicar el logo en la VPS y agregar su URL en el campo `logo`. Al abrir MPMLauncher o pulsar **Actualizar**, el pack aparece en **Catálogo**.

Cada actualización puede tener su propio enlace de descarga. Mantené el mismo `id` en el catálogo y usá el SHA-256 del nuevo ZIP para conservar la instancia y sus mundos. Git ignora los ZIP locales de `modpacks/`.

El catálogo principal está en `https://srv921711.hstgr.cloud/modpacks/catalog.json`. En la VPS lo sirve Caddy desde `/srv/rosargenta/mpmlauncher/modpacks`. Al actualizar un pack, subí primero el ZIP con el nombre de su versión y después publicá el catálogo con el enlace y la suma nuevos. El repositorio puede conservar una copia del JSON y del logo.

Para distribuir imágenes del carrusel con el launcher, colocá hasta ocho archivos JPG, PNG o WebP en `modpacks/gallery/<id>/` junto al ejecutable. Se muestran en orden alfabético. Para alojarlas en línea, agregá sus URL HTTPS en el arreglo opcional `gallery` de la entrada del catálogo. Se guardan en `data/gallery/` tras la primera carga.

```powershell
cargo run --locked -- --catalogo dist\modpacks
```

### ZIP de CurseForge y packs preparados

Un ZIP de CurseForge suele contener referencias a los mods. MPMLauncher admite dos formas de completar la instalación.

- Para que el jugador instale el pack sin configurar una clave de CurseForge, prepara un ZIP con los mods que tengas permiso de redistribuir. Instala primero la versión exacta del pack en CurseForge y usa la carpeta `mods` de esa instancia limpia. Publica el ZIP de salida, que conserva el manifiesto y los archivos de `overrides` e incorpora esos mods.
- Para usar el ZIP original con referencias, el jugador puede configurar su propia clave autorizada en la variable `CURSEFORGE_API_KEY` o en `data/curseforge-api-key.txt`. Si CurseForge restringe una descarga, el launcher indica el archivo afectado. Mantén las claves fuera de GitHub y de los paquetes compartidos.

```powershell
cargo run --locked -- --preparar C:\Descargas\export.zip C:\Ruta\Instancia\mods modpacks\aventura.zip
```

## Compilar

Usá Rust estable 1.92 o posterior. En Ubuntu o Debian, instalá las herramientas de compilación y las dependencias de OpenSSL.

```sh
sudo apt install build-essential pkg-config libssl-dev
```

En Windows, instalá la cadena de compilación de Rust y el SDK de Windows. Desde la raíz del repositorio, ejecutá los mismos comandos en ambos sistemas.

```sh
cargo test --locked
cargo build --locked --release
```

El binario queda en `target/release/mpmlauncher` en Linux y en `target/release/mpmlauncher.exe` en Windows. Podés copiarlo a una carpeta independiente y renombrarlo a `MPMLauncher` o `MPMLauncher.exe`, según tu sistema.

- [Exportar modpacks en CurseForge](https://support.curseforge.com/support/solutions/articles/9000198501-exporting-and-importing-modpacks)
- [Archivos de datos de Prism Launcher portátil](https://prismlauncher.org/wiki/getting-started/data-location/)
