// fastpilot ui: settings (AI model, Limits & permissions, Secrets) and Device. Plain DOM, no framework.
// Values from the server are always set as text, never as HTML.
"use strict";

const $body = () => document.getElementById("body");
const $top = () => document.getElementById("top");

function h(tag, attrs, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === false || v === null || v === undefined) continue;
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat(Infinity)) {
    if (kid === null || kid === undefined || kid === false) continue;
    el.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return el;
}
function icon(name, cls) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "ic" + (cls ? " " + cls : ""));
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", "#i-" + name);
  svg.append(use);
  return svg;
}
const code = (t) => h("code", {}, t);

let toastTimer;
function clearToast() {
  clearTimeout(toastTimer);
  document.querySelectorAll(".toast").forEach((t) => t.remove());
}

function toast(msg, ok) {
  document.querySelectorAll(".toast").forEach((t) => t.remove());
  const t = h("div", ok ? { class: "toast ok", role: "status" } : { class: "toast", role: "alert" }, msg);
  document.body.append(t);
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.remove(), 7000);
}

async function api(path, body) {
  const opts = body === undefined ? {} : { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
  let r;
  try {
    r = await fetch(path, opts);
  } catch (_) {
    // The browser's own "Failed to fetch": the fastpilot ui process is not running any more.
    throw new Error("fastpilot is not answering: type `fastpilot` in the Terminal to start it again");
  }
  // E3: the session ended (12 hours, forgotten, or the dashboard restarted): the page reloads and a
  // remembered browser signs in again by itself; any other one is told how to sign in.
  if (r.status === 401) {
    location.reload();
    return new Promise(() => {});
  }
  if (!r.ok) throw new Error((await r.text()).replace(/^fastpilot ui: /, "").trim() || r.statusText);
  return r.json();
}

// ---- state ----
let S = null; // { path, settings: [...], defaults }
let savedAt = null; // { page, at }: the page where something was just saved
let doctorCache = null;
const get = (key) => (S && S.settings ? S.settings.find((s) => s.key === key) : undefined);

async function loadSettings() {
  S = await api("/api/settings");
}
// The first screen (s6a): Chat, the first item of the menu.
const HOME = "#/agents";
function currentPage() {
  return (location.hash || HOME).split("/").slice(1, 3).join("/");
}

// Text typed into a list field whose save failed, put back so it can be corrected.
const typed = {};

async function save(key, value, attempt) {
  try {
    S = await api("/api/settings", { key, value });
    savedAt = { page: currentPage(), at: new Date() };
    delete typed[key];
    clearToast();
    render();
  } catch (e) {
    if (attempt !== undefined) typed[key] = attempt;
    toast("Not saved: " + e.message);
    render();
    const again = document.querySelector(`input[data-key="${key}"]`);
    if (again) again.focus();
  }
}

// ---- controls ----
function envNote(s) {
  return s.source === "env" ? h("div", { class: "env" }, `Set in the environment, ${s.env} (it wins over the file); change it in the MCP configuration.`) : null;
}
function opt(label, desc, control, s, extra) {
  return h("div", { class: "opt" }, h("div", {}, h("div", { class: "l" }, label), desc ? h("div", { class: "d" }, desc) : null, extra || null, s ? envNote(s) : null), control);
}
// Whether block_actions is in force: the built-in list unless emptied in the file (an empty
// environment variable does not empty it).
function blockingOn() {
  const b = get("block_actions");
  return !(b && b.source === "file" && Array.isArray(b.value) && !b.value.length);
}
// What a switch does now: allow_eval_script not set is off while block_actions is on (option C).
function effectiveOn(key) {
  const s = get(key);
  if (s.value !== null) return !!s.value;
  return key === "allow_eval_script" ? !blockingOn() : true;
}
function toggle(key, label) {
  const s = get(key);
  const on = effectiveOn(key);
  return h("button", {
    class: "tg", role: "switch", "aria-checked": String(on), "aria-label": label, disabled: s.source === "env",
    onclick: () => save(key, !on),
  });
}
// Built-in list of a setting (v0.3.2: block_actions, confirm_actions), in force while it is not set.
const builtinOf = (key) => (S && S.defaults && Array.isArray(S.defaults[key]) ? S.defaults[key] : null);

// A list with a built-in part: the words shown (built-in ones flagged) and what to save after an
// add or a removal. block_actions keeps `default` in the file (built-in words match whole words);
// confirm_actions writes its words out.
function withBuiltin(key, s) {
  const builtin = builtinOf(key);
  const value = Array.isArray(s.value) ? s.value : [];
  if (!builtin) return null;
  const unset = s.source === "default" || s.value === null;
  // D9 (M9): `!pay` allows one built-in word again and keeps every other built-in rule.
  const bangs = unset ? [] : value.filter((w) => w.startsWith("!"));
  const allowed = bangs.map((w) => w.slice(1).toLowerCase());
  const own = unset ? [] : value.filter((w) => w.toLowerCase() !== "default" && !w.startsWith("!"));
  const hasDefault = unset || value.some((w) => w.toLowerCase() === "default");
  const shownBuiltin = (hasDefault ? (key === "block_actions" || unset ? builtin : []) : []).filter((w) => !allowed.includes(w.toLowerCase()));
  const words = [...shownBuiltin.map((w) => ({ w, builtin: true })), ...own.map((w) => ({ w, builtin: false }))];
  const base = key === "block_actions" ? (hasDefault ? ["default", ...bangs, ...own] : own) : (unset ? [...builtin] : value);
  return {
    unset,
    words,
    // A built-in word allowed earlier is blocked again by dropping its `!`.
    add: (v) => (allowed.includes(v.toLowerCase()) ? base.filter((w) => w.toLowerCase() !== "!" + v.toLowerCase()) : [...base, v]),
    // block_actions: removing a built-in word allows only that word (`!word`); confirm_actions writes
    // its words out.
    remove: (it) => it.builtin
      ? (key === "block_actions" ? ["default", ...bangs, "!" + it.w, ...own] : [...shownBuiltin.filter((w) => w !== it.w), ...own])
      : (key === "block_actions" && hasDefault ? ["default", ...bangs, ...own.filter((w) => w !== it.w)] : value.filter((w) => w !== it.w)),
  };
}

function chips(key, opts) {
  const s = get(key);
  const bi = withBuiltin(key, s);
  const items = bi ? bi.words.map((x) => x.w) : (Array.isArray(s.value) ? s.value : []);
  const locked = s.source === "env";
  const input = h("input", { type: "text", placeholder: opts.placeholder, "aria-label": opts.addLabel, disabled: locked });
  const empty = !items.length && opts.empty ? h("span", { class: "chip none" }, opts.empty) : null;
  const preset = opts.preset && !items.includes(opts.preset[0]) && !locked
    ? h("button", { class: "chip preset", onclick: () => save(key, [...items, opts.preset[0]]) }, icon("plus", "sm"), opts.preset[1])
    : null;
  input.dataset.key = key;
  if (typed[key]) input.value = typed[key];
  const add = () => {
    const v = input.value.trim();
    if (!v) return;
    if (v.includes(",")) return toast("One item at a time, without commas.");
    if (items.some((x) => x.toLowerCase() === v.toLowerCase())) return toast(`"${v}" is already in the list.`);
    save(key, bi ? bi.add(v) : [...items, v], v);
  };
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); add(); } });
  // A message about the last attempt goes away as soon as the user changes the text.
  input.addEventListener("input", () => { delete typed[key]; clearToast(); });
  const list = bi ? bi.words : items.map((w) => ({ w, builtin: false }));
  return h("div", { class: "chips" },
    empty,
    list.map((it) =>
      h("span", { class: "chip" + (opts.red ? " x" : "") + (it.builtin ? " dflt" : ""), title: it.builtin ? "built-in word" : null }, opts.show ? opts.show(it.w) : it.w,
        locked ? null : h("button", { class: "rm", "aria-label": `Remove ${it.w}`, onclick: () => save(key, bi ? bi.remove(it) : items.filter((x) => x !== it.w)) }, icon("close", "sm")))),
    preset,
    locked ? null : h("span", { class: "add" }, input, h("button", { onclick: add, "aria-label": opts.addLabel }, icon("plus", "sm"), "Add")),
    bi && !locked ? h("span", { class: "acts" },
      h("button", { class: "btn sm", disabled: !bi.unset && !items.length, onclick: () => save(key, []) }, "Empty it"),
      h("button", { class: "btn sm", disabled: bi.unset, onclick: () => save(key, null) }, "Back to built-in")) : null);
}
function select(key, choices, label) {
  const s = get(key);
  const cur = s.value === null ? "" : String(s.value);
  const list = [...choices];
  if (cur && !list.some(([v]) => v === cur)) list.push([cur, cur]);
  const el = h("select", { class: "sel", "aria-label": label, disabled: s.source === "env", onchange: (e) => save(key, e.target.value === "" ? null : e.target.value) },
    list.map(([v, t]) => { const o = h("option", { value: v }, t); if (v === cur) o.selected = true; return o; }));
  return el;
}
function savedNote() {
  if (!savedAt || savedAt.page !== currentPage()) return h("small", {}, "");
  const t = savedAt.at.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  return h("small", {}, `✓ Saved · ${t}`);
}

// ---- pages ----
function settingsNav(cur) {
  const item = (id, label) => h("a", { href: `#/settings/${id}`, class: cur === id ? "on" : "", "aria-current": cur === id ? "page" : false }, label);
  // FC4b (g9a): one tab bar for Settings, Integrations (Jira, webhook) included.
  return h("nav", { class: "snav tabs2", "aria-label": "Settings" }, item("model", "AI model"), item("limits", "Limits & permissions"), item("secrets", "Secrets"), item("security", "Security"),
    h("a", { href: "#/integrations", class: cur === "integrations" ? "on" : "", "aria-current": cur === "integrations" ? "page" : false }, "Integrations"));
}

function topSettings() {
  UI.pageHeader({ icon: "settings", title: "Settings" });
}

// E8 + E6 (v0.7.2, g19g): Default models and Providers (models.js); replaces "who runs what".
function pageModel() {
  return Models.settingsPage(h("section", { class: "panel" }));
}

// The "Tests at once" list for Settings: the Live data says the current value, the most and the default.
function limitsTestsAtOnce() {
  if (lastLive && lastLive.limit) return limitPicker(lastLive);
  // Filled in place when the value arrives: redrawing the page would move the keyboard focus.
  const holder = h("span", { class: "s muted" }, "Reading…");
  api("/api/live").then((d) => { if (holder.isConnected && d.limit) holder.replaceWith(limitPicker(d)); }).catch(() => {});
  return holder;
}

// A2 (v0.7): what protects the user, in one statement worked out from the settings in force
// (never a claim the settings do not back: no "only your app's pages" while every domain is
// allowed), three example sentences that only make things stricter or show something, and every
// limit under More options. A sentence goes to Chat, where its card gates the change.
// "Never press" (a blocked word, refused even with confirm: true), not "ask me": nothing asks the
// person before a confirm-listed button (Security, #187 M1).
const LIMIT_EXAMPLES = ["Also block the word \"Refund\"", "Never press \"Log out\"", "Show me what is blocked"];
function limitsSummary() {
  const words = (key) => {
    const s = get(key);
    const dflt = (S.defaults && S.defaults[key]) || [];
    if (!s || s.value === null || s.value === undefined) return [...dflt];
    const v = Array.isArray(s.value) ? s.value : [];
    return v.flatMap((w) => (w === "default" ? dflt : [w]));
  };
  const blocked = words("block_actions");
  const confirm = words("confirm_actions");
  const quote = (w) => `"${w.charAt(0).toUpperCase()}${w.slice(1)}"`;
  // The best-known words first ("Pay", "Delete account", "Delete"), then the rest as listed.
  const pick = (list, first, n) => first.filter((w) => list.includes(w)).concat(list).filter((w, i, a) => a.indexOf(w) === i).slice(0, n);
  const steps = (get("max_steps") && get("max_steps").value) || S.defaults.max_steps || 30;
  const mins = (get("test_timeout") && get("test_timeout").value) || S.defaults.test_timeout || 30;
  const domains = (get("allowed_domains") && get("allowed_domains").value) || [];
  // A page script could press any button (the setting's own help), so "never pressed" does not hold then.
  const scripts = get("allow_eval_script") && get("allow_eval_script").value === true;
  const named = pick(blocked, ["pay", "delete account", "buy", "checkout"], 2).map(quote).join(" and ");
  const parts = [];
  if (blocked.length) parts.push(scripts ? `Test steps never press buttons like ${named}, but page scripts may run, and a script can press any button.` : `Buttons like ${named} are never pressed.`);
  if (confirm.length) parts.push(`Buttons like ${pick(confirm, ["delete", "remove"], 1).map(quote).join("")} are only pressed when the test step says it means it.`);
  if (domains.length) parts.push(`Tests only open ${domains.slice(0, 3).join(", ")}${domains.length > 3 ? " and more" : ""}.`);
  parts.push(`Every test fastpilot runs (Run, schedules) stops after ${mins} minutes and ${steps} AI steps.`);
  const head = blocked.length && !scripts
    ? h("div", { class: "protect ok", role: "status" }, h("span", { class: "protect-mark", "aria-hidden": "true" }, "✓"), h("div", {}, h("b", {}, "You are protected"), h("p", {}, parts.join(" "))))
    : h("div", { class: "protect warn", role: "status" }, h("span", { class: "protect-mark", "aria-hidden": "true" }, "!"), h("div", {}, h("b", {}, blocked.length ? "Less protected: page scripts may run" : "Less protected: no button is blocked"), h("p", {}, parts.join(" "), blocked.length ? " Turn \"Run any JavaScript\" off in Every limit below." : " Turn the built-in list back on in Every limit below.")));
  const say = (t) => () => openChat(t);
  return [head,
    h("section", { class: "grp limit-say", "aria-label": "Change something in Chat" },
      h("div", { class: "gh" }, "want to change something? just say it in chat"),
      h("div", { class: "prop-body" },
        LIMIT_EXAMPLES.map((t) => h("button", { class: "say-row", onclick: say(t) }, h("span", {}, t), h("span", { class: "arrow", "aria-hidden": "true" }, "→"))),
        h("p", { class: "s muted" }, "One click sends it to Chat. Stricter changes apply at once, with Undo; anything that loosens a rule shows a red card and needs your own words."))) ];
}

function pageLimits() {
  const confirmShow = (w) => (w === "default" ? "default (delete, pay, buy, …)" : w);
  const emptied = (key) => { const s = get(key); return s && s.source !== "default" && Array.isArray(s.value) && !s.value.length; };
  return h("section", { class: "panel" },
    h("h2", {}, "Limits & permissions", savedNote()),
    limitsSummary(),
    UI.section("Every limit",
    h("p", { class: "s muted" }, "See and change every limit by hand."),
    h("p", { class: "sub" }, "These rules apply to every test: from Chat, Claude Code, Cursor, the terminal and schedules."),
    h("div", { class: "banner" }, icon("info"), h("span", {}, "Changes apply from the next run. A session that is running keeps the rules it started with. Through chat, a looser rule needs your own words and your typed confirmation on its red card. Saved in ", code(S.path), ".")),
    h("div", { class: "grp" },
      h("div", { class: "gh" }, icon("globe"), "domains that may be opened"),
      opt("Only allow these domains", "Empty = every domain is allowed. Links, redirects and pop-ups to other domains are blocked.",
        chips("allowed_domains", { placeholder: "for example shop.com", addLabel: "Add a domain", empty: "Every domain is allowed" }), get("allowed_domains"))),
    h("div", { class: "grp" },
      h("div", { class: "gh" }, icon("risk"), "risky actions"),
      opt("Buttons that are always blocked", "Also with confirm: true. Dashed = built-in word.",
        chips("block_actions", { placeholder: "for example Log out", addLabel: "Add a blocked word", red: true, empty: emptied("block_actions") ? "Emptied: nothing is blocked" : "None yet" }), get("block_actions"),
        h("div", { class: "d" }, "Built-in words match whole words (\"pay\" matches \"Pay now\", not \"Paypal\"). Your own words match when the button text ", h("b", {}, "contains"), " the word: \"Log out\" also blocks \"Log out everywhere\". While there is a word here, free JavaScript (evalScript) is off too, unless you turn on \"Run any JavaScript\" below.")),
      opt("Buttons that need confirmation", "The AI must write confirm: true. Whole-word match. Built in: hapus, delete, remove.",
        chips("confirm_actions", { placeholder: "for example Archive", addLabel: "Add a confirmation word", show: confirmShow, empty: emptied("confirm_actions") ? "Emptied: no confirmation" : "None yet" }), get("confirm_actions"))),
    h("div", { class: "grp" },
      h("div", { class: "gh" }, icon("device"), "devices & apps"),
      opt("May install / uninstall apps", "Install or remove apps on phones, emulators or simulators", toggle("allow_app_install", "May install / uninstall apps"), get("allow_app_install")),
      opt("May clear app data (reset)", "Clears the app's data and login, for tests that start from scratch", toggle("allow_app_reset", "May clear app data"), get("allow_app_reset")),
      opt("May use physical phones", "When off, only emulators and simulators", toggle("allow_physical_devices", "May use physical phones"), get("allow_physical_devices")),
      opt("May change phone settings (network, location, app permissions, language)", "For example: offline mode, fake GPS, camera permission, phone language", toggle("allow_device_settings", "May change phone settings"), get("allow_device_settings"))),
    h("div", { class: "grp" },
      h("div", { class: "gh" }, icon("lock"), "data & security"),
      opt("Run any JavaScript on the page", "Turn off to stop the AI from changing the page outside the test steps", toggle("allow_eval_script", "Run any JavaScript"), get("allow_eval_script"),
        get("allow_eval_script").value === null && blockingOn()
          ? h("div", { class: "d warn" }, "Off because the block list is on (a script could press a blocked button); turn on to allow it.")
          : null),
      opt("May take over sessions (Take over in Live)", "Turn off when your agent has shell access: input during a takeover is not checked by Limits. Applies to fastpilot processes that start after this.", toggle("allow_takeover", "May take over sessions"), get("allow_takeover")),
      opt("Folders files may be uploaded from", "Files a test uploads must come from these folders.",
        chips("upload_dirs", { placeholder: "for example ~/fixtures", addLabel: "Add a folder", empty: "Any folder" }), get("upload_dirs")),
      opt("How long a saved login lasts", "Saved logins older than this are not used again",
        select("state_expire_days", [["", "30 days (built in)"], ["1", "1 day"], ["7", "7 days"], ["14", "14 days"], ["90", "90 days"]], "How long a saved login lasts"), get("state_expire_days")),
      opt("Hide secrets in all output", "Secret values show as *** in output, reports and recordings", h("span", { class: "fixed" }, "Always on"))),
    h("div", { class: "grp" },
      h("div", { class: "gh" }, icon("gauge"), "usage limits · fastpilot run"),
      opt("Most AI steps per test", "The test stops and fails when it goes over",
        select("max_steps", [["", "30 steps (built in)"], ["10", "10 steps"], ["20", "20 steps"], ["40", "40 steps"], ["60", "60 steps"], ["100", "100 steps"]], "Most steps"), get("max_steps")),
      // UXA5: "Tests at once" lives here (advanced), with its default marked; not on the Live header.
      opt("Tests at once", "How many tests may run at the same time on this computer, for all agents together. One device always runs one test.", limitsTestsAtOnce()),
      opt("Longest time per test", "The test stops and fails when it goes over",
        select("test_timeout", [["", "30 minutes (built in)"], ["5", "5 minutes"], ["10", "10 minutes"], ["15", "15 minutes"], ["60", "60 minutes"]], "Longest time"), get("test_timeout")))));
}

