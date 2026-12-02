// fastpilot ui: E17 (v0.7.6) "Set up this iPhone", one card for the Device page and Chat. The lines
// come from /api/ios/setup and are read again every 4 seconds while the card is on screen, so a
// step done on the phone or in Xcode turns ✓ by itself. Buttons post a fixed action for a listed
// phone; the server checks the button is on the card now. Values from the server are set as text,
// never as HTML. Uses h(), icon(), toast() from app.js; shares only window.IphoneSetup.
(() => {
"use strict";

const EVERY = 4000;
const last = new Map(); // udid -> the last checklist, so a redraw does not flash "Checking…"
const picked = new Map(); // udid -> the team chosen in the list, before "Use this team"
let readOnce = false;

async function read() {
  const r = await fetch("/api/ios/setup");
  if (r.status === 401) { location.reload(); return new Promise(() => {}); }
  if (!r.ok) throw new Error("Could not check the iPhone.");
  const v = await r.json();
  readOnce = true;
  return v;
}

async function act(udid, action, extra) {
  const r = await fetch("/api/ios/setup", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ udid, action, ...(extra || {}) }) });
  const text = await r.text();
  let v = null;
  try { v = JSON.parse(text); } catch (_) { v = null; }
  if (!r.ok) throw new Error((v && v.error) || text);
  return v;
}

const GLYPH = { done: "✓", problem: "✕", soon: "!" };
const SAY = { done: "Done", todo: "To do", working: "Working", problem: "Problem", soon: "Needs attention soon", waiting: "Waiting" };

function teamList(c, s) {
  const chosen = picked.get(c.udid) || (s.teams[0] && s.teams[0].id);
  return h("div", { class: "opts", role: "radiogroup", "aria-label": "Teams in Xcode" },
    s.teams.map((t) => h("label", { class: "opt" + (t.id === chosen ? " on" : "") },
      h("input", { type: "radio", name: "team-" + c.udid, value: t.id, checked: t.id === chosen, onchange: () => { picked.set(c.udid, t.id); for (const x of cards) x.draw(true); } }),
      h("span", { class: "nm" }, h("b", {}, t.name), h("small", {}, t.free ? "Free account" : "Paid team")))));
}

const initials = (n) => n.split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0].toUpperCase()).join("") || "A";

