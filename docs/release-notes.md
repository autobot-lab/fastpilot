## What's new in 0.7.6

Chat keeps going while it works, long messages fit, and a real iPhone is set up with buttons.

- **Chat keeps going while it works.** Type your next message at any time. It waits in line as *Queued · sends when this answer ends* (up to 5, each with **Remove** and **Undo**) and goes to the bot as soon as the answer ends. **Stop** still stops the answer. If the answer stops with an error, your queued messages come back in the box.
- **Try again keeps what you typed.** It sends the failed message again and does not empty the box.
- **Long test plans fit.** You can send up to **50,000 characters** in one message (the limit was 4,000). A long message is folded in the chat with **Show all**; the box counts from 45,000 and tells you before it is too long.
- **A real iPhone is set up with buttons.** The Device page and Chat show one **Set up this iPhone** card: Xcode new enough, iPhone trusted, Developer Mode, Apple ID, **Install helper on iPhone**, then pick the app from the list of apps on the phone. If your default Xcode is too old, **Use Xcode** lets fastpilot use a newer one for its own work only. No terminal commands, no team id, no bundle id to type.
- When you ask Chat to use the iPhone before it is set up, the card shows in the chat; after you pick the app, the answer **goes on without a reload**.
- The app list says plainly when your app is not on the iPhone yet, using the app's whole name.

