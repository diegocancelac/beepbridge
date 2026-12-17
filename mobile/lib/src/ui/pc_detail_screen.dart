// PC detail: local name, fingerprint, addresses and "Forget" with the sent-unconfirmed warning.

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';
import '../model.dart';
import '../rules.dart';

class PcDetailScreen extends StatefulWidget {
  const PcDetailScreen({super.key, required this.app, required this.pc});

  final AppState app;
  final PcRecord pc;

  @override
  State<PcDetailScreen> createState() => _PcDetailScreenState();
}

class _PcDetailScreenState extends State<PcDetailScreen> {
  late final _name = TextEditingController(text: widget.pc.localName ?? '');

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _forget() async {
    final l = L.of(context);
    final open = await widget.app.store.openScans(widget.pc.id);
    final unconfirmed = sentUnconfirmedCount(open);
    if (!mounted) return;
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(l.forgetPc),
        content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          if (unconfirmed > 0) ...[
            Row(children: [
              const Icon(Icons.warning),
              const SizedBox(width: 12),
              Expanded(
                child: Text(l.forgetWarning(unconfirmed),
                    style: const TextStyle(fontWeight: FontWeight.bold)),
              ),
            ]),
            const SizedBox(height: 12),
          ],
          Text(l.forgetConfirm(widget.pc.displayName)),
        ]),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(l.cancel)),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(l.forget)),
        ],
      ),
    );
    if (!(ok ?? false)) return;
    await widget.app.forgetPc(widget.pc);
    if (mounted) Navigator.pop(context);
  }

  /// The profiles the PC offers; the chosen one is used for new scans on this PC.
  Widget _profiles(BuildContext context, L l, PcRecord pc) {
    final book = widget.app.book;
    return ListenableBuilder(
      listenable: Listenable.merge([widget.app, ?book]),
      builder: (context, _) {
        final active = pc.effectiveProfile.id;
        return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(l.profileSection, style: Theme.of(context).textTheme.titleSmall),
          Text(l.profileHelp, style: Theme.of(context).textTheme.bodySmall),
          for (final p in pc.profiles)
            ListTile(
              key: ValueKey('profile-${p.id}'),
              enabled: p.selectable,
              selected: p.id == active,
              leading: Icon(p.id == active ? Icons.radio_button_checked : Icons.radio_button_unchecked),
              title: Text(p.name),
              subtitle: p.selectable ? null : Text(l.profileNeedsFields),
              onTap: p.selectable ? () => widget.app.selectProfile(pc, p.id) : null,
            ),
        ]);
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final pc = widget.pc;
    return Scaffold(
      appBar: AppBar(title: Text(pc.displayName)),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        TextField(
          controller: _name,
          maxLength: 64,
          decoration: InputDecoration(labelText: l.localName, hintText: pc.name),
          onSubmitted: (v) => widget.app.renamePc(pc, v),
        ),
        FilledButton.tonal(
          onPressed: () => widget.app.renamePc(pc, _name.text),
          child: Text(l.save),
        ),
        const SizedBox(height: 16),
        _profiles(context, l, pc),
        const Divider(),
        ListTile(
          leading: const Icon(Icons.fingerprint),
          title: Text(l.fingerprint),
          subtitle: SelectableText(pc.fingerprint, style: const TextStyle(fontFamily: 'monospace')),
        ),
        ListTile(
          leading: const Icon(Icons.lan),
          title: Text(l.address),
          subtitle: Text('${[pc.lastAddress, ...pc.addresses].whereType<String>().toSet().join(', ')} · ${l.port} ${pc.port}'),
        ),
        const SizedBox(height: 24),
        OutlinedButton.icon(
          icon: const Icon(Icons.delete_forever),
          label: Text(l.forgetPc),
          style: OutlinedButton.styleFrom(foregroundColor: Theme.of(context).colorScheme.error),
          onPressed: _forget,
        ),
      ]),
    );
  }
}
