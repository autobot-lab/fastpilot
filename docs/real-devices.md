# Real devices: setup

fastpilot drives physical phones with the same tools as emulators and simulators. Nothing is
installed on a phone except fastpilot's own helpers (Android agent; iOS runner + host app).

## Android (Xiaomi/Redmi/POCO, Samsung, Pixel)

1. Developer options → **USB debugging** on; plug in, allow the computer (tick *Always allow*).
2. Xiaomi/Redmi/POCO also: **Install via USB** and **USB debugging (Security settings)** (needs a
   Mi account and a SIM). Samsung: turn off **Auto Blocker**.
3. Battery: *No restrictions* (Xiaomi, plus Autostart) / *Unrestricted* (Samsung) for
   `com.fastpilot.agent`. Screen lock: Swipe or None, or keep the phone unlocked; a PIN is never
   automated.
4. `session { action: devices }` shows it as `android-device:<serial>`; start with
   `device: android-device:<serial>` (needed only when several are attached).

fastpilot saves the phone's animation scales and stay-awake setting before changing them and
restores them when the session stops. Unauthorized/offline phones are listed with what to do.

## iPhone / iPad (iOS 17+; iOS 26 needs Xcode 26)

**With buttons (fastpilot 0.7.6 and later).** Plug the iPhone in, unlock it and tap **Trust**. Then open
**Device** in `fastpilot ui` (or ask Chat to check your real device): the **Set up this iPhone** card lists
the steps and checks them again by itself every few seconds.

- **Xcode new enough for the phone's iOS.** If not, the card says so and has an **Open App Store**
  button. If several Xcodes are installed and a newer one can test the phone, it offers **Use Xcode x.y**
  (fastpilot uses it for its own commands; nothing is changed on your Mac and no `sudo` is typed).
- **Developer Mode** on the iPhone (Settings → Privacy & Security → Developer Mode, then restart it).
- **Apple ID in Xcode** (Xcode → Settings → Accounts; a free one is fine). One team is used
  automatically; with several, you pick one from a list once.
- **Install helper on iPhone** builds the helper app from sources inside the fastpilot program, signs
  it with that team and installs it on this iPhone only. A free Apple ID's helper works for 7 days; the
  card shows **Reinstall helper** before it stops. The first time, trust your Apple ID on the iPhone
  (Settings → General → VPN & Device Management).
- **App to test**: pick it from the list of apps on the iPhone. (**More options** lets you type the bundle id of an app that is on the phone.)

Apple still requires the Xcode, the Apple ID and Developer Mode. Plugged-in phones must be allowed
first (the card asks, or turn on `allow_physical_devices`). The steps below do the same by hand, for a
source checkout or for the terminal.

1. Mac: install the Xcode that matches the phone's iOS, `sudo xcode-select -s /Applications/Xcode.app`,
   open it once. Xcode → Settings → Accounts → add your Apple ID (a free personal team works).
2. iPhone: USB, unlock, **Trust This Computer**; Settings → Privacy & Security → **Developer Mode**
   (restart); Auto-Lock → Never.
3. Build the runner for the phone (free profiles last 7 days: repeat weekly):

```bash
FASTPILOT_IOS_TEAM=<team id> FASTPILOT_IOS_BUNDLE_PREFIX=com.<you>.fastpilot ios-runner/build.sh --device <udid>
```

4. First install: Settings → General → VPN & Device Management → trust your developer certificate.
   iOS 26 may also need Settings → Developer → **Enable UI Automation**.
5. Check everything: `fastpilot ios doctor` (each problem comes with its fix).
6. Start with `device: ios-device:<udid>`. A physical iPhone is never picked unless named.

Free Apple ID budget: 3 apps signed by you per device = host + runner + the app under test.
Install your app yourself: `xcrun devicectl device install app --device <udid> <App.app>`.

Transport: USB via usbmux (default; the runner listens on loopback only). With
`FASTPILOT_IOS_TRANSPORT=tunnel` fastpilot uses the CoreDevice tunnel instead (Wi-Fi after
pairing) and the runner listens on every interface. Either way the first request must carry a
random per-start token, and an unauthenticated client is dropped after 5 s.

One session per phone at a time; stopping the session quits the runner and xcodebuild (the next
session starts them again).

On a device: `openLink` works (iOS 16.4+), `clearState` works for development-signed apps,
`setPermissions` supports `unset`; `clearKeychain`, `setLocation`, `pushNotification`, allow/deny
permissions and screen recording are simulator-only and report `unsupported`.

## WKWebView content (simulator and iPhone)

Web content inside the app is read and driven through the Web Inspector, like Safari's Develop
menu: the DOM is merged into the snapshot under the web view, and `tapOn`, `inputText` and
`evalScript` on web elements go through the inspector protocol. Needed:

1. The app sets `webView.isInspectable = true` (iOS 16.4+; a debug-build flag is enough).
2. iPhone only: Settings → Safari (Apps → Safari on iOS 18+) → Advanced → **Web Inspector** on,
   USB cable, phone unlocked. `fastpilot ios doctor` reports whether the service answers.

The simulator uses its `webinspectord_sim` socket (`FASTPILOT_WEBINSPECTOR_SOCKET` overrides when
several simulators are booted). A device uses lockdownd's `com.apple.webinspector` service over
usbmux with TLS from this Mac's pair record; the RemoteXPC (`.shim.remote`) variant is not
implemented. Without an inspectable page the snapshot keeps the native accessibility tree and
`evalScript` reports `unsupported` with these steps.

Limits: web taps are DOM `click()`s and typing uses `insertText` (no touch events); with several
WKWebViews the first page listed is used; bounds ignore a translucent bar's content inset.
