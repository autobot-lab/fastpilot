# E18 spike

Throwaway code for real iPhone testing without a matching Xcode. Not part of the fastpilot
workspace and not shipped.

- `e18-launch/`: installs the runner as one IPA and starts it over usbmuxd with no Xcode and no
  sudo, on `idevice` pinned to `=0.1.69`. `cargo test --locked` runs it against a fake phone on a
  Unix socket. `E18_IPA=<path>` uses the IPA from the `ios runner ipa` workflow instead of a small one.
- `e18-identity/probe.m`: shows whether this Mac can make Apple's device identity headers itself.
  Prints names and lengths, never values. No Apple ID and no sign-in.
