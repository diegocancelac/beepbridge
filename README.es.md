<p align="center">
  <img src="docs/icon.png" width="128" height="128" alt="Icono de BeepBridge">
</p>

<h1 align="center">BeepBridge</h1>

<p align="center">Tu móvil como lector de códigos inalámbrico: escaneas un código y el ordenador lo teclea donde esté el cursor.</p>

<p align="center">
  <a href="https://github.com/diegocancelac/beepbridge/releases/latest"><img src="https://img.shields.io/github/v/release/diegocancelac/beepbridge" alt="Última versión"></a>
  <a href="https://github.com/diegocancelac/beepbridge/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/diegocancelac/beepbridge/ci.yml?branch=main&label=CI" alt="Estado de CI"></a>
  <a href="https://github.com/diegocancelac/beepbridge/releases"><img src="https://img.shields.io/github/downloads/diegocancelac/beepbridge/total" alt="Descargas"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="Licencia: GPL-3.0"></a>
  <img src="https://img.shields.io/badge/platforms-Android%20%7C%20iOS%20%7C%20Windows%20%7C%20macOS%20%7C%20Linux-lightgrey" alt="Android, iOS, Windows, macOS y Linux">
  <img src="https://img.shields.io/badge/Flutter-3.50-02569B?logo=flutter&logoColor=white" alt="Flutter 3.50">
  <img src="https://img.shields.io/badge/Tauri-2-24C8D8?logo=tauri&logoColor=white" alt="Tauri 2">
  <img src="https://img.shields.io/badge/Rust-1.100%2B-000000?logo=rust" alt="Rust 1.100 o posterior">
</p>

<p align="center"><a href="README.md">Read in English</a></p>

BeepBridge tiene dos partes: una app en el móvil, que lee los códigos con la cámara, y otra en el
ordenador, que los recibe y los teclea como lo haría un lector USB en modo teclado. Está pensada
para quien mete códigos en una hoja de cálculo, un programa de almacén o un formulario web y
tiene un móvil a mano.

## Funciones

- **Teclea en la aplicación que tiene el foco.** No hay nada que integrar: donde se puede
  escribir, puede llegar un escaneo.
- **Te dice qué ha pasado.** El móvil solo da un escaneo por enviado cuando el ordenador responde
  que está **tecleado**; los pendientes y los fallidos se ven y suenan distinto.
- **Como mucho una vez.** El ordenador anota cada escaneo antes de teclearlo. Si no puede saber
  si llegó, lo dice en lugar de teclearlo otra vez.
- **Guarda lo que no pudo enviar.** Lo escaneado sin conexión espera en el móvil. Lo más antiguo
  solo se teclea cuando tú lo envías, tras una cuenta atrás que se puede cancelar.
- **Perfiles.** Eliges qué se escribe alrededor de cada código: texto, teclas como Tab o Intro,
  pausas y campos.
- **Campos.** El móvil pide una cantidad, un lote o una opción, y se teclea con el código.
- **Registro CSV e historial.** El ordenador guarda en CSV lo que teclea, y se puede desactivar.
  El móvil tiene un historial que puedes exportar.
