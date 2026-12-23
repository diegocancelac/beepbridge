# Phase 3 manual checklist

Automated tests cover the logic; this list is what a person checks on real systems.
Systems: **Linux** (GNOME Wayland), **Windows** (the `.exe` artifact of the CI job),
**Android** (the APK artifact), **macOS** (the `.app` artifact). Each block adds its own
section below as it lands.

## Fields

Needs the PC app and the Android app (artifacts of the PR). Update the phone app over the
previous version, without uninstalling, with a few scans pending and some in the history:
after the update they are still there and new scans keep counting from the same number.

### Editor (Linux, then Windows and macOS)

1. *Profiles* → "Inventory". Add *Lot* (text, once per batch, required), *Quantity*
   (number, after every scan, default `1`) and *Size* (choice `S`, `M`, `L`, after every
   scan). Put *Lot* before the code (`LOT-`, *Lot*, `Tab`) and *Quantity* and *Size* after
   it (`Tab`, *Quantity*, `Tab`, *Size*, `Enter`).
2. The preview shows a sample for each field. *Save*, then *Test in 5 s* into a text
   editor: it types what the preview shows.
3. Reorder and rename fields: the tokens still point at the same field.
4. Delete a field that a token uses: a warning appears in the page. *Keep it* changes
   nothing; *Delete field* removes the field and its tokens. Undo by selecting the profile
   again before saving.
5. Try to save an empty label, and a choice without options: refused with the field
   number, and the saved profile is unchanged.
6. Light and dark theme, Spanish and English: nothing overlaps at the smallest window
   size. Every control can be reached with the keyboard.

### Phone, scanning

1. Select "Inventory" on the phone. A sheet asks for *Lot* at once. Fill it in: a chip
   shows it on the scanner.
2. Scan a code: the sheet shows the code, a numeric keyboard for *Quantity* (check that
   `-`, `.` and `,` can be typed), `1` filled in and chips for *Size*. Confirm: the PC
   types everything in order.
3. With the sheet open, point the camera at other labels: nothing else is read. Confirm
   with the same label still in view: it is not scanned a second time. Move it away and
   bring it back: it is.
4. *Cancel*, and on another scan the back gesture: "Scan discarded", nothing is typed and
   the pending count does not change. A touch outside the sheet and a swipe down do
   nothing. After a cancel, the label still in view does not reopen the sheet.
5. The next sheet offers "Last: …" under *Quantity*.
6. In *Burst* mode, pass three labels: one sheet each, one after the other.
7. Manual entry: the same sheet appears after typing the code.
8. Change *Lot* from its chip, then scan: the new value is typed; earlier scans in the
   history keep the old one. *New batch* asks for *Lot* again.
9. TalkBack: the fields, chips and buttons are announced by name; errors are read. Large
   system font: the sheet scrolls and its buttons stay reachable with the keyboard open.

### Phone, offline and changes on the PC

1. Close BeepBridge on the PC. Scan twice, changing *Lot* in between. Force-stop the phone
   app and open it again: both are pending, each with its own values in *Pending*. Start
   the PC app, *Send all*: after the countdown each is typed with its own values.
2. Open the sheet on the phone, then change a field of the profile on the PC and save: the
   sheet closes and a dialog says to scan again. Nothing is typed.
3. With a scan pending, add a required field to the profile on the PC, then send it: it is
   rejected ("a field is missing or not valid") and nothing is typed.
4. With a scan pending, delete the profile on the PC, then send it: rejected, nothing
   typed.

### Line breaks

On the PC set "Inventory" to map CR and LF in the code to the `Enter` key. Put a line
break in a text field on the phone (paste two lines): the PC types the text on one line
and presses no `Enter` of its own for it.

### Typed only in part

Set the profile's delay between characters to 200 ms. Scan into a text editor and switch
window while it types (Linux/X11, Windows or macOS; Wayland cannot watch the focus). Phone
and PC say "Typed only in part"; the phone's notice and *Pending* say to delete what was
written before *Resend*.

## Scan log on the PC

The files are in `Documents/BeepBridge/`. Run this on Linux and Windows; on macOS run the
first block and *Documents permission*.

### Open it in a spreadsheet

1. Scan a few codes with "Inventory", one of them starting with `=` or `-` and one with
   leading zeros typed by hand (`00123`).