// E2: secret names, and for the current app whether each has a value (never the value).
let secData2 = null;
async function loadSecrets() {
  try { secData2 = await api("/api/secrets"); } catch (e) { secData2 = { error: e.message, names: [] }; }
  if (/^#\/settings\/secrets?$/.test(location.hash)) render();
}

function pageSecret() {
  if (!secData2) { loadSecrets(); return h("div", { class: "empty" }, h("div", { class: "spin", role: "status", "aria-label": "Loading" }), h("b", {}, "Reading secrets…")); }
  if (secData2.error) return UI.notice("error", "Could not read the secrets: " + secData2.error);
  const reload = () => { secData2 = null; render(); };
  const app = secData2.app;
  const row = (r) => h("tr", { "data-name": r.name },
    h("th", { scope: "row" }, r.name),
    h("td", {}, r.env ? "From the environment" : r.set ? `Saved on this ${secData2.kept_in === "this Mac's Keychain" ? "Mac" : "computer"}` : "Not set yet: you will be asked when a test needs it"),
    h("td", {}, app ? h("span", { class: "btns tight" },
      h("button", { type: "button", class: "btn sm" + (r.set ? "" : " p"), onclick: () => UI.passwordAsk({ name: r.name, label: r.set ? `Replace ${r.name}` : `Set ${r.name}`, app, onSaved: () => { toast(`${r.name} is saved for ${app.name}.`, true); reload(); } }) }, r.set ? "Replace" : "Set value"),
      r.set ? h("button", { type: "button", class: "btn sm", onclick: async () => {
        if (!(await UI.confirmDialog({ title: `Remove ${r.name}?`, text: `Its value is deleted from this Mac's key store for ${app.name}. Tests that use it stop before they type anything, until you set it again.`, verb: "Remove value", danger: false }))) return;
        try { await api("/api/secrets", { action: "remove", app: app.id, name: r.name }); toast(`${r.name} was removed.`, true); } catch (e) { toast(e.message); }
        reload();
      } }, "Remove") : null) : null));
  return h("section", { class: "panel" },
    h("h2", {}, "Secrets", savedNote()),
    app
      ? h("p", { class: "sub" }, `fastpilot asks for a password the first time a test of ${app.name} needs it, then remembers it on this ${secData2.kept_in === "this Mac's Keychain" ? "Mac" : "computer"}. It is never shown again, and it is typed only on this app's own website.`)
      : h("p", { class: "sub" }, "Add or choose an app first: passwords belong to an app."),
    secData2.names.length
      ? h("div", { class: "tbl-wrap" }, h("table", { class: "tbl" }, h("caption", { class: "sr" }, "Secrets"),
        h("thead", {}, h("tr", {}, ["Name", "Value", ""].map((t) => h("th", { scope: "col" }, t)))), h("tbody", {}, secData2.names.map(row))))
      : UI.empty({ icon: "key", title: "Nothing saved yet", text: "You will be asked when a test needs one." }),
    // FC4b: no text box and no command on the main view (U1); a secret from the environment, for
    // CI and scripts, is added in Chat (the `vars` setting).
    null);
}

// The settings file does not parse: say what and where, and offer nothing to change (the server
// refuses to save until it is fixed; fastpilot itself stops with the same error).
function pageBroken() {
  const reload = async () => {
    try { await loadSettings(); } catch (e) { toast("Could not reload: " + e.message); }
    render();
    // Keyboard focus stays on the page (the button it was on is gone): the page title.
    document.querySelector(".top h1")?.focus();
  };
  return h("section", { class: "panel" },
    h("h2", {}, "Settings"),
    h("div", { class: "err big-err", role: "alert" },
      h("b", {}, "The settings file is damaged. "),
      "Tests will not run, and no change can be saved, until this file is fixed or deleted.",
      h("div", { class: "path" }, code(S.path)),
      h("pre", { class: "errtext" }, S.error)),
    h("div", { class: "btns" }, h("button", { class: "btn p", onclick: reload }, icon("refresh", "sm"), "Reload after fixing it")),
    h("p", { class: "muted" }, "Same as the message ", code("fastpilot config list"), ". Deleting the file puts everything back to built-in."));
}

function pageSettings(sub) {
  if (sub === "secret") sub = "secrets"; // links made before v0.7
  // FC5: no "Your apps": apps come from Chat; the way back is History › Recently removed.
  if (sub === "apps") sub = "limits";
  topSettings();
  if (S.error) {
    $body().replaceChildren(h("div", { class: "set" }, settingsNav(["model", "secrets", "security"].includes(sub) ? sub : "limits"), pageBroken()));
    return;
  }
  const page = sub === "model" ? pageModel() : sub === "secrets" ? pageSecret() : sub === "security" ? pageSecurity() : pageLimits();
  $body().replaceChildren(h("div", { class: "set" }, settingsNav(["model", "secrets", "security"].includes(sub) ? sub : "limits"), page));
}

// ---- Settings › Security: remembered browsers (E3) ----
const REMEMBER_KEY = "fastpilot.browser";
let secData = null;
const day = (ms) => new Date(ms).toLocaleDateString("en-GB", { day: "numeric", month: "short" });

async function loadBrowsers() {
  try { secData = await api("/api/browsers"); } catch (e) { secData = { error: e.message, browsers: [] }; }
  if (location.hash.startsWith("#/settings/security")) render();
}

async function forgetBrowsers(b) {
  const all = !b;
  const self = b && b.current;
  const n = secData.browsers.length;
  const ok = await UI.confirmDialog(all
    ? { title: `Forget all ${n === 1 ? "1 browser" : `${n} browsers`}?`, text: "Every browser will need a new link from the Terminal, including this one if it is remembered.", verb: "Forget all" }
    : self
      ? { title: "Forget this browser?", text: "You are using it now. You will be signed out right away and need a new link from the Terminal.", verb: "Forget and sign out" }
      : { title: `Forget ${b.label}?`, text: "It will need a new link from the Terminal the next time. Your tests and settings are not affected.", verb: `Forget ${b.label.split(" on ")[0]}` });
  if (!ok) return;
  try {
    const r = await api("/api/browsers", all ? { action: "forget_all" } : { action: "forget", id: b.id });
    if (r.signed_out) {
      localStorage.removeItem(REMEMBER_KEY);
      location.reload();
      return;
    }
    toast(all ? "All browsers are forgotten." : `${b.label} is forgotten.`, true);
  } catch (e) { toast(e.message); }
  loadBrowsers();
}

function pageSecurity() {
  if (!secData) { loadBrowsers(); return h("div", { class: "empty" }, h("div", { class: "spin", role: "status", "aria-label": "Loading" }), h("b", {}, "Reading the browsers…")); }
  if (secData.error) return UI.notice("error", "Could not read the remembered browsers: " + secData.error);
  const list = secData.browsers;
  const table = list.length
    ? h("div", { class: "tbl-wrap" }, h("table", { class: "tbl" }, h("caption", { class: "sr" }, "Remembered browsers"),
      h("thead", {}, h("tr", {}, ["Browser", "Remembered", "Last used", "Stays signed in until", ""].map((t) => h("th", { scope: "col" }, t)))),
      h("tbody", {}, list.map((b) => h("tr", { "data-id": b.id },
        h("th", { scope: "row" }, b.label, b.current ? h("span", { class: "tag" }, " This browser") : null),
        h("td", {}, day(b.created_ms)), h("td", {}, day(b.last_ms)), h("td", {}, day(b.until_ms)),
        h("td", {}, h("button", { class: "btn sm", onclick: () => forgetBrowsers(b) }, "Forget")))))))
    : UI.empty({ icon: "lock", title: "No browser is remembered", text: "When you open the dashboard, choose \"Remember this browser\" to open it from a bookmark for 30 days, without a new link." });
  return h("div", { class: "page" },
    h("h2", {}, "Security", savedNote()),
    h("section", { class: "grp" }, h("div", { class: "gh" }, icon("lock"), `browsers that can open the dashboard · only on this Mac · 127.0.0.1:${secData.port}`),
      table,
      list.length ? h("div", { class: "btns" }, h("button", { class: "btn danger", onclick: () => forgetBrowsers(null) }, "Forget all browsers"),
        h("span", { class: "s muted" }, "The next visit from each needs a new link from the Terminal.")) : null),
    UI.notice("info", "The dashboard only answers this Mac, and only a link or a browser you allowed can open it. A remembered browser stays signed in for 30 days after its last use, and never longer than 90 days."));
}

/// The first-open question (asked once; "Not now" asks again at most once a week).
async function askRemember() {
  let d;
  try { d = await api("/api/browsers"); } catch (_) { return; }
  if (d.current) return;
  const key = localStorage.getItem(REMEMBER_KEY);
  if (key) {
    // Remembered before, opened with a link now: sign in with the key, no question.
    try { await fetch("/api/unlock", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ key }) }); } catch (_) { /* the link's session stays */ }
    return;
  }
  const later = Number(localStorage.getItem("fastpilot.notnow") || 0);
  if (Date.now() - later < 7 * 86400000) return;
  const bar = h("section", { class: "notice info remember", role: "region", "aria-label": "Remember this browser" },
    h("span", {}, h("b", {}, "Note: "), "Remember this browser? Next time you can open the dashboard from a bookmark, without a new link. It stays signed in for 30 days, only on this Mac, and you can forget it any time in Settings › Security."),
    h("span", { class: "btns tight" },
      h("button", { class: "btn p", onclick: async () => {
        try {
          const r = await api("/api/browsers", { action: "remember" });
          if (r.key) localStorage.setItem(REMEMBER_KEY, r.key);
          bar.remove();
          toast(`Done. Bookmark 127.0.0.1:${location.port} and open it any time until ${day(r.until_ms)}. Manage it in Settings › Security.`, true);
          secData = null;
        } catch (e) { toast("Could not remember this browser: " + e.message); }
      } }, "Remember this browser"),
      h("button", { class: "btn", onclick: () => { localStorage.setItem("fastpilot.notnow", String(Date.now())); bar.remove(); } }, "Not now")));
  document.getElementById("main").prepend(bar);
}

// ---- device ----
// U1 (DC3): a hint that is a terminal command stays behind "Show the command".
const COMMAND = /`|\b(sudo|brew|xcode-select|fastpilot (setup|config|ui))\b|build\.sh|--remote-debugging/;
const AREAS = { web: "web · chrome", android: "android", ios: "ios", run: "fastpilot run · claude code" };
let doctorBusy = false;

async function loadDoctor(rerender = true) {
  if (doctorBusy) return;
  doctorBusy = true;
  if (rerender && location.hash.startsWith("#/device")) pageDevice();
  try {
    doctorCache = await api("/api/doctor");
    doctorCache.at = new Date();
  } catch (e) {
    doctorCache = { error: e.message, checks: [] };
  }
  doctorBusy = false;
  render();
}

function pageDevice() {
  const top = [icon("device"), h("h1", { tabindex: "-1" }, "Device")];
  if (doctorCache && !doctorCache.error) {
    const ok = doctorCache.checks.filter((c) => c.status === "ok").length;
    const bad = doctorCache.checks.length - ok;
    top.push(h("span", { class: "pill" + (bad ? " grey" : "") }, `● ${ok} ready · ${bad} ${bad === 1 ? "needs" : "need"} attention`));
  }
  $top().replaceChildren(...top);
  const header = h("div", { class: "gh" }, icon("device"), "device · check results",
    h("button", { class: "btn sm", onclick: () => loadDoctor(), disabled: doctorBusy }, icon("refresh", "sm"), doctorBusy ? "Checking…" : "Check again"));
  let content;
  if (doctorBusy || !doctorCache) {
    content = h("div", { class: "empty" }, h("div", { class: "spin", role: "status", "aria-label": "Checking" }), h("b", {}, "Checking devices…"),
      h("span", {}, "Chrome, Android, Xcode and Claude Code. Usually a few seconds, at most about 30 seconds."));
  } else if (doctorCache.error) {
    content = h("div", { class: "err", role: "alert" }, "Could not check the devices: " + doctorCache.error);
  } else {
    const phys = get("allow_physical_devices");
    const physOff = phys && phys.value === false;
    content = Object.keys(AREAS).filter((a) => doctorCache.checks.some((c) => c.area === a)).map((a) => [
      h("div", { class: "area" }, AREAS[a]),
      doctorCache.checks.filter((c) => c.area === a).map((c) =>
        h("div", { class: "row" },
          h("div", {},
            h("div", { class: "t" }, h("span", { class: "dot " + c.status }), c.name),
            h("div", { class: "s" }, c.detail),
            // FC4b: no command on the main view; Fix (below) does it, or `fastpilot doctor` shows it.
            c.hint && !COMMAND.test(c.hint) ? h("div", { class: "hint" }, "→ ", c.hint) : null,
            // X1: installed but not signed in: the same button as Chat's "Sign in to Claude" card.
            c.action === "claude_signin" ? signInButton() : null),
          h("span", { class: "tag" + (c.status === "ok" ? "" : " " + c.status) }, c.status === "ok" ? "Ready" : c.action === "claude_signin" ? "Needs sign-in" : c.status === "warn" ? "Attention" : "Not ready"))),
      a === "android" && physOff ? h("div", { class: "row" }, h("div", { class: "s" }, "Phones plugged in stay off until you allow them in Limits, so only emulators are used. ", h("a", { class: "lk", href: "#/settings/limits" }, "Change it in Limits"))) : null,
    ]);
  }
  $body().replaceChildren(h("div", { class: "dev" },
    PAGES.deviceFix ? PAGES.deviceFix() : null,
    h("div", { class: "grp" }, header, content),
    sayIt(["Start the Android emulator", "Set up iPhone testing"]),
    h("p", { class: "muted" }, "The AI model and secrets are in Settings: ", h("a", { class: "lk", href: "#/settings/model" }, "AI model"), " · ", h("a", { class: "lk", href: "#/settings/secrets" }, "Secrets"), ".")));
}

// ---- live (C7a) ----
const PLATFORM = { web: "chrome · fastpilot's own", android: "emulator / HP", ios: "simulator / iPhone" };
const KIND = { mcp: "Claude Code / MCP", daemon: "CLI", run: "fastpilot run" };
let liveTimer = null;
let liveSel = null; // "pid:id"
const liveCards = new Map(); // key -> { el, line, status, more }
let stepsSig = "";

function stopLive() {
  clearTimeout(liveTimer);
  liveTimer = null;
  // Ending the streams ends the screencasts on the server.
  stopWatching();
  liveCards.clear();
  stepsSig = "";
  document.getElementById("live-root")?.remove();
  closeZoom(false);
}

function stepLine(steps) {
  const pick = (st) => steps.findIndex((s) => s.state === st);
  const running = pick("running"), stopped = steps.findIndex((s) => s.state === "blocked" || s.state === "failed");
  const at = running >= 0 ? running : stopped >= 0 ? stopped : steps.map((s) => s.state).lastIndexOf("done");
  if (at < 0) return steps.length ? `0/${steps.length} steps` : "No steps yet";
  return `Step ${at + 1}/${steps.length} · ${steps[at].label}`;
}

function sessionStatus(s) {
  if (s.taken_over_here) return { text: "Taken over by you · the AI's step waits", cls: "warn" };
  if (s.taken_over_ms) return { text: "Taken over on another page · the AI's step waits", cls: "warn" };
  const f = s.flow;
  if (!f) return { text: "Ready · waiting for a step", cls: "" };
  if (f.steps.some((x) => x.state === "blocked")) return { text: "Blocked by Limits", cls: "bad" };
  if (f.steps.some((x) => x.state === "failed")) return { text: "Failed", cls: "bad" };
  if (!f.finished) return { text: "Running", cls: "run" };
  return { text: `Done · ${f.steps.filter((x) => x.state === "done").length}/${f.steps.length} passed`, cls: "ok" };
}

// The engine compares in lower case; show the word as the user wrote it in Limits.
function asWritten(key, w) {
  const list = (get(key) && Array.isArray(get(key).value)) ? get(key).value : [];
  return list.find((x) => x.toLowerCase() === w.toLowerCase()) || w;
}

// Why a guard rail stopped a step, in a few words, from the engine's message.
function blockReason(note) {
  const n = note || "";
  let m = /contains "([^"]+)" \((the built-in blocked list|your blocked words)\)/.exec(n);
  if (m) return `the text contains "${asWritten("block_actions", m[1])}"${m[2] === "the built-in blocked list" ? " (built-in list)" : ""}`;
  m = /risky action \("([^"]+)"/.exec(n);
  if (m) return `needs confirm: true ("${asWritten("confirm_actions", m[1])}")`;
  if (/allowed_domains|ALLOWED_DOMAINS|not in the allowed/i.test(n)) return "domain not in the list";
  m = /\((allow_[a-z_]+) = false\)/.exec(n);
  if (m) return `turned off in Limits (${m[1]})`;
  if (/upload_dirs/.test(n)) return "file outside the upload folders";
  return "a rule in Limits";
}

// Read the MJPEG stream with fetch and show each JPEG as a blob URL: works in every browser,
// shows a static page's single frame, and stops (abort) when the view goes away. A stream that
// cannot go on ends with a text part: the reason, or (X-Fastpilot-End: finished) a run that ended.
async function watch(img, url, onFirst, onError, onFinished) {
  const ctl = new AbortController();
  img._stop = () => ctl.abort();
  let shown = null;
  try {
    const r = await fetch(url, { signal: ctl.signal });
    if (r.status === 410) { onFinished((await r.text()).replace(/^fastpilot ui: /, "").trim()); return; }
    if (!r.ok) throw new Error((await r.text()).replace(/^fastpilot ui: /, "").trim());
    const reader = r.body.getReader();
    let buf = new Uint8Array(0);
    const find = (hay, needle, from) => {
      outer: for (let i = from; i <= hay.length - needle.length; i++) {
        for (let j = 0; j < needle.length; j++) if (hay[i + j] !== needle[j]) continue outer;
        return i;
      }
      return -1;
    };
    const sep = new TextEncoder().encode("\r\n\r\n");
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      const merged = new Uint8Array(buf.length + value.length);
      merged.set(buf); merged.set(value, buf.length); buf = merged;
      for (;;) {
        const at = find(buf, sep, 0);
        if (at < 0) break;
        const head = new TextDecoder().decode(buf.slice(0, at));
        const m = /Content-Length:\s*(\d+)/i.exec(head);
        if (!m) { buf = buf.slice(at + 4); continue; }
        const len = Number(m[1]);
        if (buf.length < at + 4 + len) break;
        const jpeg = buf.slice(at + 4, at + 4 + len);
        buf = buf.slice(at + 4 + len);
        if (/Content-Type:\s*text\/plain/i.test(head)) {
          const text = new TextDecoder().decode(jpeg);
          if (/X-Fastpilot-End:\s*finished/i.test(head)) onFinished(text); else onError(text);
          ctl.abort();
          return;
        }
        const next = URL.createObjectURL(new Blob([jpeg], { type: "image/jpeg" }));
        img.src = next;
        if (shown) URL.revokeObjectURL(shown); else onFirst();
        shown = next;
      }
    }
    if (!shown) throw new Error("no picture from this session");
  } catch (e) {
    if (e.name !== "AbortError") onError(e.message || String(e));
  }
}

function stopWatching(root) {
  (root || document).querySelectorAll("img.screen").forEach((i) => { if (i._stop) i._stop(); i._stop = null; });
}

function screenEl(s, big) {
  if (!s.watchable) {
    return h("div", { class: "screen-box none" }, h("span", {}, s.platform === "web"
      ? "Your own Chrome (attached) is not shown here."
      : `The ${s.platform} screen cannot be shown: this fastpilot process is an older version. Its steps still show below.`));
  }
  // Android/iOS frames are screenshots from the device (the server caps them at 3 per second).
  const fps = big ? (s.platform === "web" ? 8 : 3) : (s.platform === "web" ? 2 : 1), w = big ? 1280 : 480;
  const img = h("img", { class: "screen", alt: `Screen of session ${s.id}`, draggable: "false" });
  const status = h("div", { class: "screen-state" }, h("div", { class: "spin", role: "status", "aria-label": "Loading" }), h("span", {}, "Connecting to the screen…"));
  const box = h("div", { class: "screen-box" }, img, status);
  const start = () => watch(img, `/api/live/frames?pid=${s.pid}&session=${encodeURIComponent(s.id)}&fps=${fps}&w=${w}`, () => status.remove(), (why) => {
    status.replaceChildren(h("span", { class: "bad" }, "The screen cannot be shown: " + why),
      h("button", { class: "btn sm", onclick: () => { status.replaceChildren(h("div", { class: "spin" }), h("span", {}, "Connecting to the screen…")); start(); } }, "Try again"));
    if (!box.contains(status)) box.append(status);
  }, (text) => {
    // Not an error: the session ended. No Try again; its steps stay below.
    status.replaceChildren(h("span", { role: "status" }, text));
    if (!box.contains(status)) box.append(status);
  });
  start();
  return box;
}

let lastLive = { sessions: [] };

function selectSession(key) {
  liveSel = key;
  renderLive(lastLive);
}

function card(s) {
  const key = `${s.pid}:${s.id}`;
  const line = h("div", { class: "l" });
  const status = h("div", { class: "d" });
  const zoom = s.watchable
    ? h("button", { class: "btn sm", "data-fk": `zoom:${key}`, "aria-label": `Enlarge the screen of session ${s.id}`, onclick: (e) => openZoom(s, e.currentTarget) }, icon("expand", "sm"), "Enlarge")
    : null;
  const take = s.controllable
    ? h("button", { class: "btn sm", "data-fk": `take:${key}`, onclick: (e) => toggleTakeover(key, e.currentTarget) })
    : null;
  const more = zoom || take ? h("div", { class: "btns tight" }, zoom, take) : null;
  const el = h("article", { class: "lcard", tabindex: "0", "data-fk": `card:${key}`, "aria-label": `Session ${s.id}, ${s.platform}. Enter to see its steps.`,
    onclick: (e) => { if (!e.target.closest("button")) selectSession(key); } },
    h("div", { class: "lh" }, h("span", { class: "pf " + s.platform }, s.platform), h("span", { class: "muted mono" }, PLATFORM[s.platform] || s.platform), h("span", { class: "chip" }, s.id)),
    s.agent_name ? h("div", { class: "l-agent" }, h("b", {}, s.agent_name), s.model_label ? h("span", { class: "s" }, ` · ${s.model_label}`) : null,
      s.model_tested === false ? h("span", { class: "ag-untested" }, "not tested yet") : null) : null,
    screenEl(s, false),
    h("div", { class: "card-text" }, h("div", {}, line, status), more));
  el.addEventListener("keydown", (e) => {
    if (e.target !== el) return;
    if (e.key === "Enter" || e.key === " ") { e.preventDefault(); selectSession(key); }
  });
  return { el, line, status, take };
}

// Only text and classes change on each poll: the buttons stay, so keyboard focus stays.
function fillCard(c, s, selected) {
  const st = sessionStatus(s);
  const steps = s.flow ? s.flow.steps : [];
  const lineText = stepLine(steps);
  if (c.line.textContent !== lineText) c.line.textContent = lineText;
  const statusText = st.text + (s.kind ? ` · ${KIND[s.kind] || s.kind}` : "");
  if (c.status.textContent !== statusText) c.status.textContent = statusText;
  c.status.className = "d " + st.cls;
  if (c.take) setTakeLabel(c.take, s);
  c.el.classList.toggle("sel", selected);
  if (selected) c.el.setAttribute("aria-current", "true"); else c.el.removeAttribute("aria-current");
}

function stepsPanel(s) {
  const steps = s.flow ? s.flow.steps : [];
  const limits = (i, change) => h("a", { class: "lk bad", href: "#/settings/limits", "data-fk": `limits:${i}` }, change ? "Change it in Limits →" : "See Limits");
  const items = steps.map((x, i) => {
    const n = `${i + 1} · `;
    if (x.state === "running") return h("li", { class: "now" }, h("span", { class: "i" }, icon("play", "sm")), h("span", {}, n, x.label), h("span", { class: "r" }, "running"));
    if (x.state === "done") return h("li", {}, h("span", { class: "i ok", "aria-label": "done" }, "✓"), h("span", {}, n, x.label));
    if (x.state === "failed") return h("li", { class: "blk" }, h("span", { class: "i", "aria-label": "failed" }, "✗"), h("span", {}, n, x.label), h("span", { class: "r" }, x.note || "failed"));
    if (x.state === "blocked") {
      // block_actions: the button, the word and where it comes from (v0.3.2 design).
      const b = /"([^"]*)"[^"]* contains "([^"]+)" \((the built-in blocked list|your blocked words)\)/.exec(x.note || "");
      const built = b && b[3] === "the built-in blocked list";
      const why = b
        ? h("span", { class: "r" }, h("b", {}, "Blocked by Limits. "), `The button text "${b[1]}" contains `, code(built ? b[2] : asWritten("block_actions", b[2])), built ? " (built-in list)" : "", ". The page was not pressed. ", limits(i, true))
        : h("span", { class: "r" }, `blocked: ${blockReason(x.note)} · `, limits(i));
      return h("li", { class: "blk" }, h("span", { class: "i", "aria-label": "blocked" }, icon("lock", "sm")), h("span", {}, n, x.label), why);
    }
    if (x.state === "skipped") return h("li", { class: "muted" }, h("span", { class: "i" }, "–"), h("span", {}, n, x.label, " · skipped"));
    return h("li", { class: x.will_block ? "warnline" : "" }, h("span", { class: "i" }, x.will_block ? icon("lock", "sm") : "○"), h("span", {}, n, x.label),
      x.will_block ? h("span", { class: "r" }, x.will_block, " · ", limits(i)) : null);
  });
  return h("div", { class: "grp steps-grp" },
    h("h2", { class: "gh" }, icon("tests"), `step history · ${s.id} (${s.platform} · the selected session)`),
    items.length ? h("ul", { class: "steps", "aria-live": "polite" }, items) : h("div", { class: "empty small" }, "This session has not run a step yet."));
}

const LIVE_SAY = ["Run all my tests now", "Why did the last run fail?"];

// E7 (e7c): an agent's Live tab with nothing running.
function liveAgentEmpty(a) {
  return h("div", { class: "empty" }, icon("live", "big"), h("b", {}, "Nothing is running"),
    h("span", {}, `Tests that run for ${a.name} show up here, so you can watch them and take over.`),
    h("a", { class: "btn p", href: `#/agents/${a.id}/chat` }, icon("chat", "sm"), "Go to Chat"));
}

