# MPMLauncher

Launcher portátil en Rust para Minecraft Java en Windows x64. Abre `MPMLauncher.exe` desde cualquier carpeta con permiso de escritura. Las instancias, las descargas, las copias de seguridad y los archivos de Prism si lo usas quedan en `data/` junto al ejecutable.

## Jugar desde MPMLauncher

1. Abre el ejecutable y selecciona un modpack.
2. Elegí **No Premium**, escribí tu nombre de jugador y pulsá **PLAY**. MPMLauncher guarda el nombre y abre Minecraft directamente con un perfil local. El motor consulta las versiones en línea y descarga Minecraft, Java y el cargador según lo que falte.
3. Pulsa **Reinstalar** para reconstruir la instancia. Si el pack se distribuye en línea, MPMLauncher vuelve a descargar su ZIP antes de reemplazar la instancia. Se conservan los mundos, las capturas, los ajustes de Minecraft y la lista de servidores. La copia completa anterior queda en `data/backups/`.

Cada pack vive en `data/prism/instances/<id>/minecraft/`. Para mover la instalación, cierra Minecraft y MPMLauncher y mueve la carpeta completa. Copia únicamente el ejecutable para compartir una edición limpia.

La primera vez que jugás a un pack del catálogo remoto, su ZIP verificado se guarda en `data/downloads/`. **PLAY** reutiliza la instancia de la versión actual. Si hace falta reconstruirla, puede usar el ZIP local verificado.

**No Premium** sirve para mundos locales y servidores que aceptan perfiles sin autenticación. Para servidores que verifican cuentas Microsoft, elegí **Premium**. Ese modo usa Prism portátil para iniciar sesión con una cuenta que tenga acceso a Minecraft Java.

### Solo modpacks

Abre el ejecutable con `--solo-modpacks` para instalar y reinstalar sin arrancar Prism ni descargar Minecraft. Puedes abrir la carpeta aislada o copiar su ruta. El catálogo se consulta en la VPS y en GitHub. Los mods que falten pueden venir de CurseForge, según el ZIP. `--local` omite los catálogos remotos.

## Agregar un modpack

1. Descargá el ZIP **de cliente** de CurseForge, con `manifest.json`. Para usarlo localmente, guardalo en `modpacks/` junto al ejecutable con un nombre en minúsculas, números y guiones, como `aventura.zip`.
2. Para distribuir el pack, alojá el ZIP en Cloudflare R2, en un servidor de archivos HTTPS o como adjunto de una GitHub Release. La dirección debe descargar el ZIP sin exigir una cuenta o una clave.
3. Generá los datos del catálogo en la carpeta local donde guardaste el ZIP. Copiá la entrada al catálogo de la VPS y agregá el enlace de descarga en el campo `url`. Conservá el `sha256` que genera el launcher.
4. Podés publicar el logo en la VPS y agregar su URL en el campo `logo`. Al abrir MPMLauncher o pulsar **Actualizar**, el pack aparece en **Catálogo**.

Cada actualización puede tener su propio enlace de descarga. Mantené el mismo `id` en el catálogo y usá el SHA-256 del nuevo ZIP para conservar la instancia y sus mundos. Git ignora los ZIP locales de `modpacks/`.

El catálogo principal está en `https://srv921711.hstgr.cloud/modpacks/catalog.json`. En la VPS lo sirve Caddy desde `/srv/rosargenta/mpmlauncher/modpacks`. Al actualizar un pack, subí primero el ZIP con el nombre de su versión y después publicá el catálogo con el enlace y la suma nuevos. El repositorio puede conservar una copia del JSON y del logo.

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

Con Rust estable y la cadena de compilación de Windows instalada, ejecuta desde la raíz del repositorio:

```powershell
cargo test --locked
cargo build --locked --release
```

El binario queda en `target/release/mpmlauncher.exe`. Puedes renombrarlo a `MPMLauncher.exe` y abrirlo desde una carpeta independiente.

- [Exportar modpacks en CurseForge](https://support.curseforge.com/support/solutions/articles/9000198501-exporting-and-importing-modpacks)
- [Archivos de datos de Prism Launcher portátil](https://prismlauncher.org/wiki/getting-started/data-location/)
