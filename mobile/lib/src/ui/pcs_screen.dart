// Paired PCs, with the active one marked and "Add PC".

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';
import 'add_pc_screen.dart';
import 'pc_detail_screen.dart';
import 'settings_screen.dart';
import 'texts.dart';

class PcsScreen extends StatelessWidget {
  const PcsScreen({super.key, required this.app});

  final AppState app;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    return ListenableBuilder(
      listenable: app,
      builder: (context, _) {
        final canPop = Navigator.of(context).canPop();
        return Scaffold(
          appBar: AppBar(
            title: Text(l.pcsTitle),
            actions: [
              if (!canPop)
                IconButton(
                  tooltip: l.settingsTitle,
                  icon: const Icon(Icons.settings),
                  onPressed: () => Navigator.push(context,
                      MaterialPageRoute<void>(builder: (_) => SettingsScreen(app: app))),
                ),
            ],
          ),
          floatingActionButton: FloatingActionButton.extended(
            icon: const Icon(Icons.add),
            label: Text(l.addPc),
            onPressed: () async {
              final added = await Navigator.push<bool>(
                  context, MaterialPageRoute(builder: (_) => AddPcScreen(app: app)));
              if ((added ?? false) && context.mounted && canPop) Navigator.pop(context);
            },
          ),
          body: app.pcs.isEmpty
              ? Center(
                  child: Padding(
                    padding: const EdgeInsets.all(32),
                    child: Text(l.pcsEmpty, textAlign: TextAlign.center),
                  ),
                )
              : ListView(children: [
                  for (final pc in app.pcs)
                    ListTile(
                      leading: Icon(
                        app.activePc?.id == pc.id ? Icons.radio_button_checked : Icons.radio_button_off,
                      ),
                      title: Text(pc.displayName),
                      subtitle: Text(app.activePc?.id == pc.id && app.connection != null
                          ? linkText(l, app.connection!.status)
                          : pc.fingerprint),
                      trailing: IconButton(
                        icon: const Icon(Icons.info_outline),
                        onPressed: () => Navigator.push(context,
                            MaterialPageRoute<void>(builder: (_) => PcDetailScreen(app: app, pc: pc))),
                      ),
                      onTap: () async {
                        await app.activate(pc.id);
                        if (context.mounted && canPop) Navigator.pop(context);
                      },
                    ),
                ]),
        );
      },
    );
  }
}