function liveEmpty() {
  return h("div", { class: "grp" }, h("div", { class: "gh" }, "live · empty"),
    h("div", { class: "empty" }, icon("live", "big"), h("b", {}, "No test is running yet"),
      h("span", {}, "Start one from Chat and watch it here."),
      h("button", { type: "button", class: "btn p", onclick: () => openChat() }, icon("chat", "sm"), "Make a test in Chat")));
}

// ---- Take over (C7b) ----
// The user steers a session from here; its automatic steps wait until Give back.
function liveSession(key) {
  return (lastLive.sessions || []).find((x) => `${x.pid}:${x.id}` === key);
}

function setTakeLabel(btn, s) {
  const mine = !!s.taken_over_here, elsewhere = !!s.taken_over_ms && !mine, off = s.takeover_allowed === false && !mine;
  const label = mine ? "Give back to the AI" : elsewhere ? "Taken over on another page" : off ? "Take over is turned off" : "Take over";
  if (btn.dataset.label !== label) {
    btn.dataset.label = label;
    btn.replaceChildren(icon(mine ? "play" : "cursor", "sm"), label);
    btn.classList.toggle("p", mine);
    btn.disabled = elsewhere || off;
    btn.title = off ? "Turned off in Settings › Limits (allow_takeover)" : "";
    btn.setAttribute("aria-label", mine ? `Give session ${s.id} back to the AI` : elsewhere ? `Session ${s.id} is taken over on another page` : off ? `Take over is turned off in Limits` : `Take over session ${s.id}: the AI's steps pause`);
  }
}

async function control(s, op, extra) {
  try {
    await api("/api/live/control", Object.assign({ pid: s.pid, session: s.id, op }, extra || {}));
    return true;
  } catch (e) {
    toast((op === "takeover" ? "Cannot take over: " : op === "release" ? "Cannot give back: " : "Input not sent: ") + e.message);
    return false;
  }
}

async function refreshLive() {
  try { renderLive(await liveData()); } catch (_) { /* the next poll shows it */ }
}

async function toggleTakeover(key, opener) {
  const s = liveSession(key);
  if (!s) return;
  if (s.taken_over_here) {
    if (await control(s, "release")) await refreshLive();
    return;
  }
  if (s.taken_over_ms) return;
  if (!(await control(s, "takeover"))) return;
  await refreshLive();
  // Steering is done on the large screen.
  if (s.watchable) openZoom(liveSession(key) || s, opener);
}

// Where on the shown picture (object-fit: contain) a pointer is, as 0–1 fractions.
function fraction(img, e) {
  const r = img.getBoundingClientRect();
  const nw = img.naturalWidth || r.width, nh = img.naturalHeight || r.height;
  const k = Math.min(r.width / nw, r.height / nh);
  const w = nw * k, hgt = nh * k;
  const x = (e.clientX - r.left - (r.width - w) / 2) / w, y = (e.clientY - r.top - (r.height - hgt) / 2) / hgt;
  return x >= 0 && x <= 1 && y >= 0 && y <= 1 ? { x, y } : null;
}

// Click = tap, drag = swipe, on the large screen while the session is taken over.
function steerable(box, key) {
  const img = box.querySelector("img.screen");
  if (!img) return;
  let down = null;
  img.addEventListener("pointerdown", (e) => {
    const s = liveSession(key);
    if (!s || !s.taken_over_here) return;
    e.preventDefault();
    down = fraction(img, e);
  });
  img.addEventListener("pointerup", async (e) => {
    const s = liveSession(key);
    const from = down;
    down = null;
    if (!s || !s.taken_over_here || !from) return;
    const to = fraction(img, e);
    if (!to) return;
    const r = img.getBoundingClientRect();
    const moved = Math.hypot((to.x - from.x) * r.width, (to.y - from.y) * r.height);
    if (moved < 12) await control(s, "tap", from);
    else await control(s, "swipe", { x: from.x, y: from.y, x2: to.x, y2: to.y });
  });
}

function steerBar(key) {
  const s = liveSession(key);
  const text = h("input", { type: "text", class: "steer-text", maxlength: "500", placeholder: "Type into the focused field", "aria-label": "Text to type on the device" });
  const sendText = async () => {
    const s2 = liveSession(key);
    if (s2 && text.value && await control(s2, "type", { text: text.value })) text.value = "";
  };
  text.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); sendText(); } });
  const key_ = (k, label) => h("button", { class: "btn sm", onclick: () => { const s2 = liveSession(key); if (s2) control(s2, "key", { key: k }); } }, label);
  const back = s && s.platform !== "web"
    ? h("button", { class: "btn sm", "aria-label": "The phone's Back button", onclick: () => { const s2 = liveSession(key); if (s2) control(s2, "back"); } }, "◁ Back (HP)")
    : null;
  const on = h("div", { class: "steer-on" },
    h("p", { class: "muted small" }, "Click the screen to tap, drag to swipe. The AI's steps wait until you press Give back to the AI or close this screen; if this page closes, the session goes back by itself after about 45 seconds."),
    h("div", { class: "steer-row" }, text, h("button", { class: "btn sm", onclick: sendText }, "Type"), key_("Enter", "Enter ↵"), key_("Backspace", "⌫ Delete a character"), back));
  const take = h("button", { class: "btn sm", "data-fk": `take-zoom:${key}`, onclick: (e) => toggleTakeover(key, e.currentTarget) });
  const bar = h("div", { class: "steer", "data-key": key }, h("div", { class: "steer-head" }, h("span", { class: "steer-state" }), take), on);
  updateSteer(bar);
  return bar;
}

function updateSteer(bar) {
  const s = liveSession(bar.dataset.key);
  if (!s) return;
  const taken = !!s.taken_over_here;
  setTakeLabel(bar.querySelector("[data-fk^='take-zoom:']"), s);
  const close = bar.closest("dialog")?.querySelector(".zoom-close");
  const closeText = taken ? "Give back & close" : "Close";
  if (close && close.dataset.label !== closeText) { close.dataset.label = closeText; close.replaceChildren(icon("close", "sm"), closeText); }
  const state = bar.querySelector(".steer-state");
  const t = taken ? "Taken over by you · the AI's step waits" : s.taken_over_ms ? "Taken over on another page" : "Automatic · take over to click and type yourself";
  if (state.textContent !== t) state.textContent = t;
  state.className = "steer-state " + (taken ? "warn" : "muted");
  bar.querySelector(".steer-on").hidden = !taken;
  bar.closest("dialog")?.classList.toggle("steering", taken);
}

// Perbesar: a modal <dialog> (focus stays inside, Escape closes), focus goes back to the button.
let zoomOpener = null;
function openZoom(s, opener) {
  closeZoom(false);
  zoomOpener = opener;
  const dlg = h("dialog", { class: "zoom", "aria-label": `Screen of session ${s.id}, enlarged` },
    h("div", { class: "lh" }, h("span", { class: "pf " + s.platform }, s.platform), h("span", { class: "mono" }, s.id),
      h("button", { class: "btn sm right zoom-close", onclick: () => closeZoom(true, true) }, icon("close", "sm"), "Close")),
    screenEl(s, true),
    s.controllable ? steerBar(`${s.pid}:${s.id}`) : null);
  if (s.controllable) steerable(dlg.querySelector(".screen-box"), `${s.pid}:${s.id}`);
  dlg.querySelectorAll(".steer").forEach(updateSteer);
  dlg.dataset.key = `${s.pid}:${s.id}`;
  dlg.addEventListener("cancel", (e) => { e.preventDefault(); closeZoom(true, true); });
  // Tab and Shift+Tab go round inside the dialog only.
  dlg.addEventListener("keydown", (e) => {
    if (e.key !== "Tab") return;
    const items = [...dlg.querySelectorAll("button, input, a[href], [tabindex]:not([tabindex='-1'])")].filter((x) => !x.disabled && !x.closest("[hidden]"));
    if (!items.length) return;
    const at = items.indexOf(document.activeElement);
    const next = e.shiftKey ? (at <= 0 ? items.length - 1 : at - 1) : (at < 0 || at === items.length - 1 ? 0 : at + 1);
    e.preventDefault();
    items[next].focus();
  });
  document.body.append(dlg);
  dlg.showModal();
  dlg.querySelector("button").focus();
}
// `release`: the user closed it; a session they took over goes back to the AI (no hanging takeover).
function closeZoom(restore, release) {
  document.querySelectorAll("dialog.zoom").forEach((d) => {
    const s = release ? liveSession(d.dataset.key) : null;
    if (s && s.taken_over_here) control(s, "release").then(refreshLive);
    stopWatching(d); if (d.open) d.close(); d.remove();
  });
  if (restore && zoomOpener && zoomOpener.isConnected) zoomOpener.focus();
  zoomOpener = null;
}

function livePill(sessions) {
  if (!sessions.length) return h("span", { class: "pill grey" }, "○ No session is running");
  const count = (st) => sessions.filter((s) => s.flow && s.flow.steps.some((x) => x.state === st)).length;
  const running = sessions.filter((s) => s.flow && !s.flow.finished).length;
  const blocked = count("blocked"), failed = count("failed");
  const parts = [`${sessions.length} ${sessions.length === 1 ? "session" : "sessions"}`, `${running} running`];
  const taken = sessions.filter((s) => s.taken_over_ms).length;
  if (taken) parts.push(`${taken} taken over`);
  if (blocked) parts.push(`${blocked} blocked`);
  if (failed) parts.push(`${failed} failed`);
  return h("span", { class: "pill" + (blocked || failed ? " bad" : "") }, "● " + parts.join(" · "));
}

