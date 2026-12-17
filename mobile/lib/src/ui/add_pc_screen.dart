// Add PC: scan the pairing QR or enter the same data by hand. Both run the same handshake.

import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';
import '../pairing.dart';
import '../rust/api.dart' as ffi;

class AddPcScreen extends StatefulWidget {
  const AddPcScreen({super.key, required this.app});

  final AppState app;

  @override
  State<AddPcScreen> createState() => _AddPcScreenState();
}

class _AddPcScreenState extends State<AddPcScreen> {
  final _camera = MobileScannerController(formats: const [BarcodeFormat.qrCode]);
  final _address = TextEditingController();
  final _port = TextEditingController(text: '${ffi.defaultPort()}');
  final _code = TextEditingController();
  bool _manual = false;
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _camera.dispose();
    _address.dispose();
    _port.dispose();
    _code.dispose();
    super.dispose();
  }

  Future<void> _onQr(BarcodeCapture c) async {
    final raw = c.barcodes.firstOrNull?.rawValue;
    if (raw == null || _busy) return;
    final link = ffi.parsePairLink(uri: raw);
    if (link == null) {
      setState(() => _error = L.of(context).invalidQr);
      return;
    }
    await _camera.stop();
    await _pair(link.addresses, link.port, link.code);
  }

  Future<void> _submitManual() async {
    final l = L.of(context);
    final addr = _address.text.trim();
    final port = int.tryParse(_port.text.trim());
    final code = ffi.normalizePairCode(input: _code.text);
    if (InternetAddress.tryParse(addr) == null) return setState(() => _error = l.invalidAddress);
    if (port == null || port < 1 || port > 65535) return setState(() => _error = l.invalidPort);
    if (code == null) return setState(() => _error = l.invalidCode);
    await _pair([addr], port, code);
  }

  Future<void> _pair(List<String> addresses, int port, String code) async {
    final l = L.of(context);
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final pc = await pairWithPc(
        addresses: addresses,
        port: port,
        code: code,
        secret: widget.app.identity.secret,
        device: widget.app.device,
      );
      await widget.app.addPc(pc);
      if (!mounted) return;
      await showDialog<void>(
        context: context,
        builder: (ctx) => AlertDialog(
          icon: const Icon(Icons.check_circle),
          title: Text(l.pairedWith(pc.name)),
          content: Column(mainAxisSize: MainAxisSize.min, children: [
            Text(l.fingerprint),
            SelectableText(pc.fingerprint,
                style: Theme.of(ctx).textTheme.titleLarge?.copyWith(fontFamily: 'monospace')),
            const SizedBox(height: 8),
            Text(l.fingerprintHelp, textAlign: TextAlign.center),
          ]),
          actions: [FilledButton(onPressed: () => Navigator.pop(ctx), child: Text(l.ok))],
        ),
      );
      if (mounted) Navigator.pop(context, true);
    } on PairException catch (e) {
      setState(() {
        _busy = false;
        _error = switch (e.failure) {
          PairFailure.unreachable => l.pairFailedUnreachable,
          PairFailure.refused => l.pairFailedRefused,
          PairFailure.timeout => l.pairFailedTimeout,
          PairFailure.protocol => l.pairFailedProtocol,
        };
      });
      if (!_manual) await _camera.start();
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    return Scaffold(
      appBar: AppBar(title: Text(l.addPcTitle)),
      body: ListView(padding: const EdgeInsets.all(16), children: [
        if (_error != null)
          Card(
            color: Theme.of(context).colorScheme.errorContainer,
            child: ListTile(leading: const Icon(Icons.error), title: Text(_error!)),
          ),
        if (_busy)
          Padding(
            padding: const EdgeInsets.all(24),
            child: Column(children: [
              const CircularProgressIndicator(),
              const SizedBox(height: 12),
              Text(l.pairing),
            ]),
          )
        else if (!_manual) ...[
          Text(l.scanPairQr),
          const SizedBox(height: 12),
          SizedBox(
            height: 300,
            child: ClipRRect(
              borderRadius: BorderRadius.circular(12),
              child: MobileScanner(controller: _camera, onDetect: _onQr),
            ),
          ),
          const SizedBox(height: 12),
          OutlinedButton.icon(
            icon: const Icon(Icons.keyboard),
            label: Text(l.enterManually),
            onPressed: () async {
              await _camera.stop();
              setState(() => _manual = true);
            },
          ),
        ] else ...[
          TextField(
            controller: _address,
            decoration: InputDecoration(labelText: l.address, hintText: '192.168.1.20'),
            keyboardType: const TextInputType.numberWithOptions(decimal: true),
          ),
          TextField(
            controller: _port,
            decoration: InputDecoration(labelText: l.port),
            keyboardType: TextInputType.number,
          ),
          TextField(
            controller: _code,
            decoration: InputDecoration(labelText: l.code, hintText: '482 913'),
            keyboardType: TextInputType.number,
          ),
          const SizedBox(height: 16),
          FilledButton(onPressed: _submitManual, child: Text(l.pair)),
        ],
      ]),
    );
  }
}
