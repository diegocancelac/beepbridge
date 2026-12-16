// The phone's static key, kept in Android Keystore / iOS Keychain backed storage (SPEC §5.4).

import 'dart:typed_data';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'rust/api.dart' as ffi;

const _key = 'identity_secret_v1';

Future<ffi.Identity> loadOrCreateIdentity({FlutterSecureStorage? storage}) async {
  // Device-only keychain item: never synced or restored to another device.
  final s = storage ??
      const FlutterSecureStorage(
        iOptions: IOSOptions(accessibility: KeychainAccessibility.first_unlock_this_device),
      );
  final hex = await s.read(key: _key);
  if (hex != null) {
    try {
      return ffi.loadIdentity(secret: _fromHex(hex));
    } on ffi.LinkError {
      // Corrupt entry: a new key means a new device ID; paired PCs must pair again.
    }
  }
  final id = ffi.generateIdentity();
  await s.write(key: _key, value: ffi.hex(bytes: id.secret));
  return id;
}

Uint8List _fromHex(String hex) => Uint8List.fromList([
      for (var i = 0; i + 1 < hex.length; i += 2) int.parse(hex.substring(i, i + 2), radix: 16),
    ]);