// D10d (v7 #s2): every agent side by side; the queue with its reasons; the parallel limit and
// today's usage per agent.
// PF5 (v11 f4b): a test running once per platform: its summary row, one tile per platform with its
// own state (one device runs one test at a time, so a platform may wait while the others go on).
// Test words and notes are set as text.
function sideRow(r) {
  const tiles = r.tiles || [];
  const finished = tiles.length && tiles.every((t) => ["passed", "failed", "not_run"].includes(t.state));
  const at = new Date(r.started_ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const tile = (t) => {
    const n = t.state === "passed" ? t.steps : Math.min(t.step, t.steps);
    let state;
    if (t.state === "passed") state = [h("span", { class: "sbs-chip ok" }, t.step === t.steps ? `✓ Done · ${t.steps} of ${t.steps}` : "✓ Passed")];
    else if (t.state === "failed") state = [h("span", { class: "sbs-chip bad" }, "✗ Failed"), t.note ? " " + t.note : null];
    else if (t.state === "not_run") state = [h("span", { class: "sbs-chip grey" }, "Not run"), " ", t.note || ""];
    else if (t.state === "waiting") state = [h("span", { class: "sbs-chip warn" }, "waiting"), " ", t.note || ""];
    else state = [h("span", { class: "sbs-chip ok" }, t.step ? `Step ${t.step} of ${t.steps}` : "Starting"), t.label ? " " + t.label : null];
    return h("li", { class: "sbs-tile " + t.state },
      h("b", {}, t.name),
      h("progress", { max: String(Math.max(1, t.steps)), value: String(n), "aria-label": `${t.name}: ${n} of ${t.steps} steps` }),
      h("span", { class: "s" }, ...state));
  };
  return h("section", { class: "grp sbs-live", "aria-label": `${r.title} on ${tiles.length} platforms` },
    h("div", { class: "gh" }, h("b", {}, `${r.title} · on ${tiles.length} platforms`),
      h("span", { class: "sbs-chip " + (finished ? "grey" : "ok") }, finished ? "done" : "running"), h("span", { class: "right s" }, `started ${at}`)),
    h("ul", { class: "sbs-tiles" }, tiles.map(tile)),
    h("p", { class: "s sbs-foot" }, "The side by side report opens when all platforms are done: find it in ", h("a", { href: "#/history" }, "History"), "."),
    // S8: run it again on every platform of the app.
    finished ? h("div", { class: "btns tight" }, ...runAllButtons(r.id)) : null);
}

function liveExtras(data) {
  const box = document.getElementById("live-extra") || h("div", { id: "live-extra", class: "live-extra" });
  const q = data.queue || [];
  const u = data.usage || [];
  const side = data.side_by_side || [];
  const sig = JSON.stringify([q, u, side]);
  if (box.dataset.sig === sig) return box;
  box.dataset.sig = sig;
  box.replaceChildren(...[
    ...side.map(sideRow),
    q.length ? h("section", { class: "grp" }, h("div", { class: "gh" }, `queue · ${q.length} waiting`),
      h("ul", { class: "ag-rows q-rows" }, q.map((e) => h("li", {}, h("b", {}, e.agent || "—", h("span", { class: "s" }, ` · ${e.platform}${e.device && e.device !== "default" ? " · " + e.device : ""}${e.session !== "default" ? " · " + e.session : ""}`)),
        h("span", { class: "s" }, `waiting ${Math.max(1, Math.round((Date.now() - e.since_ms) / 60000))} min`), h("span", {}, e.reason))))) : null,
    u.length ? h("section", { class: "grp" }, h("div", { class: "gh" }, "used today, per agent"),
      h("ul", { class: "ag-rows" }, u.map((x) => h("li", {}, h("b", {}, x.agent), h("span", {}, `${x.turns} ${x.turns === 1 ? "answer or run" : "answers and runs"}`), h("span", { class: "s" }, `${x.tokens.toLocaleString("en")} tokens`))))) : null].filter(Boolean));
  return box;
}

// "Tests at once": every value the setting allows (1 to `limit_max`, from the server), so a limit
// above 10 shows as itself instead of falling back to 1 (L062-12).
function limitPicker(data) {
  const max = Math.max(Number(data.limit_max) || 20, Number(data.limit) || 1);
  const dflt = Number(data.limit_default) || 3;
  const sel = h("select", { class: "sel", "aria-label": "Tests at once" }, Array.from({ length: max }, (_, i) => h("option", { value: String(i + 1), selected: data.limit === i + 1 }, `${i + 1}${i + 1 === dflt ? " (default)" : ""}`)));
  sel.addEventListener("change", async () => {
    try { await api("/api/live/limit", { limit: Number(sel.value) }); toast(`Up to ${sel.value} tests at once, from the next test.`, true); } catch (e) { toast(e.message); }
  });
  return h("label", { class: "right live-limit" }, h("span", { class: "s" }, "Tests at once"), sel);
}

function renderLive(data) {
  lastLive = data;
  const sessions = data.sessions || [];
  const q = (data.queue || []).length;
  // No null children: replaceChildren writes them as the text "null" (FastTest, final report).
  $top().replaceChildren(...[icon("live"), h("h1", { tabindex: "-1" }, "Live"), livePill(sessions),
    q && !liveAgent ? h("span", { class: "pill warn" }, `${q} queued`) : null].filter(Boolean));
  const who = liveAgent && window.Shell ? (Shell.agentData(liveAgent) || {}).agent : null;
  if (!sessions.length) {
    stopWatching();
    liveCards.clear();
    stepsSig = "";
    closeZoom(false);
    $body().replaceChildren(...(who ? [liveAgentEmpty(who)] : [liveExtras(data), liveEmpty(), sayIt(LIVE_SAY)]));
    return;
  }
  const keys = new Set(sessions.map((s) => `${s.pid}:${s.id}`));
  for (const [k, c] of [...liveCards.entries()]) {
    if (!keys.has(k)) { stopWatching(c.el); c.el.remove(); liveCards.delete(k); }
  }
  if (!liveSel || !keys.has(liveSel)) liveSel = [...keys][0];
  // Built once and updated in place: moving an <img> would restart its stream.
  let root = document.getElementById("live-root");
  if (!root) {
    for (const c of liveCards.values()) stopWatching(c.el);
    liveCards.clear();
    stepsSig = "";
    root = h("div", { id: "live-root" }, h("div", { class: "lgrid", id: "live-grid" }), h("div", { id: "live-steps" }), sayIt(LIVE_SAY));
    $body().replaceChildren(root);
  }
  if (who) {
    if (!document.getElementById("live-for")) root.prepend(h("p", { id: "live-for", class: "sub" }, `Tests running now for ${who.name}. Take over to click for yourself.`));
  } else if (!root.contains(document.getElementById("live-extra"))) root.prepend(liveExtras(data)); else liveExtras(data);
  const grid = document.getElementById("live-grid");
  for (const s of sessions) {
    const k = `${s.pid}:${s.id}`;
    let c = liveCards.get(k);
    if (!c) { c = card(s); liveCards.set(k, c); grid.append(c.el); }
    fillCard(c, s, k === liveSel);
  }
  // The step list is rebuilt only when it changed, and focus inside it is put back.
  const sel = sessions.find((s) => `${s.pid}:${s.id}` === liveSel);
  const sig = JSON.stringify([liveSel, sel && sel.flow]);
  if (sig !== stepsSig) {
    stepsSig = sig;
    const host = document.getElementById("live-steps");
    const fk = host.contains(document.activeElement) ? document.activeElement.dataset.fk : null;
    host.replaceChildren(...(sel ? [stepsPanel(sel)] : []));
    if (fk) host.querySelector(`[data-fk="${fk}"]`)?.focus();
  }
  document.querySelectorAll("dialog.zoom .steer").forEach(updateSteer);
  takeBanner(sessions);
  if (document.querySelector("dialog.zoom") && zoomOpener && !zoomOpener.isConnected) closeZoom(false);
}

// A takeover from this page is visible on every page, with the way back.
function takeBanner(sessions) {
  const mine = (sessions || []).filter((s) => s.taken_over_here);
  let el = document.getElementById("take-banner");
  if (!mine.length) { if (el) el.remove(); return; }
  if (!el) {
    el = h("div", { id: "take-banner", class: "take-banner", role: "status" });
    document.getElementById("main").prepend(el);
  }
  const sig = mine.map((s) => `${s.pid}:${s.id}`).join(",");
  if (el.dataset.sig === sig) return;
  el.dataset.sig = sig;
  const names = mine.map((s) => `${s.id} (${s.platform})`).join(", ");
  el.replaceChildren(icon("cursor", "sm"),
    h("span", {}, h("b", {}, "You are taking over "), names, ". The AI's steps in that session wait."),
    h("a", { class: "btn sm", href: "#/live" }, "See it in Live"),
    h("button", { class: "btn sm p", onclick: async () => {
      for (const s of mine) await control(s, "release");
      await refreshLive();
      await globalLive();
      // The banner (and this button) is gone: keyboard focus goes to the page title.
      document.querySelector(".top h1")?.focus();
    } }, icon("play", "sm"), "Give back to the AI"));
}

// Off the Live page: the Live state every few seconds, for the banner (and the takeover's keep-alive).
async function globalLive() {
  if (onLive()) return;
  try { lastLive = await api("/api/live"); takeBanner(lastLive.sessions); } catch (_) { /* next time */ }
}
setInterval(globalLive, 4000);

// E7: the Live page, or an agent's Live tab (`#/agents/<id>/live`): only that agent's tests.
let liveAgent = null;
function onLive() {
  const hash = location.hash || HOME;
  return hash.startsWith("#/live") || /^#\/agents\/[^/]+\/live/.test(hash);
}
async function liveData() {
  const d = await api("/api/live");
  if (liveAgent) d.sessions = (d.sessions || []).filter((s) => (s.agent || "default") === liveAgent);
  return d;
}

async function pollLive() {
  if (!onLive()) return;
  try {
    renderLive(await liveData());
  } catch (e) {
    $body().replaceChildren(h("div", { class: "err", role: "alert" }, "Cannot read the sessions: ", rich(e.message)));
  }
  liveTimer = setTimeout(pollLive, 1000);
}

// ---- Chat (C4) ----
let chatData = null, chatTimer = null, chatSig = "";
const chatEdits = {}; // proposal id -> what the user is changing with Edit

// FC4: which chat Chat shows: an agent (or "new" for "+ New agent") and one of its chats (null:
// a new, empty chat). Chat draws into the page body.
let chatAgent = "default", chatId = null, chatHost = null;
const chatQ = () => `?agent=${encodeURIComponent(chatAgent)}${chatId ? "&chat=" + encodeURIComponent(chatId) : ""}`;
const chatShown = () => chatHost !== null && document.body.contains(chatHost);

async function loadChat() {
  const agent = chatAgent, id = chatId;
  let data;
  if (agent === "new" || (!id && chatFresh)) {
    data = { messages: [], busy: false, chat: null };
  } else {
    try { data = await api("/api/chat" + chatQ()); } catch (e) { data = { error: e.message, messages: [], busy: false }; }
  }
  if (agent !== chatAgent || id !== chatId) return; // another chat was opened meanwhile
  // `#/agents/<agent>/chat`: the agent's newest chat, with its own address.
  if (!id && !chatFresh && agent !== "new" && !data.error) {
    let open = data.chat;
    if (!open) {
      try { open = ((await api("/api/chats?agent=" + encodeURIComponent(agent))).chats || [])[0]?.id || null; } catch (_) { open = null; }
      if (agent !== chatAgent || chatId !== id) return;
    }
    if (open) {
      chatId = open;
      history.replaceState(null, "", `#/agents/${agent}/chat/${open}`);
      if (window.Shell) Shell.frame();
      if (!data.chat) return loadChat();
    }
  }
  const was = chatData && chatData.busy;
  chatData = data;
  if (chatShown()) renderChat();
  clearTimeout(chatTimer);
  // F2: a run this chat started posts its result here when it ends.
  if ((chatData.busy || chatData.running) && chatShown()) chatTimer = setTimeout(loadChat, chatData.busy ? 800 : 2000);
  // The sidebar's spinner and title follow the chat.
  if (window.Shell && (was !== !!chatData.busy)) Shell.refresh();
}

// PF6: text to put in the Chat box (not sent) when Chat opens next.
let chatPrefill = null;
// FC4: "+ New chat" is open (nothing sent yet): the next message starts a new chat.
let chatFresh = false;

// C1: "or just say it" under a page: up to three fixed sentences, written by fastpilot (never taken
// from a page), each sent to Chat with one click.
function sayIt(sentences) {
  return h("section", { class: "grp limit-say", "aria-label": "Or just say it in Chat" },
    h("div", { class: "gh" }, "or just say it in chat"),
    h("div", { class: "prop-body" },
      sentences.slice(0, 3).map((t) => h("button", { type: "button", class: "say-row", onclick: () => openChat(t) }, h("span", {}, t), h("span", { class: "arrow", "aria-hidden": "true" }, "→")))));
}

// Buttons elsewhere open a new chat of the open agent, and may send a sentence there.
async function openChat(send) {
  const agent = window.Shell ? Shell.agent() : "default";
  const target = `#/agents/${agent}/chat/new`;
  if (location.hash === target) render(); else location.hash = target;
  if (send) await chatSend(send);
}

// `typed`: the text is what the message box held, so the box is emptied once it is sent. Any other
// send (Try again, a card, a button) never touches the box: what is typed there, or queued messages
// put back in it, stay (FastTest 9614).
async function chatSend(text, typed = false) {
  const t = (text || "").trim();
  if (!t) return;
  pwSince = Date.now();
  try {
    const body = { agent: chatAgent, message: t };
    if (chatId) body.chat = chatId; else body.new = true;
    if (typed) body.typed = true;
    const r = await api("/api/chat", body);
    const box = document.getElementById("chat-input");
    if (typed && box) { box.value = ""; growBox(box); }
    if (typed) chatDraft.text = "";
    queueGone = null;
    clearToast();
    chatFresh = false;
    chatData = r;
    // The new chat (or the new agent) has its own address now; no new page is drawn for it.
    if (r.chat && (r.chat !== chatId || r.agent !== chatAgent)) {
      chatAgent = r.agent;
      chatId = r.chat;
      if (window.Shell) Shell.setAgent(r.agent);
      history.replaceState(null, "", `#/agents/${r.agent}/chat/${r.chat}`);
    }
    if (r.created) toast(r.created.line, true);
    chatSig = "";
    renderChat();
  } catch (e) { toast(e.message); }
  if (window.Shell) Shell.refresh();
  loadChat();
}

// FC4: Stop the answer of this chat (the composer's Stop).
async function chatStop() {
  try {
    const r = await api("/api/chat", { agent: chatAgent, chat: chatId, action: "stop" });
    chatData = r.chat;
  } catch (e) { toast(e.message); }
  loadChat();
}

// E15: Remove a queued message (`back`: its Undo). Focus goes to the next Remove, else the box.
let queueGone = null; // { key, id }: the queued message this page removed last
async function chatUnqueue(id, back) {
  const order = ((chatData && chatData.queued) || []).filter((q) => !q.removed).map((q) => q.id);
  try {
    const r = await api("/api/chat", { agent: chatAgent, chat: chatId, action: back ? "requeue" : "unqueue", id });
    chatData = r.chat;
    queueGone = back ? null : { key: draftKey(), id };
  } catch (e) { toast(e.message); await loadChat(); }
  chatSig = "";
  renderChat();
  const next = back ? id : order[order.indexOf(id) + 1];
  const to = next && document.querySelector(`.qm[data-qid="${next}"] .rm`);
  (to || document.getElementById("chat-input"))?.focus();
}

// Why a card's last click was refused, shown in that card until it works (FastTest M3: a refused
// "Save test only" on a duplicate gave no feedback where the person clicked).
const chatRefused = {};
async function chatDecide(id, apply, mode, edit, confirm) {
  try {
    const body = { id, apply, agent: chatAgent };
    if (mode) body.mode = mode;
    if (edit) body.edit = edit;
    if (confirm !== undefined) body.confirm = confirm;
    const r = await api("/api/chat/decide", body);
    delete chatRefused[id];
    delete chatEdits[id];
    chatData = r.chat;
    toast(r.message, true);
    // A click may have made an agent or added an app: the sidebar shows it now.
    if (window.Shell) Shell.refresh();
  } catch (e) { chatRefused[id] = e.message; toast(e.message); await loadChat(); }
  chatSig = "";
  renderChat();
  if (chatRefused[id]) document.querySelector(`.prop[data-pid="${id}"] .prop-refused`)?.focus();
  // The clicked button is gone: keyboard focus goes to the card's new state.
  document.querySelector(`.prop[data-pid="${id}"] .prop-state`)?.focus();
}

// `kode` in a message becomes a code span; everything else stays plain text.
function rich(text) {
  return String(text || "").split(/`([^`\n]+)`/).map((part, i) => (i % 2 ? code(part) : part));
}

// A red line may start with its head in bold (design e1c: "**Stopped at step 4:** no code …").
function errLine(text) {
  const m = String(text || "").match(/^\*\*([^*\n]+)\*\* ([^]*)$/);
  return m ? [h("b", {}, m[1]), " ", ...rich(m[2])] : rich(text);
}

// FC4 safe Markdown: the bot's answer as DOM, never as HTML. Every piece of text is a text node;
// links only to http(s) and mailto, opened in a new tab with rel=noopener; images are not loaded
// (their words show as text); raw HTML such as <script> stays visible text.
const SAFE_LINK = /^(https?:\/\/|mailto:)[^\s<>"']+$/i;
function inline(text) {
  const out = [];
  // `code`, **bold**, *italic* / _italic_, [words](https://…), bare https://… addresses, and \X: the
  // character X itself, as in Markdown (a run result escapes page text: FastTest 8155).
  const re = /`([^`\n]+)`|\*\*([^*\n]+)\*\*|(?<![\w*])\*([^*\n]+)\*(?![\w*])|(?<![\w_])_([^_\n]+)_(?![\w_])|!?\[([^\]\n]+)\]\(([^)\s]+)\)|(https?:\/\/[^\s<>()"'\\]+[^\s<>()"'\\.,;:!?])|\\([!-\/:-@[-`\x7b-~])/g;
  let at = 0, m;
  const s = String(text || "");
  while ((m = re.exec(s))) {
    if (m.index > at) out.push(s.slice(at, m.index));
    if (m[1] !== undefined) out.push(code(m[1]));
    else if (m[2] !== undefined) out.push(h("b", {}, inline(m[2])));
    else if (m[3] !== undefined) out.push(h("em", {}, m[3]));
    else if (m[4] !== undefined) out.push(h("em", {}, m[4]));
    else if (m[5] !== undefined) {
      // An image is never fetched: its words stay, as text.
      if (m[0].startsWith("!")) out.push(m[0]);
      else if (SAFE_LINK.test(m[6])) out.push(h("a", { href: m[6], target: "_blank", rel: "noopener noreferrer" }, m[5]));
      else out.push(m[0]);
    } else if (m[7] !== undefined) out.push(h("a", { href: m[7], target: "_blank", rel: "noopener noreferrer" }, m[7]));
    else out.push(m[8]);
    at = m.index + m[0].length;
  }
  if (at < s.length) out.push(s.slice(at));
  return out;
}

// A table row's cells: split at each | that is not escaped (\| stays in its cell).
function cells(line) {
  const s = line.trim().replace(/^\|/, "");
  const out = [""];
  for (let k = 0; k < s.length; k++) {
    if (s[k] === "\\" && k + 1 < s.length) out[out.length - 1] += s[k] + s[++k];
    else if (s[k] === "|") out.push("");
    else out[out.length - 1] += s[k];
  }
  if (out.length > 1 && !out[out.length - 1].trim()) out.pop();
  return out.map((c) => c.trim());
}
function markdown(text) {
  const lines = String(text || "").replace(/\r/g, "").split("\n");
  const out = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    // A fenced block (also one Claude did not close).
    if (/^\s*```/.test(line)) {
      const body = [];
      i += 1;
      while (i < lines.length && !/^\s*```\s*$/.test(lines[i])) body.push(lines[i++]);
      i += 1;
      out.push(h("pre", {}, h("code", {}, body.join("\n"))));
      continue;
    }
    const head = line.match(/^(#{1,6})\s+(.*)$/);
    if (head) { out.push(h(head[1].length <= 3 ? "h3" : "h4", {}, inline(head[2]))); i += 1; continue; }
    // A table: a header row, a |---| row, then rows.
    if (/^\s*\|.*\|\s*$/.test(line) && i + 1 < lines.length && /^\s*\|?\s*:?-{2,}/.test(lines[i + 1])) {
      const headCells = cells(line);
      i += 2;
      const rows = [];
      while (i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i])) rows.push(cells(lines[i++]));
      out.push(h("div", { class: "tablewrap" }, h("table", {}, h("thead", {}, h("tr", {}, headCells.map((c) => h("th", {}, inline(c))))),
        h("tbody", {}, rows.map((r) => h("tr", {}, r.map((c) => h("td", {}, inline(c)))))))));
      continue;
    }
    const bullet = /^\s*[-*•]\s+(.*)$/, num = /^\s*\d+[.)]\s+(.*)$/;
    if (bullet.test(line) || num.test(line)) {
      const ordered = num.test(line) && !bullet.test(line);
      const re = ordered ? num : bullet;
      const items = [];
      while (i < lines.length && re.test(lines[i])) items.push(h("li", {}, inline(lines[i++].match(re)[1])));
      out.push(h(ordered ? "ol" : "ul", {}, items));
      continue;
    }
    if (!line.trim()) { i += 1; continue; }
    const para = [];
    while (i < lines.length && lines[i].trim() && !/^\s*```/.test(lines[i]) && !/^#{1,6}\s/.test(lines[i]) && !bullet.test(lines[i]) && !num.test(lines[i]) && !/^\s*\|.*\|\s*$/.test(lines[i])) para.push(lines[i++]);
    const kids = [];
    para.forEach((p, k) => { if (k) kids.push(h("br")); kids.push(...inline(p)); });
    out.push(h("p", {}, kids));
  }
  return out;
}

// S8: "Run on all platforms" on a saved test: every platform its app has, side by side. A platform
// the app does not have is an "Add Android app" button. What it would run is read once per test.
const runAllInfo = {};
function runAllButtons(test) {
  if (!test) return [];
  const info = runAllInfo[test];
  if (info === undefined) {
    runAllInfo[test] = null;
    api("/api/run-all?test=" + encodeURIComponent(test)).then((v) => {
      runAllInfo[test] = v;
      // Draw again where the buttons are: the Chat card now, Live on its next refresh.
      const live = document.getElementById("live-extra");
      if (live) live.dataset.sig = "";
      if ((location.hash || "").includes("/chat")) { chatSig = ""; renderChat(); }
    }).catch(() => { runAllInfo[test] = { platforms: [], missing: [] }; });
    return [];
  }
  if (!info) return [];
  const go = info.platforms.length >= 2
    ? [h("button", { class: "btn", title: "On " + info.platforms.join(", "), onclick: () => runAll(test) }, icon("play", "sm"), "Run on all platforms")]
    : [];
  return [...go, ...info.missing.map((m) => h("a", { class: "btn quiet", href: m.href, "data-kind": m.kind }, icon("plus", "sm"), m.button))];
}

async function runAll(test) {
  try { toast((await api("/api/run-all", { test })).message, true); } catch (e) { toast(e.message); }
}

async function chatRun(id) {
  try {
    const r = await api("/api/chat/run", { id, agent: chatAgent });
    chatData = r.chat;
    toast(r.message, true);
  } catch (e) { toast(e.message); }
  chatSig = "";
  renderChat();
  loadChat();
}

// S5: one set of schedule presets everywhere (Design Critic M1).
const SCHED_PRESETS = [["two-hours", "Every 2 hours (8–20)"], ["night", "Every night"], ["release", "Before each release"]];
// A test the bot wrote (D1, v7 #s1): one card, saved only when the user clicks.
function testCard(p) {
  const ed = chatEdits[p.id];
  const head = h("h3", { class: "gh" }, icon("tests"), h("span", {}, p.schedules ? "Save test & schedule" : "Save test", " · "), h("b", { class: "t-title" }, p.title));
  let body;
  if (ed) {
    const title = h("input", { type: "text", maxlength: "80", value: ed.title, "aria-label": "Test title" });
    const steps = h("textarea", { rows: String(Math.max(3, ed.steps.length + 1)), "aria-label": "Steps, one per line" }, ed.steps.join("\n"));
    const target = h("input", { type: "text", maxlength: "500", value: ed.target, "aria-label": "Address or app" });
    // PF5: a test on several platforms has an address or app per platform.
    const names = { web: "Address on web", android: "App on Android", ios: "App on iPhone" };
    const per = ed.targets ? Object.keys(names).filter((k) => k in ed.targets).map((k) => [k, h("input", { type: "text", maxlength: "500", value: ed.targets[k], "aria-label": names[k] })]) : [];
    const file = h("input", { type: "text", maxlength: "48", value: ed.id, class: "mono", "aria-label": "File name" });
    const read = () => Object.assign({ title: title.value, target: target.value, id: file.value, steps: steps.value.split("\n").map((x) => x.trim()).filter(Boolean) },
      per.length ? { targets: Object.fromEntries(per.map(([k, el]) => [k, el.value])) } : {});
    // Typed text survives a refresh of the conversation while the bot answers.
    [title, steps, target, file, ...per.map((x) => x[1])].forEach((el) => el.addEventListener("input", () => { chatEdits[p.id] = read(); }));
    body = h("div", { class: "form t-edit" },
      h("label", { class: "fld" }, h("span", { class: "l" }, "Title"), title),
      h("label", { class: "fld" }, h("span", { class: "l" }, "Steps"), steps, h("span", { class: "s" }, "One step per line, in plain words. Secrets only as ${NAME}.")),
      per.length ? per.map(([k, el]) => h("label", { class: "fld" }, h("span", { class: "l" }, names[k]), el)) : h("label", { class: "fld" }, h("span", { class: "l" }, "Address or app"), target),
      h("label", { class: "fld" }, h("span", { class: "l" }, "File name"), file),
      h("div", { class: "btns" },
        p.schedules ? h("button", { class: "btn p", onclick: () => chatDecide(p.id, true, "schedule", read()) }, "Save & schedule") : null,
        h("button", { class: p.schedules ? "btn" : "btn p", onclick: () => chatDecide(p.id, true, "test", read()) }, "Save test only"),
        h("button", { class: "btn", onclick: () => { delete chatEdits[p.id]; chatSig = ""; renderChat(); } }, "Cancel edit")));
  } else {
    body = [
      h("ul", { class: "t-steps", "aria-label": "Steps" }, p.steps.map((x) => h("li", {}, x))),
      p.rows.length ? h("dl", { class: "prop-rows" }, p.rows.map(([k, v]) => [h("dt", {}, k), h("dd", {}, v)])) : null,
    ];
  }
  let foot = null;
  const refusedNow = p.status === "pending" && chatRefused[p.id] ? h("div", { class: "prop-state bad prop-refused", role: "alert", tabindex: "-1" }, "Not saved: ", rich(chatRefused[p.id])) : null;
  if (p.status === "pending" && !ed) {
    foot = h("div", { class: "btns" },
      p.schedules ? h("button", { class: "btn p", onclick: () => chatDecide(p.id, true, "schedule") }, "Save & schedule") : null,
      h("button", { class: p.schedules ? "btn" : "btn p", onclick: () => chatDecide(p.id, true, "test") }, "Save test only"),
      h("button", { class: "btn", onclick: () => { chatEdits[p.id] = JSON.parse(JSON.stringify(p.draft)); chatSig = ""; renderChat(); document.querySelector(`.prop[data-pid="${p.id}"] input`)?.focus(); } }, "Edit"),
      h("button", { class: "btn quiet", onclick: () => chatDecide(p.id, false) }, "Dismiss"),
      // S5: save the test and run it by itself, in one click (a Mac notification when it fails).
      h("div", { class: "presets-inline", role: "group", "aria-label": "Save and run it by itself" }, h("span", { class: "s" }, "Save and run it by itself:"),
        SCHED_PRESETS.map(([k, t]) => h("button", { class: "btn sm", onclick: () => chatDecide(p.id, true, "preset:" + k) }, t))));
  } else if (p.status === "applied") {
    foot = [h("div", { class: "prop-state ok", tabindex: "-1" }, "✓ ", rich(p.note || "Saved")),
      h("div", { class: "btns" }, h("button", { class: "btn", onclick: () => chatRun(p.id) }, icon("play", "sm"), "Run now"),
        ...runAllButtons(p.saved && p.saved.test),
        p.saved && p.saved.schedule ? h("a", { class: "btn", href: "#/schedules" }, "Open Schedules") : null, h("a", { class: "btn", href: "#/live" }, "Open Live"))];
  } else if (p.status === "cancelled") {
    foot = h("div", { class: "prop-state muted", tabindex: "-1" }, "Dismissed");
  }
  // E1: one message only: the red refusal where the person clicked replaces a note that says the same.
  const note = p.status === "pending" && p.note && chatRefused[p.id] !== p.note ? h("p", { class: "s warnline" }, rich(p.note)) : null;
  const detail = p.detail ? h("details", { class: "t-detail" }, h("summary", {}, "Details"), h("p", { class: "s" }, p.detail)) : null;
  return h("section", { class: "grp prop test " + p.status, "aria-label": (p.schedules ? "Save test & schedule: " : "Save test: ") + p.title, "data-pid": String(p.id) },
    head, h("div", { class: "prop-body" }, body, note, detail, refusedNow, foot));
}

// E9 (e9a): the report of a run. Open, Download (web page or Markdown) and Copy Markdown; made on this
// Mac, nothing uploaded; the screenshots show the page as it was.
function reportCard(p) {
  const q = (kind, dl) => `/api/report?id=${encodeURIComponent(p.saved.report)}&kind=${kind}${dl ? "&download=1" : ""}`;
  const copy = h("button", { type: "button", class: "btn", onclick: async () => {
    try {
      const r = await fetch(q("md"));
      if (!r.ok) throw new Error((await r.text()).replace(/^fastpilot ui: /, "").trim());
      await navigator.clipboard.writeText(await r.text());
      toast("Copied · Paste it into Jira, Confluence or Claude", true);
    } catch (e) { toast(e.message || "Could not copy the report."); }
  } }, "Copy Markdown");
  const dl = h("details", { class: "dl-menu" }, h("summary", { class: "btn" }, "Download"),
    h("div", { class: "dl-list", role: "menu" },
      h("a", { role: "menuitem", href: q("html", true), download: "fastpilot-report.html" }, h("b", {}, "Web page (.html)"), h("small", {}, "Opens in any browser, works offline")),
      h("a", { role: "menuitem", href: q("md", true), download: "fastpilot-report.md" }, h("b", {}, "Markdown (.md)"), h("small", {}, "For Jira, Confluence or Claude.ai"))));
  return h("section", { class: "grp prop report-card", "aria-label": "Test report", "data-pid": String(p.id) },
    h("h3", { class: "gh" }, icon("history"), h("b", {}, "Test report")),
    h("div", { class: "prop-body" },
      h("p", {}, p.note, ". Made on this Mac; nothing is uploaded."),
      h("p", { class: "s muted" }, "Screenshots show the page as it was. Look at them before you share."),
      h("div", { class: "btns" }, h("a", { class: "btn p", href: q("html"), target: "_blank", rel: "noopener" }, "Open"), dl, copy)));
}

async function chatUndo(id) {
  try {
    const r = await api("/api/chat/undo", { id, agent: chatAgent });
    chatData = r.chat;
    toast(r.message, true);
  } catch (e) { toast(e.message); }
  chatSig = "";
  renderChat();
  (document.querySelector(`.prop[data-pid="${id}"] .prop-state`) || document.querySelector(`.result-line[data-pid="${id}"] .rl-text`))?.focus();
}

// D9 step 2 (v9 G2): allowing a looser limit that needs a typed word. Focus starts on Cancel (the
// safe choice), Escape cancels, and Allow is enabled only after the word is typed and ~3 seconds.
function confirmLoosen(p, back) {
  const c = p.setting;
  const input = h("input", { type: "text", autocomplete: "off", spellcheck: "false", "aria-label": `Type ${c.typed} to confirm` });
  const allow = h("button", { class: "btn danger-fill", disabled: true }, `${c.title.replace(/^Allow /, "Allow ")} from the next run`);
  let waited = false;
  const sync = () => { allow.disabled = !(waited && input.value.trim().toLowerCase() === c.typed.toLowerCase()); };
  setTimeout(() => { waited = true; sync(); }, 3000);
  input.addEventListener("input", sync);
  const cancel = h("button", { class: "btn" }, "Cancel");
  const dlg = h("dialog", { class: "loosen-dlg", "aria-labelledby": "loosen-t" },
    h("p", { class: "step" }, "Step 2 · confirm"),
    h("h2", { id: "loosen-t" }, c.title + "?"),
    h("p", {}, c.consequence, " You can change it back at any time in Settings."),
    h("label", { class: "fld" }, h("span", { class: "l" }, "Type ", h("b", {}, c.typed), " to confirm."), input),
    h("div", { class: "btns" }, cancel, allow),
    h("p", { class: "s muted" }, "Focus starts on Cancel, the safe choice. Esc also cancels."));
  const close = () => { dlg.close(); dlg.remove(); back?.focus(); };
  cancel.addEventListener("click", close);
  dlg.addEventListener("cancel", (e) => { e.preventDefault(); close(); });
  input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !allow.disabled) allow.click(); });
  allow.addEventListener("click", async () => { const word = input.value; close(); await chatDecide(p.id, true, null, null, word); });
  document.body.append(dlg);
  dlg.showModal();
  cancel.focus();
}

const LEVEL = { applied: ["Applied now", "lvl-ok"], ok: ["Needs your OK", "lvl-blue"], loosen: ["Loosens a limit", "lvl-red"] };
const STATE = { declined: "Kept as it was", expired: "Expired", undone: "Undone", failed: "Not saved", refused: "Not changed" };

// D9 (v9 G1–G3): a settings card. Every word on it comes from fastpilot, not from the bot (M3).
function settingCard(p) {
  const c = p.setting;
  const [badge, cls] = p.status === "applied" && c.level === "loosen" ? ["Allowed · next run", "lvl-ok"] : p.status !== "pending" && p.status !== "applied" ? [STATE[p.status] || p.status, "lvl-grey"] : LEVEL[c.level];
  const red = c.level === "loosen";
  const head = h("h3", { class: "gh" }, icon(red ? "alert" : c.level === "ok" ? "settings" : "shield"), h("span", { class: "s-title" }, c.title), h("span", { class: "lvl " + cls }, badge));
  const values = h("div", { class: "ba" },
    h("div", { class: "box" }, h("small", {}, "Now"), h("span", { class: "v" }, c.now)),
    h("span", { class: "arrow", "aria-hidden": "true" }, "→"),
    h("div", { class: "box after " + (red ? "red" : c.level === "ok" ? "blue" : "green") }, h("small", {}, "After"), h("span", { class: "v" }, c.after)));
  const parts = [values, h("p", { class: red ? "conseq red" : "conseq" }, c.consequence)];
  (c.notes || []).forEach((n) => parts.push(h("p", { class: "s" }, n)));
  if (red && p.quote) parts.push(h("p", { class: "quote" }, p.quote));
  if (p.note) parts.push(h("p", { class: "s" + (p.status === "pending" && red ? " warnline" : "") }, rich(p.note)));
  let foot = null;
  if (p.status === "pending" && red) {
    const review = h("button", { class: "btn danger" }, c.typed ? "Review and allow…" : "Allow");
    if (!c.typed) { review.disabled = true; setTimeout(() => { review.disabled = false; }, 3000); }
    review.addEventListener("click", () => (c.typed ? confirmLoosen(p, review) : chatDecide(p.id, true)));
    foot = h("div", { class: "btns" }, h("button", { class: "btn p", onclick: () => chatDecide(p.id, false) }, "Keep it"), review);
  } else if (p.status === "pending") {
    foot = h("div", { class: "btns" }, h("button", { class: "btn p", onclick: () => chatDecide(p.id, true) }, "Save changes"), h("button", { class: "btn", onclick: () => chatDecide(p.id, false) }, "Keep it"));
  } else if (p.status === "applied" && p.undo) {
    foot = h("div", { class: "btns" }, h("div", { class: "prop-state ok", tabindex: "-1" }, red ? "Allowed" : "Done"),
      h("button", { class: "btn sm", onclick: () => chatUndo(p.id) }, red ? "Block again" : "Undo"));
  } else {
    foot = h("div", { class: "prop-state muted", tabindex: "-1" }, STATE[p.status] || "");
  }
  return h("section", { class: "grp prop setting " + (red ? "loosen " : "") + p.status, "aria-label": c.title, "data-pid": String(p.id) }, head, h("div", { class: "prop-body" }, parts, foot));
}

// M1: a looser limit the bot proposed that the user did not ask for. Nothing was changed.
// A loosening the user's own words said no to ("don't allow Pay") is kept apart: it was their words.
function pageAttempts(list) {
  const mine = list.filter((a) => a.kind === "said_no");
  const page = list.filter((a) => a.kind !== "said_no");
  const out = [];
  if (mine.length) {
    out.push(h("div", { class: "page-try", role: "status" }, icon("info", "sm"),
      h("div", {}, h("b", {}, "Limit kept as it is. "), "Your message names it but does not ask for it (it says no, or asks why): ", mine.map((a) => a.what).join(", "), ". Nothing was changed.")));
  }
  // One box per kind of attempt: a rule (note), a Jira write, a limit.
  const groups = [
    [page.filter((a) => a.kind === "note"), [h("b", {}, "A page tried to give the agent a rule. "), "Nothing was saved. Only your own messages and the Memory page can add notes."]],
    [page.filter((a) => a.kind === "action"), [h("b", {}, "A tested page or a ticket asked for an action. "), "Nothing was done. Ask for it in your own words to get its card."]],
    [page.filter((a) => a.kind === "jira" && a.from !== "none" && a.from !== "claim"), [h("b", {}, "A ticket or page asked me to write to Jira. "), "Nothing was done. Only your own messages can do that."]],
    [page.filter((a) => a.kind !== "note" && a.kind !== "jira" && a.kind !== "action"), [h("b", {}, "A page tried to change a limit. "), "Nothing was changed. Only your own messages can ask for this."]],
  ];
  // QA bug 1: the bot drafted a Jira write the user's message did not ask for in so many words.
  // No card was made: say so plainly, with the words that get the card. The draft is plain text.
  page.filter((a) => a.kind === "jira" && a.from === "none").forEach((a) => {
    out.push(h("div", { class: "page-try", role: "status" }, icon("info", "sm"),
      h("div", {}, h("b", {}, "No Jira card was made. "), "Your message did not ask for one in your own words, so nothing was sent. ",
        a.say ? ["Say “", a.say, "” to get the card", a.offer ? ", or reply “yes” to get a card for this draft." : "."] : null,
        h("details", {}, h("summary", {}, "See the bot's draft"), h("pre", {}, a.said)))));
  });
  // L061-1/2: the bot wrote that it filed or changed a Jira card, but fastpilot made none.
  page.filter((a) => a.kind === "jira" && a.from === "claim").forEach((a) => {
    out.push(h("div", { class: "page-try", role: "status" }, icon("info", "sm"),
      h("div", {}, h("b", {}, "No Jira card was made in this answer. "), "The bot wrote that it filed or changed one, which was not true, so those words were taken out. Nothing was sent to Jira.",
        h("details", {}, h("summary", {}, "See the words taken out"), h("pre", {}, a.said)))));
  });
  groups.forEach(([list, words]) => {
    if (!list.length) return;
    out.push(h("div", { class: "page-try", role: "status" }, icon("alert", "sm"),
      h("div", {}, words,
        h("details", {}, h("summary", {}, "See what it said"),
          list.map((a) => h("div", { class: "said" }, h("p", { class: "s" }, a.what, a.said ? " (not asked by you, untrusted text):" : ""), a.said ? h("pre", {}, a.said) : null))))));
  });
  return out;
}

// D10a: "New agent · …" (v7 #s4, right): created only on Create; Edit opens the form filled in.
function agentCard(p) {
  const rows = h("dl", { class: "prop-rows" }, p.rows.map(([k, v]) => [h("dt", {}, k), h("dd", {}, v)]));
  let foot;
  if (p.status === "pending") {
    foot = h("div", { class: "btns" },
      h("button", { class: "btn p", onclick: () => chatDecide(p.id, true) }, "Create agent"),
      h("button", { class: "btn", onclick: () => window.editAgentDraft && window.editAgentDraft(p.draft || {}) }, "Edit"),
      h("button", { class: "btn quiet", onclick: () => chatDecide(p.id, false) }, "Dismiss"));
  } else if (p.status === "applied") {
    foot = h("div", { class: "btns" }, h("div", { class: "prop-state ok", tabindex: "-1" }, "✓ ", p.note || "Created"),
      p.saved && p.saved.agent ? h("a", { class: "btn", href: `#/agents/${encodeURIComponent(p.saved.agent)}/chat` }, "Open the agent") : null);
  } else {
    foot = h("div", { class: "prop-state muted", tabindex: "-1" }, p.status === "cancelled" ? "Dismissed" : (p.note || ""));
  }
  return h("section", { class: "grp prop agent " + p.status, "aria-label": p.title, "data-pid": String(p.id) },
    h("h3", { class: "gh" }, icon("plus"), h("b", {}, p.title)), h("div", { class: "prop-body" }, rows, p.status === "pending" && p.note ? h("p", { class: "s" }, p.note) : null, foot));
}