// Line 6: the apps on the phone (read once per card), searchable, the one matching the agent's app
// selected as Best match; More options takes a bundle id, only one that is on the phone.
function picker(c, ctx, onDone) {
  const st = ctx.pick;
  if (!st.data && !st.loading) {
    st.loading = true;
    fetch(`/api/ios/apps?udid=${encodeURIComponent(c.udid)}&agent=${encodeURIComponent(ctx.agent || "")}`)
      .then(async (r) => { const v = await r.json().catch(() => ({})); st.data = r.ok ? v : { error: v.error || "Could not read the apps on the iPhone." }; })
      .catch(() => { st.data = { error: "Could not read the apps on the iPhone." }; })
      .finally(() => { st.loading = false; ctx.draw(true); });
  }
  if (!st.data) return { body: h("p", { class: "s muted" }, h("span", { class: "spin sm", "aria-hidden": "true" }), " Reading the apps on this iPhone…"), use: null };
  if (st.data.error) {
    return { body: h("p", { class: "why" }, st.data.error, " ", h("button", { type: "button", class: "lk", onclick: () => { st.data = null; ctx.draw(true); } }, "Try again")), use: null };
  }
  const apps = st.data.apps || [];
  const pick = async (bundle, btn) => {
    if (btn) btn.disabled = true;
    try {
      const r = await act(c.udid, "pick_app", { bundle, agent: ctx.agent || "", card: ctx.cardId || null });
      toast(r.ok, true);
      ctx.changing = false;
      // E17-T2: the server sent the request that asked for the phone again: Chat shows it working.
      if (r.continued && ctx.onContinue) ctx.onContinue();
    } catch (e) { toast(e.message); }
    if (btn) btn.disabled = false;
    onDone();
  };
  // Typing and choosing change only the list, the notes and the buttons, never the field being
  // typed in (a redraw would take its focus).
  const listBox = h("div", {});
  const notesBox = h("div", {});
  const use = h("button", { type: "button", class: "btn sm p" });
  let chosen = null;
  use.addEventListener("click", () => { if (chosen) pick(chosen.bundle, use); });
  const fill = () => {
    const q = st.query.trim().toLowerCase();
    const shown = apps.filter((a) => !q || a.name.toLowerCase().includes(q) || a.bundle.toLowerCase().includes(q));
    chosen = apps.find((a) => a.bundle === (st.sel || st.data.best)) || (shown.length === 1 ? shown[0] : null);
    use.hidden = !chosen;
    use.textContent = chosen ? `Use ${chosen.name}` : "";
    listBox.replaceChildren(h("div", { class: "opts", role: "radiogroup", "aria-label": "Apps on this iPhone",
      onkeydown: (e) => { if (e.key === "Enter" && chosen) { e.preventDefault(); pick(chosen.bundle, use); } } },
      shown.map((a) => h("label", { class: "opt" + (chosen && a.bundle === chosen.bundle ? " on" : "") },
        h("input", { type: "radio", name: "app-" + c.udid, value: a.bundle, checked: !!(chosen && a.bundle === chosen.bundle), onchange: (e) => { st.sel = a.bundle; fill(); listBox.querySelector(`input[value="${CSS.escape(a.bundle)}"]`)?.focus(); } }),
        h("span", { class: "ai", "aria-hidden": "true" }, initials(a.name)),
        h("span", { class: "nm" }, h("b", {}, a.name), h("small", { class: "mono" }, a.bundle)),
        a.bundle === st.data.best ? h("span", { class: "tagm" }, "Best match") : null))));
    notesBox.replaceChildren(
      q && !shown.length ? h("p", { class: "s" }, `No app called "${st.query.trim()}" on this iPhone. Check the spelling, or install the app on the iPhone first.`)
        : !q && st.data.missing && !st.data.best ? h("p", { class: "s" }, `${st.data.missing} isn't on this iPhone. Install it (App Store or TestFlight), then it shows here.`)
        : !q && st.data.install_hint && !st.data.best ? h("p", { class: "s" }, "Install your app on this iPhone (App Store or TestFlight), then it shows here.") : "");
  };
  const search = h("input", { type: "search", class: "srch-in", placeholder: "Search apps on this iPhone", "aria-label": "Search apps on this iPhone", value: st.query,
    oninput: (e) => { st.query = e.target.value; fill(); } });
  fill();
  let more;
  if (st.more) {
    const useTyped = h("button", { type: "button", class: "btn sm" }, "Use this app");
    const hint = h("p", { class: "hint" }, "That app isn't on this iPhone.");
    const check = () => {
      const typed = st.typed.trim();
      const found = apps.some((a) => a.bundle === typed);
      useTyped.disabled = !found;
      hint.hidden = !typed || found;
    };
    useTyped.addEventListener("click", () => pick(st.typed.trim(), useTyped));
    more = h("div", { class: "more-box" },
      h("label", { class: "s", for: "bid-" + c.udid }, "Type a bundle id"),
      h("div", { class: "fld" },
        h("input", { id: "bid-" + c.udid, class: "in mono", value: st.typed, spellcheck: "false", autocapitalize: "off", oninput: (e) => { st.typed = e.target.value; check(); } }),
        useTyped),
      hint);
    check();
  } else {
    more = h("button", { type: "button", class: "lk more", "aria-expanded": "false", onclick: () => { st.more = true; ctx.draw(true); } }, "More options");
  }
  return { body: [search, notesBox, listBox, more], use };
}

function stepEl(c, s, onDone, ctx) {
  const busy = s.state === "working";
  const glyph = busy ? h("span", { class: "spin sm", "aria-hidden": "true" }) : h("span", { "aria-hidden": "true" }, GLYPH[s.state] || String(s.n));
  let btn = null;
  let extra = null;
  if (s.n === 6 && ctx && (s.button && s.button.action === "pick_app" && s.state === "todo" || ctx.changing && s.state === "done")) {
    const p = picker(c, ctx, onDone);
    extra = p.body;
    btn = p.use;
  } else if (s.n === 6 && ctx && s.state === "done") {
    btn = h("button", { type: "button", class: "lk", onclick: () => { ctx.changing = true; ctx.draw(true); } }, "Change");
  } else if (s.button) {
    const waiting = s.state === "waiting";
    btn = h("button", {
      type: "button",
      class: "btn sm" + (waiting ? "" : " p"),
      disabled: waiting,
      "aria-label": s.button.opens ? `${s.button.label}, opens another app` : null,
      onclick: async () => {
        btn.disabled = true;
        try {
          const extra = s.button.action === "pick_team" ? { team: picked.get(c.udid) || (s.teams[0] && s.teams[0].id) } : null;
          const r = await act(c.udid, s.button.action, extra);
          toast(r.ok, true);
        } catch (e) { toast(e.message); }
        btn.disabled = false;
        onDone();
      },
    }, s.button.label, s.button.opens ? " ↗" : "");
  }
  // A problem's full message (home folder as ~), for a ticket or a chat.
  const copy = s.details ? h("button", { type: "button", class: "btn sm", onclick: async () => {
    try { await navigator.clipboard.writeText(s.details); } catch (_) { toast("Could not copy."); return; }
    copy.textContent = "Copied";
    setTimeout(() => { copy.textContent = "Copy details"; }, 2000);
  } }, "Copy details") : null;
  return h("li", { class: "st " + s.state },
    h("span", { class: "g", role: "img", "aria-label": `Step ${s.n}: ${SAY[s.state] || s.state}` }, glyph),
    h("div", { class: "tx" },
      h("b", {}, s.title),
      h("p", { class: s.why ? "why" : null }, s.why ? [h("b", {}, s.why), " "] : null, s.text,
        s.since_ms ? [" ", h("span", { class: "tm", "data-since": String(s.since_ms), "aria-hidden": "true" }, clock(s.since_ms))] : null),
      s.hint ? h("p", { class: "hint-l" }, s.hint) : null,
      s.teams && s.teams.length ? teamList(c, s) : null,
      extra),
    btn || copy ? h("div", { class: "act" }, btn, copy) : null);
}

