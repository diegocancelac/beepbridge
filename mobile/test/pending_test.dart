import 'dart:async';
import 'dart:typed_data';

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/store.dart';
import 'package:beepbridge/src/ui/banner.dart';
import 'package:beepbridge/src/ui/pending_screen.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

PcRecord pc() => PcRecord(
      id: 'ef' * 16,
      name: 'Office-PC',
      publicKey: Uint8List(32),
      fingerprint: 'EFEF EFEF EFEF EFEF',
      addresses: ['192.168.1.20'],
      port: 47120,
      pairedAt: DateTime(2026),
    );

Widget host(Widget body, {Locale locale = const Locale('en')}) => MaterialApp(
      locale: locale,
      supportedLocales: L.supportedLocales,
      localizationsDelegates: const [
        L.delegate,
        ...GlobalMaterialLocalizations.delegates,
      ],
      home: body,
    );

/// A book that knows when everything asked of it is over.
class TrackedBook extends ScanBook {
  TrackedBook(super.store, super.pc, {super.graceWindow, super.releaseId});

  var _running = 0;

  bool get idle => _running == 0;

  Future<T> _tracked<T>(Future<T> action) {
    _running++;
    return action.whenComplete(() => _running--);
  }

  @override
  Future<ReleaseRun?> release({Iterable<int>? seqs}) => _tracked(super.release(seqs: seqs));

  @override
  Future<ScanRecord?> resend(int seq) => _tracked(super.resend(seq));

  @override
  Future<bool> markTyped(int seq) => _tracked(super.markTyped(seq));

  @override
  Future<int> discardAllUnsent() => _tracked(super.discardAllUnsent());

  @override
  Future<void> applyStatuses(List<(int, String, String?)> items) =>
      _tracked(super.applyStatuses(items));
}

/// A book whose sends take as long as the test wants, as a long backlog on a slow phone does.
class SlowBook extends TrackedBook {
  SlowBook(super.store, super.pc, {super.graceWindow, super.releaseId});

  final sending = Completer<void>();

  /// The scans have left; only the screen still waits.
  var sent = false;

  @override
  Future<ReleaseRun?> release({Iterable<int>? seqs}) => _tracked(() async {
        final run = await super.release(seqs: seqs);
        sent = true;
        await sending.future;
        return run;
      }());
}

/// Waits, in real time, for something that does happen and for the book to be done with it,
/// however loaded the machine is. To be run inside `runAsync`.
Future<void> happens(bool Function() done) async {
  final watch = Stopwatch()..start();
  while (!done()) {
    if (watch.elapsed > const Duration(seconds: 20)) fail('it never happened');
    await Future<void>.delayed(const Duration(milliseconds: 5));
  }
}