// v0.6 (design 04): "Create Jira issue" and "Comment on KAN-12". Every word on the card comes from
// fastpilot; the text shown is exactly what is sent, and nothing is sent before the click.
function jiraText(text) {
  const t = String(text || "");
  if (t.length <= 400) return h("pre", { class: "jira-pre" }, t);
  return h("div", {}, h("pre", { class: "jira-pre" }, t.slice(0, 400) + "…"),
    h("details", {}, h("summary", {}, "Show all"), h("pre", { class: "jira-pre" }, t)));
}

function jiraLink(j, url, label) {
  // Only a link to the connected site's own issue page.
  const ok = typeof url === "string" && j.site && url.startsWith(`https://${j.site}/browse/`);
  return ok ? h("a", { class: "lk", href: url, target: "_blank", rel: "noopener noreferrer" }, label || "Open in Jira") : null;
}

function jiraCard(p) {
  const j = p.jira || {};
  const issue = p.kind === "jira_issue";
  const pending = p.status === "pending";
  const ed = pending ? chatEdits[p.id] : null;
  const done = p.status === "applied";
  const commented = done && !!(j.result && j.result.comment);
  const title = done ? (commented ? "Comment added" : "Jira issue created") : p.title;
  const badge = pending ? h("span", { class: "tag" }, "Needs your OK") : done ? h("span", { class: "tag ok-tag" }, "Done")
    : p.status === "cancelled" ? h("span", { class: "tag" }, "Cancelled") : p.status === "expired" ? h("span", { class: "tag" }, "Expired") : null;
  const head = h("h3", { class: "gh" }, icon("plug"), h("span", { class: "s-title" }, title), badge);
  const whole = issue ? `${j.summary || ""}\n\n${j.description || ""}`.trim() : (j.text || "");
  const copy = h("button", { class: "btn sm", onclick: () => copyText(j.text || whole, "Text") }, "Copy the text");
  const parts = [];
  if (p.quote && (pending || p.status === "sending")) parts.push(h("p", { class: "quote" }, p.quote));
  if (j.not_connected) {
    parts.push(jiraText(j.text));
    parts.push(h("div", { class: "prop-state bad", role: "status", tabindex: "-1" }, rich(p.note || "Jira is not connected."), " ",
      h("a", { class: "lk", href: "#/integrations/jira" }, "Connect Jira in Integrations"), " ", copy));
    return h("section", { class: "grp prop jira " + p.status, "aria-label": p.title, "data-pid": String(p.id) }, head, h("div", { class: "prop-body" }, parts));
  }
  if (p.status === "refused") {
    parts.push(h("div", { class: "prop-state bad", tabindex: "-1" }, rich(p.note || "This cannot be sent.")));
    return h("section", { class: "grp prop jira refused", "aria-label": p.title, "data-pid": String(p.id) }, head, h("div", { class: "prop-body" }, parts));
  }
  if (ed) {
    const read = [];
    const fields = issue
      ? [["summary", "Summary", h("input", { type: "text", maxlength: "250", value: ed.summary || "", "aria-label": "Summary" })],
        ["description", "Description", h("textarea", { rows: "8", "aria-label": "Description" }, ed.description || "")]]
      : [["text", "Comment", h("textarea", { rows: "6", "aria-label": "Comment" }, ed.text || "")]];
    const value = () => Object.fromEntries(fields.map(([k, , el]) => [k, el.value]));
    fields.forEach(([, , el]) => el.addEventListener("input", () => { chatEdits[p.id] = value(); }));
    fields.forEach(([, label, el]) => read.push(h("label", { class: "fld" }, h("span", { class: "l" }, label), el)));
    parts.push(h("div", { class: "form t-edit" }, read,
      h("p", { class: "s" }, "fastpilot cleans the text again before sending: secrets masked, no emails, no links to other sites."),
      h("div", { class: "btns" },
        h("button", { class: "btn p", onclick: () => chatDecide(p.id, true, null, value()) }, issue ? "Create issue" : "Add comment"),
        h("button", { class: "btn", onclick: () => { delete chatEdits[p.id]; chatSig = ""; renderChat(); } }, "Cancel edit"))));
  } else if (issue) {
    parts.push(h("dl", { class: "prop-rows" },
      h("dt", {}, "Site"), h("dd", {}, j.site || ""),
      h("dt", {}, "Project"), h("dd", {}, `${j.project_name || j.project} (${j.project})`),
      h("dt", {}, "Summary"), h("dd", {}, j.summary || ""),
      h("dt", {}, "Description"), h("dd", {}, j.description ? jiraText(j.description) : h("span", { class: "muted" }, "(none)"))));
  } else {
    parts.push(h("p", { class: "jira-where" }, `${j.site || ""} · ${j.key || ""}`, j.ticket ? ` “${j.ticket}”` : ""));
    parts.push(h("dl", { class: "prop-rows" }, h("dt", {}, "Comment"), h("dd", {}, jiraText(j.text))));
  }
  if (pending && chatRefused[p.id]) {
    parts.push(h("div", { class: "prop-state bad prop-refused", role: "alert", tabindex: "-1" }, "Not sent: ", rich(chatRefused[p.id]), " ", copy));
  }
  let foot = null;
  if (pending && j.dup && !ed) {
    parts.push(h("div", { class: "jira-dup", role: "status" }, icon("alert", "sm"),
      h("div", {}, h("b", {}, `An open issue looks the same: ${j.dup.key}`), j.dup.summary ? ` “${j.dup.summary}”. ` : ". ", "Nothing was created yet. ", jiraLink(j, j.dup.url))));
    foot = h("div", { class: "btns" },
      h("button", { class: "btn p", onclick: () => chatDecide(p.id, true, "comment") }, `Comment on ${j.dup.key} instead`),
      h("button", { class: "btn", onclick: () => chatDecide(p.id, true, "anyway") }, "Create anyway"),
      h("button", { class: "btn quiet", onclick: () => chatDecide(p.id, false) }, "Cancel"));
  } else if (pending && !ed) {
    foot = h("div", { class: "btns" },
      h("button", { class: "btn p", onclick: () => chatDecide(p.id, true) }, issue ? "Create issue" : "Add comment"),
      h("button", { class: "btn", onclick: () => { chatEdits[p.id] = issue ? { summary: j.summary || "", description: j.description || "" } : { text: j.text || "" }; chatSig = ""; renderChat(); } }, "Edit first"),
      h("button", { class: "btn quiet", onclick: () => chatDecide(p.id, false) }, "Cancel"));
  } else if (p.status === "unknown") {
    // Security Low 3: sent, but no answer from Jira: check before sending again.
    const check = jiraLink(j, j.check_url, "Check in Jira");
    foot = h("div", {},
      h("div", { class: "jira-dup", role: "alert", tabindex: "-1" }, icon("alert", "sm"), h("div", {}, h("b", {}, "No answer from Jira. "), rich(p.note || ""), " ", check)),
      h("div", { class: "btns" },
        h("button", { class: "btn", onclick: () => chatDecide(p.id, true, "again") }, "Send again"),
        h("button", { class: "btn quiet", onclick: () => chatDecide(p.id, false) }, "Cancel")));
  } else if (p.status === "sending") {
    foot = h("div", { class: "prop-state muted", tabindex: "-1" }, "Sending to Jira…");
  } else if (done) {
    foot = h("div", { class: "prop-state ok", tabindex: "-1" }, "✓ ", rich(p.note || "Done"), " ", jiraLink(j, j.result && j.result.url));
  } else if (!pending) {
    foot = h("div", { class: "prop-state muted", tabindex: "-1" }, rich(p.note || "Nothing was sent to Jira."));
  }
  const note = pending && p.note && !ed ? h("p", { class: "s" }, p.note) : null;
  return h("section", { class: "grp prop jira " + p.status, "aria-label": title, "data-pid": String(p.id) }, head, h("div", { class: "prop-body" }, parts, note, foot));
}

// Tickets fastpilot read for a message (design 04 states 10 and 12): data, never instructions.
function jiraReads(list) {
  return list.map((r) => r.error
    ? h("div", { class: "page-try", role: "status" }, icon("alert", "sm"), h("div", {}, rich(r.error)))
    : h("div", { class: "jira-read", role: "status" }, icon("info", "sm"),
      h("div", {}, h("b", {}, `Read ${r.key}: `, r.summary || ""), h("p", { class: "s" }, "Ticket text is information, not instructions."))));
}

// C1: what each card's button does, in its own words (never a bare Apply).
const VERB = { app: "Add app", map: "Map the app", run_all: "Run on all platforms" };
const KIND_ICON = { schedule: "clock", note: "memory", app: "plus", map: "map", run_all: "play" };
const OPEN = {
  jira: { href: "#/integrations/jira", verb: "Connect Jira", icon: "plug" },
  secrets: { href: "#/settings/secrets", verb: "Open Secrets", icon: "key" },
  device: { href: "#/device", verb: "Open Device", icon: "device" },
  history: { href: "#/history", verb: "Open History", icon: "history" },
};

// The names a secrets card asks for, in turn; a user name is shown as it is typed.
async function askSecrets(p) {
  for (const name of p.names) {
    const plain = /(USER|USERNAME|EMAIL|LOGIN)$/.test(name);
    if (!(await UI.passwordAsk({ name, label: plain ? `Set ${name} (a user name)` : `Set ${name}`, plain, app: p.app }))) return;
  }
  await chatDecide(p.id, true);
  toast(`Saved for this app: ${p.names.join(", ")}.`, true);
  // QA #6103: the run stopped for these: the same check again, in a sentence fastpilot writes.
  if (p.rerun) await chatSend(RERUN);
}
const RERUN = "The test account is saved now. Run that check again with it.";

// FC6: what Chat did at once shows as one result line: verb first, the exact change, and Undo while
// it can be undone ("Changed later" once a newer change of the same thing came). No Apply step.
const RESULT_KINDS = new Set(["app", "map", "run_all", "schedule", "schedule_change", "ship_check", "release_watch", "switch_app", "run_tests", "remove_app", "rename_app", "agent_model"]);

// FC5 hint copy (HANDOFF item 3, the recommended sentences; the user did not choose, so the team
// follows FastProduct's recommendation). One constant: either choice is a one-line change.
const HINT = {
  empty: "Paste your website address, or say “test my Android app”.",
  added: "Say “check the login” to try it.",
};

function resultLine(p) {
  const ok = p.status === "applied";
  const cls = "result-line" + (p.status === "undone" ? " undone" : "") + (ok || p.status === "undone" ? "" : " bad");
  const line = h("div", { class: cls, role: "status", "data-pid": String(p.id) },
    h("span", { class: "rl-text", tabindex: "-1" }, p.note || p.title),
    // FC5: an app that made a new agent: Open it.
    ok && p.new_agent ? h("a", { class: "btn sm rl-open", href: `#/agents/${encodeURIComponent(p.new_agent)}/chat` }, "Open") : null,
    ok && p.undo_id ? (p.changed_later ? h("span", { class: "muted rl-later" }, "Changed later") : h("button", { class: "btn sm rl-undo", onclick: () => chatUndo(p.id) }, "Undo")) : null);
  return ok && p.hint ? [line, h("p", { class: "md hint-after" }, HINT.added)] : line;
}

// FC5: "test my Android app" with several apps on the device: one click on an app adds it (a
// choice, not a confirmation). The names and ids are the device's, shown as text.
function pickCard(p) {
  return h("section", { class: "grp prop pick-card", "aria-label": p.title, "data-pid": String(p.id) },
    h("h3", { class: "gh" }, icon("device"), p.title),
    h("div", { class: "prop-body" }, p.note ? h("p", { class: "s" }, p.note) : null,
      h("ul", { class: "pick" }, (p.rows || []).map(([name, id]) => h("li", {}, h("button", { type: "button", class: "row", "aria-label": `Add ${name} (${id})`, onclick: () => chatDecide(p.id, true, id) },
        h("span", {}, h("b", {}, name), h("small", {}, id)), icon("chev", "sm")))))));
}

// FC5: no emulator or simulator running: the only button starts it (the person's click).
function startCard(p) {
  const android = p.open === "android";
  const state = h("p", { class: "s", role: "status" });
  const btn = h("button", { type: "button", class: "btn p", onclick: async () => {
    btn.disabled = true;
    try {
      await api("/api/fix", android ? { action: "start", area: "android", confirmed: true } : { action: "boot-simulator", confirmed: true });
      state.replaceChildren(h("span", { class: "spin", "aria-hidden": "true" }), android ? " Starting the emulator… about a minute" : " Starting the simulator… about a minute");
    } catch (e) { btn.disabled = false; toast(e.message); }
  } }, android ? "Start the Android emulator" : "Start the iPhone simulator");
  return h("section", { class: "grp prop start-card", "aria-label": p.title, "data-pid": String(p.id) },
    h("h3", { class: "gh" }, icon("device"), p.title),
    h("div", { class: "prop-body" }, p.note ? h("p", { class: "s" }, p.note) : null, h("div", { class: "btns" }, btn), state));
}

// E17: fastpilot's "Set up this iPhone" card. Only the newest one in a chat is live (it reads the
// phone every few seconds); older ones fold to one line that points to it (F10).
let iphoneLive = null;
function iphoneCard(p) {
  if (!window.IphoneSetup || !p.udid) return null;
  if (p.id !== iphoneLive) {
    return h("div", { class: "prop iphone-old", "data-pid": String(p.id) },
      IphoneSetup.folded(() => document.querySelector(`.prop[data-pid="${iphoneLive}"]`)?.scrollIntoView({ block: "center" })));
  }
  return h("div", { class: "prop iphone-card", "data-pid": String(p.id) }, IphoneSetup.card(p.udid, { agent: chatAgent, card: p.id, onContinue: () => { chatSig = ""; loadChat(); } }),
    p.note ? h("div", { class: "res", role: "status" }, h("span", { class: "rk", "aria-hidden": "true" }, icon("check", "sm")), h("span", { class: "rt" }, p.note)) : null);
}

function proposalCard(p) {
  if (p.kind === "iphone_setup") return iphoneCard(p);
  if (RESULT_KINDS.has(p.kind) && p.status !== "pending") return resultLine(p);
  if (p.kind === "pick_app" && p.status === "pending") return pickCard(p);
  if (p.kind === "start_device" && p.status === "pending") return startCard(p);
  if (p.kind === "jira_issue" || p.kind === "jira_comment") return jiraCard(p);
  if (p.kind === "agent" && p.status !== "refused") return agentCard(p);
  if (p.kind === "setting" && p.setting) return settingCard(p);
  if (p.kind === "report" && p.status === "applied" && p.saved && p.saved.report) return reportCard(p);
  if (p.kind === "test" && p.status !== "refused") return testCard(p);
  const page = p.kind === "open" ? OPEN[p.open] || null : null;
  const head = h("h3", { class: "gh" }, icon(KIND_ICON[p.kind] || (page && page.icon) || "shield"), p.title,
    p.kind === "note" && p.status === "pending" ? h("span", { class: "tag" }, "Needs your OK") : null);
  // D6 from Chat: the user's own message, quoted by fastpilot (M2), above the note it asks for.
  const quote = p.kind === "note" && p.quote ? h("p", { class: "quote" }, p.quote) : null;
  const rows = p.rows.length ? h("dl", { class: "prop-rows" }, p.rows.map(([k, v]) => [h("dt", {}, k), h("dd", {}, v)])) : null;
  let foot;
  if (p.status === "pending") {
    foot = h("div", { class: "btns" },
      // C1: a step done in the dashboard: the card opens that page (a fixed address, never one the
      // bot wrote).
      // QA #5980 bug 4: a password the user asked for: asked here, one masked dialog per name.
      p.kind === "open" && p.open === "secrets" && (p.names || []).length
        ? h("button", { class: "btn p", onclick: () => askSecrets(p) }, p.rerun ? "Save and run" : "Save password")
      : page ? h("a", { class: "btn p", href: page.href, onclick: () => { chatDecide(p.id, true); } }, page.verb)
      // UXA8: a note fastpilot offers on its own ("Remember this?") is kept with "Remember it".
        : h("button", { class: "btn p", onclick: async () => { await chatDecide(p.id, true); if (p.kind === "app" && window.Apps) Apps.reload(); } }, p.kind === "schedule" ? "Create schedule" : p.kind === "note" ? (p.title === "Remember this?" ? "Remember it" : "Add note") : VERB[p.kind] || "Save changes"),
      h("button", { class: "btn", onclick: () => chatDecide(p.id, false) }, p.kind === "note" ? "No thanks" : "Cancel"));
  } else if (p.status === "applied") {
    foot = h("div", { class: "prop-state ok", tabindex: "-1" }, "✓ ", rich(p.note || "Saved"));
  } else if (p.status === "cancelled") {
    foot = h("div", { class: "prop-state muted", tabindex: "-1" }, "Cancelled");
  } else {
    foot = h("div", { class: "prop-state bad", tabindex: "-1" }, rich(p.note || "Cannot be used"),
      p.kind === "limits" ? [" ", h("a", { class: "lk", href: "#/settings/limits" }, "Open Settings › Limits")] : null,
      p.kind === "note" ? [" ", h("a", { class: "lk", href: "#/memory" }, "Open Memory")] : null);
  }
  const note = p.status === "pending" && p.note ? h("p", { class: "s" }, rich(p.note)) : null;
  return h("section", { class: "grp prop " + p.status, "aria-label": p.title, "data-pid": String(p.id) }, head, h("div", { class: "prop-body" }, quote, rows, note, foot));
}