- **Varios móviles** pueden enviar al mismo ordenador.
- **Por tu propia red.** Móvil y ordenador hablan directamente y cifrados, sin cuenta ni
  servidor. En [Privacidad](#privacidad) se explica qué envía la biblioteca de lectura de Google
  en Android.
- **En español e inglés**, con tema claro y oscuro.

<!--
## Capturas

<p align="center">
  <img src="docs/screenshots/desktop-status.png" width="640" alt="La ventana de BeepBridge: estado, móviles conectados y últimos escaneos">
  <img src="docs/screenshots/desktop-profiles.png" width="640" alt="El editor de perfiles en el ordenador">
  <img src="docs/screenshots/phone-scanner.png" width="260" alt="El escáner en el móvil">
  <img src="docs/screenshots/phone-pending.png" width="260" alt="Los escaneos pendientes en el móvil">
</p>
-->

## Requisitos

- Un ordenador con uno de estos sistemas:
  - Windows 10 1809 o posterior, x64.
  - macOS 12 o posterior, en Apple silicon o Intel.
  - Debian 12 o posterior, o Ubuntu 22.04 o posterior, x64, con Wayland o X11.
- Un móvil con Android 7.0 o posterior (ARM), o un iPhone con iOS 15 o posterior (ver
  [Limitaciones conocidas](#limitaciones-conocidas)).
- Los dos en la misma red local.

## Instalación

Instala la app en el ordenador y en el móvil. Todos los ficheros están en la
[última versión publicada](https://github.com/diegocancelac/beepbridge/releases/latest), con un
`SHA256SUMS` para comprobarlos: `sha256sum -c --ignore-missing SHA256SUMS` en Linux,
`shasum -a 256 <fichero>` en macOS y `Get-FileHash <fichero>` en PowerShell.

### Android

1. Descarga `beepbridge-<versión>-android-arm64-v8a.apk`, que vale para la mayoría de móviles.
   `armeabi-v7a` es para los de 32 bits; `universal` sirve en ambos.
2. Ábrelo y, cuando Android lo pida, permite que esa app instale otras.

Un APK más nuevo se instala encima y conserva tus datos. Al desinstalar se borran los
emparejamientos y los escaneos pendientes.

### iPhone, con AltStore

El `.ipa` no está firmado, así que se instala con [AltStore](https://altstore.io).

1. Instala AltStore en el iPhone con AltServer desde un Mac o un PC con Windows.
2. Abre `beepbridge-<versión>-ios-unsigned.ipa` con AltStore.
3. Confía en tu perfil de desarrollador en **Ajustes › General › VPN y gestión de dispositivos**
   y activa el Modo de desarrollador si te lo pide.
4. Permite el acceso a la cámara y a la red local.

Con un Apple ID gratuito la app deja de abrirse a los 7 días, hasta que AltStore la renueva.

### Windows

Ejecuta `beepbridge-<versión>-windows-x64-setup.exe`, que se instala para tu usuario sin permisos
de administrador, o usa `…-windows-x64-portable.exe` tal cual.

- **SmartScreen.** Los dos ficheros van sin firmar, así que Windows muestra "Windows protegió su
  PC". Elige **Más información** y después **Ejecutar de todas formas**.
- **Firewall.** El instalador ofrece añadir una regla para redes privadas; solo ese paso pide un
  administrador. Sin ella, permite BeepBridge en redes **privadas** cuando Windows pregunte.
- **WebView2.** Windows 10 y 11 actualizados lo incluyen. Donde falta, el instalador lo descarga
  de Microsoft; para el portable, instala tú el *Evergreen WebView2 Runtime*.

### macOS

Abre `beepbridge-<versión>-macos-universal.dmg` y arrastra BeepBridge a **Aplicaciones**.

La app va firmada ad hoc y Apple no la ha notarizado, así que Gatekeeper frena el primer
arranque. Cierra el aviso sin mandar la app a la papelera y después:

- **macOS 15 o posterior:** **Ajustes del Sistema › Privacidad y seguridad › Abrir igualmente**.
- **macOS 12 a 14:** clic derecho sobre BeepBridge en Aplicaciones y elige **Abrir**.
- **Cualquier versión, desde Terminal:**

  ```sh
  xattr -dr com.apple.quarantine /Applications/BeepBridge.app
  ```

Luego macOS pide algunos permisos:

- **Accesibilidad**, necesario para teclear: **Ajustes del Sistema › Privacidad y seguridad ›
  Accesibilidad**.
- **Red local**, necesario para que el móvil conecte.
- **Carpeta Documentos**, donde se guarda el registro CSV.

**Después de cada actualización**, quita BeepBridge de la lista de Accesibilidad con **−** y
vuelve a añadirla. macOS ata el permiso a la compilación exacta: la entrada antigua sigue
apareciendo activada, pero ya no funciona.

### Linux

```sh
sudo apt install ./beepbridge-<versión>-linux-amd64.deb
```

- **Permiso de Wayland.** El sistema pide una vez permiso para controlar el teclado. Permítelo y
  deja activado "Recordar".
- **Icono de bandeja.** GNOME necesita la extensión AppIndicator. Sin ella, al cerrar la ventana
  se minimiza y BeepBridge sigue funcionando.
- **Firewall.** Si usas uno, permite TCP 47120–47129 y UDP 5353 desde tu red local.
- **Sin portal de escritorio.** En **Ajustes** hay un teclado virtual (`uinput`). Necesita una
  regla udev, y la propia app muestra los pasos.

Para quitarlo: `sudo apt remove beepbridge`. Tus ajustes se quedan en tu carpeta personal.

## Uso

### Emparejar

1. En el ordenador, abre **Móviles › Emparejar un móvil**. Aparece un QR y, a su lado, la
   dirección, el puerto y un código de 6 dígitos.
2. En el móvil, pulsa **Añadir PC** y escanea el QR, o elige **Introducir a mano** y escribe los
   tres datos. Las dos formas son igual de seguras.
3. Comprueba que la huella del móvil coincide con la de **Este PC**, en la pantalla **Estado** del
   ordenador.

El emparejamiento se cierra a los cinco minutos o tras tres códigos erróneos. Un móvil puede
estar emparejado con varios ordenadores y envía al que elijas.

### Escanear

Haz clic en el ordenador donde quieras el código y apunta con el móvil.

- **Individual** se detiene tras cada escaneo, hasta que tocas para seguir. **Ráfaga** sigue
  leyendo.
- Una etiqueta que sigue a la vista no se vuelve a leer. En **Ajustes** hay otras reglas de
  duplicados y los formatos de código que se leen.
- **Escribir un código** permite meterlo a mano, y hay un botón de linterna.

| En el móvil | Qué significa |
| --- | --- |
| Tecleado | El ordenador entregó las teclas al sistema. |
| Pendiente | No se ha tecleado. Espera, con el motivo a la vista. |
| Rechazado, Falló | No se ha tecleado, o el tecleo salió mal. Se muestra el motivo. |
| Incierto | El ordenador no puede saber si se tecleó. |
| Tecleado solo en parte | Cambió la ventana enfocada, o se bloqueó la pantalla, mientras tecleaba. |

**Tecleado** significa que las teclas se entregaron al sistema operativo, no que se haya
comprobado el texto en pantalla. Una aplicación que ignore las teclas, o un cursor que no esté en
una caja de texto, cuentan igualmente como tecleado.

El ordenador no teclea con la pantalla bloqueada, con el foco en la ventana de BeepBridge, con el
tecleo en pausa desde la bandeja, durante la entrada segura de macOS (un campo de contraseña) ni,
en Windows, macOS y X11, con una tecla modificadora pulsada. Esos escaneos vuelven al móvil como
pendientes.

### Cola y envío

Sin conexión, o con el tecleo en pausa, los escaneos se quedan en el móvil. Tras una
interrupción breve, por defecto de hasta 10 segundos, se reenvían solos. Los más antiguos esperan en **Escaneos pendientes**, y los nuevos se
ponen detrás para que el orden no cambie.

1. En **Escaneos pendientes**, elige **Enviar todo** o marca algunos y envíalos.
2. El ordenador hace una cuenta atrás, de 5 segundos por defecto. Aprovéchala para hacer clic en
   la ventana que quieres.
3. **Cancelar**, en el móvil, en la ventana de BeepBridge o en el menú de la bandeja, la detiene.

Con un escaneo **incierto**, mira la aplicación de destino: elige **Marcar como tecleado** si el
texto está, o **Reenviar** para mandarlo como un escaneo nuevo. Si solo hay una parte, bórrala
antes.

### Perfiles

Los perfiles se editan en el ordenador, en **Perfiles**, y se eligen en el móvil, en la pantalla
del PC emparejado. El predeterminado teclea el código y pulsa Intro.

Un perfil dice qué va antes y después del código y qué caracteres se aceptan. **Probar en 5 s**
escribe un ejemplo donde hagas clic. Los perfiles se pueden exportar e importar en JSON.

Lo que llega del móvil se escribe como texto. Las teclas solo las pulsa el perfil, que está en el
ordenador.

### Campos

Un perfil puede pedir datos: texto, un número o una opción de una lista, con un valor por defecto
si quieres. Cada campo se pide tras cada escaneo o una vez por lote (**Nuevo lote** empieza
otro), y se teclea donde lo coloque el perfil.

### Registro CSV e historial

En el ordenador, los escaneos tecleados y los inciertos se guardan en `Documents/BeepBridge`, un
fichero CSV por día y perfil. Viene activado; en **Ajustes** se cambian la carpeta y el
separador, o se desactiva. Si otro programa tiene el fichero abierto, las filas siguientes van a
uno nuevo (`_2`). Si no se puede escribir en la carpeta, se sigue tecleando, aparece un aviso y
las filas se escriben más tarde.

En el móvil, **Historial** muestra cada escaneo con su estado. Puedes buscar, exportar a CSV por
lote o por fechas y elegir cuánto tiempo se conserva.

## Solución de problemas

- **El móvil no llega al ordenador.** Comprueba que están en la misma red (una Wi-Fi de invitados
  suele aislar los equipos), que BeepBridge está abierto y que el firewall lo deja pasar. Si tu
  red usa direcciones públicas, activa **Aceptar conexiones desde redes no privadas**.
- **Los escaneos se quedan pendientes.** El móvil dice por qué. Desbloquea el ordenador, sal de
  la ventana de BeepBridge, reanuda el tecleo o concede el permiso que indique.
- **macOS dejó de teclear tras actualizar.** Quita BeepBridge de la lista de Accesibilidad y
  vuelve a añadirla.
- **Wayland sigue sin dejar teclear.** Usa **Ajustes › Restablecer el permiso de Wayland** y
  permítelo de nuevo.
- **En Windows no aparece nada en una ventana concreta.** Una ventana que se ejecuta como
  administrador no acepta teclas de un programa que no lo es.
- **Una aplicación pierde caracteres.** Sube la **Pausa entre caracteres** en **Ajustes** o en el
  perfil.
- **Salen caracteres equivocados con `uinput`.** Indica la distribución de teclado en **Ajustes**.
- **El aviso del registro no se va.** Usa **Reintentar ahora** o **Elegir otra carpeta**.

Los registros de diagnóstico, que no contienen valores escaneados, están en la carpeta `logs` de
`%APPDATA%\BeepBridge\` (Windows), `~/Library/Application Support/BeepBridge/` (macOS) o
`~/.local/share/beepbridge/` (Linux).

## Limitaciones conocidas

- **Tecleado no se comprueba en pantalla.** Ver [Escanear](#escanear).
- **Las teclas modificadoras solo se miran antes de empezar a teclear.** Una pulsada a mitad de un
  escaneo no se detecta y puede convertir el resto en atajos. En Wayland y `uinput` no se miran
  nunca.
- **En Wayland y `uinput` no se vigila el cambio de ventana.** Las teclas van a lo que tenga el
  foco en ese momento, así que la cuenta atrás es la única protección.
- **En Windows, macOS y X11 solo se detecta el cambio de ventana**, no el paso a otro campo o a
  otra pestaña dentro de ella.
- **Un bloqueo a mitad de un escaneo no se detecta al instante.** En Wayland y `uinput` el
  bloqueo se mira cada décima de segundo, así que lo que se teclee en ese tiempo, que puede ser un
  código corto entero, aún puede llegar después. En Windows, macOS y X11 el tecleo solo se para si
  el bloqueo cambia la ventana enfocada, lo que no se ha probado con los bloqueadores de X11.
- **En un Mac, una aplicación que no contesta a Accesibilidad** deja los escaneos en Pendientes.
- **macOS puede volver a pedir el permiso de Documentos** después de actualizar.
- **La app de iPhone no se ha probado en un dispositivo.** Solo se compila.
- **X11 no se ha probado en una sesión real.**
- **El móvil solo envía con la app abierta** en pantalla.
- **Los códigos que no contienen texto** no se pueden teclear.
- **BeepBridge no arranca solo** con el ordenador.

## Privacidad

BeepBridge no tiene cuentas ni servidor, no hace analítica propia ni busca actualizaciones. Su
propio código solo conecta el móvil y los ordenadores que emparejas, dentro de tu red local.
Cada sesión va cifrada y autenticada con claves que se intercambian al emparejar. El
emparejamiento usa el crate `spake2` de RustCrypto, que no tiene una auditoría independiente.

**Android usa ML Kit, de Google, para leer los códigos, y ML Kit envía a Google métricas de
uso.** Google indica que recoge datos como el modelo del dispositivo, las versiones del sistema y
de la app y cifras de rendimiento (ver la
[declaración de datos de ML Kit](https://developers.google.com/ml-kit/android-data-disclosure)).
Las imágenes y los resultados se procesan en el móvil y ML Kit no los envía a Google, según los
[términos de ML Kit](https://developers.google.com/ml-kit/terms#privacy). BeepBridge no tiene un
ajuste para desactivar las métricas. La app de iPhone usa en su lugar el lector de Apple.

En Windows la ventana la dibuja WebView2, de Microsoft, que se rige por los ajustes de Microsoft.

Qué se guarda y dónde:

- **Ordenador:** ajustes, móviles emparejados, perfiles y la anotación de lo tecleado en
  `%APPDATA%\BeepBridge\` (Windows), `~/Library/Application Support/BeepBridge/` (macOS) o
  `~/.config/beepbridge/` y `~/.local/share/beepbridge/` (Linux).
- **Registro CSV:** los códigos y los valores de los campos, en texto plano, en la carpeta que
  elijas. Con el registro desactivado, el ordenador no conserva ninguno.
- **Móvil:** escaneos, historial y ordenadores emparejados, dentro de la app, fuera de las copias
  de seguridad del sistema en Android y en iOS.

## Compilar desde el código

Necesitas Rust 1.100 o posterior (con rustup), Node 24 o posterior y, para la app del móvil,
Flutter 3.50 con JDK 17 y el SDK de Android con el NDK 28.2.13676358. Para compilar iOS y macOS
hace falta un Mac con Xcode.

En Debian o Ubuntu la app de escritorio necesita además:

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libssl-dev libxkbcommon-dev
```

Después:

```sh
# App de escritorio
cd desktop
npm ci
npx tauri build

# App de Android
cd ../mobile
flutter build apk --release --target-platform android-arm64
```

Los tests y las herramientas de desarrollo están en [CONTRIBUTING.md](CONTRIBUTING.md) (en
inglés). La especificación es [`docs/SPEC.md`](docs/SPEC.md) y el formato del protocolo,
[`docs/protocol.md`](docs/protocol.md).

## Licencia

BeepBridge es software libre bajo la [Licencia Pública General de GNU v3.0](LICENSE) con
[permisos adicionales](LICENSE-EXCEPTION). Copyright Diego Cancela.