void main() {
  sqfliteFfiInit();
  late Store store;
  late TrackedBook book;
  final written = <(int, String?)>[];
  final cancelled = <String>[];

  setUp(() async {
    written.clear();
    cancelled.clear();
    await TestWidgetsFlutterBinding.ensureInitialized().runAsync(() async {
      store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
      await store.savePc(pc());
      book = TrackedBook(store, pc(), graceWindow: () => Duration.zero, releaseId: () => 'rel-1');
      await book.load();
      // Two held scans, one sent and unconfirmed, one uncertain.
      await book.capture('HELD-1', 'qr');
      await book.capture('HELD-2', 'qr');
      book.linkState('armed', null, 0, const []);
      book.linkReady((s, {release}) {
        written.add((s.seq, release));
        return true;
      }, canceller: (id) {
        cancelled.add(id);
        return true;
      });
      final lost = await store.capture(pc().id, 'LOST-3', 'qr', DateTime.now());
      lost.state = ScanState.uncertain;
      lost.reason = 'crashed';
      await store.updateScan(lost);
      await book.load();
    });
  });

  tearDown(() async {
    book.dispose();
    await store.close();
  });

  Future<void> pump(WidgetTester tester) async {
    await tester.pumpWidget(host(PendingScreen(book: book)));
    await tester.pump();
  }

  /// Gives what was tapped some turns to run: SQLite needs real time and the screen fake
  /// time. Only to check that something does not happen.
  Future<void> work(WidgetTester tester) async {
    for (var i = 0; i < 10; i++) {
      await tester.pump();
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    }
  }

  /// [happens] for what the screen started, which also needs turns of the screen. The fake
  /// clock does not move, so the screen's pauses stay.
  Future<void> until(WidgetTester tester, bool Function() done) async {
    final watch = Stopwatch()..start();
    while (true) {
      await tester.pump();
      if (done() && book.idle) break;
      if (watch.elapsed > const Duration(seconds: 20)) fail('it never happened');
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
    }
    await tester.pump();
  }

  /// Two taps in a row in the same place, however the screen moves under them. [done] is what
  /// the first one does.
  Future<void> twice(WidgetTester tester, Finder target, bool Function() done) async {
    final where = tester.getCenter(target);
    await tester.tapAt(where);
    await until(tester, done);
    await tester.tapAt(where);
    await work(tester);
  }

  testWidgets('lists what the phone holds and what the PC could not vouch for', (tester) async {
    await pump(tester);
    expect(find.text('Held by this phone (2)'), findsOneWidget);
    expect(find.text('HELD-1'), findsOneWidget);
    expect(find.text('LOST-3'), findsOneWidget);
    expect(find.text('May or may not be typed (1)'), findsOneWidget);
    expect(find.text('Resend'), findsOneWidget);
    expect(find.text('Mark as typed'), findsOneWidget);
    expect(find.text('Send all'), findsOneWidget);
    expect(find.text('Discard unsent'), findsOneWidget);
  });

  testWidgets('Send all releases the backlog in order and shows it as waiting for the PC',
      (tester) async {
    await pump(tester);
    await tester.runAsync(() async {
      await tester.tap(find.text('Send all'));
      await happens(() => written.length == 2 && book.idle);
    });
    await tester.pump();
    expect(written, [(1, 'rel-1'), (2, 'rel-1')]);
    expect(find.text('Waiting for the PC (2)'), findsOneWidget);
    expect(find.textContaining('cannot be discarded'), findsOneWidget);
    expect(find.text('Send all'), findsNothing, reason: 'no backlog left to send');
  });

  testWidgets('Send selected sends only the ticked scan', (tester) async {
    await pump(tester);
    await tester.tap(find.byKey(const ValueKey('pending-2')));
    await tester.pump();
    expect(find.text('Send 1 selected'), findsOneWidget);
    await tester.runAsync(() async {
      await tester.tap(find.text('Send 1 selected'));
      await happens(() => written.length == 1 && book.idle);
    });
    await tester.pump();
    expect(written, [(2, 'rel-1')]);
    expect(find.text('HELD-1'), findsOneWidget, reason: 'the other one is still backlog');
  });

  testWidgets('Send explains itself when the PC is not ready', (tester) async {
    await pump(tester);
    book.linkState('paused', 'paused', 0, const []);
    await tester.pump();
    await tester.tap(find.text('Send all'));
    await tester.pump();
    expect(find.textContaining('Cannot send now'), findsOneWidget);
    expect(written, isEmpty);
  });

  testWidgets('Resend creates a new scan and sends it with a countdown; the old one goes away',
      (tester) async {
    await pump(tester);
    await tester.runAsync(() async {
      await tester.tap(find.text('Resend'));
      await happens(() => written.length == 1 && book.idle);
    });
    await tester.pump();
    expect(written, [(4, 'rel-1')]);
    expect(find.text('May or may not be typed (1)'), findsNothing);
  });

  testWidgets('Mark as typed removes the uncertain scan and sends nothing', (tester) async {
    await pump(tester);
    await tester.runAsync(() async {
      await tester.tap(find.text('Mark as typed'));
      await happens(() => book.uncertain.isEmpty && book.idle);
    });
    await tester.pump();
    expect(find.text('LOST-3'), findsNothing);
    expect(written, isEmpty);
  });

  testWidgets('Discard unsent asks first and only touches the backlog', (tester) async {
    await pump(tester);
    await tester.tap(find.text('Discard unsent'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Discard 2 unsent scans?'), findsOneWidget);
    await tester.tap(find.text('Discard'));
    await until(tester, () => book.open.isEmpty);
    await tester.pumpAndSettle();
    expect(find.text('HELD-1'), findsNothing);
    expect(find.text('HELD-2'), findsNothing);
    expect(find.text('LOST-3'), findsOneWidget);
  });

  testWidgets('the countdown banner shows the target and cancels the release', (tester) async {
    await pump(tester);
    await tester.runAsync(() async {
      await tester.tap(find.text('Send all'));
      await happens(() => written.length == 2 && book.idle);
      // Longer than the screen takes no taps after an action.
      await Future<void>.delayed(const Duration(milliseconds: 700));
    });
    book.countdown('rel-1', 5, 'Notepad');
    await tester.pump();
    expect(find.byType(CountdownBanners), findsOneWidget);
    expect(find.textContaining('Typing 2 scans in 5 s into: Notepad'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pump();
    expect(cancelled, ['rel-1']);

    // The window changed: the banner follows.
    book.countdown('rel-1', 4, 'Browser');
    await tester.pump();
    expect(find.textContaining('into: Browser'), findsOneWidget);
    book.countdown('rel-1', 4, null);
    await tester.pump();
    expect(find.textContaining('into the window in focus'), findsOneWidget);
    // Let the periodic ticker go away with the widget.
    await tester.pumpWidget(const SizedBox());
  });

  for (final (language, state, warning) in [
    ('en', 'Typed only in part', 'Delete what was written before pressing Resend'),
    ('es', 'Tecleado solo en parte', 'Borra lo que quedó escrito antes de pulsar Reenviar'),
  ]) {
    testWidgets('a scan typed only in part says so and what to do before Resend ($language)',
        (tester) async {
      await tester.runAsync(() async {
        final s = (await store.scan(pc().id, 3))!..reason = 'focus_changed';
        await store.updateScan(s);
        await book.load();
      });
      await tester.pumpWidget(host(PendingScreen(book: book), locale: Locale(language)));
      await tester.pump();
      expect(find.textContaining('$state. $warning'), findsOneWidget);
    });
  }

  /// Uncertain scans after LOST-3, on a screen tall enough to list them all.
  Future<void> moreUncertain(WidgetTester tester, List<String> codes) async {
    await tester.runAsync(() async {
      for (final code in codes) {
        final s = await store.capture(pc().id, code, 'qr', DateTime.now());
        s.state = ScanState.uncertain;
        await store.updateScan(s);
      }
      await book.load();
    });
    tester.view.physicalSize = const Size(800, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  Future<List<String>> stillUncertain(WidgetTester tester) async => (await tester
      .runAsync(() async => [for (final s in await store.openUncertain(pc().id)) s.code]))!;

  testWidgets('a second tap on Send does not send what was not selected', (tester) async {
    await pump(tester);
    await tester.tap(find.byKey(const ValueKey('pending-2')));
    await tester.pump();
    await twice(tester, find.text('Send 1 selected'), () => written.length == 1);
    expect(written, [(2, 'rel-1')]);

    // A tap of its own, a moment later, does what it says.
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text('Send all'));
    await until(tester, () => written.length == 2);
    expect(written, [(2, 'rel-1'), (1, 'rel-1')]);
    await tester.pump(const Duration(seconds: 1));
    // The timers waiting for the PC to say it has them.
    book.linkLost();
  });

  testWidgets('a second tap on Mark as typed does not mark the next scan', (tester) async {
    await moreUncertain(tester, ['LOST-4']);
    await pump(tester);
    await twice(tester, find.byKey(const ValueKey('mark-3')), () => book.uncertain.length == 1);
    expect(await stillUncertain(tester), ['LOST-4']);
    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('a second tap on Resend does not resend another scan', (tester) async {
    await moreUncertain(tester, ['LOST-4', 'LOST-5']);
    await pump(tester);
    await twice(tester, find.byKey(const ValueKey('resend-5')), () => written.length == 1);
    expect(await stillUncertain(tester), ['LOST-3', 'LOST-4']);
    expect(written.length, 1);
    await tester.pump(const Duration(seconds: 1));
    book.linkLost();
  });

  testWidgets('a second tap on Cancel does not tick what takes its place', (tester) async {
    await tester.runAsync(() async {
      // The PC gives the scans back at once.
      book.linkReady((s, {release}) => true, canceller: (id) {
        book.applyStatuses([
          for (final seq in [1, 2]) (seq, 'deferred', 'release_cancelled'),
        ]);
        return true;
      });
    });
    await pump(tester);
    await tester.tap(find.text('Send all'));
    await until(tester, () => book.inFlight.length == 2);
    await tester.pump(const Duration(seconds: 1));
    // A title long enough to make the banner two lines taller, as real ones do.
    book.countdown('rel-1', 5, 'Stock count of the north warehouse - Office spreadsheet ' * 2);
    await tester.pump();

    await twice(tester, find.text('Cancel'), () => book.backlog.length == 2);
    expect(find.text('Held by this phone (2)'), findsOneWidget);
    expect(find.text('Send all'), findsOneWidget, reason: 'nothing got ticked');
    // The one notice for the scans given back, and the pause after the tap.
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('Cancel answers half a second after Send, while the scans are still being sent',
      (tester) async {
    late SlowBook slow;
    await tester.runAsync(() async {
      book.dispose();
      book = slow = SlowBook(store, pc(), graceWindow: () => Duration.zero, releaseId: () => 'rel-1');
      await book.load();
      book.linkState('armed', null, 0, const []);
      book.linkReady((s, {release}) => true, canceller: (id) {
        cancelled.add(id);
        return true;
      });
    });
    await moreUncertain(tester, const []);
    await pump(tester);
    await tester.tap(find.text('Send all'));
    // Not [until]: the send stays unfinished on purpose.
    await tester.runAsync(() => happens(() => slow.sent));
    book.countdown('rel-1', 3, 'Notepad');
    await tester.pump();

    // The banner has just appeared under the finger: a double tap does not cancel.
    await tester.tap(find.text('Cancel'), warnIfMissed: false);
    await tester.pump();
    expect(cancelled, isEmpty);

    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.text('Cancel'));
    await tester.pump();
    expect(cancelled, ['rel-1']);

    // The rest of the screen still waits for the send, and half a second more.
    Future<void> mark() async {
      await tester.tap(find.byKey(const ValueKey('mark-3')), warnIfMissed: false);
      await work(tester);
    }

    await tester.pump(const Duration(seconds: 1));
    await mark();
    expect(await stillUncertain(tester), ['LOST-3'], reason: 'the send is not over');
    slow.sending.complete();
    await until(tester, () => true);
    await mark();
    expect(await stillUncertain(tester), ['LOST-3'], reason: 'it has only just ended');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.byKey(const ValueKey('mark-3')));
    await until(tester, () => book.uncertain.isEmpty);
    expect(await stillUncertain(tester), isEmpty);

    await tester.pump(const Duration(seconds: 1));
    book.linkLost();
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('it reads in Spanish too', (tester) async {
    await tester.pumpWidget(host(PendingScreen(book: book), locale: const Locale('es')));
    await tester.pump();
    expect(find.text('Escaneos pendientes'), findsOneWidget);
    expect(find.text('Retenidos en este móvil (2)'), findsOneWidget);
    expect(find.text('Enviar todo'), findsOneWidget);
    expect(find.text('Reenviar'), findsOneWidget);
  });
}
