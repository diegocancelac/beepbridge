// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Spanish Castilian (`es`).
class LEs extends L {
  LEs([String locale = 'es']) : super(locale);

  @override
  String get appTitle => 'BeepBridge';

  @override
  String get ok => 'Aceptar';

  @override
  String get cancel => 'Cancelar';

  @override
  String get save => 'Guardar';

  @override
  String get close => 'Cerrar';

  @override
  String get welcomeTitle => 'Tu móvil, un lector inalámbrico';

  @override
  String get welcomeBody =>
      'Escanea códigos de barras y QR con la cámara. BeepBridge los teclea en tu PC, como si los escribieras tú, solo a través de tu red local. Sin cuentas ni nube.';

  @override
  String get welcomeCamera =>
      'BeepBridge necesita la cámara para leer códigos. Las imágenes nunca salen del móvil.';

  @override
  String get welcomeStart => 'Empezar';

  @override
  String get pcsTitle => 'PCs';

  @override
  String get pcsEmpty =>
      'Todavía no hay ningún PC emparejado. Abre BeepBridge en tu PC y elige Emparejar un móvil.';

  @override
  String get addPc => 'Añadir PC';

  @override
  String get addPcTitle => 'Añadir PC';

  @override
  String get scanPairQr => 'Escanea el QR que muestra BeepBridge en tu PC.';

  @override
  String get enterManually => 'Introducir a mano';

  @override
  String get address => 'Dirección';

  @override
  String get port => 'Puerto';

  @override
  String get code => 'Código de 6 dígitos';

  @override
  String get pair => 'Emparejar';

  @override
  String get pairing => 'Emparejando…';

  @override
  String pairedWith(String name) {
    return 'Emparejado con $name';
  }

  @override
  String get fingerprint => 'Huella';

  @override
  String get fingerprintHelp =>
      'Debe coincidir con la huella que muestra el PC.';

  @override
  String get pairFailedUnreachable =>
      'No se puede llegar al PC. Comprueba que ambos están en la misma red y que BeepBridge está abierto en el PC.';

  @override
  String get pairFailedRefused =>
      'El PC rechazó el emparejamiento. Revisa el código o vuelve a empezar el emparejamiento en el PC.';

  @override
  String get pairFailedTimeout => 'El PC no respondió a tiempo.';

  @override
  String get pairFailedProtocol =>
      'El emparejamiento falló: respuesta inesperada del PC.';

  @override
  String get invalidQr =>
      'Este QR no es un código de emparejamiento de BeepBridge.';

  @override
  String get invalidCode => 'El código tiene 6 dígitos.';

  @override
  String get invalidAddress => 'Introduce la dirección IP del PC.';

  @override
  String get invalidPort => 'Introduce un puerto entre 1 y 65535.';

  @override
  String get statusOnline => 'Conectado';

  @override
  String get statusOffline => 'Sin conexión';

  @override
  String get statusConnecting => 'Conectando…';

  @override
  String get statusUnpaired => 'Ya no está emparejado';

  @override
  String get statusIdle => 'En espera';

  @override
  String get pcPaused => 'El tecleo está en pausa en el PC';

  @override
  String pcUnavailable(String reason) {
    return 'El PC no puede teclear: $reason';
  }

  @override
  String get manualEntry => 'Escribir un código';

  @override
  String get manualEntryHint => 'Código';

  @override
  String get send => 'Enviar';

  @override
  String get torch => 'Linterna';

  @override
  String get lastScans => 'Últimos escaneos';

  @override
  String get noScans => 'Escanea un código para enviarlo al PC.';

  @override
  String get warningScanLog =>
      'El PC no puede escribir su registro de escaneos. Los escaneos se siguen tecleando.';

  @override
  String get cameraDenied =>
      'Permiso de cámara denegado. Actívalo en los ajustes del sistema o escribe los códigos a mano.';

  @override
  String get binaryRejected =>
      'Este código no tiene texto y no se puede teclear.';

  @override
  String pendingBadge(int count) {
    return '$count pendientes';
  }

  @override
  String backlogBanner(int count, String pc) {
    return '$count escaneos sin enviar a $pc. No se teclea nada hasta que los envíes; los nuevos esperan detrás.';
  }

  @override
  String unconfirmedBanner(int count) {
    return '$count escaneos enviados sin confirmar. Esperando a que el PC diga si se teclearon.';
  }

  @override
  String get discard => 'Descartar';

  @override
  String get discardAll => 'Descartar no enviados';

  @override
  String discardConfirm(int count) {
    return '¿Descartar $count escaneos no enviados? Nunca se teclearon.';
  }

  @override
  String get cannotDiscard =>
      'Enviado sin confirmar: puede que el PC lo haya tecleado. No se puede descartar hasta que el PC diga qué pasó.';