// "1:42" since a working line started; the page ticks it every second (announced only when the
// line changes, not each second).
function clock(since) {
  const s = Math.max(0, Math.floor((Date.now() - since) / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
setInterval(() => document.querySelectorAll(".sc .tm[data-since]").forEach((t) => { t.textContent = clock(Number(t.dataset.since)); }), 1000);

function body(c, onDone, ctx) {
  const pill = c.ready ? h("span", { class: "pill dn" }, "Ready") : h("span", { class: "pill" }, `${c.done} of ${c.steps.length} done`);
  return [
    h("div", { class: "hd" },
      h("span", { class: "ico", "aria-hidden": "true" }, icon("device")),
      h("div", {}, h("b", {}, "Set up this iPhone"), h("small", {}, `${c.name} · iOS ${c.os}`)),
      pill),
    h("ol", { class: "sts" }, c.steps.map((s) => stepEl(c, s, onDone, ctx))),
    h("div", { class: "ft", role: "status", "aria-live": "polite" },
      h("span", { class: "dotp", "aria-hidden": "true" }),
      c.ready ? `${c.name} is ready for tests.` : "fastpilot checks these again by itself every few seconds. You do not need to press anything after a step."),
  ];
}

const cards = new Set(); // live cards on screen: {el, udid, draw}

function redrawAll() { for (const c of cards) c.draw(); }

let timer = null;
let reading = false;
let lastRows = null;
async function poll() {
  clearTimeout(timer);
  timer = null;
  for (const c of [...cards]) if (!c.el.isConnected) cards.delete(c);
  if (!cards.size) return;
  if (!document.hidden && !reading) {
    reading = true;
    try {
      const v = await read();
      for (const p of v.phones || []) last.set(p.udid, p);
      // The Device page's rows follow a change too (set up, ready, stopped answering).
      const rowSig = JSON.stringify(v.rows || []);
      if (lastRows !== null && rowSig !== lastRows) window.dispatchEvent(new Event("iphone-setup-reload"));
      lastRows = rowSig;
      const listed = new Set((v.phones || []).map((p) => p.udid));
      for (const u of [...last.keys()]) if (!listed.has(u)) last.delete(u);
      redrawAll();
    } catch (_) { /* the next tick tries again */ }
    reading = false;
  }
  timer = setTimeout(poll, EVERY);
}

// The card for phone `udid`, live while it is on screen. `opts`: the agent it picks the app for, the
// Chat card it is (Chat goes on with the request once the phone is ready), and `onContinue`, called
// when it did.
function card(udid, opts) {
  const el = h("section", { class: "sc", "aria-label": "Set up this iPhone", "data-udid": udid });
  const entry = { el, udid, draw: null, agent: (opts || {}).agent || "", cardId: (opts || {}).card || null, onContinue: (opts || {}).onContinue || null, changing: false, pick: { data: null, loading: false, query: "", sel: null, more: false, typed: "" } };
  let drawn = null;
  entry.draw = (force) => {
    const c = last.get(udid);
    // The poll redraws only when a line changed: a field being typed in keeps its focus.
    const sig = c ? JSON.stringify(c) : String(readOnce);
    if (!force && sig === drawn) return;
    drawn = sig;
    if (!c) {
      el.replaceChildren(h("div", { class: "hd" }, h("span", { class: "ico", "aria-hidden": "true" }, icon("device")),
        h("div", {}, h("b", {}, "Set up this iPhone"), h("small", {}, readOnce ? "No iPhone found. Plug it in with a cable, unlock it and tap Trust." : "Checking the iPhone…"))));
      return;
    }
    // Keep focus on the same button across a redraw.
    const focused = document.activeElement && el.contains(document.activeElement) ? [...el.querySelectorAll("button,input")].indexOf(document.activeElement) : -1;
    el.replaceChildren(...body(c, () => { clearTimeout(timer); poll(); }, entry));
    if (focused >= 0) {
      const f = el.querySelectorAll("button,input")[focused];
      if (f) { f.focus(); if (f.tagName === "INPUT" && f.type !== "radio") { try { f.setSelectionRange(f.value.length, f.value.length); } catch (_) { /* not a text field */ } } }
    }
  };
  entry.draw();
  cards.add(entry);
  if (!timer && !reading) queueMicrotask(poll);
  return el;
}

// An older card in a chat: one line, the current one is further down (F10).
function folded(onOpen) {
  return h("div", { class: "frozen" }, h("span", { class: "rt" }, h("b", {}, "Set up this iPhone"), " · older view"),
    h("button", { type: "button", class: "lk", onclick: onOpen }, "Open the current steps"));
}

// F8: real phones are a limit. Turning it on is the person's click on a red card, with the safe
// choice first, dark and focused; Esc keeps it off. The setting is the one of Settings › Limits.
function allowPhones() {
  const back = document.activeElement;
  const done = async (yes) => {
    dlg.close();
    dlg.remove();
    if (back && back.isConnected) back.focus();
    if (!yes) return;
    try {
      const r = await fetch("/api/settings", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ key: "allow_physical_devices", value: true }) });
      if (!r.ok) throw new Error((await r.text()).replace(/^fastpilot ui: /, "") || "Not saved.");
      toast("Real phones are allowed. You can turn this off again in Settings › Limits & permissions.", true);
    } catch (e) { toast(e.message); }
    window.dispatchEvent(new Event("iphone-setup-reload"));
  };
  const no = h("button", { type: "button", class: "btn p", onclick: () => done(false) }, "Not now");
  const dlg = h("dialog", { class: "cdlg rc-dlg", role: "alertdialog", "aria-modal": "true", "aria-labelledby": "rc-t", "aria-describedby": "rc-d" },
    h("div", { class: "rh" }, h("span", { class: "ico", "aria-hidden": "true" }, icon("risk")), h("h2", { id: "rc-t" }, "Allow tests on a plugged-in phone?"), h("span", { class: "pl" }, "Real phone")),
    h("p", { id: "rc-d" }, "fastpilot will open apps and tap on your iPhone while it tests, like you would. It follows the same limits as everything else. You can turn this off again in Settings › Limits & permissions."),
    h("div", { class: "btns tight" }, no, h("button", { type: "button", class: "btn risk", onclick: () => done(true) }, "Allow real phones")));
  dlg.addEventListener("cancel", (e) => { e.preventDefault(); done(false); });
  document.body.append(dlg);
  dlg.showModal();
  no.focus();
}

