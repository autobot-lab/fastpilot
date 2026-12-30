# E18 spike

Throwaway code for real iPhone testing without a matching Xcode. Not part of the fastpilot
workspace and not shipped.

`e18-b1/` is one tool for the whole way: sign the unsigned runner with a certificate and
development profile already on this Mac, install it, mount a developer image only if none is
mounted, open the tunnel without sudo, start XCTest without xcodebuild, take one screenshot, do one
tap, stop. Each step prints PASS or FAIL and the run stops at the first FAIL. USB only.

- `check-mac` reads this Mac only. `check` also reads the phone. Neither changes anything.
- `run <ipa> <folder>` does the whole way and writes what it changed to an undo list in the folder.
- `undo <folder>` removes the runner and unmounts the image only if `run` mounted it.
- Run it without a command to see all commands.

Signing goes through Apple's `codesign`. The key stays in the Keychain. No Apple ID.

`cargo test --locked` needs macOS. It runs against a fake phone on a Unix socket, a local fake of
Apple's image signing server and a throwaway certificate in a temporary keychain.
`E18_IPA=<path>` uses the IPA from the `ios runner ipa` workflow instead of a small one.

Do not run `check`, `run` or `undo` on a real phone without the owner's yes, and do not paste the
output in public: error texts of the phone can hold details this tool does not know.
