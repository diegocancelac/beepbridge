// The bottom sheet that asks for field values (SPEC §11.1.5): after a scan for the `each`
// fields, and for the batch fields when a batch starts or one of them is edited.

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../model.dart';
import '../rules.dart';

/// What the sheet came back with: the values, or `null` when nothing was confirmed. [stale]
/// says the sheet closed by itself because what it was asking is not valid any more.
typedef FieldAnswers = ({Map<String, String>? values, bool stale});

/// Asks for [fields]. [initial] fills the form and [suggestions] offers the last value of a
/// field. While it is open [stale] is asked again on every change of [changes]; only the
/// buttons and the back gesture close it otherwise, so a stray touch never drops a scan.
Future<FieldAnswers> askFields(
  BuildContext context, {
  required String title,
  String? subtitle,
  required List<PhoneField> fields,
  Map<String, String> initial = const {},
  Map<String, String?> suggestions = const {},
  required Listenable changes,
  required bool Function() stale,
}) async {
  final answers = await showModalBottomSheet<FieldAnswers>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    isDismissible: false,
    enableDrag: false,
    builder: (_) => FieldSheet(
      title: title,
      subtitle: subtitle,
      fields: fields,
      initial: initial,
      suggestions: suggestions,
      changes: changes,
      stale: stale,
    ),
  );
  return answers ?? (values: null, stale: false);
}

class FieldSheet extends StatefulWidget {
  const FieldSheet({
    super.key,
    required this.title,
    this.subtitle,
    required this.fields,
    required this.initial,
    required this.suggestions,
    required this.changes,
    required this.stale,
  });

  final String title;
  final String? subtitle;
  final List<PhoneField> fields;
  final Map<String, String> initial;
  final Map<String, String?> suggestions;
  final Listenable changes;
  final bool Function() stale;

  @override
  State<FieldSheet> createState() => _FieldSheetState();
}

class _FieldSheetState extends State<FieldSheet> {
  late final Map<String, TextEditingController> _text = {
    for (final f in widget.fields)
      if (f.type != FieldType.choice) f.id: TextEditingController(text: widget.initial[f.id] ?? ''),
  };
  late final Map<String, String> _choice = {
    for (final f in widget.fields)
      if (f.type == FieldType.choice)
        f.id: f.options.contains(widget.initial[f.id]) ? widget.initial[f.id]! : '',
  };
  final _errors = <String, FieldError>{};
  bool _closed = false;

  @override
  void initState() {
    super.initState();
    widget.changes.addListener(_check);
  }

  @override
  void dispose() {
    widget.changes.removeListener(_check);
    for (final c in _text.values) {
      c.dispose();
    }
    super.dispose();
  }

  void _check() {
    if (mounted && widget.stale()) _close((values: null, stale: true));
  }

  void _close(FieldAnswers answers) {
    if (_closed) return;
    _closed = true;
    Navigator.pop(context, answers);
  }

  String _value(PhoneField f) =>
      f.type == FieldType.choice ? _choice[f.id]! : _text[f.id]!.text.trim();

  void _set(PhoneField f, String value) => setState(() {
        if (f.type == FieldType.choice) {
          _choice[f.id] = value;
        } else {
          _text[f.id]!.text = value;
        }
        _errors.remove(f.id);
      });

  void _confirm() {
    final errors = {
      for (final f in widget.fields) f.id: ?fieldError(f, _value(f)),
    };
    if (errors.isNotEmpty) {
      setState(() {
        _errors
          ..clear()
          ..addAll(errors);
      });
      return;
    }
    _close((values: {for (final f in widget.fields) f.id: _value(f)}, stale: false));
  }

  String? _errorText(L l, PhoneField f) => switch (_errors[f.id]) {
        null => null,
        FieldError.required => l.fieldRequired,
        FieldError.number => l.fieldNotNumber,
        FieldError.choice => l.fieldNotChoice,
        FieldError.tooLong => l.fieldTooLong(maxFieldChars),
      };

  Widget _field(BuildContext context, L l, PhoneField f, {required bool focus}) {
    final label = f.required ? f.label : l.fieldOptional(f.label);
    final last = widget.suggestions[f.id];
    final suggest = last != null && last.isNotEmpty && last != _value(f) && fieldError(f, last) == null;
    final error = _errorText(l, f);
    final theme = Theme.of(context);
    return Padding(
      key: ValueKey('field-${f.id}'),
      padding: const EdgeInsets.only(bottom: 12),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (f.type == FieldType.choice) ...[
          Text(label, style: theme.textTheme.titleSmall),
          const SizedBox(height: 4),
          Wrap(spacing: 8, runSpacing: 4, children: [
            for (final o in f.options)
              ChoiceChip(
                label: Text(o),
                selected: _choice[f.id] == o,
                // Tapping the chosen option of an optional field leaves it empty.
                onSelected: (on) => _set(f, on || f.required ? o : ''),
              ),
          ]),
          if (error != null)
            Text(error, style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.error)),
        ] else
          TextField(
            controller: _text[f.id],
            autofocus: focus,
            keyboardType: f.type == FieldType.number
                ? const TextInputType.numberWithOptions(signed: true, decimal: true)
                : TextInputType.text,
            textInputAction: f == widget.fields.last ? TextInputAction.done : TextInputAction.next,
            decoration: InputDecoration(labelText: label, errorText: error),
            onChanged: (_) => setState(() => _errors.remove(f.id)),
            onSubmitted: f == widget.fields.last ? (_) => _confirm() : null,
          ),
        if (suggest)
          ActionChip(
            avatar: const Icon(Icons.history, size: 16),
            label: Text(l.fieldLast(last)),
            onPressed: () => _set(f, last),
          ),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final theme = Theme.of(context);
    final firstTyped = widget.fields.where((f) => f.type != FieldType.choice).firstOrNull;
    return Padding(
      // Stays above the keyboard.
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(20),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(widget.title, style: theme.textTheme.titleMedium),
          if (widget.subtitle != null)
            Text(widget.subtitle!, maxLines: 2, overflow: TextOverflow.ellipsis),
          const SizedBox(height: 16),
          for (final f in widget.fields) _field(context, l, f, focus: identical(f, firstTyped)),
          Row(mainAxisAlignment: MainAxisAlignment.end, children: [
            TextButton(
              onPressed: () => _close((values: null, stale: false)),
              child: Text(l.cancel),
            ),
            const SizedBox(width: 8),
            FilledButton(onPressed: _confirm, child: Text(l.confirm)),
          ]),
        ]),
      ),
    );
  }
}
