// About: version, licence, author and source links, with the third-party licences as a
// secondary entry. Every entry has an icon and a label.

import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';

const siteUrl = 'https://diegocancela.cc';
const repoUrl = 'https://github.com/diegocancelac/beepbridge';

/// Opens a link in the system browser; false when nothing could handle it.
typedef LinkOpener = Future<bool> Function(Uri uri);

Future<bool> openInBrowser(Uri uri) => launchUrl(uri, mode: LaunchMode.externalApplication);

class AboutScreen extends StatelessWidget {
  const AboutScreen({super.key, this.openLink = openInBrowser});

  final LinkOpener openLink;

  Future<void> _open(BuildContext context, String url) async {
    final l = L.of(context);
    final messenger = ScaffoldMessenger.of(context);
    var opened = false;
    try {
      opened = await openLink(Uri.parse(url));
    } catch (_) {
      opened = false;
    }
    if (!opened) messenger.showSnackBar(SnackBar(content: Text(l.linkOpenFailed)));
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(title: Text(l.about)),
      body: ListView(
        children: [
          ListTile(title: Text(l.appTitle), subtitle: Text(l.aboutVersion(appVersion))),
          ListTile(leading: const Icon(Icons.balance), title: Text(l.aboutLicense)),
          ListTile(
            leading: const Icon(Icons.person_outline),
            title: Text(l.aboutCreatedBy),
            trailing: const Icon(Icons.open_in_new),
            onTap: () => _open(context, siteUrl),
          ),
          ListTile(
            leading: const Icon(Icons.code),
            title: Text(l.aboutSource),
            trailing: const Icon(Icons.open_in_new),
            onTap: () => _open(context, repoUrl),
          ),
          const Divider(),
          ListTile(
            dense: true,
            title: Text(
              l.aboutThirdParty,
              style: theme.textTheme.bodyMedium?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => Navigator.of(context).push(
              MaterialPageRoute<void>(
                builder: (_) =>
                    LicensePage(applicationName: l.appTitle, applicationVersion: appVersion),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
