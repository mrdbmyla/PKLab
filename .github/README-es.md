<img width="130" height="120" alt="PKLab" src="https://github.com/user-attachments/assets/3f519223-4539-4050-92d5-a4a1bffdd908" />

# PKLab

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](../LICENSE)

[English](../README.md) / [Français](README-fr.md) / Español

PKLab es un compañero para los juegos de Pokémon (Gen 2 a 7: Game Boy Color, GBA, DS y 3DS). Ejecuta él mismo tu juego, con emulación integrada, y muestra en directo tu equipo, el rival, las debilidades, las estadísticas y los movimientos. También incluye cooperativo, un randomizer con modo Hardcore, un editor y un reparador de partidas, una herramienta de probabilidad de shiny y un control de la velocidad del juego. PKLab está escrito en Rust.

Descarga: [PKLab para Windows](https://github.com/mrdbmyla/PKLab/releases/latest) → `PKLab.exe` (sin instalación ni emulador aparte). Las ROM no están incluidas. En Linux (x86_64), descarga `PKLab-x86_64.AppImage` de la [versión 1.1.0](https://github.com/mrdbmyla/PKLab/releases/tag/v1.1.0): tiene las mismas funciones. En Mac (beta, macOS 13.3 o posterior, chip Apple e Intel), descarga `PKLab-macos.zip` de la misma versión. Apple no ha verificado la aplicación: la primera vez, ábrela desde Ajustes del Sistema > Privacidad y seguridad > «Abrir igualmente».

## Capturas de pantalla

<img src="../docs/assets/captures-rust/pasted-image-7.jpg" alt="Combate en directo: tu equipo, el rival, las debilidades y los trucos alrededor del juego" width="100%"><br>Combate en directo: tu equipo, el rival, las debilidades y los trucos alrededor del juego

| | | |
|---|---|---|
| <img src="../docs/assets/captures-rust/pasted-image-10.jpg" alt="Historial de combates" width="100%"><br>Historial de combates | <img src="../docs/assets/captures-rust/pasted-image-8.jpg" alt="Mapa y encuentros de la zona" width="100%"><br>Mapa y encuentros de la zona | <img src="../docs/assets/captures-rust/pasted-image-9.jpg" alt="Ficha de un Pokémon" width="100%"><br>Ficha de un Pokémon |
| <img src="../docs/assets/captures-rust/pasted-image-2.jpg" alt="Randomizer &amp; Hardcore" width="100%"><br>Randomizer & Hardcore | <img src="../docs/assets/captures-rust/pasted-image-3.jpg" alt="Probabilidad de shiny" width="100%"><br>Probabilidad de shiny | <img src="../docs/assets/captures-rust/pasted-image-5.jpg" alt="Reparador de partidas" width="100%"><br>Reparador de partidas |
| <img src="../docs/assets/captures-rust/pasted-image-11.jpg" alt="Controles y pantallas" width="100%"><br>Controles y pantallas |  |  |

## Licencia

Este repositorio contiene el código fuente de PKLab. Cualquiera puede comprobar lo que hace el programa (sin virus, sin telemetría, y los únicos datos enviados se enumeran más abajo).
PKLab es software libre: © 2026 Mourad, publicado bajo la **Licencia Pública General de GNU v3.0** (GPL-3.0, ver [LICENSE](../LICENSE)). Puedes usarlo, estudiarlo, modificarlo y compartirlo; cualquier versión que distribuyas, modificada o no, debe seguir bajo GPL-3.0 con su código fuente. Las imágenes y nombres de los juegos y de los Pokémon pertenecen a Nintendo / The Pokémon Company y no están cubiertos por esta licencia.

Lo que hace el programa, en resumen:
- servidor local solo en `127.0.0.1:8731` (no accesible desde la red);
- ejecuta los juegos dentro de PKLab, con núcleos integrados, y lee ahí la memoria del juego para mostrar tu equipo. No se inicia ni se descarga ningún emulador externo;
- si Discord está abierto, indica allí que estás usando PKLab, con un enlace a su sitio y nada sobre tu partida;
- descargas de Internet (no se envía nada sobre ti):
  - la API de GitHub de este repositorio, para las actualizaciones (`rust/crates/pklab-update`); los archivos descargados se comprueban con su sha256;
  - `raw.githubusercontent.com/pret/…`: datos públicos de los mapas (`rust/crates/pklab-live`), guardados en caché;
  - `raw.githubusercontent.com/PokeAPI/sprites`: imágenes de respaldo de los Pokémon;
- Amigos, mensajes y cooperativo (opcional, desactivado hasta que eliges un apodo en el panel Amigos):
  - PKLab crea entonces una identidad aleatoria en este PC y la registra en el relé de PKLab (`https://social.pklab.fr`, `rust/crates/pklab-net`, código del servidor en `rust/crates/pklab-relay`). Sin correo, sin contraseña, sin cuenta externa;
  - se envía al relé: tu apodo, el juego en curso, los mensajes que escribes, las solicitudes de amistad, bloqueos y denuncias; tu equipo solo si activas compartirlo; tu progreso (capturas, variocolores, entrenadores, medallas, contadores Nuzlocke) solo si activas compartirlo con amigos o con la comunidad;
  - durante un cooperativo o un Soul Link: posiciones, diálogos, combates y Pokémon intercambiados van a tus compañeros, directamente entre PC cuando es posible (tu dirección IP les resulta visible; PKLab pide tu dirección pública a `stun.cloudflare.com`), si no a través del relé. Las partidas guardadas se quedan en tu PC;
  - el relé borra los mensajes y denuncias tras 180 días, y olvida tu juego y tu equipo tras 24 horas de inactividad;
  - «Eliminar mi cuenta de Amigos» en el panel Amigos borra del relé tu perfil, amigos, mensajes, progreso y sesiones cooperativas, así como el archivo de identidad de tu PC;
- informes de errores (opcionales, desactivados por defecto): se envían al relé de PKLab solo si los activas, y requieren un perfil de Amigos;
- sin telemetría, sin publicidad, sin venta de datos.

## Contenido

| Ruta | Función |
|---|---|
| `rust/crates/pklab-app` | ventana, servidor HTTP local, biblioteca, herramientas |
| `rust/crates/pklab-play` | partida en curso: sesión, velocidad, estados rápidos, caza shiny ×4 |
| `rust/crates/pklab-emu` | capa común de los núcleos de emulación |
| `rust/crates/pklab-live` | lectura del juego en marcha: equipo, combates, mapas, encuentros |
| `rust/crates/pklab-coop` | cooperativo: compañeros en el mapa, diálogos, intercambios |
| `rust/crates/pklab-net` | Amigos, mensajes y conexiones directas entre PC |
| `rust/crates/pklab-relay` | servidor de relé |
| `rust/crates/pklab-rom` | randomizer, modo Hardcore, probabilidad de shiny, búsqueda de ROM |
| `rust/crates/pklab-save` | editor y reparador de partidas |
| `rust/crates/pklab-update` | actualizaciones y montaje del exe |
| `rust/crates/pklab-data`, `rust/crates/pklab-wire` | datos y formatos compartidos |
| `rust/vendor/` | núcleos de emulación, modificados para PKLab (ver cada `MODIFICATIONS.md`) |
| `pklab.html`, `data/` | interfaz y datos |
| `app/`, `mgba_gen2_bridge.lua`, `mgba_gen3_bridge.lua` | versión anterior en Python, conservada como referencia y por sus pruebas |
| `docs/` | sitio web |

## Compilar el exe uno mismo

Requisitos: Windows, Rust 1.100.1 (`x86_64-pc-windows-gnu`) y un MinGW-w64 con CMake en el `PATH`.

```bash
cd rust
cargo build --release --locked -p pklab-app -p pklab-update
```

El resultado es `rust/target/release/PKLab.exe`, que todavía no contiene la interfaz ni los datos. Para ejecutarlo así, pon en `PKLAB_RES_DIR` la ruta de la raíz del repositorio.

Para obtener un solo archivo, `pklab-livraison` le añade los recursos. `WebView2Loader.dll` (x64) sale de la compilación, en la carpeta de `webview2-com-sys`:

```bash
target/release/pklab-livraison exe target/release/PKLab.exe <WebView2Loader.dll> .. 1.1.0 PKLab-completo.exe
```

Las imágenes de los juegos y de los Pokémon (`boxart/`, `data/sprites/` y otras) **no** están en este repositorio: pertenecen a Nintendo / The Pokémon Company y no están cubiertas por la GPL. Sin ellas faltan imágenes, y el resultado no es idéntico al `PKLab.exe` publicado.

Para ejecutar las pruebas: `cargo test --locked -- --test-threads=1` en `rust/`.

## Núcleos de emulación

| Consolas | Núcleo | Licencia |
|---|---|---|
| Game Boy Color, GBA | [rgba](https://github.com/portlandhodl/rgba), basado en [mGBA](https://mgba.io) | MPL-2.0 |
| Nintendo DS | [dust](https://github.com/kelpsyberry/dust) | GPL-3.0 |
| Nintendo 3DS | [zakuro](https://github.com/fearkov/zakuro) | MIT |

Su código fuente modificado está en `rust/vendor/`.

## Créditos

Pokémon y todos los nombres relacionados son marcas de Nintendo, Game Freak y The Pokémon Company. PKLab no está afiliado ni respaldado por ellos.
