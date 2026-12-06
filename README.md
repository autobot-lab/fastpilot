# fastpilot

**Test your web, Android, and iOS apps in plain language, from one dashboard.**
You say what to check; AI runs it on your own computer, shows you every step live, and tells you
what passed and what failed. Free, open source, no cloud. Payment and delete-account buttons are
blocked from the start.

New in 0.7.6:
- **Chat keeps going while it works.** Type your next message at any time. It waits in line as
  *Queued · sends when this answer ends* (up to 5, each with **Remove** and **Undo**) and goes to the
  bot as soon as the answer ends. **Stop** still stops the answer.
- **Long test plans fit.** You can send up to **50,000 characters** in one message (the limit was 4,000).
  A long message is folded in the chat with **Show all**; the box counts from
  45,000 and tells you before it is too long.
- **A real iPhone is set up with buttons.** The Device page and Chat show one **Set up this iPhone**
  card: Xcode new enough, iPhone trusted, Developer Mode, Apple ID, **Install helper on iPhone**, then
  pick the app from the list of apps on the phone. No terminal commands, no team id, no bundle id to
  type. Apple still needs Xcode (new enough for the phone's iOS), an Apple ID signed in to Xcode (a
  free one is fine) and Developer Mode on the iPhone. It is tested with stand-in Apple tools, not yet
  on a real iPhone.

New in 0.7.5: **Live shows the Android or iPhone screen** when you start with just `fastpilot`, and
says why when it cannot. **Device** says when Claude Code is **not signed in** (with a **Sign in to
Claude** button), and lists emulators by their own names. `fastpilot demo` opens **Demo shop** first.
Chat keeps finding your saved tests when you start `fastpilot` in another folder, and counts read right.