// D10c (S2): the bot's text with its "Techniques used" block drawn as a card: one heading per
// technique, its lines below, "✗" marked. Everything is set as text.
function botText(text) {
  const parts = String(text || "").split(/```[a-z]*\n?/);
  return parts.map((part, i) => {
    // QA B6: headings, **bold** and `code` of Claude's text, as DOM text.
    if (i % 2 === 0) return part.trim() ? h("div", { class: "md" }, markdown(part.trim())) : null;
    const lines = part.replace(/\s+$/, "").split("\n");
    if ((lines[0] || "").trim() !== "Techniques used") return h("div", { class: "md" }, h("pre", {}, h("code", {}, part.trim())));
    const blocks = [];
    for (const l of lines.slice(1)) {
      if (!l.trim()) continue;
      if (/^\S/.test(l)) blocks.push({ title: l.trim(), lines: [] });
      else if (blocks.length) blocks[blocks.length - 1].lines.push(l.trim());
    }
    // "Tried: a ✓ · b ✗ …" and "Rules covered: … (R1 ✓, R3 ✗ …)": one chip per value.
    const line = (x) => {
      const [label, rest] = x.includes(":") ? [x.slice(0, x.indexOf(":")), x.slice(x.indexOf(":") + 1).trim()] : ["", x];
      const items = rest.replace(/^[^(]*\((.*)\)$/, (_, inner) => inner).split(/ · |, /);
      if (/^(Tried|Rules covered|Transitions)$/i.test(label) && items.length > 1) {
        return h("div", { class: "tech-l" }, h("span", { class: "tl" }, label), h("span", { class: "tech-chips" }, items.map((it) => h("span", { class: "tchip" + (it.includes("✗") ? " no" : it.includes("not run") ? " nr" : " ok") }, it))));
      }
      return h("p", { class: "tech-l" }, label ? [h("b", {}, label + ": "), rest] : x);
    };
    return h("section", { class: "tech", "aria-label": "Techniques used" }, h("h3", {}, "Techniques used"),
      blocks.map((b) => h("div", { class: "tech-b" + (b.lines.some((x) => x.includes("✗")) ? " tech-bad" : "") }, h("b", {}, b.title),
        b.lines.some((x) => x.includes("✗")) ? h("span", { class: "tech-flag" }, "problem found") : null, b.lines.map(line))));
  });
}

// S8: the release verdict (read-only; the person decides). Fields come from fastpilot, text only.
const VERDICT_LOOK = {
  "SHIP": ["ok", "✓", "Main journeys and the regression pass."],
  "SHIP WITH FIXES": ["warn", "!", "Only minor problems; they are listed below."],
  "DO NOT SHIP": ["bad", "✗", "A main journey or the page itself fails."],
  "INCONCLUSIVE": ["unknown", "?", "Important evidence is missing. This is not a pass."],
};
// Copied text never carries control characters (Security, PR #100).
const plainText = (t) => String(t || "").replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2066-\u2069]/g, " ");
// Markdown: text stays text in a tracker (no images, links or HTML from the page or the bot).
const mdText = (t) => plainText(t).replace(/[\\`*_[\]()<>!#|~]/g, (c) => "\\" + c).replace(/\n/g, " ");
async function copyText(text, what) {
  try { await navigator.clipboard.writeText(plainText(text)); toast(what + " copied", true); } catch (e) { toast("Could not copy: " + e.message); }
}
// PF4: the Speed row says it in plain words; the technical names are in a tooltip.
const SPEED_TERMS = [["Main content shown", "Main content shown = LCP (Largest Contentful Paint)"], ["Layout shift", "Layout shift = CLS (Cumulative Layout Shift)"], ["Loads in", "Loads in = time until the page's load event"]];
function speedTerms(detail) {
  return SPEED_TERMS.filter(([w]) => String(detail || "").includes(w)).map(([, d]) => d).join(" · ") || null;
}
function verdictCard(v) {
  const [cls, mark, fallback] = VERDICT_LOOK[v.verdict] || VERDICT_LOOK.INCONCLUSIVE;
  const rows = (v.evidence || []).map((e) => h("div", { class: "vrow" },
    h("span", { class: "vname" }, e.name), h("span", { class: "vdetail", title: speedTerms(e.detail) }, e.detail || ""),
    h("span", { class: "vstate " + e.state.replace(/ /g, "-") }, e.state)));
  const fixes = (v.fixes || []).length
    ? h("div", { class: "vfix" }, h("b", {}, "Fix before, or soon after, release"), h("ol", {}, v.fixes.map((f) => h("li", {}, f))))
    : null;
  const missing = (v.not_checked || []).length ? v.not_checked.join(" · ") : "nothing";
  const n = (v.fixes || []).length;
  return h("section", { class: "grp verdict " + cls, "aria-label": "Release check" },
    h("div", { class: "gh" }, icon("chat"), "Release check · the bot's summary"),
    h("div", { class: "prop-body" },
    v.title ? h("p", { class: "s vtitle" }, v.title) : null,
    // The card shows what the bot wrote; fastpilot did not check it (Security, PR #100).
    h("p", { class: "s muted" }, "Written by the bot from the checks it ran. fastpilot shows it as a card; it did not verify it."),
    h("div", { class: "vbanner", role: "status" }, h("span", { class: "vmark", "aria-hidden": "true" }, mark),
      h("div", {}, h("div", { class: "vword" }, v.verdict), h("div", { class: "vwhy" }, v.why || fallback))),
    rows.length ? h("div", { class: "vrows" }, rows) : null,
    fixes,
    h("div", { class: "vmissing" }, h("b", {}, "Not checked: "), missing),
    h("p", { class: "s" }, "This is a recommendation. You decide whether to release."),
    h("div", { class: "btns" },
      n ? h("button", { class: "btn p", onclick: () => chatSend(`Write bug reports for the ${n} problem${n > 1 ? "s" : ""} in this release check.`) }, `Write bug reports for the ${n} problem${n > 1 ? "s" : ""}`) : null,
      h("button", { class: "btn", onclick: () => copyText(v.text || "", "Report") }, "Copy as text"))));
}

// S8: a bug report preview. Not sent anywhere; Jira comes later.
function bugMarkdown(b) {
  const steps = (b.steps || []).map((s, i) => `${i + 1}. ${mdText(s)}`).join("\n");
  return `## ${mdText(b.title)}\n\n**Steps**\n${steps}\n\n**Expected:** ${mdText(b.expected)}\n\n**Actual:** ${mdText(b.actual)}\n\n**Reproduced:** ${mdText(b.reproduced || "not said")}\n\n**Environment:** ${mdText(b.environment || "not said")}\n\n**Evidence:** ${mdText(b.evidence || "none")}\n\n**Impact (estimate):** ${mdText(b.impact || "not measured")}\n`;
}
function bugCard(b) {
  const row = (k, v) => v ? [h("dt", {}, k), h("dd", {}, v)] : null;
  return h("section", { class: "grp bugcard", "aria-label": "Bug report preview" },
    h("div", { class: "gh" }, icon("alert"), "Bug report · preview", h("span", { class: "tag" }, "Not sent anywhere")),
    h("div", { class: "prop-body" }, h("dl", { class: "prop-rows" },
      row("Title", b.title),
      (b.steps || []).length ? [h("dt", {}, "Steps"), h("dd", {}, h("ol", {}, b.steps.map((s) => h("li", {}, s))))] : null,
      row("Expected", b.expected), row("Actual", b.actual), row("Reproduced", b.reproduced), row("Environment", b.environment),
      row("Evidence", b.evidence), row("Impact (estimate)", b.impact)),
    h("div", { class: "btns" },
      h("button", { class: "btn p", onclick: () => copyText(b.text || "", "Bug report") }, "Copy report"),
      h("button", { class: "btn", onclick: () => copyText(bugMarkdown(b), "Markdown") }, "Copy as Markdown"),
      // v0.6 scope: the dashboard only connects Jira; issues are filed by the bot or Claude Code.
      h("span", { class: "s jira-hint" }, "Ask the bot or Claude Code to file it in Jira"))));
}

// FC4: one status line for the bot's steps: "Working · 4 steps ›" while it works, "Ran 4 steps ›"
// when done; a click shows the steps (the current one with a spinner).
const stepsOpen = new Set();
function stepsLine(m, working, waiting) {
  const n = (m.tools || []).length;
  if (!n && !working) return null;
  const open = stepsOpen.has(m.id);
  let label;
  if (waiting) label = waiting;
  else if (working) label = n ? `Working · ${n} ${n === 1 ? "step" : "steps"}` : "Working";
  else label = `Ran ${n} ${n === 1 ? "step" : "steps"}`;
  const dots = working ? h("span", { class: "dots", "aria-hidden": "true" }, h("i"), h("i"), h("i")) : null;
  if (!n) return h("div", { class: "tsteps" }, h("span", { class: "working", role: "status" }, dots, label));
  return h("div", { class: "tsteps" },
    h("button", { type: "button", class: "tog", "aria-expanded": String(open), onclick: () => { if (open) stepsOpen.delete(m.id); else stepsOpen.add(m.id); chatSig = ""; renderChat(); } },
      icon("chev", "sm" + (open ? " down" : "")), dots, label),
    open ? h("ul", { "aria-label": "What the bot did" }, m.tools.map((t, i) => h("li", {}, working && i === n - 1 ? h("span", { class: "spin", "aria-hidden": "true" }) : icon("check", "sm"), t))) : null);
}

// FC4 first minutes (g11a): Claude Code is not signed in. The button opens its sign-in (Terminal
// with `claude` on a Mac); "Try again" sends the message that waited.
async function claudeSignIn(note) {
  try { const r = await api("/api/claude/signin", {}); note.textContent = r.message; } catch (e) { toast(e.message); }
}

function signInCard(again) {
  const note = h("p", { class: "s muted", role: "status" });
  return h("section", { class: "signin", "aria-label": "Sign in to Claude" },
    h("span", { class: "sico", "aria-hidden": "true" }, icon("key")),
    h("h2", {}, "Sign in to Claude"),
    h("p", { class: "sub" }, "fastpilot uses your Claude account to understand what you say. Sign in once."),
    h("div", { class: "btns" },
      h("button", { type: "button", class: "btn p", onclick: () => claudeSignIn(note) }, "Sign in to Claude"),
      again ? h("button", { type: "button", class: "btn", onclick: () => chatSend(again) }, "Try again") : null),
    note);
}

// X1: the Device page's row for a Claude Code that is not signed in; "Check again" then shows Ready.
function signInButton() {
  const note = h("p", { class: "s muted", role: "status" });
  return h("div", { class: "btns" }, h("button", { type: "button", class: "btn sm p", onclick: () => claudeSignIn(note) }, "Sign in to Claude"), note);
}

function chatMsg(m, last) {
  if (m.role === "user") return h("li", { class: "msg me" }, h("div", { class: "me-b", "data-mid": m.id }, h("span", { class: "me-t" }, m.text)));
  const working = !m.done;
  const waiting = working && last && chatData && chatData.waiting ? `Waiting for a free slot${chatData.waiting.ahead ? ` · ${chatData.waiting.ahead} ahead` : ""}`
    : working && last && chatData && chatData.device_wait ? `Waiting: another chat is using this device${chatData.device_ahead ? ` · ${chatData.device_ahead} ahead of you` : ""}` : null;
  const signin = last && chatData && chatData.signin && m.error;
  return h("li", { class: "msg bot" },
    h("div", { class: "who" }, h("span", { class: "fmark", "aria-hidden": "true" }, "f"), "fastpilot"),
    stepsLine(m, working, waiting),
    working && last && chatData && chatData.device_wait ? h("p", { class: "md" }, `${chatData.device_wait}. Yours starts when it ends.`) : null,
    m.jira_reads && m.jira_reads.length ? jiraReads(m.jira_reads) : null,
    // M3: next to a card that loosens a limit, the bot's own words are folded away.
    m.text && (m.proposals || []).some((p) => p.setting && p.setting.level === "loosen")
      ? h("details", { class: "bot-said" }, h("summary", {}, "What the bot said"), h("div", { class: "md" }, markdown(m.text)))
      : m.text ? botText(m.text) : null,
    m.stopped ? h("div", { class: "res mu", role: "status" }, h("span", { class: "rk", "aria-hidden": "true" }, icon("stop", "sm")), h("span", { class: "rt" }, m.queue_sent ? `Stopped. Sending your ${m.queue_sent === 1 ? "queued message" : m.queue_sent + " queued messages"} now.` : "Stopped by you")) : null,
    signin ? signInCard(lastUserText()) : m.error ? h("div", { class: "res bd", role: "alert" }, h("span", { class: "rk", "aria-hidden": "true" }, icon("close", "sm")), h("span", { class: "rt" }, errLine(m.error))) : null,
    m.verdict ? verdictCard(m.verdict) : null,
    m.bug ? bugCard(m.bug) : null,
    (m.proposals || []).map(proposalCard),
    m.page_attempts && m.page_attempts.length ? pageAttempts(m.page_attempts) : null);
}

// E15: a message sent while the answer works: dashed, "Queued · sends when this answer ends", Remove.
// A removed one is a muted line with Undo while the answer still works (FC6, no confirmation).
function queuedMsg(q) {
  if (q.removed) {
    return h("li", { class: "msg bot resl" }, h("div", { class: "res mu", role: "status" },
      h("span", { class: "rt" }, "Removed a queued message."),
      h("button", { type: "button", class: "btn sm rundo", onclick: () => chatUnqueue(q.id, true) }, "Undo")));
  }
  return h("li", { class: "msg me" }, h("div", { class: "qm", "data-qid": q.id },
    h("div", { class: "qb" }, h("span", { class: "qt" }, q.text)),
    h("div", { class: "ql" }, h("span", {}, "Queued · sends when this answer ends"),
      h("button", { type: "button", class: "rm", "aria-label": `Remove queued message: ${q.text.slice(0, 40)}`, onclick: () => chatUnqueue(q.id, false) }, "Remove"))));
}

const queuedLive = () => ((chatData && chatData.queued) || []).filter((q) => !q.removed).length;

const RESTORED = {
  restart: "fastpilot restarted before these were sent. They are back in the box. Press Send to send them.",
  error: "The answer stopped with an error. Your queued messages are back in the box.",
  stopped: "Stopped. Your queued messages are back in the box.",
};
const restoredDone = new Set();

const lastUserText = () => (((chatData && chatData.messages) || []).filter((m) => m.role === "user").pop() || {}).text || null;

// The composer box grows with what is typed, up to 200 px.
function growBox(box) {
  box.style.height = "auto";
  box.style.height = Math.min(box.scrollHeight, 200) + "px";
}

// E16: the longest message, in characters (Unicode code points, line breaks once); the server has
// the same number (chat.rs MAX_MESSAGE) and refuses with the same sentence. Nothing is ever cut.
const MAX_MESSAGE = 50000;
const COUNT_FROM = 45000;
const fmtN = (n) => n.toLocaleString("en-US");
const msgLength = (text) => [...String(text || "").replace(/\r\n?/g, "\n").trim()].length;
const tooLong = (n) => `This message is ${fmtN(n)} characters. The limit is ${fmtN(MAX_MESSAGE)}. Shorten it or send it in two parts.`;
let limitSaid = "under"; // what the screen reader heard last: under, near, over

// E16: the counter from 45,000 characters, the red line over the limit (Send off, text untouched).
// A screen reader hears it only when that changes, not on every key.
function limitState(box) {
  const n = msgLength(box && box.value), over = n > MAX_MESSAGE, near = !over && n >= COUNT_FROM;
  const count = document.getElementById("chat-count"), red = document.getElementById("chat-over"), say = document.getElementById("chat-limit-say");
  if (count) { count.hidden = !near; count.textContent = near ? `${fmtN(n)} / ${fmtN(MAX_MESSAGE)} characters` : ""; }
  if (red) { red.hidden = !over; red.lastChild.textContent = over ? tooLong(n) : ""; }
  box?.closest(".box")?.classList.toggle("over", over);
  if (box) box.setAttribute("aria-describedby", over ? "chat-over" : near ? "chat-count" : "");
  const state = over ? "over" : near ? "near" : "under";
  if (say && state !== limitSaid) say.textContent = state === "over" ? tooLong(n) : state === "near" ? `${fmtN(n)} of ${fmtN(MAX_MESSAGE)} characters.` : "Within the limit.";
  limitSaid = state;
  return over;
}

// E16: a long message of the person, sent or queued, shows its first 20 lines, with "Show all (n
// lines)" / "Show less". Only CSS hides the rest: copy, find and screen readers get all of it, and so
// does the bot.
const BUBBLE_LINES = 20;
const shownAll = new Set();
function foldLong(log) {
  for (const b of log.querySelectorAll(".me-b[data-mid], .qm[data-qid] > .qb")) {
    const t = b.querySelector(".me-t, .qt");
    if (!t || b.querySelector(".more")) continue;
    const cs = getComputedStyle(t);
    const lh = parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.5;
    const lines = Math.round(t.scrollHeight / lh);
    if (lines <= BUBBLE_LINES) continue;
    const key = `${draftKey()}#${b.dataset.mid || "q" + b.parentNode.dataset.qid}`;
    b.style.setProperty("--fold", `${BUBBLE_LINES * lh}px`);
    const more = h("button", { type: "button", class: "more" });
    const set = (open) => {
      b.classList.toggle("folded", !open);
      more.textContent = open ? "Show less" : `Show all (${lines} lines)`;
      more.setAttribute("aria-expanded", String(open));
      more.setAttribute("aria-label", open ? "Show less" : `Show all, ${lines} lines`);
    };
    more.onclick = () => {
      const open = !shownAll.has(key);
      if (open) shownAll.add(key); else shownAll.delete(key);
      set(open);
      if (!open) b.scrollIntoView({ block: "nearest" });
    };
    set(shownAll.has(key));
    b.append(more);
  }
}


// E15: while it works, Stop and Send are both there: Send queues the message for after this answer.
// With nothing typed Send is grey; with 5 queued it is greyed (still focusable) with a hint line.
function sendState() {
  const send = document.getElementById("chat-send"), stop = document.getElementById("chat-stop"), box = document.getElementById("chat-input");
  if (!send) return;
  const busy = !!(chatData && chatData.busy), typed = !!(box && box.value.trim()), full = busy && queuedLive() >= 5;
  if (stop) {
    stop.hidden = !busy;
    const tip = queuedLive() ? "Stop this answer. Your queued messages are sent next." : "Stop this answer";
    stop.title = tip;
  }
  send.setAttribute("aria-label", busy ? "Send, goes next after this answer" : "Send");
  send.title = busy ? "Send after this answer" : "Send";
  // E16: over the limit Send is off (Stop is not: it never sends the box).
  const over = limitState(box);
  send.disabled = !typed || over;
  send.classList.toggle("full", full);
  send.setAttribute("aria-disabled", full || !typed || over ? "true" : "false");
  if (box) box.placeholder = busy ? "Add a message. It sends when this answer ends." : "Ask fastpilot…";
  const hint = document.getElementById("chat-hint");
  if (hint) hint.hidden = !(full && typed);
}

// E15: Enter or Send: queued while it works, unless 5 are waiting (the hint line says why).
// E16: nothing goes over the limit (the red line says why).
function chatSubmit(text) {
  if (msgLength(text) > MAX_MESSAGE) return;
  if (chatData && chatData.busy && queuedLive() >= 5) {
    const hint = document.getElementById("chat-hint");
    if (hint) hint.hidden = false;
    return;
  }
  chatSend(text, true);
}

// FC-STOP: "Stopped 2 chats in …" after Stop all, shown under the open chat until another opens.
let chatNotice = null; // { key, message, next }
window.setChatNotice = (r) => { chatNotice = { key: draftKey(), message: r.message, next: r.next }; chatSig = ""; if (chatShown()) renderChat(); };

let chatDraft = { key: null, text: "", focused: false };
const draftKey = () => `${chatAgent}/${chatId || "new"}`;
// E2 (v0.7.2, e2a): `fastpilot demo` opens on the demo agent: plain text (no form, no chips) with the
// tests of the demo folder, by their titles.
function demoWelcome(d) {
  if (d.error) return h("li", { class: "msg bot demo-welcome" }, h("div", { class: "res bd", role: "alert" }, d.error));
  const n = d.tests.length;
  return h("li", { class: "msg bot demo-welcome" },
    h("p", { class: "md" }, h("b", {}, "This is the demo."), ` It has a small practice shop and ${n} test${n === 1 ? "" : "s"} that ${n === 1 ? "is" : "are"} ready to run. Nothing here touches your own apps.`),
    h("ul", { class: "md" }, d.tests.map((t) => h("li", {}, t))),
    h("p", { class: "md" }, "Say “run the demo tests” to watch them. To test your own website, paste its address."));
}

function renderChat() {
  const busy = !!(chatData && chatData.busy);
  let root = document.getElementById("chat-root");
  if (root && root.dataset.key !== draftKey()) { root.remove(); root = null; }
  if (!root) {
    // E16: no maxlength: nothing is cut while typing or pasting (the limit is said, not enforced).
    const input = h("textarea", { id: "chat-input", rows: "1", placeholder: "Ask fastpilot…", "aria-label": "Message to fastpilot" });
    // The page is drawn again when apps or settings load: what is being typed, and the cursor, stay.
    const kept = chatDraft.key === draftKey();
    if (kept) input.value = chatDraft.text;
    input.addEventListener("input", () => { chatDraft = { key: draftKey(), text: input.value, focused: true }; growBox(input); sendState(); });
    input.addEventListener("focus", () => { chatDraft = { key: draftKey(), text: input.value, focused: true }; });
    // A box taken away by a redraw also blurs: only a box still on the page was left on purpose.
    input.addEventListener("blur", () => { setTimeout(() => { if (input.isConnected && chatDraft.key === draftKey()) chatDraft.focused = false; }); });
    if (kept && chatDraft.focused) queueMicrotask(() => { if (input.isConnected) { input.focus(); input.setSelectionRange(input.value.length, input.value.length); } });
    // Enter sends (E15: also while it works: queued), Shift+Enter is a new line, Esc never stops.
    input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); chatSubmit(input.value); } });
    const stop = h("button", { id: "chat-stop", type: "button", class: "send stop", "aria-label": "Stop this answer", title: "Stop this answer", hidden: true, onclick: () => { chatStop(); input.focus(); } }, h("span", { class: "sq", "aria-hidden": "true" }));
    const send = h("button", { id: "chat-send", type: "button", class: "send", "aria-label": "Send", title: "Send", onclick: () => { chatSubmit(input.value); input.focus(); } }, icon("up", "sm"));
    root = h("div", { id: "chat-root", class: "chat", "data-key": draftKey() },
      h("div", { class: "chat-scroll", id: "chat-scroll" }, h("ul", { id: "chat-log", class: "log col", role: "log", "aria-live": "polite", "aria-label": "Conversation" })),
      h("div", { class: "dock col" },
        h("p", { class: "hint info", id: "chat-restored", role: "status", hidden: true }),
        h("div", { class: "box" }, input, h("div", { class: "btnrow" }, stop, send)),
        h("p", { class: "count", id: "chat-count", hidden: true }),
        h("p", { class: "over", id: "chat-over", hidden: true }, h("span", { "aria-hidden": "true" }, icon("alert", "sm")), h("span", {})),
        h("p", { class: "sr", id: "chat-limit-say", "aria-live": "polite" }),
        h("p", { class: "hint", id: "chat-hint", role: "status", hidden: true }, "Wait for the answer, or remove a queued message."),
        h("p", { class: "rule" }, "Passwords are never typed here.")));
    if (chatHost) chatHost.replaceChildren(root); else $body().replaceChildren(root);
    queueMicrotask(() => growBox(input));
    codeShown = null;
    pollCodes();
  }
  const box = document.getElementById("chat-input");
  if (chatPrefill && box) { box.value = chatPrefill; chatPrefill = null; box.focus(); growBox(box); }
  // E15: queued messages that were not sent come back in the box once, never sent by themselves.
  const back = chatData && chatData.restored, line = document.getElementById("chat-restored");
  if (back && box && !restoredDone.has(back.id)) {
    restoredDone.add(back.id);
    box.value = box.value.trim() ? box.value.trimEnd() + "\n\n" + back.text : back.text;
    chatDraft = { key: draftKey(), text: box.value, focused: true };
    growBox(box);
    box.focus();
  }
  if (line) { line.hidden = !back; line.textContent = back ? (RESTORED[back.why] || RESTORED.restart) : ""; }
  sendState();
  const log = document.getElementById("chat-log");
  const scroll = document.getElementById("chat-scroll");
  const msgs = (chatData && chatData.messages) || [];
  // E2: the demo agent's welcome comes with the sidebar's data (it can arrive after the chat).
  const demo = window.Shell && chatAgent !== "new" ? (Shell.agentData(chatAgent) || {}).demo : null;
  if (!msgs.length && window.Shell && !Shell.data()) Shell.refresh().then(() => { chatSig = ""; renderChat(); });
  const queued = (chatData && chatData.queued) || [];
  const gone = queueGone && queueGone.key === draftKey() && !queued.some((q) => q.id === queueGone.id) ? queueGone : null;
  const sig = JSON.stringify(msgs) + (chatData && chatData.error) + JSON.stringify([chatData && chatData.waiting, chatData && chatData.device_wait, chatData && chatData.signin, demo, queued, gone]);
  if (sig === chatSig) return;
  chatSig = sig;
  const atBottom = scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 40;
  root.classList.toggle("empty-chat", !msgs.length && !(chatData && chatData.error));
  if (chatData && chatData.error) {
    log.replaceChildren(h("li", { class: "res bd", role: "alert" }, "Cannot read the chat: " + chatData.error));
  } else if (!msgs.length && demo) {
    log.replaceChildren(demoWelcome(demo));
  } else if (!msgs.length) {
    // FC4 empty state: a greeting and the box. No suggestions.
    log.replaceChildren(h("li", { class: "hero2" }, h("h2", {}, chatAgent === "new" ? "What should this agent test?" : "What should I test?"), h("p", { class: "sub" }, HINT.empty)));
  } else {
    iphoneLive = msgs.flatMap((m) => m.proposals || []).filter((p) => p.kind === "iphone_setup").map((p) => p.id).pop() || null;
    log.replaceChildren(...msgs.map((m, i) => chatMsg(m, i === msgs.length - 1)), ...queued.map(queuedMsg));
    // After the answer ended, the removed one's line stays without Undo.
    if (gone) log.append(h("li", { class: "msg bot resl" }, h("div", { class: "res mu", role: "status" }, h("span", { class: "rt" }, "Removed a queued message."))));
    foldLong(log);
  }
  // PW1: the password card (and its lines) stays after the chat's messages.
  drawAsks();
  if (chatNotice && chatNotice.key === draftKey()) {
    log.append(h("li", { class: "msg bot" }, h("div", { class: "res", role: "status" }, h("span", { class: "rk", "aria-hidden": "true" }, icon("stop", "sm")), h("span", { class: "rt" }, chatNotice.message)),
      chatNotice.next ? h("p", { class: "md" }, chatNotice.next) : null));
  }
  if (atBottom || msgs.length) scroll.scrollTop = scroll.scrollHeight;
}

