<div align="center">
  <img src="assets/rustybatt-256.png" width="96" height="96" alt="Icono de RustyBatt" />
  <h1>RustyBatt</h1>
  <p><strong>Monitor nativo de batería para periféricos inalámbricos en Windows 10/11 y el Dock de RustyFiles.</strong><br/>
  100% Rust puro &bull; HyperGlass real en GPU &bull; Cero telemetría &bull; Base USB/HID offline &bull; ~3 MB</p>

  <p>
    <a href="README.md">English</a> &middot; <strong>Español</strong>
  </p>
</div>

---

## Características principales

- **Integración nativa con el Dock de RustyFiles** — Se acopla automáticamente dentro de `rustyfiles.DockGap` (`Derecha`, `Izq. apps` o `Der. apps`) y se adapta a `thin dock`. En barras de ancho completo (`DockBackdropGlass`) se funde directamente con el cristal de RustyFiles sin bordes dobles; fuera de RustyFiles usa la bandeja clásica de Windows.
- **HyperGlass real en GPU (Direct3D 11 + DirectComposition)** — Captura en VRAM mediante DXGI Desktop Duplication, pirámide mip **13-tap de Jiménez**, SDF de doble normal, refracción **Ley de Snell (`IOR = 1.5`)**, muestreo Catmull-Rom + anisotrópico 16× y sombra exterior suave, con **5 sliders en tiempo real** (`Desenfoque`, `Refracción`, `Tinte`, `Saturación`, `Superficie`) y botón **`Sinc. RustyFiles`**.
- **Sincronización en vivo con `look.json`** — En modo **`Auto`** sigue los colores, `hover`/`pressed`/`selection`, `accent`, `text_percent`, `material` y el objeto `glass` de RustyFiles en tiempo real (`light`, `dark` y `black` OLED).
- **4 estilos rediseñados para la bandeja** — **Cápsula**, **Anillos**, **Píldoras** y **Compacto**, centrados ópticamente con `Segoe UI Variable Text`, trazos de `1.68×`, indicador blanco para dispositivos conectados sin reporte de batería y versión atenuada para dispositivos desconectados vistos previamente.
- **Flyout dinámico y fluido (VSync `DwmFlush`)** — Se adapta de 1 a 6 dispositivos sin scroll (7+ con scroll fino de 4 px) y expande Ajustes sin scroll. Permite **renombrar inline**, **mostrar/ocultar en bandeja** y **eliminar** dispositivos desconectados.
- **Notificaciones propias + puente silencioso para RustyFiles** — Cápsulas minimalistas con 4 esquinas, 4 animaciones, pausa infinita al pasar el ratón por encima y **3 packs de sonido WAV 48 kHz** (*Sage Organic*, *Cyber Neon*, *Retro 16-Bit* o *Silencio*), además de registro silencioso WinRT (`SetSuppressPopup(true)`) en el Centro de Notificaciones de RustyFiles.
- **100% local, sin telemetría ni auto-actualizador** — Sin red, sin Electron, sin WebView2. Los datos se guardan en `%APPDATA%\RustyBatt\config.toml` y `%LOCALAPPDATA%\RustyBatt\history.json`.

## Instalación

- **Tienda de complementos de RustyFiles:** instala **RustyBatt** desde **Ajustes › Complementos**.
- **Instalador independiente:** descarga **`RustyBatt-Setup-1.0.0-x64.exe`** desde [Releases](https://github.com/ixyren/rustybatt/releases/latest).
- **Licencia:** [MIT](LICENSE) — © 2026 iXyren.
