import 'package:material_ui/material_ui.dart';

import 'src/app.dart';
import 'src/app_state.dart';
import 'src/identity.dart';
import 'src/licenses.dart';
import 'src/rust/frb_generated.dart';
import 'src/settings.dart';
import 'src/store.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  registerRustLicenses();
  await RustLib.init();
  final store = await Store.open();
  final settings = Settings(store);
  await settings.load();
  final identity = await loadOrCreateIdentity();
  final app = AppState(store, settings, identity);
  await app.init();
  runApp(BeepBridgeApp(app: app));
}
