// Attention banners shared by the scanner and the pending screens.

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../scan_book.dart';
import 'theme.dart';

/// A banner under the camera. Amber for things to look at, red for errors; never colour
/// alone: every banner has its icon and its text.
class AttentionBanner extends StatelessWidget {
  const AttentionBanner({
    super.key,
    required this.icon,
    required this.text,
    this.actions = const [],
    this.error = false,
  });

  final IconData icon;
  final String text;
  final List<Widget> actions;
  final bool error;

  @override
  Widget build(BuildContext context) {
    final bg = error ? Attention.failedBg(context) : Attention.pendingBg;
    final fg = error ? Attention.failedFg(context) : Attention.pendingFg;
    return Material(
      color: bg,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 8, 8, 4),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Row(children: [
            Icon(icon, color: fg),
            const SizedBox(width: 12),
            Expanded(child: Text(text, style: TextStyle(color: fg))),
          ]),
          if (actions.isNotEmpty)
            Align(
              alignment: Alignment.centerRight,
              child: Wrap(spacing: 4, children: actions),
            ),
          if (actions.isEmpty) const SizedBox(height: 4),
        ]),
      ),
    );
  }
}

/// A button for an [AttentionBanner], in the banner's text colour.
class BannerButton extends StatelessWidget {
  const BannerButton({super.key, required this.label, required this.onPressed});

  final String label;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => TextButton(
        onPressed: onPressed,
        child: Text(label, style: const TextStyle(color: Attention.pendingFg)),
      );
}

/// One banner for every release counting down on the PC: how many scans, how long is left,
/// where they will go, and "Cancel" (SPEC §6.6 rule 5). Re-reads the clock while it is shown.
class CountdownBanners extends StatefulWidget {
  const CountdownBanners({super.key, required this.book, this.onCancel});

  final ScanBook book;

  /// Called when "Cancel" is tapped: the banner is about to go and the screen to move.
  final VoidCallback? onCancel;

  @override
  State<CountdownBanners> createState() => _CountdownBannersState();
}

class _CountdownBannersState extends State<CountdownBanners> {
  Timer? _tick;

  @override
  void initState() {
    super.initState();
    _tick = Timer.periodic(const Duration(milliseconds: 250), (_) {
      if (mounted && widget.book.countingDown.isNotEmpty) setState(() {});
    });
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    return ListenableBuilder(
      listenable: widget.book,
      builder: (context, _) => Column(children: [
        for (final r in widget.book.countingDown)
          AttentionBanner(
            key: ValueKey('countdown-${r.id}'),
            icon: Icons.timer,
            text: _text(l, r, DateTime.now()),
            actions: [
              if (widget.book.canCancelRelease)
                BannerButton(
                  label: l.cancel,
                  onPressed: () {
                    widget.onCancel?.call();
                    widget.book.cancelRelease(r);
                  },
                ),
            ],
          ),
      ]),
    );
  }

  String _text(L l, ReleaseRun r, DateTime now) {
    final seconds = (r.left(now).inMilliseconds / 1000).ceil();
    final target = r.target;
    return target == null || target.isEmpty
        ? l.countdownBannerNoTarget(r.count, seconds)
        : l.countdownBanner(r.count, seconds, target);
  }
}