New in 0.7.4: **Chat answers with the AI model you chose for each agent** (Claude, or another
provider), and every agent shows all its tabs from the first start. Since 0.7.2, each agent can use
its **own AI model**, you can make **reports** of a run to share, and one-time codes are asked once
while the test waits. fastpilot is **MIT**-licensed. See the
[release notes](https://github.com/autobot-lab/fastpilot/releases).

<img src="docs/images/11-chat-demo-result.png" width="860" alt="The fastpilot dashboard. On the left, the agent Demo shop. In the chat, the answer to 'run the demo tests': All 3 demo tests passed, with one row per test: Fill in the card form (stops before Pay), Add a product to the cart and Check the login, each Passed.">

<img src="docs/images/demo.gif" width="860" alt="A 53-second tour of fastpilot: run the demo tests from Chat, type the next message while it works and see it wait in line, watch the steps on Live, see the answer, pick the AI on the Model tab, make a report, turn on a one-click schedule, and rename an app with Undo.">

*A 53-second tour, sped up where the AI is working. It was recorded from the code of 0.7.6, with fastpilot's own demo and Claude as the AI.*

## Start in 2 steps

You need a Mac (or Linux), Google Chrome, and [Claude Code](https://claude.com/claude-code) signed in.
No project folder is needed: run it from anywhere.

**1. Install** (once)

```bash
npm install -g fastpilot
```

**2. Open the dashboard** (every time)

```bash
fastpilot
```

Your browser opens the dashboard. Keep the Terminal open while you use it; `Ctrl-C` closes it.

- The first screen is Chat. Paste your app's address (or say *"test my Android app"*) and fastpilot
  adds the app itself. An address that does not load is not added. Then say *"check the login"*.
- If the test needs a password, fastpilot asks for the test account right there, once, in a masked
  field, in that same answer. Click **Save and run**. It is kept in this Mac's Keychain for that app
  and typed only on that app's own website, never into Chat.
- Your tests, schedules and notes live in `~/fastpilot`. Each app has its own tester (agent), listed on
  the left.
- The first `fastpilot` also adds fastpilot to Claude Code for every folder, so Claude Code can run
  your tests too.
- Typed again while the dashboard runs, `fastpilot` opens the same dashboard with a fresh link.
  After an update it offers to restart an older dashboard (it asks first, and only stops its own).
- The link works **once**, for **10 minutes**. If it expired, type `fastpilot` again.
- On the first open the dashboard asks **Remember this browser?** Say yes, and a bookmark of the
  dashboard opens it again without a new link, even after `fastpilot ui` restarts (it keeps its
  port). It stays signed in for 30 days after its last use, at most 90 days, only on this Mac. See
  and forget remembered browsers in Settings › Security.
- The dashboard only works on this computer.
- Open it yourself; do not ask the AI to open it for you.

Everything else happens in the dashboard.

> Just want to look around first? Run `fastpilot demo` instead. It makes a demo folder with demo
> pages and example tests, and opens the dashboard on the agent **Demo shop**. Say *"run the demo
> tests"* in Chat: Pay is never pressed (it is blocked), and the answer ends with
> *All 3 demo tests passed.* and one row per test.

### Developer mode: tests next to your code (optional)

If you want the tests in your code repository (reviewed in pull requests, run by the GitHub Action),
set fastpilot up inside that repository:

```bash
cd ~/your-project
fastpilot init
```

`init` asks before each change; answer `y`. The dashboard then shows the repository as one more app.
For CI, a password can also come from the environment (`export DEMO_PASS=...`).

> Using the Claude Code plugin (the MCP server and its 24 skills in one step:
> `/plugin marketplace add autobot-lab/fastpilot`, then `/plugin install fastpilot@fastpilot`)? Use **either** the plugin **or** the registration fastpilot
> adds itself, not both: both together start two fastpilot servers. `fastpilot doctor` shows where
> it is registered.

## Guide: your first test in the dashboard

### 1. Check your devices: **Device**
Shows whether Chrome, Android, and iOS are ready, with a ✓ or the reason why not.
- Each emulator is listed by its name, with its serial in small type. **Use for tests** picks the one
  your tests use.
- If Claude Code is installed but not signed in, the row says **Needs sign-in**; click **Sign in to
  Claude** and sign in once in the Terminal that opens.
- **Install Chrome**, **Set up an emulator** and **Set up iPhone testing** are **Fix** buttons. Each
  asks you first and says what it will do. They work only from this page, never from Chat.
- **iPhone simulator** testing needs a one-time setup with your Xcode (about 5 minutes).
- A **plugged-in iPhone** shows a **Set up this iPhone** card with its steps. Each step is done (✓),
  a button, or one plain sentence; fastpilot checks again by itself every few seconds. **Install
  helper on iPhone** builds a small helper app with your Xcode and Apple ID and installs it on that
  iPhone only (a free Apple ID's helper works for 7 days, and the card tells you before it stops).
  Then pick the app to test from the list of apps on the phone. Plugged-in phones must be allowed
  first (the card asks).
  The iPhone's row says where it stands on the right: **Not set up**, **Ready**, **Not answering**, or
  **Not found** (with "Plug it in with a cable, unlock it and tap Trust"). When a free Apple ID's helper
  is about to stop, the row offers **Reinstall helper**. If no Apple ID is signed in, **Open Xcode**
  takes you to Xcode to add one (Settings › Accounts).
- Only web? Chrome is enough.

<img src="docs/images/18-device.png" width="768" alt="The iPhone row on the Device page for an example iPhone (Sam's iPhone, iOS 27.2.1, tagged Not set up) with its Set up this iPhone card open: 4 of 6 steps done. Xcode 27.2 can test iOS 27.2, the iPhone trusts this Mac, Developer Mode is on, and an Apple ID is signed in, each with a check mark. Step 5, fastpilot helper on the iPhone, has an Install helper on iPhone button; step 6, App to test, waits."">

<img src="docs/images/20-iphone-apps.png" width="768" alt="The same card after the helper is installed: 5 of 6 steps done, and step 6 lists the apps on the iPhone (Example Notes, Example Shop) with a search box, to pick the one to test.">

### 2. AI model and passwords: **Settings**
- **AI model:** Claude Code is used by default, with your own sign-in and no API key. Under
  **Providers** you can add OpenAI, OpenRouter, Groq, Ollama (runs on this Mac, no key) or any
  OpenAI-compatible server (**Other**, with its address). fastpilot loads the list of models from the
  provider, and you can type a model id yourself. **Default models** are what new agents start with.
  An API key is kept in this Mac's key store, never shown again, and sent only to its own provider.
  We have tried Claude only: models from other providers are shown as "not tried with fastpilot yet",
  and we have not run real OpenAI, OpenRouter or Groq accounts. Page text from the tests, and what you
  type in Chat when that provider is the agent's Explore and repair model, go to the provider you
  choose; with Ollama they stay on this Mac.
- **Passwords:** you are not asked to add names first. The first time a check needs a password, a
  masked field appears in the same answer in Chat: type it once and click **Save and run**.
  **Settings › Secrets** only lists the passwords your tests use (names only, never values), with
  **Replace** and **Remove**.
- **Limits & permissions:** one "You are protected" statement, example changes you can click (they go
  to Chat), and every limit under **Every limit**. See the next section, "Safe from the start".
- **Security** lists the browsers you chose to remember. **Integrations** has Jira (**Sign in with
  Atlassian**, Jira Cloud only), webhook and GitHub. A real Atlassian sign-in has not been tested by
  the maker yet ([setup](docs/guide.md#jira)).

### 3. Agents and skills
An agent is a tester for one app. **My tester** is there from the start, with all its tabs: **Chat**,
**Live**, **Skills**, **Schedules**, **History**, **Memory**, **Map**, **Model** and **About**. A tab with
nothing in it yet says what to do next.
- **New agent** (top left) asks for a website address, or say *"test my Android app"*. Or describe the
  agent in one sentence in Chat and click **Create**.
- The **Skills** tab: **General QA** (8 skills) is always on. Specialist skills are switches, grouped by
  technique (equivalence partitions, boundary values, decision table, state transitions, pairwise),
  checklists (safe checkout, login and one-time code, forms, accessibility, mobile) and acceptance
  tests. Each switch acts at once, with Undo. **Back to General QA** turns them all off.
- Jira skills appear after you connect Jira.
- The **Model** tab: choose the AI for this agent, one for **Replay** (repeats steps that are already
  recorded, fast and cheap) and one for **Explore and repair** (talks with you in Chat, makes new tests, and
  fixes a replay that fails).
  Each is **Same as default** or a provider and model, and they can come from different providers. Chat
  answers with the Explore and repair model, and the tab says what goes to that provider. If a
  provider does not answer, the run or the Chat answer stops with a plain message; nothing goes to
  another provider by itself. After you change a model or provider, Chat starts fresh.
- The **Live** tab shows only this agent's running tests. The **About** tab has its name, model,
  skills, **Stop all** and **Remove agent** (with Undo).

<img src="docs/images/13-model-tab.png" width="860" alt="The Model tab of the agent Demo shop: Replay uses Haiku 5.5 and Explore and repair uses Sonnet 5.5, both marked Default, Claude Code, and each with a drop-down list.">

You can have several agents, for example "Checkout" on web and "Login" on Android. Each has its own
chats, schedules, history, memory and map.

### 4. Ask for a test: **Chat**
Write what you want in plain words:

| You want to | Type in Chat |
|---|---|
| Check something now | *Check that login on https://yourapp.com goes to the Dashboard* |
| Save a test | *Create a test for the checkout flow and save it* |
| Test a field properly | *Test the quantity field properly* (it picks the technique and shows what it covered) |
| Run everything | *Run a regression* (newly failing tests come first) |
| Before a release | *Is staging ready to ship?* (one verdict: SHIP, SHIP WITH FIXES, DO NOT SHIP) |
| Understand a failure | *Why did the checkout test fail?* |

If a step needs a one-time code (an SMS or email code), fastpilot asks for it in Chat while the test
waits, in a masked field. The code is used once and never saved, and it is typed only on the app's own
website. If nobody types it within 3 minutes, the test stops there, once, with one red line
(*Stopped at step N: no code was typed in 3 minutes…*); say *"run it again"* when you have the code.
A test that needs a one-time code cannot run by itself on a schedule, because nobody is there to type
it: it says *Could not run* (never a pass). Start it from the dashboard.

When a test is ready, a card shows its steps: **Save & schedule** or **Save test only**, or one of the
one-click schedules under them. A test is saved only when you click.

### 5. Watch it run: **Live**
Watch every test step by step, on web, Android, and iOS. **Take over** if you need to tap something
yourself, then hand it back to the AI. Several agents can run at the same time; a phone runs one
test at a time and the others wait their turn. Tests started by hand or by a schedule show up here too.

<img src="docs/images/12-live.png" width="860" alt="The Live page: a demo test is open in Chrome on the Checkout page, with Enlarge and Take over buttons. All 5 steps are ticked and the card says Done, 5/5 passed.">

<img src="docs/images/19-live-android.png" width="860" alt="The Live page on an Android emulator: the phone screen of the demo app shows the Login form, the card says Done, 3/3 passed, with Enlarge and Take over buttons, and the three steps are ticked below.">

### 6. Run it automatically: **Schedules**
- **One click:** three buttons run all of the app's tests by themselves: **Every 2 hours (8–20)**,
  **Every night** (2:00) and **Before each release** (it runs when you ask Chat *"Can we release?"*).
  A button that is on says **On · Turn off**.
- **Run now** for any schedule. A schedule saved from the dashboard uses the app's saved passwords,
  on **Run now** and on its timer. A schedule you made for an app added in Chat before 0.7.2 may say it
  needs a password: save it again from the dashboard.
- **Release watch** is one switch: after a release, re-check every 10 minutes for 2 hours and only
  tell you about new problems. It ends by itself.
- **Other times** (New schedule): pick which tests and when (every day, on weekdays or weekly).
- When something fails you get a notification on this computer. Under **Other times** you can also
  add a webhook (a Slack-compatible URL) or a GitHub issue.
- Or just ask in Chat: *"run the checkout tests every 2 hours"*.

<img src="docs/images/16-schedules.png" width="860" alt="The Schedules page: three one-click cards (Every 2 hours, Every night, Before each release). Every night is on, with a message that it was created and an Undo. Below are the ship check and the switch for the release watch.">

### 7. See results: **History** and **Memory**
- **History:** every run and every Chat conversation, with report, screenshots, and video. **Make a
  report** on a run (or ask Chat *"make a report of that run"*, or run `fastpilot report`) writes a
  web page that opens offline and a Markdown file, with every screenshot of a failed test and the last
  one of each passing test. fastpilot writes them itself, on this Mac, and nothing is uploaded. Passwords
  and card numbers in the text show as `***`, but the screenshots show the page as it was: look at
  them before you share. Open, Download and Copy Markdown are on the card.

  <img src="docs/images/14-report-card.png" width="640" alt="A report card in Chat: Made report for 3 tests in tests, passed, 3 screenshots, made on this Mac and nothing uploaded, with the buttons Open, Download and Copy Markdown.">

  <img src="docs/images/15-report-page.png" width="640" alt="The report web page: the title, 3 of 3 tests passed, a table with each test Passed, and the last screen of each passing test."> Delete
  one, several, or all, or let them be deleted after 7, 30 (the default), or 90 days. Removed apps,
  schedules, chats and agents are kept for 7 days under **Recently removed**, with **Restore**.
- **Memory:** how each test is doing (Reliable, Unstable, Failing, Set aside), plus **project notes**
  every agent reads, for example *"Staging is https://staging.yourapp.com"* or *"Login uses a code"*.

## Dashboard map

| Where | What it's for |
|---|---|
| **Chat** (agents and their chats, on the left) | Ask for anything (see "Control everything from Chat" below). **+ New chat** starts another chat |
| **Live** (tab) | The running tests of this agent |
| **Model** | The AI for this agent: Replay, and Explore and repair |
| **About** | Name, model, skills, **Stop all**, **Remove agent** |
| **Skills** | General QA (always on) and specialist switches |
| **Schedules** | One-click schedules, release watch, other times |
| **History** | Past runs and conversations, **Recently removed** |
| **Memory** | Test health and project notes |
| **Map** | Which screens of your app have a test |
| **Live** (bottom left) | Every running test, from all agents |
| **Device** | Chrome, Android, iOS readiness and Fix buttons |
| **Settings** | AI model (default models and providers), Limits & permissions, Secrets, Security (remembered browsers), Integrations |

## Safe from the start

- Buttons like **pay, buy, checkout, transfer, delete account** are always blocked.
- Plain **delete/remove** buttons must be confirmed first.
- The AI can make the rules stricter, never looser. To loosen one, **you** approve it: Chat shows a red
  card that quotes what you asked, and allowing **Pay** also needs you to type "Pay". Text on a tested
  page can never ask for a change.
- Actions start only from your own message. Text from a page or a ticket cannot start a change, a run
  or a card.
- Every change is kept in `~/.fastpilot/audit.jsonl`.

Want to test a checkout for real? Ask in Chat: *"Allow the Pay button for this project"*, or open
**Settings › Limits & permissions**.

These limits protect you from what a tested page tells the AI. They are not a lock against programs
on your own computer: anything that runs as you can edit `~/.fastpilot/config.toml`.

## Control everything from Chat

What a dashboard page does, you can also ask for in Chat (the dashboard's, or Claude Code's), or
type in a terminal. All three use the same apps, tests, schedules and passwords.

| What | In a terminal |
|---|---|
| Your apps | `fastpilot app list`, `app add https://your-site` (or `app add com.shop.app --android`), `app switch NAME`, `app remove NAME` |
| One-click schedules | `fastpilot schedule add` (every 2 hours, 8–20), `--nightly` or `--before-release`; `schedule pause ID`, `resume ID`, `remove ID` |
| Agents | `fastpilot agent skills "My tester" +safe-checkout` (General QA is always on), `agent stop NAME` (stops that agent's running chats), `agent model NAME --replay X --explore Y` (or `--default`) |
| AI providers | `fastpilot provider list`, `add openrouter` (the key is read hidden), `models`, `refresh`, `remove NAME` |
| Reports | `fastpilot report` (the newest run; `--open`, `--markdown`, `--list`) |
| Test passwords | `fastpilot secret set TEST_PASSWORD` (typed hidden, or piped in; never on the command line), `secret list`, `secret remove NAME` |

In Claude Code, just ask in your own words: *"add my app https://shop.example"*, *"run the login
test"*, *"schedule all tests every night"*, *"pause that schedule"*, *"map the app"*, *"can we
release?"*, *"make a checkout tester"*. fastpilot's tools `apps`, `tests`, `schedules`, `map`,
`ship_check`, `secrets`, `memory`, `history`, `reports`, `agents` and `providers` do it. No tool takes a
password's value or an API key: Claude tells you to set it in the dashboard or in a terminal.

In the dashboard Chat, what you ask for is done at once and shows as one line, such as
*Paused schedule “Every night” · its history is kept*, with **Undo** on it. Renaming an app and
changing an agent's model have **Undo** too, and typing *"undo"* undoes the newest line that has an
Undo button in that chat. Loosening a safety limit
still needs your click on its red card, and a password is still typed only in its masked field.

<img src="docs/images/17-chat-undo.png" width="860" alt="The fastpilot Chat: after rename this app to Shop (test), the answer is one line, Renamed the app to Shop (test), with an Undo button. Above it is a report card with Open, Download and Copy Markdown.">

There is no setup form: paste your website's address in the dashboard Chat and it is added (an
address that does not load is not added), or say *"test my Android app"* and pick it from the apps
on the running emulator. A new address in an agent that already has an app makes a new agent.

The dashboard works like a chat app: the agents are on the left, each with its chats (**+ New chat**
starts another; several can work at once, up to your "tests at once" limit, and the next one waits
for a free slot). **Stop** ends an answer and makes nothing it was about to make. Removing a chat
keeps it 7 days, with Undo.

You do not have to wait for an answer: type the next message and send it. It shows as **Queued** (up to 5,
each with **Remove**) and goes to the bot when the answer ends. A message can be up to 50,000 characters,
so you can paste a long test plan; it is folded in the chat, with **Show all**.

<img src="docs/images/21-chat-queue.png" width="860" alt="The fastpilot Chat while an answer is working: the sidebar says Working · 2 queued. Two messages sent in the meantime show with dashed borders and the line Queued · sends when this answer ends, each with a Remove link. The box has a Stop button and a Send button.">

<img src="docs/images/22-chat-long.png" width="860" alt="A long test plan sent in Chat (105 lines, about 4,800 characters), folded after 20 lines with a Show all (105 lines) link.">

Every change can be undone: the terminal prints `Undo: fastpilot undo <id>`, and `fastpilot undo --list`
shows what you can undo. Removing an app or a schedule keeps it 7 days (History › Recently removed,
with Restore). A password is kept for its app in this Mac's Keychain
and typed only on that app's own website, wherever you set it from.

A few things to say in Chat:

- *"remove my app"* removes the app of the chat you are in, kept 7 days, with Undo.
- *"rename this app to Shop (test)"* renames the app of the chat you are in, with Undo.
- *"use Haiku for replay and Sonnet for explore"* sets this agent's models (with Undo). A provider has
  to be connected first, in Settings › AI model.
- *"make a report of the last run"* makes the report described under History.
- *"stop tests after 5 minutes"* sets the time limit per test in minutes (built in: 30). A shorter time
  applies at once, with Undo. A longer one is a looser limit and needs the red card.
- To stop everything an agent is running, click the agent's name at the top, then **Stop all** under
  **Running now**. It stops every running chat of that agent, including the Claude Code and browsers
  they started, and leaves other agents running. It shows only while something runs.

## Prefer the terminal?

Everything also works from Claude Code. Open Claude in any folder (`claude`) and say it in
plain words, for example *"fastpilot, run a regression"* or *"fastpilot, test the login page"*.
Results, schedules, and history show up in the dashboard too.

In GitHub Actions, use [`autobot-lab/fastpilot-action@v1`](https://github.com/autobot-lab/fastpilot-action):
it runs your tests on every pull request and adds the JUnit and HTML reports.

## If you get stuck

Open **Device** in the dashboard, or run:

```bash
fastpilot doctor
```

| Problem | Try |
|---|---|
| The dashboard link doesn't work | It works once, for 10 minutes. Type `fastpilot` again for a fresh one. Choose "Remember this browser" so a bookmark works next time |
| Chrome or Android isn't ready | **Device** › Fix buttons, or `fastpilot setup web` / `fastpilot setup android` |
| A plugged-in iPhone isn't ready, or says **Not found** or **Not answering** | **Device** › **Set up this iPhone**, and follow the steps. For **Not found** and **Not answering**: unplug and plug in the cable, unlock the iPhone and tap Trust |
| The iPhone simulator isn't ready | `fastpilot setup ios` (once, with Xcode) |
| fastpilot doesn't show up in Claude | Run `fastpilot doctor`, then `fastpilot init --global` |
| A test stops with "Blocked by limits" | That's on purpose. See **Settings › Limits & permissions** |
| A test stops with "setup needed: the test needs the password …" | In Chat, click **Save and run** on the card and type it once (or **Set value** in Settings › Secrets). In CI: `export FASTPILOT_VARS=TEST_PASS TEST_PASS=...` |
| A test stops with "a password of this app is only used on its own website" | On purpose: a saved password is typed and sent only to the app's own site. Check the app's address with `fastpilot app list` |
| A test stops with "no code was typed in 3 minutes" | On purpose: a one-time code is asked while the test waits. Say *"run it again"* and type the code when the card appears |
| A model or provider is "Not running" or "Not answering" | Start it (Ollama), or check the address and key in **Settings › AI model**, then **Check again**. Runs and Chat answers that need it stop until it answers; they do not switch to another provider |
| A test or chat runs too long | Click **Stop** in the chat, or **Stop all** under the agent's name. Or say *"stop tests after 5 minutes"* |

## Learn more

- **[Full guide](docs/guide.md)**: writing tests by hand, all settings, Android, iOS, Claude Desktop,
  devices on another computer, known limits
- [Physical phones](docs/real-devices.md)
- [Release notes](https://github.com/autobot-lab/fastpilot/releases) (the latest is
  [0.7.6](https://github.com/autobot-lab/fastpilot/releases/tag/v0.7.6))

## Contributing

Bug reports, ideas and pull requests are welcome.

- [CONTRIBUTING.md](CONTRIBUTING.md): build, test, and how to send a pull request
- [Discussions](https://github.com/autobot-lab/fastpilot/discussions): questions and ideas
- [Issues](https://github.com/autobot-lab/fastpilot/issues): bugs, and `good first issue` to start small
- [SECURITY.md](SECURITY.md): report a security problem privately, not in a public issue
- [Code of Conduct](CODE_OF_CONDUCT.md)

License: [MIT](LICENSE). Versions up to 0.7.1 were released under Apache-2.0.
