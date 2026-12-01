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
      h("input", { type: "radio", name: "team-" + c.udid, value: t.id, checked: t.id === chosen, onchange: () => { picked.set(c.udid, t.id); redrawAll(); } }),
      h("span", { class: "nm" }, h("b", {}, t.name), h("small", {}, t.free ? "Free account" : "Paid team")))));
}

function stepEl(c, s, onDone) {
  const busy = s.state === "working";
  const glyph = busy ? h("span", { class: "spin sm", "aria-hidden": "true" }) : h("span", { "aria-hidden": "true" }, GLYPH[s.state] || String(s.n));
  let btn = null;
  if (s.button) {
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
      s.teams && s.teams.length ? teamList(c, s) : null),
    btn || copy ? h("div", { class: "act" }, btn, copy) : null);
}

// "1:42" since a working line started; the page ticks it every second (announced only when the
// line changes, not each second).
function clock(since) {
  const s = Math.max(0, Math.floor((Date.now() - since) / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
setInterval(() => document.querySelectorAll(".sc .tm[data-since]").forEach((t) => { t.textContent = clock(Number(t.dataset.since)); }), 1000);

function body(c, onDone) {
  const pill = c.ready ? h("span", { class: "pill dn" }, "Ready") : h("span", { class: "pill" }, `${c.done} of ${c.steps.length} done`);
  return [
    h("div", { class: "hd" },
      h("span", { class: "ico", "aria-hidden": "true" }, icon("device")),
      h("div", {}, h("b", {}, "Set up this iPhone"), h("small", {}, `${c.name} · iOS ${c.os}`)),
      pill),
    h("ol", { class: "sts" }, c.steps.map((s) => stepEl(c, s, onDone))),
    h("div", { class: "ft", role: "status", "aria-live": "polite" },
      h("span", { class: "dotp", "aria-hidden": "true" }),
      c.ready ? `${c.name} is ready for tests.` : "fastpilot checks these again by itself every few seconds. You do not need to press anything after a step."),
  ];
}

const cards = new Set(); // live cards on screen: {el, udid, draw}

function redrawAll() { for (const c of cards) c.draw(); }

let timer = null;
let reading = false;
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
      const listed = new Set((v.phones || []).map((p) => p.udid));
      for (const u of [...last.keys()]) if (!listed.has(u)) last.delete(u);
      redrawAll();
    } catch (_) { /* the next tick tries again */ }
    reading = false;
  }
  timer = setTimeout(poll, EVERY);
}

// The card for phone `udid`, live while it is on screen.
function card(udid) {
  const el = h("section", { class: "sc", "aria-label": "Set up this iPhone", "data-udid": udid });
  const entry = { el, udid, draw: null };
  entry.draw = () => {
    const c = last.get(udid);
    if (!c) {
      el.replaceChildren(h("div", { class: "hd" }, h("span", { class: "ico", "aria-hidden": "true" }, icon("device")),
        h("div", {}, h("b", {}, "Set up this iPhone"), h("small", {}, readOnce ? "No iPhone found. Plug it in with a cable, unlock it and tap Trust." : "Checking the iPhone…"))));
      return;
    }
    // Keep focus on the same button across a redraw.
    const focused = document.activeElement && el.contains(document.activeElement) ? [...el.querySelectorAll("button,input")].indexOf(document.activeElement) : -1;
    el.replaceChildren(...body(c, () => { clearTimeout(timer); poll(); }));
    if (focused >= 0) el.querySelectorAll("button,input")[focused]?.focus();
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

// The Device page's rows: one per paired iPhone, its card under it.
const open = new Set();
function rows(phones, off) {
  if (off) {
    return [h("div", { class: "row dev-line", "data-kind": "iphone" },
      h("div", {}, h("div", { class: "t" }, h("span", { class: "dot fail", "aria-hidden": "true" }), "Phones plugged in"),
        h("div", { class: "s" }, "Off. Turn it on to test on an iPhone or Android phone that is plugged in.")))];
  }
  const out = [];
  for (const p of phones || []) {
    last.set(p.udid, p);
    const state = p.ready ? "ready for tests" : p.plugged_in ? "plugged in · set up iPhone testing first" : "not plugged in · set up iPhone testing first";
    const shown = open.has(p.udid);
    out.push(h("div", { class: "row dev-line", "data-kind": "iphone", "data-udid": p.udid },
      h("div", {}, h("div", { class: "t" }, h("span", { class: "dot " + (p.ready ? "ok" : "warn"), "aria-hidden": "true" }), p.name),
        h("div", { class: "s" }, `iOS ${p.os} · ${state}`)),
      p.ready ? h("span", { class: "s" }, "Ready")
        : h("button", { type: "button", class: "btn sm p", "aria-expanded": String(shown), onclick: () => { if (shown) open.delete(p.udid); else open.add(p.udid); window.dispatchEvent(new Event("iphone-setup-toggle")); } }, shown ? "Hide steps" : "Set up this iPhone")));
    if (shown) out.push(card(p.udid));
  }
  return out;
}

window.IphoneSetup = { card, folded, rows, read };
})();