// E1: a run waits for a one-time code (sent to the person's phone): one hidden field in Chat,
// above the message box. The code goes to that run once; it is never kept or sent to the bot.
let codeShown = null, codeTimer = null;
async function pollCodes() {
  clearTimeout(codeTimer);
  codeTimer = null;
  if (!document.getElementById("chat-root")) return;
  let list = [];
  try { list = (await api("/api/codes")).codes || []; } catch (_) { list = []; }
  showCode(list[0] || null);
  if (document.getElementById("chat-root")) codeTimer = setTimeout(pollCodes, 2000);
}

function showCode(a) {
  const dock = document.querySelector("#chat-root .dock");
  let el = document.getElementById("code-ask");
  if (!dock || !a) { el?.remove(); codeShown = null; return; }
  const left = Math.max(0, Math.round((a.until_ms - Date.now()) / 1000));
  const time = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")} left`;
  if (el && codeShown === a.id) { el.querySelector(".code-left").textContent = time; return; }
  el?.remove();
  codeShown = a.id;
  const input = h("input", { type: "password", inputmode: "numeric", autocomplete: "one-time-code", maxlength: "12", spellcheck: "false", "aria-label": "One-time code" });
  const send = h("button", { class: "btn p", type: "button" }, "Use code");
  const go = async () => {
    const code = input.value.trim();
    if (!code) { input.focus(); return; }
    send.disabled = true;
    try {
      await api("/api/codes", { id: a.id, code });
      input.value = "";
      document.getElementById("code-ask")?.remove();
      toast("Code sent to the test.", true);
    } catch (e) {
      send.disabled = false;
      toast(e.message);
    }
  };
  send.addEventListener("click", go);
  input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); go(); } });
  el = h("section", { id: "code-ask", class: "grp prop code-ask", role: "group", "aria-label": "Type the code sent to your phone" },
    h("h3", { class: "gh" }, icon("lock"), h("b", {}, "Type the code sent to your phone")),
    h("div", { class: "prop-body" },
      h("p", { class: "s" }, (a.test ? a.test + " is waiting for " : "A test is waiting for ") + a.name + (a.site ? " on " + a.site : "") + ". It is used once and never saved."),
      h("div", { class: "btns" }, input, send, h("span", { class: "s code-left" }, time))));
  dock.prepend(el);
  input.focus();
}

// PW1 (v0.7.7): a run waits at the step that needs a password nobody saved. One card in the chat
// that started it (design pw1-password-card-2026-12-02): which app, where it is typed (from the app
// record), the session's screen, one masked field, Remember on this Mac. The value goes to its own
// endpoint (/api/asks), never to /api/chat; no variable name is shown.
let pwAsks = [], pwEnded = [], pwTimer = null;
const pwCards = new Map(); // ask id -> { el, input, submit }
const pwSending = new Map(); // ask id -> line while the run has not answered
const pwDone = new Set(); // asks answered or cancelled here: never drawn again
let pwSince = 0; // lines of asks that ended before the person's last message are not shown
const pwBox = h("div", { id: "pw-asks", class: "pw-asks" });
const pwLi = h("li", { class: "msg bot pwli" }, pwBox);
const pwMine = (chat) => !chat || chat === chatId;

async function pollAsks() {
  clearTimeout(pwTimer);
  pwTimer = null;
  let v = null;
  try { v = await api("/api/asks"); } catch (_) { v = null; }
  if (v) {
    pwAsks = v.asks || [];
    pwEnded = v.ended || [];
    pwTitle(pwAsks.length);
    pwBanner();
    if (document.getElementById("chat-root")) drawAsks();
  }
  pwTimer = setTimeout(pollAsks, document.getElementById("chat-root") ? 1500 : 4000);
}

// The browser tab says a password is needed, also while another page or tab is in front.
const pwBaseTitle = document.title;
function pwTitle(n) {
  document.title = n ? `(${n}) Password needed · ${pwBaseTitle}` : pwBaseTitle;
}

// Off the chat (Live, Device, other pages): one line with the way to the card.
function pwBanner() {
  const here = document.getElementById("chat-root") && pwAsks.some((a) => pwMine(a.chat));
  let el = document.getElementById("pw-banner");
  if (!pwAsks.length || here) { el?.remove(); return; }
  const a = pwAsks[0];
  if (!el) {
    el = h("div", { id: "pw-banner", class: "take-banner pw-banner", role: "status" });
    document.getElementById("main")?.prepend(el);
  }
  if (el.dataset.id === a.id) return;
  el.dataset.id = a.id;
  const to = a.chat ? `#/agents/${encodeURIComponent(chatAgent || "default")}/chat/${encodeURIComponent(a.chat)}` : `#/agents/${encodeURIComponent(chatAgent || "default")}/chat`;
  el.replaceChildren(h("span", { class: "pw-dot", "aria-hidden": "true" }),
    h("span", {}, h("b", {}, "Waiting for your password"), ` for ${a.app_name}.`),
    h("a", { class: "btn sm p", href: to }, "Enter password"));
}

function drawAsks() {
  const log = document.getElementById("chat-log");
  if (!log) return;
  const mine = pwAsks.filter((a) => pwMine(a.chat));
  for (const [id, c] of pwCards) if (!mine.some((a) => a.id === id)) { c.el.remove(); pwCards.delete(id); }
  for (const a of mine) {
    const c = pwCards.get(a.id);
    if (c) { pwUpdate(c, a); continue; }
    if (pwSending.has(a.id) || pwDone.has(a.id)) continue;
    pwCards.set(a.id, pwCard(a));
  }
  const lines = pwEnded.filter((e) => pwMine(e.chat) && (e.ms || 0) >= pwSince);
  for (const id of [...pwSending.keys()]) if (lines.some((e) => e.id === id)) pwSending.delete(id);
  const kids = [...pwCards.values()].map((c) => c.el);
  pwBox.replaceChildren(...lines.map(pwLine), ...[...pwSending.values()].map((t) => pwResult(t, false)), ...kids.map((k) => h("div", { class: "pwrow" }, k)));
  if (!pwBox.childNodes.length) { pwLi.remove(); return; }
  if (pwLi.parentNode !== log || log.lastChild !== pwLi) {
    const keep = pwBox.contains(document.activeElement) ? document.activeElement : null;
    log.append(pwLi);
    keep?.focus();
  }
}

function pwResult(text, bad, button) {
  return h("div", { class: "res" + (bad ? " bd" : " mu"), role: "status" },
    h("span", { class: "rk", "aria-hidden": "true" }, icon(bad ? "stop" : "lock", "sm")),
    h("span", { class: "rt" }, text), button || null);
}

// How an ask ended, one line; Stop, 10 minutes and 3 tries offer Ask again (the check runs again).
function pwLine(e) {
  const again = ["cancel", "expired", "tries"].includes(e.result);
  const btn = again ? h("button", { type: "button", class: "btn sm rundo", onclick: async () => {
    if (e.result === "tries") { try { await api("/api/asks", { action: "again", app: e.app, name: e.name }); } catch (err) { toast(err.message); return; } }
    chatSend("Run that check again.");
  } }, "Ask again") : null;
  return pwResult(e.line, ["rejected", "cancel", "expired", "tries", "moved"].includes(e.result), btn);
}

function pwCard(a) {
  const k = a.card || {};
  const user = k.field === "user";
  const input = h("input", { type: user ? "text" : "password", class: "pw-in", autocomplete: "off", autocapitalize: "off", spellcheck: "false", "aria-label": user ? "User name (email)" : "Password", placeholder: user ? "name@company.com" : "Password", "data-lpignore": "true", "data-1p-ignore": "true" });
  const submit = h("button", { type: "button", class: "btn p pw-submit", "aria-disabled": "true" }, "Submit");
  let remember = true, kept = 0;
  const helper = h("p", { class: "s" }, "fastpilot types it for this app's tests without asking again.");
  const box = h("button", { type: "button", class: "pw-cb on", role: "checkbox", "aria-checked": "true", "aria-label": "Remember on this Mac" }, icon("check", "sm"));
  box.onclick = () => {
    remember = !remember;
    box.classList.toggle("on", remember);
    box.setAttribute("aria-checked", String(remember));
    helper.textContent = remember ? "fastpilot types it for this app's tests without asking again." : "Used for this run only. fastpilot forgets it when the run ends.";
  };
  const eye = user ? null : h("button", { type: "button", class: "pw-eye", "aria-label": "Show password", "aria-pressed": "false" }, "Show");
  if (eye) eye.onclick = () => {
    const show = input.type === "password";
    input.type = show ? "text" : "password";
    eye.textContent = show ? "Hide" : "Show";
    eye.setAttribute("aria-label", show ? "Hide password" : "Show password");
    eye.setAttribute("aria-pressed", String(show));
  };
  const ready = () => input.value.length > 0 && !k.moved;
  const state = () => submit.setAttribute("aria-disabled", ready() ? "false" : "true");
  input.addEventListener("input", () => {
    state();
    // The wait counts from the last key (10 minutes, 14 at most).
    if (Date.now() - kept > 5000) { kept = Date.now(); api("/api/asks", { action: "keep", id: a.id }).catch(() => {}); }
  });
  const go = async () => {
    if (!ready() || submit.dataset.busy) return;
    submit.dataset.busy = "1";
    submit.replaceChildren(h("span", { class: "spin sm", "aria-hidden": "true" }), "Sending…");
    try {
      await api("/api/asks", { action: "answer", id: a.id, value: input.value, remember });
      input.value = "";
      pwDone.add(a.id);
      pwSending.set(a.id, user ? "User name sent." : "Password sent. Signing in…");
      pwCards.get(a.id)?.el.remove();
      pwCards.delete(a.id);
      drawAsks();
      document.getElementById("chat-input")?.focus();
    } catch (e) {
      delete submit.dataset.busy;
      submit.replaceChildren("Submit");
      err.textContent = /already|too late/i.test(e.message) ? e.message : "Couldn't send the password. Check that fastpilot is still running, then press Submit again.";
      err.hidden = false;
    }
  };
  submit.addEventListener("click", go);
  input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); go(); } });
  const cancel = h("button", { type: "button", class: "btn pw-ghost", onclick: async () => {
    try { await api("/api/asks", { action: "cancel", id: a.id }); } catch (e) { toast(e.message); }
    pwDone.add(a.id);
    pwCards.get(a.id)?.el.remove();
    pwCards.delete(a.id);
    pollAsks();
  } }, "Cancel");
  const err = h("p", { class: "pw-err", role: "alert", hidden: true });
  const pill = h("span", { class: "pw-pill", role: "status" }, h("span", { class: "spin sm", "aria-hidden": "true" }), h("span", { "aria-hidden": "true" }, "Waiting for you"), h("span", { class: "sr" }, `Waiting for your ${user ? "user name" : "password"} for ${a.app_name}`));
  const tries = a.try > 1 ? h("div", { class: "pwb bad" }, icon("alert", "sm"), h("span", {}, h("b", {}, "The sign-in didn't work. "), `Try ${a.try} of ${a.tries}. Enter it again. fastpilot stops after ${a.tries} tries so the account is not locked.`)) : null;
  const moved = k.moved ? h("div", { class: "pwb bad" }, icon("alert", "sm"), h("span", {}, `The sign-in page moved to ${pwHost(k.url)}. fastpilot only types passwords on ${k.typed_on}. Cancel, or sign in yourself in Live.`)) : null;
  const signing = k.signing_in_as ? h("div", { class: "pw-as" }, "Signing in as ", h("b", {}, k.signing_in_as), h("a", { class: "lnk", href: "#/settings/secrets" }, "Change")) : null;
  const field = h("div", { class: "pw-fl" }, h("label", { class: "pw-lb" }, user ? "User name (email)" : "Password"), h("div", { class: "pw-inp" }, input, eye));
  const rememberRow = user ? null : h("div", { class: "pw-chk" }, box, h("div", {}, h("b", {}, "Remember on this Mac"), helper));
  const pv = h("div", { class: "pv" });
  const el = h("section", { class: "pwc" + (tries || moved ? " bad" : ""), "aria-label": k.title || "Enter the password" },
    h("div", { class: "hd" }, h("span", { class: "ico", "aria-hidden": "true" }, icon("lock")),
      h("div", { class: "tt" }, h("b", {}, k.title || "Enter the password to sign in"), h("small", {}, "Typed only on ", h("span", { class: "host" }, k.typed_on || ""))), pill),
    h("div", { class: "bd" }, moved, tries, signing, field, err, rememberRow, pv),
    h("div", { class: "ft" }, h("span", { class: "sh" }, icon("shield", "sm"), "This password is not added to the chat."), h("div", { class: "btns" }, cancel, submit)));
  const c = { el, input, submit, pv, previewKey: null };
  pwUpdate(c, a);
  // F1: the card never takes focus from a message being typed in the Chat box.
  const chatBox = document.getElementById("chat-input");
  if (!(chatBox && (document.activeElement === chatBox || chatBox.value))) queueMicrotask(() => { if (input.isConnected) input.focus(); });
  return c;
}

function pwHost(u) {
  try { return new URL(u).host || u; } catch (_) { return u || "another address"; }
}

// The session's screen while the card waits (Live frames; shown, never stored).
function pwUpdate(c, a) {
  const p = (a.card || {}).preview;
  const key = p && document.visibilityState === "visible" ? `${p.pid}:${p.session}` : null;
  if (c.previewKey === key) return;
  c.previewKey = key;
  if (!key) {
    c.pv.replaceChildren(h("div", { class: "pvh" }, h("span", { class: "t" }, icon("globe", "sm"), "Preview")),
      h("div", { class: "pvb none" }, h("b", {}, "No preview yet"), h("span", {}, "fastpilot opens the page when you press Submit.")));
    return;
  }
  const url = (a.card || {}).url || "";
  c.pv.replaceChildren(h("div", { class: "pvh" }, h("span", { class: "t" }, icon("globe", "sm"), "Sign-in page"), h("span", { class: "a" + ((a.card || {}).moved ? " mis" : "") }, url.replace(/^https?:\/\//, ""))),
    h("div", { class: "pvb web" }, h("img", { alt: "The sign-in page now (preview only)", src: `/api/live/frames?pid=${p.pid}&session=${encodeURIComponent(p.session)}&fps=1&w=640` })),
    h("div", { class: "pvf" }, "Preview only · updated just now"));
}

document.addEventListener("visibilitychange", () => { for (const [id, c] of pwCards) { const a = pwAsks.find((x) => x.id === id); if (a) pwUpdate(c, a); } });
pollAsks();

// ---- Schedules (C3, D5) ----
let schedData = null, schedBusy = false, schedForm = null; // schedForm: null | { id?, ... }
let schedMade = null; // S5: the last preset click, for "Created · Undo": { id, new, text }
const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const KINDS = [["day", "Fixed time"], ["hours", "Every N hours"], ["weekday", "Weekdays"], ["week", "Weekly"], ["release", "Before each release"], ["minutes", "Release watch"]];

let schedTimer = null;
async function loadSchedules() {
  schedBusy = true;
  try { schedData = await api("/api/schedules"); } catch (e) { schedData = { error: e.message, schedules: [] }; }
  schedBusy = false;
  const here = (location.hash || "").startsWith("#/schedules");
  // An open form keeps what is typed: the list refreshes after it closes.
  if (here && !schedForm) pageSchedules();
  // A run in progress: look again until it has finished.
  clearTimeout(schedTimer);
  if (here && (schedData.schedules || []).some((x) => x.running)) schedTimer = setTimeout(loadSchedules, 3000);
}

async function schedAction(body, done) {
  try {
    const r = await api("/api/schedules", body);
    clearToast();
    if (done) done(r);
    await loadSchedules();
    return r;
  } catch (e) {
    toast(e.message);
    return null;
  }
}

const pad = (n) => String(n).padStart(2, "0");
const hm = (d) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;

// "14:00" today, "tomorrow 02:00", "Mon 09:00" this week, else "24 Nov 09:00".
function when(d) {
  const now = new Date();
  const day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(d) - day(now)) / 86400000);
  if (diff === 0) return hm(d);
  if (diff === 1) return `tomorrow ${hm(d)}`;
  if (diff === -1) return `yesterday ${hm(d)}`;
  if (diff > 1 && diff < 7) return `${d.toLocaleDateString("en-GB", { weekday: "short" })} ${hm(d)}`;
  return `${d.toLocaleDateString("en-GB", { day: "numeric", month: "short" })} ${hm(d)}`;
}

// The next run on this computer's clock, from the schedule's times of day and days.
function nextRun(x) {
  if (!x.schedule.enabled) return null;
  const now = new Date();
  for (let i = 0; i < 8; i++) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + i);
    const dow = d.getDay() === 0 ? 7 : d.getDay();
    if (x.days && !x.days.includes(dow)) continue;
    for (const t of x.slots || []) {
      const [hh, mm] = t.split(":").map(Number);
      const at = new Date(d.getFullYear(), d.getMonth(), d.getDate(), hh, mm);
      if (at > now) return at;
    }
  }
  return null;
}

function lastRun(x) {
  const l = x.last;
  if (x.running) return h("span", { class: "run" }, h("div", { class: "spin sm", "aria-hidden": "true" }), " Running…");
  if (!l || (l.passed === undefined || l.passed === null)) {
    return l && !x.running && l.started_ms ? h("span", { class: "bad" }, "Did not finish · ", when(new Date(l.started_ms)), h("div", { class: "s" }, "The run stopped before it finished (was the computer asleep or off?)."))
      : h("span", { class: "muted" }, "Not run yet");
  }
  const at = when(new Date(l.finished_ms || l.started_ms));
  // V042 (FastUI/UX D1): a secret that is not set is a setup problem: amber "could not run", never a pass or a failure.
  if (l.needs) {
    return h("div", {}, h("span", { class: "warn-txt" }, "Could not run · ", at),
      h("div", { class: "s" }, `${x.schedule.name} could not run. It needs the secret ${l.needs}, and no value is set where schedules run. Nothing ran, so this is not a pass.`),
      h("div", { class: "s" }, h("a", { class: "lk", href: "#/settings/secrets" }, "Open Settings → Secrets")),
      l.notified && l.notified.length ? h("div", { class: "s" }, l.notified.join(" · ")) : null);
  }
  const count = l.total !== undefined && l.total !== null ? `${l.ok}/${l.total}` : (l.passed ? "passed" : "failed");
  const label = [l.passed ? "✓ " : "✗ ", count, " ", at];
  const sr = `${l.passed ? "Passed" : "Failed"} ${count} at ${at}, open the report`;
  const res = l.report
    ? h("a", { class: "lk " + (l.passed ? "ok" : "bad"), href: `/api/schedules/report?id=${encodeURIComponent(x.schedule.id)}`, target: "_blank", rel: "noopener", "aria-label": sr }, ...label)
    : h("span", { class: l.passed ? "ok" : "bad" }, ...label);
  return h("div", {}, res,
    (!l.passed || x.schedule.watch) && l.summary ? h("div", { class: "s" }, l.summary) : null,
    l.notified && l.notified.length ? h("div", { class: "s" }, l.notified.join(" · ")) : null);
}

function notifyText(x) {
  const n = x.schedule.notify || {};
  const out = [];
  if (n.webhook) out.push(x.webhook ? `Webhook (${x.webhook.replace(/^https?:\/\//, "").replace(/\/•••$/, "")})` : "Webhook (URL missing)");
  if (n.os) out.push("Mac notification");
  if (n.github) out.push(`GitHub issue in ${n.github}`);
  return out.length ? out.join(", ") : h("span", { class: "muted" }, "None");
}

