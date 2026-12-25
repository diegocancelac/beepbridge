# Memory after closing the window

Closing the window destroys the webview (SPEC P10): the tray, server and injector stay in
Rust, and "Open" in the tray menu (or starting BeepBridge again) builds a new window. This
check shows the memory that closing gives back. Without a tray (GNOME without the
AppIndicator extension) the window is kept and minimised instead, so there is nothing to
measure.

Use a release build (`cargo build --release -p beepbridge --features tauri/custom-protocol`
or the installed app). Debug builds and software rendering inflate every number, but not
the difference.

For each step, add up the app process and the webview processes it started.

1. Start BeepBridge and let the window load. Note the memory (**window open**).
2. Close the window with the X button. The tray icon stays; the phone stays connected.
   Wait 10 seconds and note the memory again (**window closed**).
3. Open the window from the tray menu. A new window loads; memory goes back up.

Also check that nothing stops while the window is closed: pair or scan from a phone, or
run `fake_phone` (see [CONTRIBUTING](../../CONTRIBUTING.md#development)), and the scan is typed.

## Windows

Task Manager → *Processes* groups `beepbridge.exe` with the `msedgewebview2.exe` processes
it started: expand the BeepBridge entry and add the *Memory* column of its children (or
use *Details* with the column *Memory (private working set)*). Or from PowerShell, with
BeepBridge running:

```powershell
function Show-BBMemory($label) {
  $all = Get-CimInstance Win32_Process
  $ids = @((Get-Process beepbridge).Id)
  $level = $ids
  while ($level.Count -gt 0) {
    $level = @($all | Where-Object { $level -contains $_.ParentProcessId } | ForEach-Object ProcessId)
    $ids += $level
  }
  $tree = $all | Where-Object { $ids -contains $_.ProcessId }
  $mb = [math]::Round(($tree | Measure-Object WorkingSetSize -Sum).Sum / 1MB)
  "{0}: {1} MB in {2} processes" -f $label, $mb, @($tree).Count
}
Show-BBMemory "window open"      # run, then close the window and wait 10 s
Show-BBMemory "window closed"    # run again
```

`WorkingSetSize` counts pages shared with other processes in each of them, so it
overstates the total; compare the two lines, not the absolute value. After closing, the
`msedgewebview2.exe` renderer and GPU processes should be gone.

## Linux

```sh
pid=$(pgrep -x beepbridge)
for p in $pid $(pgrep -P $pid; pgrep -P $(pgrep -P $pid)); do
  awk '/^Pss:/ {print $2}' /proc/$p/smaps_rollup
done | awk '{s+=$1} END {print s/1024 " MiB"}'
```

After closing, `WebKitWebProcess` is gone; `WebKitNetworkProcess` and the memory WebKit
left in the app process stay until the app exits.