  @override
  String pendingNotice(String reason, int count) {
    return 'Guardado como pendiente — no se ha tecleado ($reason). Pendientes: $count';
  }

  @override
  String noReplyNotice(int count) {
    return 'Sin respuesta del PC — no consta como tecleado. Pendientes: $count';
  }

  @override
  String failedNotice(String reason) {
    return 'No se tecleó: $reason';
  }

  @override
  String uncertainNotice(String reason) {
    return 'El PC no puede saber si se tecleó ($reason). Revisa la aplicación de destino.';
  }

  @override
  String get dismiss => 'Cerrar';

  @override
  String get stateUnsent => 'No enviado';

  @override
  String get stateSent => 'Enviando';

  @override
  String get stateQueued => 'En la cola del PC';

  @override
  String get stateUnconfirmed => 'Enviado sin confirmar';

  @override
  String get stateTyped => 'Tecleado';

  @override
  String get stateRejected => 'Rechazado';

  @override
  String get stateFailed => 'Falló';

  @override
  String get stateUncertain => 'Incierto';

  @override
  String get stateDiscarded => 'Descartado';

  @override
  String get pcDetailTitle => 'PC';

  @override
  String get localName => 'Nombre en este móvil';

  @override
  String get forgetPc => 'Olvidar este PC';

  @override
  String forgetConfirm(String pc) {
    return '¿Olvidar $pc? Su clave y sus escaneos se borran de este móvil. Para volver a usarlo tendrás que emparejarlo otra vez; quita también este móvil en el PC.';
  }

  @override
  String forgetWarning(int count) {
    return '$count escaneos se enviaron y nunca se confirmaron. Puede que el PC ya los haya tecleado.';
  }

  @override
  String get forget => 'Olvidar';

  @override
  String get errorNotPaired =>
      'Este PC ya no acepta este móvil. Olvídalo y vuelve a emparejarlo.';

  @override
  String get errorNotThePc => 'El PC de esta dirección no es el emparejado.';

  @override
  String get errorVersion =>
      'El PC usa una versión de BeepBridge incompatible. Actualiza ambas aplicaciones.';

  @override
  String get settingsTitle => 'Ajustes';

  @override
  String get language => 'Idioma';

  @override
  String get system => 'Sistema';

  @override
  String get theme => 'Tema';

  @override
  String get themeLight => 'Claro';

  @override
  String get themeDark => 'Oscuro';

  @override
  String get sound => 'Sonido';

  @override
  String get vibration => 'Vibración';

  @override
  String get soundHelp =>
      'Al desactivar el sonido o la vibración se silencian todos los resultados; los avisos se siguen mostrando.';

  @override
  String get keepScreenOn => 'Mantener la pantalla encendida al escanear';

  @override
  String get phoneName => 'Nombre del móvil que ve el PC';

  @override
  String get about => 'Acerca de';

  @override
  String aboutVersion(String version) {
    return 'Versión $version';
  }

  @override
  String get aboutLicense => 'GPL-3.0';

  @override
  String get aboutCreatedBy => 'Creado por diegocancela.cc';

  @override
  String get aboutSource => 'Código fuente';

  @override
  String get aboutThirdParty => 'Licencias de terceros';

  @override
  String get linkOpenFailed => 'No se pudo abrir el enlace.';

  @override
  String get licenses => 'Licencias';

  @override
  String get reasonOffline => 'sin conexión';

  @override
  String get reasonBacklog => 'hay escaneos sin enviar';

  @override
  String get reasonNoReply => 'el PC no responde';

  @override
  String get reasonPaused => 'tecleo en pausa';

  @override
  String get reasonInjectionUnavailable => 'el PC no puede teclear';

  @override
  String get reasonPermissionMissing =>
      'falta el permiso para teclear en el PC';

  @override
  String get reasonScreenLocked => 'pantalla del PC bloqueada';

  @override
  String get reasonSelfFocused =>
      'la ventana de BeepBridge tiene el foco en el PC';

  @override
  String get reasonSecureInput => 'entrada segura en el PC';

  @override
  String get reasonModifiersHeld => 'había una tecla pulsada en el PC';

  @override
  String get reasonProfileMissing => 'perfil no encontrado';

  @override
  String get reasonMissingField => 'falta un campo o no es válido';

  @override
  String get reasonCharset => 'caracteres no permitidos';

  @override
  String get reasonTooLong => 'código o campo demasiado largo';

  @override
  String get reasonBinary => 'código binario o vacío';

  @override
  String get reasonQueueFull => 'cola del PC llena';

  @override
  String get reasonCrashed => 'el PC se cerró de forma inesperada';

  @override
  String get reasonPurged => 'demasiado antiguo para comprobarlo';