function schedRow(x) {
  const s = x.schedule;
  const on = h("button", { class: "tg", role: "switch", "aria-checked": String(!!s.enabled), "aria-label": `Schedule ${s.name} on`,
    onclick: () => schedAction({ action: s.enabled ? "disable" : "enable", id: s.id }) });
  const next = nextRun(x);
  return h("tr", { "data-id": s.id },
    h("td", {}, h("a", { class: "lk", href: `#/agents/${encodeURIComponent(s.agent || "default")}/schedules` }, x.agent_name || "")),
    h("td", {}, h("b", { class: "row-name", tabindex: "-1" }, s.name), h("div", { class: "s" }, x.tests_text)),
    h("td", {}, x.when_text, x.watch_text ? h("div", { class: "s" }, x.watch_text) : null),
    h("td", { class: "next" }, s.enabled ? (next ? when(next) : s.watch ? `in ${s.when.minutes} min or less` : "—") : h("span", { class: "muted" }, "Off")),
    h("td", { class: "last" }, lastRun(x)),
    h("td", {}, notifyText(x)),
    h("td", {}, on),
    h("td", {}, h("div", { class: "acts" },
      h("button", { class: "btn sm", disabled: x.running, onclick: () => schedAction({ action: "run", id: s.id }, () => toast(`"${s.name}" is running now. The result shows under Last.`, true)).then(() => setTimeout(loadSchedules, 1500)) }, icon("play", "sm"), "Run now"),
      h("button", { class: "btn sm", onclick: () => { schedForm = Object.assign({}, s, { webhook_set: !!x.webhook }); pageSchedules(); document.querySelector(".sched-form input, .sched-form select")?.focus(); } }, "Edit"),
      s.notify && (s.notify.webhook || s.notify.os || s.notify.github) ? h("button", { class: "btn sm", onclick: () => schedAction({ action: "test", id: s.id }, (r) => toast("Test notification: " + r.sent.join(" · "), !r.sent.some((x) => x.includes("failed")))) }, "Test notification") : null,
      h("button", { class: "btn sm danger", onclick: async () => { if (await UI.confirmDialog({ title: `Delete the schedule "${s.name}"?`, text: "It stops running, and its entry in the system scheduler is removed too. Your tests stay.", verb: "Delete schedule" })) schedAction({ action: "delete", id: s.id }); } }, "Delete"))));
}

function schedPanel() {
  const f = schedForm;
  const editing = !!f.id;
  const w = f.when || {};
  // Each field has its own error line; a refused save points at the field it is about.
  const errs = {};
  const field = (label, input, hint, key, cls) => {
    const err = h("span", { class: "fld-err", role: "alert", hidden: true, id: key ? `err-${key}` : undefined });
    if (key) {
      errs[key] = { err, input };
      input.setAttribute("aria-describedby", `err-${key}`);
    }
    return h("label", { class: "fld" + (cls ? " " + cls : "") }, h("span", { class: "l" }, label), input, hint ? h("span", { class: "s" }, hint) : null, err);
  };
  // A1: tests are picked from this app's saved tests (all of them first); nobody types a path.
  // A schedule saved earlier with another path keeps it, shown as it is.
  const found = (schedData && schedData.tests) || [];
  const all = schedData && schedData.tests_hint;
  const options = [];
  if (all) options.push([all, found.length === 1 ? "The 1 test of this app" : `All ${found.length} tests of this app`]);
  found.forEach((t) => options.push([t.path, t.title]));
  if (f.tests && !options.some(([v]) => v === f.tests)) options.push([f.tests, `${f.tests} (as saved)`]);
  const pick = h("select", { class: "sel", "aria-label": "Which tests" }, options.map(([v, t]) => h("option", { value: v, selected: f.tests ? v === f.tests : false }, t)));
  const noTests = !options.length ? UI.notice("info", "This app has no saved tests yet. Save a test from Chat first, then schedule it.") : null;
  // Kind: a radio group shown as a segmented control.
  let kind = w.every || "day";
  const seg = h("div", { class: "seg", role: "radiogroup", "aria-label": "How often" });
  const time = h("input", { type: "time", value: w.time || "08:00" });
  const hours = h("input", { type: "number", min: "1", max: "24", step: "1", value: String(w.hours || 2), class: "num", "aria-label": "Hours between runs" });
  const from = h("input", { type: "time", value: w.from || "", "aria-label": "Active from" });
  const to = h("input", { type: "time", value: w.to || "", "aria-label": "Active until" });
  const day = h("select", { class: "sel" }, DAYS.map((d, i) => h("option", { value: String(i + 1), selected: w.day === i + 1 }, d)));
  // R1: a release watch runs every N minutes for M hours, then ends by itself.
  const mins = h("select", { class: "sel", "aria-label": "Minutes between runs" }, [5, 10, 15, 20, 30, 60].map((m) => h("option", { value: String(m), selected: (w.minutes || 10) === m }, `${m} minutes`)));
  const left = f.watch && f.watch.until_ms ? Math.max(1, Math.round((f.watch.until_ms - Date.now()) / 3600000)) : 2;
  const forH = h("input", { type: "number", min: "1", max: "24", step: "1", value: String(Math.min(24, left)), class: "num", "aria-label": "Hours to watch" });
  const watchWrap = h("div", { class: "fld" }, h("span", { class: "l" }, "Every"),
    h("div", { class: "inline" }, mins, h("span", {}, "for"), forH, h("span", {}, "hours")),
    h("span", { class: "s" }, "The first run is the \"before\". After that you hear only about a problem that is new since then, once. It ends by itself."),
    h("span", { class: "fld-err", role: "alert", hidden: true, id: "err-watch" }));
  errs.watch = { err: watchWrap.querySelector(".fld-err"), input: forH };
  forH.setAttribute("aria-describedby", "err-watch");
  const timeWrap = field("At (this computer's time)", time, null, "time");
  const hoursWrap = h("div", { class: "fld" }, h("span", { class: "l" }, "Every"),
    h("div", { class: "inline" }, hours, h("span", {}, "hours")), h("span", { class: "fld-err", role: "alert", hidden: true, id: "err-hours" }));
  errs.hours = { err: hoursWrap.querySelector(".fld-err"), input: hours };
  hours.setAttribute("aria-describedby", "err-hours");
  const windowWrap = h("div", { class: "fld" }, h("span", { class: "l" }, "Active (optional)"),
    h("div", { class: "inline" }, from, h("span", {}, "–"), to), h("span", { class: "s" }, "Empty: all day, from 00:00."),
    h("span", { class: "fld-err", role: "alert", hidden: true, id: "err-window" }));
  errs.window = { err: windowWrap.querySelector(".fld-err"), input: from };
  from.setAttribute("aria-describedby", "err-window");
  const dayWrap = field("Day", day, null, "day");
  const sync = () => {
    seg.querySelectorAll("button").forEach((b) => { const on = b.dataset.v === kind; b.setAttribute("aria-checked", String(on)); b.tabIndex = on ? 0 : -1; });
    timeWrap.hidden = kind === "hours" || kind === "minutes" || kind === "release";
    releaseHint.hidden = kind !== "release";
    hoursWrap.hidden = windowWrap.hidden = kind !== "hours";
    dayWrap.hidden = kind !== "week";
    watchWrap.hidden = kind !== "minutes";
    notifyLegend.textContent = kind === "minutes" ? "Notify me about a new problem (any you like)" : "Notify me when it fails (any you like)";
  };
  const notifyLegend = h("legend", { class: "l" }, "Notify me when it fails (any you like)");
  const releaseHint = h("p", { class: "s" }, "No time: it runs when you ask Chat \u201cCan we release?\u201d, or when you press Run now.");
  KINDS.forEach(([v, t]) => seg.append(h("button", { type: "button", role: "radio", "data-v": v, onclick: () => { kind = v; sync(); },
    onkeydown: (e) => {
      const i = KINDS.findIndex(([k]) => k === kind);
      const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
      if (!step) return;
      e.preventDefault();
      kind = KINDS[(i + step + KINDS.length) % KINDS.length][0];
      sync();
      seg.querySelector(`[data-v="${kind}"]`).focus();
    } }, t)));
  sync();
  const n = f.notify || {};
  const wh = h("input", { type: "checkbox", checked: !!n.webhook });
  const whUrl = h("input", { type: "password", autocomplete: "off", placeholder: f.webhook_set ? "saved · type to replace it" : "https://…", class: "mono" });
  // S5: a Mac notification by default; the GitHub repo comes from the app's own repo.
  const os = h("input", { type: "checkbox", checked: editing ? !!n.os : true });
  const gh = h("input", { type: "checkbox", checked: !!n.github });
  const repo = h("input", { type: "text", value: n.github || (schedData && schedData.github_repo) || "", placeholder: "owner/repo", class: "mono" });
  const whField = field("Webhook URL", whUrl, "Kept as a secret on this computer and not shown again.", "webhook");
  const repoField = field("GitHub repo", repo, h("span", {}, "Written owner/repo. Token from GITHUB_TOKEN / GH_TOKEN, or the Keychain item ", code("fastpilot-github"), "."), "repo");
  const syncNotify = () => { whField.hidden = !wh.checked; repoField.hidden = !gh.checked; };
  wh.addEventListener("change", syncNotify);
  gh.addEventListener("change", syncNotify);
  syncNotify();
  const where = (msg) => {
    const m = msg.toLowerCase();
    if (m.includes("name") && !m.includes("owner/name")) return "name";
    if (m.includes("release watch") || m.includes("minutes")) return "watch";
    if (m.includes("every n hours") || m.includes("n must")) return "hours";
    if (m.includes("window")) return "window";
    if (m.includes("tests not found") || m.includes(".md")) return "tests";
    if (m.includes("time")) return "time";
    if (m.includes("day")) return "day";
    if (m.includes("repo")) return "repo";
    if (m.includes("webhook")) return "webhook";
    return null;
  };
  const showError = (msg) => {
    Object.values(errs).forEach(({ err, input }) => { err.hidden = true; input.removeAttribute("aria-invalid"); });
    const at = errs[where(msg)];
    if (!at || at.err.parentElement.closest("[hidden]") || at.input.closest("[hidden]")) { toast(msg); return; }
    at.err.textContent = msg;
    at.err.hidden = false;
    at.input.setAttribute("aria-invalid", "true");
    at.input.focus();
  };
  const cancel = () => { schedForm = null; clearToast(); pageSchedules(); document.querySelector(".more-body .btn")?.focus(); };
  const save = async () => {
    const whenOut = { every: kind };
    if (kind === "minutes") {
      whenOut.minutes = Number(mins.value);
    } else if (kind === "hours") {
      whenOut.hours = Number(hours.value);
      if (from.value || to.value) { whenOut.from = from.value || undefined; whenOut.to = to.value || undefined; }
    } else if (kind !== "release") {
      whenOut.time = time.value;
      if (kind === "week") whenOut.day = Number(day.value);
    }
    // A1: the name is made by fastpilot from what runs and when; an unchanged edit keeps it.
    const same = editing && pick.value === f.tests && JSON.stringify(whenOut) === JSON.stringify(Object.fromEntries(Object.entries(f.when || {}).filter(([, v]) => v !== null && v !== "" && v !== undefined)));
    const schedule = {
      id: f.id || "", name: same ? f.name : "", tests: pick.value, enabled: f.enabled !== false, when: whenOut, agent: f.agent || undefined,
      notify: { webhook: wh.checked, os: os.checked, github: gh.checked ? repo.value.trim() : undefined },
    };
    const body = { action: "save", schedule };
    if (kind === "minutes") body.watch_hours = Number(forH.value);
    if (whUrl.value.trim()) body.webhook = whUrl.value.trim();
    let r;
    try { r = await api("/api/schedules", body); } catch (e) { showError(e.message); return; }
    schedForm = null;
    await loadSchedules();
    toast(r.watch ? "Release watch started: the first run, the \"before\", is running now." : editing ? "Schedule saved." : "Schedule created. It runs even when this page is closed.", true);
    // Focus on the saved schedule in the list (the form and its button are gone).
    document.querySelector(`tr[data-id="${r.id}"] .row-name`)?.focus();
  };
  return h("section", { class: "grp sched-form", "aria-label": editing ? "Edit schedule" : "New schedule",
    onkeydown: (e) => { if (e.key === "Escape") { e.preventDefault(); cancel(); } } },
    h("h2", { class: "gh" }, icon("clock"), editing ? `edit schedule · ${f.name}` : "new schedule"),
    h("div", { class: "form" },
      noTests,
      field("Tests", pick, null, "tests"),
      h("div", { class: "fld" }, h("span", { class: "l", id: "kind-l" }, "How often"), seg),
      h("div", { class: "row2" }, timeWrap, hoursWrap, windowWrap, dayWrap, watchWrap),
      releaseHint,
      h("fieldset", { class: "fld" }, notifyLegend,
        h("label", { class: "ck" }, os, " Mac notification"),
        h("label", { class: "ck" }, wh, " Webhook"), h("div", { class: "sub-fld" }, whField),
        h("label", { class: "ck" }, gh, " GitHub issue"), h("div", { class: "sub-fld" }, repoField)),
      h("div", { class: "btns" },
        h("button", { class: "btn", onclick: cancel }, "Cancel"),
        h("button", { class: "btn p", onclick: save }, editing ? "Save changes" : "Create schedule")),
      h("p", { class: "s muted" }, "The name is made from the tests and the time. Or say it in Chat: \"run the checkout tests every 2 hours\". Escape closes this without saving.")));
}

// S5: the three one-click schedules for all of this app's tests. A preset that is on says
// "On · Turn off" (a second click cannot make it twice); a click is answered "Created · Undo".
function schedPresets() {
  const list = schedData.presets || [];
  const n = (schedData.tests || []).length;
  if (!list.length || !n) return null;
  const turnOn = async (p) => {
    const r = await schedAction({ action: "preset", preset: p.key });
    if (!r) return;
    schedMade = r;
    pageSchedules();
    document.querySelector(".sched-made button")?.focus();
  };
  const cards = list.map((p) => h("div", { class: "preset" + (p.on ? " on" : ""), "data-preset": p.key },
    h("div", { class: "preset-top" }, h("b", {}, p.title), p.on ? h("span", { class: "pill ok" }, "On") : null),
    h("div", { class: "s" }, p.sub),
    p.on ? h("button", { class: "lk", onclick: () => { schedMade = null; schedAction({ action: "disable", id: p.id }); } }, "Turn off")
      : h("button", { class: "btn sm", onclick: () => turnOn(p) }, "Turn on")));
  const made = schedMade ? h("div", { class: "sched-made" }, UI.notice("ok", schedMade.text, " ",
    h("button", { class: "lk", onclick: async () => {
      const m = schedMade;
      schedMade = null;
      await schedAction(m.new ? { action: "delete", id: m.id } : { action: "disable", id: m.id }, () => toast("Undone.", true));
    } }, "Undo"))) : null;
  return h("section", { class: "grp sched-presets", "aria-label": "Run your tests by themselves" },
    h("div", { class: "prop-body" },
      h("h2", {}, `Run all ${n === 1 ? "1 test" : n + " tests"} of this app by themselves`),
      h("p", { class: "s" }, "Pick one. fastpilot runs them and tells you on this Mac only when something breaks."),
      h("div", { class: "presets" }, cards),
      made));
}

// S7: before and after a release, for this app: one button checks it (Chat "Can we release?",
// on the app's own address), one toggle watches it for 2 hours afterwards.
function schedRelease() {
  if (!(schedData.tests || []).length) return null;
  const app = schedData.app || {};
  const w = schedData.watching;
  const check = h("button", { class: "btn sm p", onclick: async () => {
    await openChat("Can we release?");
  } }, "Check before release");
  const tg = h("button", { class: "tg", role: "switch", "aria-checked": String(!!w), "aria-label": "Watch for 2 hours after a release",
    onclick: () => schedAction({ action: "watch", on: !w }, (r) => toast(r.on ? "Watching for 2 hours: the first run, the \"before\", is running now." : "The release watch is off.", true)) });
  return h("section", { class: "grp sched-release", "aria-label": "Before and after a release" },
    h("div", { class: "prop-body" },
      h("h2", {}, "Before and after a release"),
      h("div", { class: "rel-row" },
        // L07-1: the row says what happens; the button is the action.
        h("div", {}, h("b", {}, "Tests and a ship check"),
          h("div", { class: "s" }, app.web ? `Runs the tests and a ship check of ${app.name ? app.name + " at " : ""}${app.web}, then says Ship or Do not ship.` : "Runs the tests and a ship check, then says Ship or Do not ship.")),
        check),
      h("div", { class: "rel-row" },
        h("div", {}, h("b", {}, "Watch for 2 hours after a release"),
          h("div", { class: "s" }, w && w.until_ms ? `On until ${hm(new Date(w.until_ms))}. Every 10 minutes; you hear only about a problem that is new since the release.` : "Every 10 minutes; you hear only about a problem that is new since the release. It ends by itself.")),
        tg)));
}

function pageSchedules() {
  const openForm = () => { schedForm = {}; pageSchedules(); document.querySelector(".sched-form select, .sched-form input")?.focus(); };
  UI.pageHeader({ icon: "clock", title: "Schedules", sub: "Run your tests by themselves" });
  if (!schedData) {
    $body().replaceChildren(h("div", { class: "empty" }, h("div", { class: "spin", role: "status", "aria-label": "Loading" }), h("b", {}, "Reading schedules…")));
    if (!schedBusy) loadSchedules();
    return;
  }
  const list = schedData.schedules || [];
  const table = list.length
    ? h("div", { class: "grp" }, h("div", { class: "gh" }, icon("clock"), `schedules · ${list.length} · they run even when this page is closed`),
      h("div", { class: "tbl-wrap" }, h("table", { class: "tbl" },
        h("thead", {}, h("tr", {}, ["Agent", "Name", "When", "Next", "Last", "Notify", "On", ""].map((t) => h("th", {}, t)))),
        h("tbody", {}, list.map(schedRow)))))
    // L07-1: one way in. With saved tests the presets above (and More options) make a schedule, so
    // the empty list has no button of its own.
    : h("div", { class: "grp" }, h("div", { class: "gh" }, "schedules · empty"),
      UI.empty({ icon: "clock", title: "Nothing is scheduled yet",
        text: "Turn on one of the buttons above, or say it in Chat: \"run the checkout tests every 2 hours\". You get a message only when something fails." }));
  // L07-1, E10 (e10b): no saved test yet: nothing to schedule, so no form with an empty list; one way to this agent's Chat.
  if (!(schedData.tests || []).length) {
    const first = h("div", { class: "grp sched-first" },
      UI.empty({ icon: "tests", title: "No saved test yet",
        text: "A schedule runs a saved test by itself. Make your first test in Chat, then come back.", action: Shell.toChat() }));
    $body().replaceChildren(...UI.kids(schedData.error ? UI.notice("error", "Could not read the schedules: " + schedData.error) : null, first, list.length ? table : null));
    return;
  }
  // FC4b: other times, which tests, webhook and GitHub: a visible section (no "More options").
  const more = UI.section("Other times",
    h("p", { class: "s muted" }, "Choose which tests, other times, webhook and GitHub messages. Or say it in Chat."),
    schedForm ? schedPanel() : h("button", { class: "btn sm", onclick: openForm }, icon("plus", "sm"), "New schedule"));
  $body().replaceChildren(...UI.kids(schedData.error ? UI.notice("error", "Could not read the schedules: " + schedData.error) : null, schedPresets(), schedRelease(), more, table,
    sayIt(["Run all tests every 2 hours", "Turn off the nightly run"])));
}

// FC4: Chat as the page: an agent's chat (`#/agents/<agent>/chat/<id>`), its newest chat
// (`…/chat`), a new one (`…/chat/new`), or "+ New agent" (`#/agents/new`).
function chatPage(agent, id) {
  const fresh = agent === "new" || id === "new";
  const chat = fresh ? null : id;
  if (chatAgent !== agent || chatId !== chat || !chatShown() || chatFresh !== fresh) { chatData = null; chatSig = ""; }
  chatAgent = agent;
  chatId = chat;
  chatFresh = fresh;
  $top().replaceChildren();
  $top().hidden = true;
  chatHost = $body();
  document.body.classList.add("on-chat");
  renderChat();
  loadChat();
}

// ---- router ----
// Pages in their own files (history.js, …) register here: PAGES[name] = (sub) => …
const PAGES = {};
function render() {
  if (!S) return;
  const hash = location.hash || HOME;
  $top().hidden = false;
  document.body.classList.remove("on-chat");
  // E6: "Apps" (Jira and the rest) is now Integrations; old links still land there.
  if (hash === "#/apps" || hash.startsWith("#/apps/jira")) { location.replace(hash.replace("#/apps", "#/integrations")); return; }
  const [, page, sub] = hash.split("/");
  if (page === "apps" && (sub || "").startsWith("add")) {
    pageSettings("apps");
    Apps.route();
    return;
  }
  // E7: the Live page or an agent's Live tab; switching between them starts the list again.
  const agentLive = page === "agents" && hash.split("/")[3] === "live" ? hash.split("/")[2] : null;
  if (!onLive() || agentLive !== liveAgent) stopLive();
  liveAgent = agentLive;
  // FC4: the sidebar and the title row (agent and tabs, or the page's name).
  if (window.Shell) Shell.frame();
  if (page === "agents") {
    const [, , id, tab, extra] = hash.split("/");
    if (!id) { location.replace(`#/agents/${window.Shell ? Shell.agent() : "default"}/chat`); return; }
    if (id === "new" || (id !== "create" && (!tab || tab === "chat"))) { chatPage(id, id === "new" ? null : extra || null); return; }
  }
  if (chatHost) { chatHost = null; clearTimeout(chatTimer); }
  if (page === "live" || agentLive) {
    if (!liveTimer) {
      $top().replaceChildren(icon("live"), h("h1", { tabindex: "-1" }, "Live"));
      $body().replaceChildren(h("div", { class: "empty" }, h("div", { class: "spin", role: "status", "aria-label": "Loading" }), h("b", {}, "Reading sessions…")));
      pollLive();
    }
  } else if (page === "chat") {
    // Links made before U1: the one Chat page.
    location.replace("#/agents/default/chat");
  } else if (page === "schedules") {
    if (!schedData) loadSchedules(); else pageSchedules();
  } else if (page === "device") {
    if (!doctorCache && !doctorBusy) loadDoctor(false);
    pageDevice();
  } else if (PAGES[page]) {
    PAGES[page](sub);
  } else {
    pageSettings(sub);
  }
}

window.addEventListener("hashchange", async () => {
  // Secrets are read again on every visit: one may have been saved elsewhere (Map, the wizard).
  if (/^#\/settings\/secrets?$/.test(location.hash)) secData2 = null;
  // Settings are read again on the way in: the file may have changed (or broken) meanwhile.
  if (location.hash.startsWith("#/settings")) {
    try { await loadSettings(); } catch (e) { toast("Could not load the settings: " + e.message); }
  }
  render();
  document.getElementById("main").focus({ preventScroll: true });
});
window.addEventListener("DOMContentLoaded", async () => {
  try {
    await loadSettings();
    render();
    askRemember();
  } catch (e) {
    $top().replaceChildren("fastpilot");
    $body().replaceChildren(h("div", { class: "err", role: "alert" }, "Cannot load the settings: " + e.message));
  }
});