### Upgrade note
- Apple still needs Xcode (new enough for the phone's iOS), an Apple ID signed in to Xcode (a free one is fine) and Developer Mode on the iPhone.

### Known limits
- The iPhone setup was tested with stand-in Apple tools, **not yet on a real iPhone**. Please tell us what you see.
- After **Use Xcode**, the "check results" list on the Device page can still say the old Xcode (for example "Xcode 16.1 · Ready"), also after Check again.
- After **Try again**, the line "Your queued messages are back in the box." can stay on screen while the new answer works.
- Both are planned for 0.7.7. The known limits of 0.7.5, 0.7.4, 0.7.3 and 0.7.2 still apply.

## What's new in 0.7.5

Live and Device are more honest, and Chat keeps finding your saved tests.

- **Live shows the Android or iPhone screen again** when you start with just `fastpilot`. In 0.7.4 it could say "no picture from this session". Now, if the screen cannot be shown, it says why.
- **Device** tells you when Claude Code is installed but **not signed in**, with a **Sign in to Claude** button. `fastpilot doctor` says it too.
- Emulators show **their own names** (and serial) on Device, so two of them are no longer both called "Emulator". `fastpilot demo` uses the device you chose for tests.
- The iPhone row says **set up iPhone testing first** until the one-time setup is done.
- `fastpilot demo` opens **Demo shop** first and leaves **My tester** as it was.
- Chat keeps finding your saved tests when you start `fastpilot` in another folder. Before, after your first message, "run the demo tests" could say there were no saved tests. Chat history from older versions moves into the app's folder.
- Counts read right: "1 needs attention", "1 fix can be applied".

### Safety
- Chat resumes a Claude conversation only when its session id has the normal format (a UUID). Anything else starts a new conversation, so a planted history file cannot pass extra options to Claude Code.

### Known limits
- Small known issues are planned for 0.7.6, for example an empty message box when "Make a test" opens a Chat that already has a conversation.
- The known limits of 0.7.4, 0.7.3 and 0.7.2 still apply.

## What's new in 0.7.4

Chat now follows the model you chose for each agent.

### Chat uses the agent's Explore and repair model
- **Chat answers with the agent's Explore and repair model:** a Claude model or another provider (OpenAI, OpenRouter, Groq, Ollama, Other). Pick it on the **Model** tab; the tab says what goes to that provider.
- **No silent switch.** If that provider does not answer, Chat stops with one line and nothing is switched for you.
- **A model or provider change starts Chat fresh,** so earlier messages do not go to the new provider.

### Upgrade note
- Agents that never chose a model and whose default Explore and repair model is not Claude now chat with that provider.

### Known limits
- Only Claude was tried with real accounts; other providers were tested with a local fake server.
- The known limits of 0.7.3 and 0.7.2 still apply.

## What's new in 0.7.3

### Fixes
- **All tabs show on every agent from the start:** Chat, Live, Skills, Schedules, History, Memory, Map, Model, About. Before, a new agent showed only Chat, Live and About until a test was saved, so you could not pick its model. Empty tabs now say what to do next, with a **Make a test in Chat** button that opens that agent's Chat.

### Known limits
- Released without the full release gate, by the owner's choice; CI and the regression test passed.
- The known limits of 0.7.2 still apply.

## What's new in 0.7.2

Pick the AI model for each agent, share a report of a run, and type one-time codes during a test without ever saving them. fastpilot is now under the MIT license.

### A model for each agent
- **Replay and Explore models per agent.** Each agent can run its replays on one model and its exploring and repairing on another. The **Model** tab (and Settings › AI model) shows both, with **Undo** after a change. "Default" follows the Settings model.
- **Providers.** Claude Code is built in. Add **OpenAI**, **OpenRouter** or **Groq** with just a key, **Ollama** running on this Mac (found by itself, no key), or **Other**: any OpenAI-compatible server by its address.
- **The model list comes from the provider.** If a provider cannot list its models, you can type a model id. Keys are kept in your computer's key store, tied to that provider's own address, and sent only there.
- **No silent switch.** If a provider does not answer, refuses the key, or no longer has the model, the test stops with a plain line. fastpilot does not start another model for you. Removing a provider puts its agents back on the default and says which.
- The run report names the model used. From the terminal: `fastpilot agent model` and `fastpilot provider list|add|remove|refresh|models`. For Claude Code: the `providers` tool and the `model` action of `agents`. No key is ever taken on a command line or by Claude Code.
- **Only Claude has been tested in practice.** Other providers were tested against stand-in servers, not real accounts. Text from the page goes to the provider you pick; the dashboard says so when you add one.

### Reports
- **"Make a report of the last run"** in Chat gives a **Test report** card with Open, Download (web page or Markdown) and Copy Markdown. **History** has **Make a report** on every run, and the terminal has `fastpilot report [<run-id>] [--open] [--markdown] [--list]`. Claude Code can use the new `reports` tool.
- fastpilot writes the report itself, so it works the same with any model. The web page opens offline. Passwords and card numbers in the text show as `***`, and nothing is uploaded.

### One-time codes
- **A code is asked once, while the step waits.** When a test needs an SMS or email code, the dashboard shows one hidden field above the message box for up to 3 minutes. The code goes to that run only and is never saved, sent to the AI, or written to a log.
- **If nobody types it,** the test stops at once with one red line, "Stopped at step N: no code was typed in 3 minutes. Say "run it again" when you have the code." It no longer tries again with a second model.
- A test that needs a code can be saved from Chat with no warning. In a terminal or a scheduled run nobody can type it: the run says so and does not pass.

### Easier to use
- **Live and About tabs for every agent,** from the first start, with Stop all and Remove in About.
- **Passwords can be 1 character** long, and short ones are hidden only where they appear as a whole value.
- **`fastpilot demo`** opens on the "Demo shop" agent with its three tests, and the demo tests sign in when run from Chat. The run ends with "All 3 demo tests passed.", and Chat posts the result when a run ends.
- **Rename an app from Chat.** Rename and model changes have **Undo**, and "undo that" undoes the last change Chat made.
- A waiting chat says "· 1 ahead", and every control shows a keyboard focus ring.

### Fixes
- **An app added from Chat uses its own password** when Chat runs a test, on Schedules › Run now, and on a schedule's timer. The password card and the test use the same name.
- If the wrong key is pasted, the dashboard now says "paste it again".
- Run results in Chat show page text without stray backslashes.

### Safety
- A step that reads a code from a web address (`readOtp`) never sends a saved password to another site.
- A session or a flow's own variables never ask for a one-time code before the own-site check.
- Chat changes a model only when your own message names it; text from a page or a ticket cannot pick where page text goes.

### License
- **fastpilot is now under the MIT license** (versions up to 0.7.1 were Apache-2.0). The npm package ships the `LICENSE` file, and the GitHub Action is under MIT too.

### Known limits
- **Report screenshots are not blurred.** They show the page as it was, including anything typed in a field. Look at them before you share a report.
- Schedules saved before 0.7.2 for an app added from Chat have no app: save them again from the dashboard.
- **Jira Cloud only** (addresses ending in `.atlassian.net`). A real Atlassian sign-in has not been tested by the maker yet.
- **Windows is not supported.** Homebrew is not available yet.
- Not tested yet: models other than Claude on real accounts, Linux, physical Android phones and iPhones, and the real Keychain in the release gate (it ran with a file store).

## What's new in 0.7.1

Full control from Chat: say what you want in the dashboard Chat, the terminal or Claude Code, and fastpilot does it at once and shows one result line with **Undo**.

### Full control from Chat
- **Dashboard Chat does what the pages do.** Pause, resume, change or run a schedule, ask "can we release?", turn the release watch on, switch app, or run a test, all in one sentence. The answer is a result line, not a card to approve.
- **Chat like a messenger.** An agents sidebar with many chats per agent (each keeps its own conversation), safe Markdown answers, **Stop** while it works, and a short queue when more chats run than allowed at once.
- **Start in Chat, no form.** The first screen is Chat. Paste your address and fastpilot adds the app itself; "test my Android app" or "my iPhone app" lists the apps on your running emulator or simulator and adds the one you pick.
- **Each Chat works in its own agent's app,** so a chat no longer touches another app.
- **Skills tab** per agent: General QA is always on, and specialist skills are switches. New agents start on General QA; an agent saved with no skill list becomes General QA (its old list is in `fastpilot undo --list`).
- **One look for every page.** "More options" is gone from the pages.

### Terminal and Claude Code
- **From the terminal:** `fastpilot app`, `fastpilot schedule`, `fastpilot secret`, `fastpilot agent skills` and `fastpilot agent stop`. A password is read from a hidden prompt or stdin, never from the command line.
- **For Claude Code:** the dashboard's pages and agents are MCP tools (`apps`, `tests`, `schedules`, `map`, `ship_check`, `secrets`, `memory`, `history`, `agents`). No tool accepts a password value.

### Undo and Stop
- **Undo for every change,** in Chat, the terminal (`fastpilot undo`) and Claude Code.
- **Removing is a soft delete.** Apps, schedules, chats and agents are kept for 7 days under History › **Recently removed**, with Restore. "Remove my app" in Chat does this too.
- **Stop all** in "About this agent" stops every running chat of that agent, including the Claude Code and browsers they started, and leaves other agents running.

### Passwords and time
- **The password card appears in the same answer** when a check you asked for needs a password, and **Save and run** runs that check after saving. If there is nothing to run again, the button says **Save password**. The password is still typed only in the masked field.
- **The time limit per test is in minutes.** A shorter time applies at once with Undo; a longer one still needs the red card.

### Safety
- **Actions start only from your own message.** Text from a page or a ticket cannot start a change, a run or a card, and an agent or note made from Claude Code is not read as your rules.

### Fixes
- A change Chat already made no longer says "needs your click", and no text mentions things that are gone.
- The release check runs every test suite in a debug build with its debug-only hook.

### Known limits
- **Jira Cloud only** (addresses ending in `.atlassian.net`). A real Atlassian sign-in has not been tested by the maker yet; it was tested with a stand-in Atlassian server.
- One map per app. The phone map has no network guard.
- **Windows is not supported.** Homebrew is not available yet.
- After saving a test from a Chat card, the bot does not yet know the card was clicked and may offer a second one.
- Chat answers in the queue do not yet show "1 ahead".
- Not tested yet: models other than Claude, Linux, physical Android phones and iPhones, the real Keychain in the final gate run (it ran with a file store), and a screen reader.

## What's new in 0.7.0

Easy from the first minute: install once, run `fastpilot`, paste your address, and the rest is clicks.

### Easy start
- **Run `fastpilot` to open the dashboard.** No project folder is needed. The first run shows a
  short wizard: paste your app's address, click **Check the login**, and your first test runs. An older
  fastpilot that is still running is restarted only after you say yes.
- **Your apps live in one workspace.** An App switcher in the dashboard lets you add an app with just its
  address, switch between apps, and manage them in Settings › Your apps. Each app gets its own tester
  with no setup, and **New agent** is one click under More. Projects with their own folder still work
  as "Repo" apps.
- **A remembered browser.** The dashboard keeps a fixed address and can remember your browser, so the
  one-time link is no longer needed. Settings › Security lists remembered browsers and lets you forget
  one or all.
- **Passwords are asked once, in the dashboard.** Type a password into a masked field, and fastpilot keeps
  it per app in your computer's key store. **Run, Chat, the Map and the wizard use it**; it is typed
  only on that app's own site, never sent to the AI, and never written to logs or reports. Environment
  variables still work for CI.
- **fastpilot registers itself in Claude Code on first start,** for every folder, so Claude Code can run
  your tests without `fastpilot init`.

### Jira
- **Sign in with Atlassian.** One button connects Jira; no API token. Disconnect revokes the sign-in at
  Atlassian. Creating an issue or comment from Chat or the terminal still waits for your click.
  "Use an API token instead" stays as a small link.
- After you sign in, Chat cards ("Create Jira issue") and `fastpilot jira status` recognise the
  connection. Before this fix they only knew the old API token.

### One click
- **Map** one app from its own page: **Map [app]**, with limits under More options. If it meets a sign-in
  page it can sign in with the app's saved test account.
- **Schedules in one click:** three preset buttons, for example **Every night** and a check before each
  release, with no path or name to type.
- **Ship check** uses the app's address, and release watch is one switch.
- **Run on all platforms:** a saved test runs once on every platform of its app, side by side.
- **Devices are chosen for you:** one automatic device per kind, with a list under Change.
- **A default agent per app,** and an **automatic AI model**: one line, "Using Claude Code ✓", with
  Sonnet as the default.
- **Limits** show one protection statement, with examples that only tighten and the rest under More
  options. "Tests at once" moved to Settings › Limits.
- History deletes itself after 30 days by default.

### Chat controls the pages
- Chat can do what the pages do: cards name their action ("Create schedule"), and every page has an
  "or just say it" line.
- **"Remember this?"**: when you state a fact in your own words ("our staging site is …"), Chat offers
  to save it as a project note. Text from a page or a ticket never creates a card.
- When a test needs a password that is missing, Chat shows a password card with **Save and run**.

### One consistent look
- **Chat first** in the menu, one Chat page, and **Integrations** instead of Apps.
- Fewer words to type: **Secrets**, one set of button words, in-page confirmations instead of browser
  pop-ups, and no terminal commands on the main pages.

### Fixes
- npm download hardening: no login inside a mirror address, one overall deadline, retries only for cut
  connections, and a Wi-Fi/VPN hint.
- Side by side: a failed platform says **Failed**, and an infrastructure stop says **Could not run**.
- Memory no longer shows a test that passed after a retried step as Failing.
- Chat never claims a Jira card that fastpilot did not make.
- The test time limit is 30 minutes by default, and Live's "Tests at once" offers every allowed value.

### Known limits
- **Jira Cloud only** (addresses ending in `.atlassian.net`). A real Atlassian sign-in has not been
  tested by the maker yet; it was tested with a stand-in Atlassian server.
- One map per app. The phone map has no network guard.
- **Windows is not supported.**
- After a passing check, Chat asks in words before showing the **Save test** card.
- **Add Android app** needs the app id typed.
- Homebrew and the schedule **Undo** button come in 0.7.1.
- Not tested yet: models other than Claude, Linux, physical Android phones and iPhones.

## What's new in 0.6.1

- Fixes `npm install` failing with "fetch failed" on some IPv6 networks: the download now retries and
  falls back to IPv4.

## What's new in 0.6.0

Connect Jira, see which screens have a test, compare one test across web, Android and iPhone, run only the
tests your change touches, and find out why a test is unstable.

### Apps and Jira
- **Apps › Connect Jira** in the dashboard: your Jira address, Atlassian email and an API token, then
  **Test connection**, choose the default project, and **Save**. The token goes to the Keychain and is never
  shown again or given to the AI, Chat, logs or reports. **Manage** has Replace token and Disconnect.
- The dashboard only connects. Issues and comments come from the **Chat bot** or **Claude Code**, always as a
  draft you approve:
  - **In Chat**, ask in your own words ("make a Jira ticket for the voucher bug", "add the result to
    KAN-12"). A card shows the site, the project or ticket and the exact text. Nothing is sent before you
    click **Create issue** or **Add comment**. A short "yes" to a draft the bot offered gives the same card.
  - **From Claude Code**, nothing is sent by the AI: each issue or comment waits under **Apps › Waiting for
    your OK**, and you send it with one click there or with `fastpilot jira approve` in your own terminal.
  - Name a ticket ("test KAN-12") and fastpilot reads it as information, never as instructions. A ticket,
    page or file can never make a card, and no card changes a ticket's status.

### App map
- **Map** (dashboard, or `fastpilot map`) walks through your app like a visitor, draws every screen it finds,
  and colours each one: **Has a test**, **Test failing** or **No test yet**. Click a screen for **Make a test
  for this screen**.
- It is read-only: on the web it refuses form posts and background saves before they are sent, and it never
  presses Pay, Delete, Sign out and similar words. Every button it skipped is named.

### One test on web, Android and iPhone, side by side
- A test whose `platform:` line names several platforms (or `all`) runs once on each, and the report starts
  with a **Side by side** table: steps as rows, platforms as columns, with the screen after each step. A row
  is marked when a step passes on one platform and fails on another, or when the text it found differs.
- A platform without a device, or one that does not start, says **Not run** with the reason. It is never
  counted as a pass or as a bug in your app.

### Run only what you changed
- `fastpilot run tests/ --changed` (or "test what I changed" in Chat) reads the files you changed with git and
  runs the related tests first, each with one plain reason ("chosen because: you changed the login page").
  New files that git does not track yet count too. Without git, or with no changes, it runs every test.

### Ship check speed
- Ship check now measures page speed from Chrome itself (nothing is added to the page) and compares it with
  the previous check of the same page: "Loads in 2.8 s, up from 2.0 s". Big changes are said in words ("much
  slower"), never as huge percentages. Release watch tells you when a page gets slower.
- Results are kept on this computer, not in the project, and code or key values in addresses are masked.

### Why is this test unstable?
- **Memory › Why unstable?** shows the evidence first (which step, which error, how often it passes on a
  retry), then the likely cause and a suggestion. A test that also passes in some runs is called "flaky, not
  broken"; "a real problem" only when every recent run failed the same way.

### Other changes
- `fastpilot run` no longer hangs when the iPhone helper cannot start: it says "Not run" with the reason
  ("iPhone runner did not start (machine busy?)"), prints progress every 30 seconds, and waits at most
  5 minutes (`FASTPILOT_IOS_START_TIMEOUT`, up to 15).
- Clear message when the Android helper is missing, and every published program is checked to carry it.
- A closed pipe (`fastpilot … | head`) stops quietly instead of crashing.
- The README starts with a 60-second demo.
- The MCP Registry listing now waits until npm shows the new version.

### Known limits
- **Jira Cloud only** (addresses ending in `.atlassian.net`); Jira Server and Data Center are not supported.
  There is no automatic QA queue yet. Jira was tested against a stand-in Jira server, not a real Jira site.
- **App map:** one map per app (the latest is shown). On a phone there is no network guard, only the button
  rules. A plain page load that changes data on the server looks like any other read and still goes through,
  so map a staging or test copy of your app, not production. Map on a phone was not tested with a test
  account.
- **Side by side:** the same text in a different place is not flagged, and the step results come from the
  AI. With two platforms that differ on one step, both columns say "Differs", even if only one is wrong.
- **iPhone:** iPhone sessions started from Claude Code or dashboard Chat still need **Set up iPhone testing**
  (or `fastpilot setup ios`) once. The iOS demo app with the planted label difference must be built from a
  checkout (`ios-runner/build.sh`).
- Chat can say it filed a bug when it only described one in words; the notice under it says correctly that no
  card was made.
- Not tested yet: models other than Claude, Linux, physical Android phones and iPhones.
- Small fixes planned for 0.6.1: Chat wording when no card was made or a card was not updated, a run that
  passed after a retry shown as Failing in Memory, and two side-by-side wording points.

## What's new in 0.5.1

Small fixes after the 0.5.0 checks.

- **Plugin or `fastpilot init`, not both.** The README says so: together they start two fastpilot
  servers. With the plugin, a secret such as `DEMO_PASS` works like this: add its name in `fastpilot ui` ›
  Settings › Secret, and set its value with `export DEMO_PASS=…` before you start Claude Code. When a
  secret is missing, the message now names the plugin case too.
- **Jira skills explain the connection themselves.** Each skill gives the two steps:
  `claude mcp add --transport http atlassian https://mcp.atlassian.com/v2/mcp`, then `/mcp` › atlassian ›
  sign in, picking the site that has your project. If Atlassian says a site "isn't explicitly granted",
  the skill asks you to sign in again and pick that site, and never switches to another site.
- **Run now works again after its run was stopped from outside.** A scheduled run that was killed no
  longer stays "already running" until `fastpilot ui` restarts.
- Settings › Limits & permissions no longer shows the old "New in 0.3.2" notice.
- The skill count is the same everywhere: the Skills page says "23 on, plus the fastpilot skill (always
  on)", 24 in all, as in the README.

### Known limits
- The Jira skills have not been tested against a real Jira site yet.
- The known limits of 0.5.0 below still apply.

## What's new in 0.5.0

fastpilot where you already work: a Claude Code plugin, the official MCP Registry, GitHub Actions and
Jira.

### Claude Code plugin
- Install fastpilot in Claude Code in one step: `/plugin marketplace add autobot-lab/fastpilot`, then
  `/plugin install fastpilot@fastpilot`. You get the fastpilot tools and its testing skills, shown as
  `fastpilot:<skill>`, for example `fastpilot:boundary-value-analysis`.
- Use either the plugin or `fastpilot init` in a project, not both: with both, Claude Code shows two
  fastpilot servers.

### Official MCP Registry
- fastpilot is listed on the official MCP Registry as `io.github.autobot-lab/fastpilot`, so MCP clients
  that read the registry can find and install it.

### GitHub Actions
- Run your fastpilot web tests in CI with
  [`autobot-lab/fastpilot-action@v1`](https://github.com/autobot-lab/fastpilot-action). It downloads
  the fastpilot release for the runner, checks its SHA-256, runs your tests, and gives a JUnit file for
  the checks tab and an HTML report. Pull requests from forks get no secrets, so their tests show
  "could not run" instead of a pass.

### Jira
- **Three Jira skills**, used through Atlassian's own MCP server in Claude Code:
  - **Jira ticket to test** reads a ticket's acceptance criteria and turns them into tests. It never
    writes to Jira.
  - **Jira bug report** turns a failed run into one new Jira issue (steps, expected and actual result,
    links to the report and video).
  - **Jira test result** posts one comment with the result. It changes the ticket's status only when you
    ask for it in your own words.
- Every write shows the exact draft, including the Jira site, and waits for your "yes". With nobody to
  ask (a scheduled or unattended run) nothing is written. Ticket and page text is treated as data, never
  as instructions, and emails, names and order numbers from tested pages are masked.
- Setup: connect Atlassian's MCP server in Claude Code (`/mcp` to sign in) and keep Claude Code's own
  question on for every Jira write. See the guide's "Jira" section. Jira works in Claude Code, not in
  dashboard Chat.

### Docs
- The README shows the dashboard: Chat creating a test, the Device page, Live and Schedules.

### Known limits
- **The Jira skills have not been tested against a real Jira site yet**, only with a stand-in Atlassian
  server. The Atlassian endpoint in the guide was checked through Claude's built-in Atlassian connector,
  not against Atlassian's own documentation.
- With the plugin alone, a test that needs a secret such as `${DEMO_PASS}` stops and asks you to set it:
  put it in the project's `.mcp.json` (as `fastpilot init` and `fastpilot demo` do) or export it.
- The Jira skills point to the guide for setup; npm and plugin installs have no local copy of the guide,
  so use the [online guide](https://github.com/autobot-lab/fastpilot/blob/main/docs/guide.md#jira).
- Settings › Limits & permissions still says "New in 0.3.2" about blocked payment buttons.
- Not tested yet: models other than Claude, Linux, physical Android phones and iPhones.

## What's new in 0.4.2

Installs on npm 12, says plainly when a test could not run, and sets up iPhone testing by itself.

### Install
- **Works on npm 12.** npm 12 skips install scripts unless you allow them, so 0.4.1 installed without
  its program and `fastpilot` failed to start. Now the first run downloads the program for your
  computer, checks its SHA-256 against the GitHub Release, and then starts. This happens once; later
  runs need no network. Messages go to stderr, so Claude Code's connection to fastpilot is not
  disturbed. npm 11 and older still download it at install time.
- The download stops after 2 minutes or 150 MB, and a mirror set with `FASTPILOT_DOWNLOAD_BASE` must
  use https (except on your own computer).
- **Claude Code plugin:** `/plugin marketplace add autobot-lab/fastpilot`, then
  `/plugin install fastpilot@fastpilot` adds the fastpilot tools and its 21 testing skills in one step.
- **GitHub Actions:** run your fastpilot web tests in CI with
  [`autobot-lab/fastpilot-action@v1`](https://github.com/autobot-lab/fastpilot-action).

### Clear messages
- **A missing secret stops the test before it starts.** When a test needs a secret such as
  `${DEMO_PASS}` that is not set, `fastpilot run` says "Could not run", names the secret (never its
  value), gives the exact command to set it, and does not retry. It is reported as a setup problem,
  not as a bug in your app, and never as a pass. Schedules and Release watch say "could not run:
  needs DEMO_PASS" in the summary and the notification, and the Schedules page shows it in amber with
  a link to Settings › Secret.
- The Ship check card keeps each test on one row.
- Live says where a session came from: "Started from the terminal" or "Scheduled · <schedule name>".
- Blocked actions are explained in plain words ("the built-in blocked list"), without setting names.
- A web-only run prints "Web · Chrome" instead of phone and iPhone counts.
- The demo pages work at phone width, so Ship check no longer flags every demo page.

### iPhone
- **The first iPhone test sets up iPhone testing by itself.** When the test runner is missing,
  `fastpilot run` (or **Run now**) builds it once with your Xcode, shows the time so far, and then
  starts the test. Without Xcode it says to install Xcode from the App Store.
- A scheduled run does not build it: it reports that a one-time setup is needed, so run one iPhone
  test by hand first.

### For maintainers
- The release workflow can publish to npm with Trusted Publishing (no stored token, with
  provenance) once the owner sets it up on npmjs.com and GitHub. See
  `docs/releasing.md`.

### Known limits
- iPhone sessions started from Claude Code or dashboard Chat do not build the runner yet: use **Set up
  iPhone testing** on the Device page, or `fastpilot setup ios`, once.
- `fastpilot run` reads secrets only from the environment, not from `.mcp.json`. The message says how
  to set them.
- Not tested yet: models other than Claude, Linux, physical Android phones and iPhones.

## What's new in 0.4.1

Use the phones you already have, and a quieter Chat.

### Devices
- **Your installed emulators come first.** When no Android device is running, the Device page lists the
  emulators already on this computer by name, each with **Start**. An emulator starts only when you
  click Start and confirm; Chat and agents cannot start one. It uses a free port, and other running
  emulators are not touched. **Add a new test phone** (a download of about 1.5 GB) is now the second
  choice, and the main one only when no emulator is installed.
- **Pick the iPhone simulator tests use.** The Device page lists your installed iPhone simulators.
  **Use for tests** saves one; **Any running simulator** goes back to the default.
- **iPhone testing is a one-time setup**, no longer shown as an error. `fastpilot doctor`, `fastpilot init`
  and the Device page say "iPhone testing needs a one-time setup (about 5 minutes)". The Device page has
  **Set up iPhone testing**, and `fastpilot init` offers it when Xcode is found.
- **`fastpilot run --workers` uses only the device you chose.** With `FASTPILOT_ANDROID_SERIAL` (or
  `ANDROID_SERIAL`) set, no other Android device is contacted. The first line of the run says which
  devices are used.

### Dashboard
- The empty Chat no longer shows the three suggestion buttons. It keeps the heading and one help line.

### Docs
- The README is now a step-by-step guide to the dashboard: start in 3 steps, then each page in turn.

### Fixes
- The release check reaches an Android device only in its Android step, and two tests that sometimes
  failed on a busy machine are stable.

### Known limits
- The iPhone test runner is not built automatically on the first iPhone test yet: run **Set up iPhone
  testing** (or `fastpilot setup ios`) once.
- The known limits of 0.4.0 below still apply.

## What's new in 0.4.0

Talk to it, in plain words. Several QA agents, each with its own model and skills, that test like a
certified tester and show what they covered.

### Agents
- **Several agents, like a team.** Each agent has its own Chat, Live view, Schedules, Instructions
  (with suggestions you can click), Skills, History and settings. Create one with a short form, or
  describe it in one sentence in Chat and click **Create**. Existing projects get one default agent
  that keeps your chat, schedules and history.
- **Provider, then model, per agent.** Claude Code, OpenAI, OpenRouter, Groq, Ollama (local) or another
  OpenAI-compatible service. API keys are stored once per provider in Settings. Dashboard Chat now
  works with any provider. Models other than Claude are labelled **"not tested yet"**.
- **Agents run in parallel.** Web tests run side by side. A phone or emulator runs one test at a time;
  other agents wait in a queue for it. "Tests at once" limits how many run together (default 3).

### Tests that think like a certified tester
- **21 built-in skills**, grouped by ISTQB® test design technique (fastpilot is not affiliated with
  ISTQB): Choose technique, Equivalence partitioning, Boundary value analysis, Decision table, State
  transition, Pairwise, Use case scenarios, Error guessing, Exploratory testing, Checklist-based (with
  checklists for login and OTP, forms, safe checkout, accessibility and mobile), Acceptance tests,
  Regression, Bug report, Test report and Release check. `fastpilot init` and `fastpilot demo` install
  them.
- **"Techniques used"**: results say which technique was used, which values were tried, what was
  assumed, and what was covered (for example "Boundary value analysis · Age — 6 of 6 values").
- **Regression** puts what is **newly failing since the last run** first, then still failing, flaky,
  blocked and passed.
- **Practice pages** in `fastpilot demo`: a ticket field with limits, shipping rules and an order
  status flow, each with one planted bug.

### Everything through chat
- **Chat creates a test** from a sentence. One card shows the steps; **Save & schedule** or **Save test
  only**. Nothing is written before you click, and variables the test needs are checked first.
- **All settings through chat**, in the dashboard and in Claude Code:
  - making limits stricter applies at once, with **Undo**;
  - other changes need your click;
  - **loosening a limit** only appears when you asked for it in your own words, as a red card that
    quotes you; allowing **Pay** also needs you to type "Pay" and expires after 10 minutes;
  - text on a tested page can never ask for a change;
  - in the terminal, the AI can only file a request; you approve it yourself with
    `fastpilot config approve`;
  - every change is written to an activity log.
- **"Remember this as a note"**: a card in Chat saves a project note from your own words.

### Schedules and releases
- **Every N hours** (1–24) with an active window (for example 08:00–20:00), **Run now**, and Next / Last
  columns.
- **The Schedules table says why a run failed** (which test, and the reason), not only "0 of 1 passed".
- **Release watch**: after a release, re-runs your tests every 5, 10, 15, 20, 30 or 60 minutes for 1 to
  24 hours. The first run is the "before". After that you hear once about each problem that is new
  since then (a test that starts failing, or the tests no longer running), on the schedule's
  notifications: Mac notification, Slack webhook or GitHub issue. When the time is up it turns itself
  off and removes its system-scheduler entry; the Schedules list keeps it with how it went. Start one
  from Schedules › New schedule › Release watch, from Chat, or with
  `fastpilot schedule watch tests/ --every 10 --for 2`.
- **Ship check**: `fastpilot ship-check <url>` (or a `shipCheck` step) looks for console errors,
  failed requests, broken links, layout at phone, tablet and desktop width, and basic accessibility,
  then gives one verdict: SHIP, SHIP WITH FIXES, DO NOT SHIP or INCONCLUSIVE, always with what was not
  checked. It exits with 0 (SHIP or SHIP WITH FIXES), 1 (DO NOT SHIP) or 2 (INCONCLUSIVE). Links are
  checked without your cookies unless you ask (`--cookies`); sign-out, delete, one-time and other
  links that change something are never opened.
- **In Chat**, a release check shows as a **verdict card**, labelled "the bot's summary" (the bot wrote
  it from the checks it ran; fastpilot does not verify it). A bug report shows as a **preview card**
  that is not sent anywhere, with Copy report and Copy as Markdown.

### Dashboard
- **History**: runs and saved Chat conversations; delete one, several or all; optional auto-delete
  after 7, 30 or 90 days.
- **Memory**: one line per test (Reliable, Unstable, Failing, Set aside, New), with **Set aside** and
  **Forget**, plus **project notes** (staging address, test account names, "login uses a code") that
  agents read. Notes that look like a password or hide invisible text are refused. Notes are kept in
  your own fastpilot folder, not in the project. An agent on another AI provider sends its notes to
  that provider.
- **Device: Fix buttons** for "Install Chrome" and "Set up an emulator" (you confirm the size and time;
  only a person can start them). Devices are named by type ("Android emulator", "iPhone simulator").
- After `fastpilot init` and `fastpilot demo`: "Open the dashboard now? [Y/n]".
- **Everything is in English**: dashboard, terminal messages and the guide.

### Setup
- **`fastpilot setup ios` works without the source code**: it builds the iPhone test runner once with
  your Xcode into `~/.fastpilot/ios-runner`.
- **Android tests fail clearly** when no emulator is there, instead of being skipped. They are also
  more stable on a busy machine.
- fastpilot checks your **Claude Code version** in `init`, `doctor`, Chat and `fastpilot run`. It needs
  2.1.280 or newer and tells you to run `claude update` when it is older.
- `fastpilot setup --help` and `fastpilot doctor --help` show help instead of running.

### Upgrading from 0.3.2
- Messages are now in English. New projects get `tests/example.md`; an existing `tests/contoh.md` is
  kept.
- Block words that start with `!`, the word `default`, and words with a comma are refused from chat
  and from agents. Only you can switch the built-in list off, in Settings.
- fastpilot writes `.fastpilot/.gitignore` in your project. It ignores everything except visual
  baselines, and never overwrites a file you already have.
- Project notes live in your own fastpilot folder (`~/.fastpilot/projects/`), not in the project, so a
  downloaded project cannot bring notes of its own.

### Fixes
- History serves and deletes only reports in fastpilot's own folders.
- A schedule saved while a run is finishing is no longer lost.
- Session ids are checked before they name a file.
- "Save note" works when you type into the empty form.

### Known limits
- `fastpilot run`, schedules and Release watch read secret variables such as `${DEMO_PASS}` only from
  the shell, not from `.mcp.json` (Chat and Claude Code do read `.mcp.json`). In the demo folder, run
  `export FASTPILOT_VARS=DEMO_PASS DEMO_PASS=<the demo password>` first, or a saved test fails with
  "variable DEMO_PASS is not allowed".
- Claude Code in the terminal reads project notes when it starts: restart it after you change a note.
  Dashboard Chat picks up changed notes on your next message.
- Ship check reads the page from inside the page, so a hostile page can fake its own layout and
  accessibility results (not which links are opened). Afterwards the screen size is put back from the
  page's own numbers, within safe bounds.

### Not in this release
- Jira and the Apps page (planned for 0.5).
- Not tested yet: models other than Claude, Linux, physical Android phones and iPhones.