// The Device page's rows, as the server words them (no iPhone, not set up, ready, helper stops
// soon, stopped answering, phones off); a phone's steps open under its row.
const open = new Set();
const toggle = (udid) => { if (open.has(udid)) open.delete(udid); else open.add(udid); window.dispatchEvent(new Event("iphone-setup-toggle")); };
function rows(data) {
  const out = [];
  for (const p of (data && data.phones) || []) last.set(p.udid, p);
  for (const r of (data && data.rows) || []) {
    const shown = !!r.udid && open.has(r.udid);
    let btn = null;
    if (r.button && r.button.action === "allow_phones") {
      btn = h("button", { type: "button", class: "btn sm", onclick: allowPhones }, r.button.label);
    } else if (r.button && r.button.action === "open_card") {
      btn = h("button", { type: "button", class: "btn sm p", "aria-expanded": String(shown), onclick: () => toggle(r.udid) }, shown ? "Hide steps" : r.button.label);
    } else if (r.button) {
      btn = h("button", { type: "button", class: "btn sm", onclick: async (e) => {
        e.currentTarget.disabled = true;
        try { toast((await act(r.udid, r.button.action)).ok, true); open.add(r.udid); } catch (err) { toast(err.message); }
        window.dispatchEvent(new Event("iphone-setup-reload"));
      } }, r.button.label);
    }
    // A ready phone's steps (Change app, Reinstall) open from its name: the row shows only Ready.
    const name = r.udid && !(r.button && r.button.action === "open_card")
      ? h("button", { type: "button", class: "lk dev-name", "aria-expanded": String(shown), onclick: () => toggle(r.udid) }, r.name)
      : r.name;
    out.push(h("div", { class: "row dev-line", "data-kind": r.udid ? "iphone" : r.button ? "phones-off" : "no-iphone", "data-udid": r.udid || null },
      h("div", {}, h("div", { class: "t" }, h("span", { class: "dot " + r.dot, "aria-hidden": "true" }), name),
        h("div", { class: "s" }, r.bad ? [h("b", { class: "bad" }, r.bad), " "] : null, r.detail)),
      h("span", { class: "s dev-tag" }, r.tag, btn ? " " : null, btn)));
    if (shown) out.push(card(r.udid, { agent: window.Shell ? Shell.agent() : "" }));
  }
  return out;
}

window.IphoneSetup = { card, folded, rows, read };
})();
