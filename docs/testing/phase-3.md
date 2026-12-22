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