  @override
  String get reasonUnknown => 'el PC nunca lo recibió';

  @override
  String get reasonOther => 'otro motivo';

  @override
  String get profileSection => 'Perfil';

  @override
  String get profileHelp =>
      'Lo que el PC escribe alrededor de cada código. Los perfiles se editan en el PC.';

  @override
  String get profileNeedsFields =>
      'Usa un tipo de campo que esta versión de la app no puede rellenar';

  @override
  String profileGoneNotice(String name) {
    return 'El PC ya no ofrece el perfil «$name». Se usa Default.';
  }

  @override
  String get modeSingle => 'Individual';

  @override
  String get modeBurst => 'Ráfaga';

  @override
  String get modeToBurst => 'Cambiar a ráfaga (sigue escaneando)';

  @override
  String get modeToSingle => 'Cambiar a individual (un escaneo y pausa)';

  @override
  String duplicateIgnored(String code) {
    return 'Ya escaneado: $code';
  }

  @override
  String get newBatch => 'Nuevo lote';

  @override
  String newBatchStarted(int n) {
    return 'Lote $n iniciado';
  }

  @override
  String get scanningSection => 'Escaneo';

  @override
  String get defaultMode => 'Modo al abrir el escáner';

  @override
  String get duplicateGuard => 'Guarda de duplicados';

  @override
  String get duplicateGuardLeaving =>
      'El mismo código solo tras salir de cuadro';

  @override
  String get duplicateGuardBatch => 'Cada código una vez por lote';

  @override
  String get duplicateGuardCooldown => 'El mismo código tras una pausa';

  @override
  String get duplicateCooldownSeconds => 'Pausa (segundos)';

  @override
  String get formatsTitle => 'Formatos de código';

  @override
  String get formatsHelp =>
      'Menos formatos, menos lecturas erróneas. Siempre queda al menos uno activo.';

  @override
  String get reasonFocusChanged => 'cambió la ventana enfocada';

  @override
  String get reasonTypingCut =>
      'cambió la ventana enfocada o se bloqueó la pantalla del PC';

  @override
  String get reasonReleaseCancelled => 'se canceló el tecleo';

  @override
  String get reasonMarkedTyped => 'marcado como tecleado por ti';

  @override
  String get review => 'Revisar';

  @override
  String countdownBanner(int count, int seconds, String target) {
    return 'Tecleando $count escaneos en $seconds s en: $target';
  }

  @override
  String countdownBannerNoTarget(int count, int seconds) {
    return 'Tecleando $count escaneos en $seconds s en la ventana enfocada';
  }

  @override
  String typedSummary(int count) {
    return '$count tecleados';
  }

  @override
  String cannotSend(String reason) {
    return 'No se puede enviar ahora: $reason';
  }

  @override
  String get pendingTitle => 'Escaneos pendientes';

  @override
  String get pendingEmpty => 'No hay nada pendiente.';

  @override
  String sectionBacklog(int count) {
    return 'Retenidos en este móvil ($count)';
  }

  @override
  String get backlogHelp =>
      'No se teclea nada hasta que lo envíes. El PC hace una cuenta atrás antes y puedes cancelar.';

  @override
  String sectionInFlight(int count) {
    return 'Esperando al PC ($count)';
  }

  @override
  String sectionUncertain(int count) {
    return 'Puede que se tecleara o no ($count)';
  }

  @override
  String get uncertainHelp =>
      'El PC no pudo saber si se tecleó. Mira la aplicación de destino: si el texto está, márcalo como tecleado; si no, reenvíalo como un escaneo nuevo. Si solo hay una parte, bórrala antes de reenviar.';

  @override
  String get sendAll => 'Enviar todo';

  @override
  String sendSelected(int count) {
    return 'Enviar $count seleccionados';
  }

  @override
  String get resend => 'Reenviar';

  @override
  String get markTyped => 'Marcar como tecleado';

  @override
  String ageSeconds(int n) {
    return 'hace $n s';
  }

  @override
  String ageMinutes(int n) {
    return 'hace $n min';
  }

  @override
  String ageHours(int n) {
    return 'hace $n h';
  }

  @override
  String get graceWindow => 'Periodo de gracia';

  @override
  String get graceHelp =>
      'Tras un corte breve, los escaneos retenidos menos tiempo que esto se reenvían solos. 0 lo desactiva.';

  @override
  String seconds(int n) {
    return '$n s';
  }

  @override
  String uncertainBanner(int count) {
    return '$count escaneos pueden haberse tecleado o no.';
  }

  @override
  String batchFieldsTitle(int n) {
    return 'Campos del lote $n';
  }

  @override
  String get scanFieldsTitle => 'Campos de este escaneo';