2. *Status* → *Open scan log folder*: the file manager shows one file per day and profile.
3. Open the file in Excel (Windows, macOS) or LibreOffice Calc: accents are right and
   each value is in its column, with the separator of the app's language. The `=` value
   shows as text with a leading `'` and nothing is calculated. (The spreadsheet may drop
   leading zeros on its own when it imports numbers; the file itself keeps them.)
4. *Settings* → *CSV separator*: change it, scan again: a new `_2` file, and the old one is
   unchanged. The same when *Protect against formulas* is switched off and when a field of
   the profile is renamed.

### File open while scanning (Windows)

1. With today's file open in Excel, scan three codes. They are typed as usual, no warning
   appears, and they are in `…_2.csv`.
2. Close Excel and scan again: the row goes to `…_2.csv`, the newest file.
3. Note: LibreOffice does not lock the file; saving from it while scanning overwrites rows.

### Folder without permission

1. Make the folder read-only, including its files (Linux: `chmod -R a-w
   ~/Documents/BeepBridge`; Windows: *Settings* → choose a folder you cannot write, or
   deny *Write* in its security tab).
2. Scan three codes into a text editor: they are typed and the phone says *sent*.
3. Within a few seconds: one notification, the tray icon with the amber dot and the menu's
   first line "Scan log not saved: 3 rows pending", a red banner on every section, and the
   banner "PC is not saving the scan log" on the phone.
4. Quit BeepBridge and start it again: the rows are still pending.
5. Restore the permission: within 5 s the three rows are written in the order typed, the
   warnings clear on PC and phone, and one notification says 3 rows were written.
6. Repeat and use *Choose another folder*: the pending rows are written there. While the
   folder dialog is open, a scan from the phone is not typed into it.
7. *Settings* → switch the log off with rows pending: it asks in the page first.
8. Put the folder on a network share or a USB drive and disconnect it while scanning:
   typing stays as fast as before and the warning appears.

### Documents permission (macOS)

Needs the `.app` of the CI job with Accessibility already granted. To be asked again, quit
BeepBridge and run `tccutil reset SystemPolicyDocumentsFolder cc.diegocancela.beepbridge`.

1. **Allow.** Reset and open BeepBridge: macOS asks for access to the Documents folder and
   shows "BeepBridge saves the CSV log of your scans in your Documents folder." Allow it.
   No warning appears, and a scan is typed and gets its row in `Documents/BeepBridge/`.
2. **Don't allow.** Reset, open and refuse. Scan three codes into a text editor: they are
   typed and the phone says *sent*. The red banner says "There is no permission to write in
   the folder." with 3 rows waiting, and the phone shows "PC is not saving the scan log".
3. **Allow later.** With those rows pending, open *System Settings* → *Privacy & Security*
   → *Files and Folders* → BeepBridge and switch on *Documents Folder*. If macOS offers to
   quit and reopen BeepBridge, accept. The three rows are written in the order typed
   (within 5 s, or as soon as it starts again) and the warnings clear.
4. **Answer after more than 10 s.** Reset and open, and leave the question unanswered.
   Click into a text editor, so that typed keys do not go to the question, and scan two
   codes: they are typed as fast as usual. After 10 s the red banner says "The folder does
   not answer…". Then allow: the two rows are written and the warnings clear. Repeat and
   refuse: the banner changes to the permission message and the rows stay pending.

## History and export (Android, and iOS when it can be tested)

Update the app over the previous version first: the old scans are in *History* with their
field labels, and an export names their profile.

1. Scanner menu → *History*: batches, newest first; open one. Filter by a code, a field
   value, a state and, with two PCs, a PC.
2. Batch menu → *Export CSV* → save to Files or send it to a PC: open it in a spreadsheet
   and check columns, accents, times with their offset and every state (include a pending,
   a discarded and a failed scan).
3. *Export by dates* over two days: only those days are in the file. A range with nothing
   says so.
4. Close the share sheet without choosing, then share to an app that is slow to read (mail
   draft): the attachment still opens.
5. Delete a batch with a pending scan: the pending one stays. Delete the current batch with
   duplicate guard *never in batch*: it warns, and those codes scan again. The field sheet
   no longer suggests last values.
6. *Settings* → *Keep history* → 30 days: it asks first. Spanish and English, light and
   dark, large system font: nothing is cut off.
