// mDNS lookup of a paired PC by its short ID (SPEC §5.5, §6.4).

import 'dart:async';
import 'dart:convert';

import 'package:nsd/nsd.dart' as nsd;

const serviceType = '_beepbridge._tcp';

class Found {
  const Found(this.address, this.port);

  final String address;
  final int port;
}

/// Finds the PC whose TXT `id` is [shortId]. Returns `null` after [timeout].
Future<Found?> lookupPc(String shortId, {Duration timeout = const Duration(seconds: 4)}) async {
  nsd.Discovery? discovery;
  final done = Completer<Found?>();
  try {
    discovery = await nsd.startDiscovery(serviceType, ipLookupType: nsd.IpLookupType.v4);
    discovery.addServiceListener((service, status) {
      if (status != nsd.ServiceStatus.found || done.isCompleted) return;
      final id = service.txt?['id'];
      if (id == null || utf8.decode(id, allowMalformed: true) != shortId) return;
      final addr = service.addresses?.firstOrNull?.address;
      final port = service.port;
      if (addr != null && port != null) done.complete(Found(addr, port));
    });
    return await done.future.timeout(timeout, onTimeout: () => null);
  } catch (_) {
    // mDNS is only a fallback: no multicast on this network, or the OS refused.
    return null;
  } finally {
    if (discovery != null) {
      unawaited(nsd.stopDiscovery(discovery).catchError((_) {}));
    }
  }
}
