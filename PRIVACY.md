# TimberStat Privacy Policy

Effective 1 January 2027

This policy covers the TimberStat desktop app and the `timberstat-cli` command-line tool, published by
Homestead Systems (ItzDabbzz). It applies to version 0.5.2 and later. Other Homestead products and
websites have their own policies.

## Summary

- TimberStat works on your computer. It has no account, telemetry, analytics, advertising or
  automatic crash reporting.
- Your files, file names, scan results and duplicate-file results are never sent to us.
- Saved scans, settings and logs are stored only on your computer, in your user profile.
- On Windows, the app contacts GitHub to check for updates. That is the only connection it makes to
  an internet service on its own.

## What TimberStat reads

To show what fills a drive, TimberStat reads the names, folders, sizes, dates, attributes and file
identifiers of the files in the locations you scan. A Fast scan reads this from the drive's file
table, with administrator permission that you grant in a Windows prompt. It can include the names of
files in other users' folders on that drive.

Some features read more, when you use them:

- Duplicate search and hashing read file contents to compare files. Duplicate results are kept in
  memory and are gone when you close the app, unless you export or save them yourself.
- Archive tools read the archives you open or create.
- The uninstall tool reads the list of installed programs and the files and registry entries that
  belong to them.

## What is stored on your computer

The paths below are for an installed copy on Windows. On Linux, the same kinds of files go to your
user configuration and data folders.

| Data | Contents | Location | Kept until |
| --- | --- | --- | --- |
| Settings and workspaces | Preferences, layouts, excluded folders, bookmarks, saved searches, up to 20 recent searches and 15 recent folders | `%APPDATA%\TimberStat\config` | You change or delete them |
| Saved scans and snapshots | Scanned location, time of the scan, and the names, folders, sizes, modified dates, attributes, file identifiers and hard-link status of files. Never file contents | `%LOCALAPPDATA%\TimberStat\data\scans` | You delete them |
| Last scan: on Windows the last Fast scan of each drive (0.6.0 and later), on Linux the last scan | The same details as a saved scan. Saved automatically, [unless you turn it off](#the-last-scan) | `%LOCALAPPDATA%\TimberStat\data\scans\.incremental` | The next such scan replaces it, you turn the setting off, or you delete it |
| Logs | App events, timings and errors, which can include file and folder paths | `%LOCALAPPDATA%\TimberStat\data\logs` | Only the newest 20 log files are kept |
| Exports | The scan or chart data you choose to export, including file names and paths | `%APPDATA%\TimberStat\config\exports` and `%LOCALAPPDATA%\TimberStat\data\logs\exports`, or the file you name in the CLI | You delete them |
| Registry backups | Registry entries saved before the uninstall tool removes them | `%LOCALAPPDATA%\TimberStat\uninstall-backups` | You delete them |
| Fast scan working files | The file listing passed from the administrator helper to the app | `%LOCALAPPDATA%\TimberStat\fast` | Removed after use. A crash can leave them behind |

In portable mode these files go to the `data` folder beside the program instead, except registry
backups, which stay in the location above.

### The last scan

After each Fast scan, the app saves the result so that it can show it again the next time it starts
and so that the next Fast scan of that drive reads only what changed. This holds the names and
folders of the files on the drive, including other users' folders. **Catch up** in the footer reads
the drive's change journal, with administrator permission, and saves the updated result.

To turn this off, open Settings, choose **Charts and scanning** and switch off **Keep the last
scan** (`keep_last_scan` in `config.json`). That deletes the saved last scan of every drive at once,
and nothing new is saved. Each Fast scan then reads the whole file table. Switching it off does not
delete scans you saved yourself, exports or logs. The setting arrived after 0.6.0; version 0.6.0
saves these files with no way to turn it off. The command-line tool does not save them.

On Linux there is no Fast scan. The app saves the result of each scan instead, as one file that the
next scan replaces, and shows it at the next start. The same setting turns it off.

These files are not encrypted by TimberStat. Programs running under your user account, and
administrators of the computer, can read them.

## What is sent over the internet

**Update check (Windows).** When the app starts, it asks GitHub for the latest TimberStat release. If
you confirm an update, the app downloads it from GitHub. These requests carry the name
`TimberStat-updater` and, like any internet request, show GitHub your IP address. They contain no file
names, scan data or identifier for you or your computer. GitHub handles them under the
[GitHub Privacy Statement](https://docs.github.com/site-policy/privacy-policies/github-privacy-statement).
We do not receive your IP address from these requests. The app has no setting to turn the check off;
you can block its internet access in your firewall, and everything else keeps working. The
command-line tool and the Linux app do not check for updates.

**Links.** Links in the app open in your web browser, and the site you visit has its own policy.

**Network drives.** If you scan or manage files on a network location, that traffic goes between your
computer and that location.

## Sharing

We do not collect, sell or share your data, because TimberStat does not send it to us. If you attach a
log, export or screenshot to a GitHub issue, it becomes public. Check it for file names and paths
first.

## Deleting your data

Close TimberStat, then delete any of the folders listed above. To remove everything from an installed
copy, delete `%APPDATA%\TimberStat` and the `data`, `fast` and `uninstall-backups` folders in
`%LOCALAPPDATA%\TimberStat`. For a portable copy, delete its `data` folder and the
`uninstall-backups` folder. You can clear recent searches in the app, and turning off [Keep the last scan](#the-last-scan)
deletes those files.

Uninstalling TimberStat does not delete these files, so remove them yourself if you no longer want
them. Because we hold none of this data, we cannot access or delete it for you.

## Changes

Changes are published on this page with a new effective date. Earlier versions stay available in the
[file history](https://github.com/the-homestead/TimberStat/commits/main/PRIVACY.md).

## Contact

Ask questions in [GitHub issues](https://github.com/the-homestead/TimberStat/issues). Issues are
public, so leave out personal information. Report security problems privately, as described in the
[security policy](https://github.com/the-homestead/TimberStat/blob/main/SECURITY.md).