  @override
  String get confirm => 'Confirmar';

  @override
  String fieldOptional(String label) {
    return '$label (opcional)';
  }

  @override
  String get fieldRequired => 'Obligatorio';

  @override
  String get fieldNotNumber => 'Introduce un número, como 12 o 12,5';

  @override
  String get fieldNotChoice => 'Elige una de las opciones';

  @override
  String fieldTooLong(int n) {
    return 'Como máximo $n caracteres';
  }

  @override
  String fieldLast(String value) {
    return 'Último: $value';
  }

  @override
  String fieldValue(String label, String value) {
    return '$label: $value';
  }

  @override
  String fieldNotSet(String label) {
    return '$label: sin rellenar';
  }

  @override
  String editField(String label) {
    return 'Editar $label';
  }

  @override
  String scanDiscarded(String code) {
    return 'Escaneo descartado, no se ha enviado nada: $code';
  }

  @override
  String scanDiscardedProfile(String code) {
    return 'El perfil cambió en el PC mientras se rellenaban sus campos. El escaneo de $code se ha descartado y no se ha enviado nada. Escanéalo de nuevo.';
  }

  @override
  String get statePartlyTyped => 'Tecleado solo en parte';

  @override
  String get partlyTypedNotice =>
      'Solo se ha tecleado una parte del escaneo: cambió la ventana enfocada o se bloqueó la pantalla del PC. Borra lo que quedó escrito antes de Reenviar.';

  @override
  String get partlyTypedWarning =>
      'Borra lo que quedó escrito antes de pulsar Reenviar';

  @override
  String partlyTypedBanner(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count escaneos por comprobar; alguno se tecleó solo en parte.',
      one: '1 escaneo se tecleó solo en parte.',
    );
    return '$_temp0';
  }

  @override
  String get history => 'Historial';

  @override
  String get historyEmpty => 'Todavía no hay escaneos';

  @override
  String get historyNoMatch => 'Ningún escaneo coincide con el filtro';

  @override
  String get historySearch => 'Buscar código o campo';

  @override
  String get allStates => 'Todos los estados';

  @override
  String get allPcs => 'Todos los PC';

  @override
  String batchTitle(int n) {
    return 'Lote $n';
  }

  @override
  String get earlierScans => 'Escaneos anteriores';

  @override
  String scanCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count escaneos',
      one: '1 escaneo',
    );
    return '$_temp0';
  }

  @override
  String get currentBatch => 'Lote actual';

  @override
  String get exportCsv => 'Exportar CSV';

  @override
  String get exportDates => 'Exportar por fechas';

  @override
  String get exportNothing => 'No hay escaneos en esas fechas';

  @override
  String get exportFailed => 'No se ha podido compartir el fichero';

  @override
  String get deleteBatch => 'Borrar lote';

  @override
  String get deleteAll => 'Borrar todo el historial';

  @override
  String get delete => 'Borrar';

  @override
  String get deleteBatchConfirm =>
      '¿Borrar este lote del historial? No se puede deshacer.';

  @override
  String get deleteAllConfirm =>
      '¿Borrar todo el historial? No se puede deshacer.';

  @override
  String get deleteKeeps =>
      'Se conservan los escaneos pendientes y los que aún tienes que revisar. Se olvidan los valores sugeridos de los campos.';

  @override
  String get deleteCurrentBatch =>
      'Incluye el lote actual: sus códigos se podrán volver a escanear.';

  @override
  String deletedSummary(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count escaneos borrados',
      one: '1 escaneo borrado',
      zero: 'No se ha borrado nada',
    );
    return '$_temp0';
  }

  @override
  String keptSummary(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Se conservan $count: pendientes o por revisar',
      one: 'Se conserva 1: pendiente o por revisar',
    );
    return '$_temp0';
  }

  @override
  String get historySection => 'Historial y exportación';

  @override
  String get retention => 'Conservar el historial';

  @override
  String get retentionForever => 'Hasta que lo borre';

  @override
  String retentionDays(int n) {
    return '$n días';
  }

  @override
  String retentionConfirm(int n) {
    return 'Los escaneos de más de $n días se borran ahora y en adelante. Se conservan los pendientes, los que hay que revisar y el lote actual.';
  }

  @override
  String get csvSeparator => 'Separador CSV';

  @override
  String get separatorByLanguage => 'Según el idioma';

  @override
  String get separatorComma => 'Coma (,)';

  @override
  String get separatorSemicolon => 'Punto y coma (;)';

  @override
  String get formulaGuard => 'Proteger contra fórmulas';

  @override
  String get formulaGuardHelp =>
      'Antepone \' a los valores que empiezan por = + - @, un signo parecido o un salto de línea, para que una hoja de cálculo no los ejecute.';
}
