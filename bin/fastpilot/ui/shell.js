// fastpilot ui: the page frame (v0.7.1 FC4, HANDOFF-fc4-fc5 "Layout"). Left, the agents sidebar like
// OpenBot: "+ New agent", every agent (only the open one shows its chats: the 5 newest, "Show all",
// "+ New chat", a spinner on a chat that is answering), and Live, Device and Settings at the foot.
// Above the page, the agent's name and app with its nine tabs (Chat · Live · Skills · Schedules · History ·
// Memory · Map · Model · About, E10), or the page's own title. Under about 900 px the sidebar is a drawer behind a Menu
// button. Uses h(), icon(), api() and toast() from app.js. Server text is always set as text.
(() => {
"use strict";

// E7: Live sits next to Chat and About comes last; both show from the first start.
// E8: Model sits after Map.
const TABS = [["chat", "Chat"], ["live", "Live"], ["skills", "Skills"], ["schedules", "Schedules"], ["history", "History"], ["memory", "Memory"], ["map", "Map"], ["model", "Model"], ["about", "About"]];
const OWN_TABS = ["chat", "live", "skills", "model", "about"];
const SHOWN = 5;
const KEY = "fastpilot.agent";
let data = null; // /api/agents
let chats = { agent: null, list: [] }; // /api/chats of the open agent
let showAll = false;
let timer = null;
let lastFocus = null;
let switched = null; // the agent and app the app in use was last moved to

const agentId = () => localStorage.getItem(KEY) || "default";
function setAgent(id) {
  if (id && id !== "new" && id !== agentId()) {
    localStorage.setItem(KEY, id);
    showAll = false;
  }
}
const byId = (id) => ((data && data.agents) || []).find((x) => x.agent.id === id);
const busyAny = () => ((data && data.agents) || []).some((x) => x.busy) || chats.list.some((c) => c.busy);

async function load() {
  try {
    const id = agentId();
    const [a, c] = await Promise.all([api("/api/agents"), api("/api/chats?agent=" + encodeURIComponent(id))]);
    data = a;
    chats = { agent: id, list: c.chats || [] };
    if (!byId(id) && id !== "default") { localStorage.removeItem(KEY); return load(); }
    // FC5: an agent tests its own app: opening it makes that app the one in use (refused, and
    // left as it is, while a chat is answering or a map is being made).
    const mine = byId(id);
    // Refused: tried again on the next load (its answer moves there itself anyway).
    if (mine && mine.app_id && mine.app_id !== a.current_app && switched !== `${id}:${mine.app_id}`) {
      try { await api("/api/apps", { action: "use", id: mine.app_id }); data.current_app = mine.app_id; switched = `${id}:${mine.app_id}`; } catch (_) { /* stays */ }
    }
  } catch (_) { /* the sidebar keeps what it had */ }
  draw();
  clearTimeout(timer);
  timer = setTimeout(load, busyAny() ? 2000 : 15000);
}

// The chat open now: `#/agents/<agent>/chat/<id>` ("new" for a new chat).
function route() {
  const p = (location.hash || "").split("/");
  return { page: p[1] || "", agent: p[1] === "agents" ? p[2] : null, tab: p[1] === "agents" ? p[3] || "chat" : p[1], chat: p[1] === "agents" && p[3] === "chat" ? p[4] || null : null };
}

function avatar(x) {
  return h("span", { class: "avt " + ((x.agent.id.length % 2) ? "g" : "b"), "aria-hidden": "true" }, x.initials);
}

function chatRow(x, c, current) {
  const on = c.id === current;
  const title = c.title || "New chat";
  // S1: a chat that waits its turn says how many go first.
  const waits = c.busy && c.waiting !== null && c.waiting !== undefined;
  // E15: a working chat with messages waiting for its answer.
  const queued = c.busy && c.queued ? `Working · ${c.queued} queued` : null;
  const del = h("button", { type: "button", class: "del", "aria-label": `Remove chat “${title}”`, title: "Remove chat", onclick: (e) => { e.preventDefault(); e.stopPropagation(); removeChat(x.agent.id, c, title); } }, icon("close", "sm"));
  return h("li", { class: "crow-li" },
    h("a", { class: "crow" + (on ? " on" : ""), href: `#/agents/${x.agent.id}/chat/${c.id}`, "aria-current": on ? "page" : null, title, "aria-label": queued ? `${title}, working, ${c.queued} queued` : null },
      h("span", { class: "t" }, title, waits ? h("small", { class: "wait" }, `Waiting · ${c.waiting} ahead`) : queued ? h("small", { class: "wait" }, queued) : null),
      c.busy ? h("span", { class: "spin", role: "img", "aria-label": waits ? "Waiting" : "Working" }) : null),
    del);
}

function agentBlock(x, r) {
  const open = x.agent.id === agentId();
  const head = h("a", { class: "aghd" + (open ? " on" : ""), href: `#/agents/${x.agent.id}/chat`, "aria-current": open && r.page === "agents" && r.tab !== "chat" ? "page" : null },
    avatar(x), h("span", { class: "agtx" }, h("b", {}, x.agent.name), h("small", {}, x.app_line || "No app yet")),
    !open && x.busy ? h("span", { class: "spin", role: "img", "aria-label": "A chat is working" }) : null,
    open ? null : icon("chev", "sm"));
  if (!open) return h("li", { class: "agent" }, head);
  const list = chats.agent === x.agent.id ? chats.list : [];
  const shown = showAll ? list : list.slice(0, SHOWN);
  const current = r.agent === x.agent.id ? r.chat : null;
  return h("li", { class: "agent open" }, head,
    h("ul", { class: "chats", "aria-label": `Chats of ${x.agent.name}` },
      shown.map((c) => chatRow(x, c, current)),
      list.length > SHOWN && !showAll ? h("li", {}, h("button", { type: "button", class: "crow mute", onclick: () => { showAll = true; draw(); } }, `Show all (${list.length})`)) : null,
      h("li", {}, h("a", { class: "crow newc" + (current === "new" ? " on" : ""), href: `#/agents/${x.agent.id}/chat/new`, "aria-current": current === "new" ? "page" : null }, "+ New chat"))));
}

function draw() {
  const side = document.getElementById("side");
  if (!side) return;
  const r = route();
  const foot = [["live", "Live", "live", "#/live"], ["device", "Device", "device", "#/device"], ["settings", "Settings", "settings", "#/settings/limits"]];
  const keepToast = side.querySelector(".stoast");
  side.replaceChildren(
    h("div", { class: "brand" }, h("span", { class: "lg2", "aria-hidden": "true" }, "f"), "fastpilot"),
    h("a", { class: "newagent", href: "#/agents/new" }, icon("plus", "sm"), "New agent"),
    h("nav", { class: "agents", "aria-label": "Agents" }, h("ul", {}, ((data && data.agents) || []).map((x) => agentBlock(x, r)))),
    h("nav", { class: "sidefoot", "aria-label": "Pages" }, foot.map(([k, t, ic, href]) => {
      const on = r.page === k || (k === "settings" && r.page === "integrations");
      return h("a", { href, class: on ? "on" : "", "aria-current": on ? "page" : null }, icon(ic, "sm"), t);
    })),
    ...(keepToast ? [keepToast] : []));
  header();
}

// The title row above the page: an agent's name, app and tabs; or the page's own name.
function header() {
  const hdr = document.getElementById("hdr");
  if (!hdr) return;
  const r = route();
  const agentPage = r.page === "agents" || ["schedules", "history", "memory", "map"].includes(r.page);
  document.body.classList.toggle("in-agent", agentPage);
  if (!agentPage) {
    hdr.hidden = true;
    hdr.replaceChildren();
    return;
  }
  hdr.hidden = false;
  if (r.agent === "new") {
    hdr.replaceChildren(h("div", { class: "nm" }, h("h1", {}, "New agent"), h("span", { class: "sub" }, "No app yet")));
    return;
  }
  const x = byId(r.agent || agentId());
  if (!x) { hdr.replaceChildren(); return; }
  const tab = r.page === "agents" ? r.tab : r.page;
  // E10: all nine tabs on every agent from the first start; an empty tab says what to do next.
  const live = x.live || 0;
  const tabs = h("nav", { class: "tabs2", "aria-label": `${x.agent.name}: sections`, onkeydown: tabKeys }, TABS.map(([k, t]) => {
    const href = OWN_TABS.includes(k) ? `#/agents/${x.agent.id}/${k}` : `#/${k}`;
    const on = k === tab;
    const count = k === "live" && live ? h("span", { class: "tcount", "aria-hidden": "true" }, String(live)) : null;
    return h("a", { href, class: on ? "on" : "", "aria-current": on ? "page" : null, "aria-label": count ? `Live, ${live} running` : null }, t, count);
  }));
  hdr.replaceChildren(h("div", { class: "nm" }, h("h1", {}, h("button", { type: "button", class: "agname", "aria-haspopup": "dialog", title: "About this agent", onclick: (e) => openAbout(x.agent.id, e.currentTarget) }, x.agent.name, icon("chev", "sm"))), h("span", { class: "sub" }, x.app_line || "No app yet")), ...(tabs ? [tabs] : []));
}

// E7: arrow keys move between the tabs; Tab leaves the row.
function tabKeys(e) {
  if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
  const links = [...e.currentTarget.querySelectorAll("a")];
  const i = links.indexOf(document.activeElement);
  if (i < 0) return;
  e.preventDefault();
  links[(i + (e.key === "ArrowRight" ? 1 : links.length - 1)) % links.length].focus();
}

// ---- FC-STOP: About this agent (g12a, g18a): read first; changes are said in Chat. "Running now ·
// Stop all (N)" shows only while chats of this agent are running, and updates live. ----
let about = null; // { id, opener, timer }
function closeAbout() {
  if (!about) return;
  clearTimeout(about.timer);
  document.getElementById("about-panel")?.remove();
  document.getElementById("about-scrim")?.remove();
  const back = about.opener;
  about = null;
  if (back && back.isConnected) back.focus();
}
// What "About" shows, in the panel from the agent's name and in the About tab (E7): the same rows.
function aboutParts(x, inTab) {
  const a = x.agent;
  const row = (k, v, extra) => [h("dt", {}, k), h("dd", {}, v, extra ? h("small", {}, extra) : null)];
  const n = x.running || 0;
  // E8: the real model names ("Replay: Haiku 5.5 · Explore and repair: Sonnet 5.5"), opening the Model tab.
  const m = x.models || {};
  const model = m.replay ? [h("a", { class: "lk", href: `#/agents/${a.id}/model`, onclick: () => closeAbout() }, `Replay: ${m.replay} · Explore and repair: ${m.explore}`), null] : a.model ? [x.model_label || a.model, null] : ["Fast and cheap by default", "Haiku and Sonnet"];
  const told = [a.job, ...(a.instructions || [])].filter(Boolean).join(" ");
  const run = n ? [h("h3", {}, "Running now"), h("div", { class: "ab-box ab-run", role: "status" }, h("span", { class: "spin", "aria-hidden": "true" }), h("span", {}, n === 1 ? "1 chat is running" : `${n} chats are running`),
    h("button", { type: "button", class: "btn", "data-fk": "stop", "aria-label": `Stop all ${n} running ${n === 1 ? "chat" : "chats"} in ${a.name}`, onclick: () => stopAll(a) }, `Stop all (${n})`))] : null;
  if (!inTab) {
    return [
      h("dl", { class: "ab-rows" }, row("Name", a.name), row("Tests", x.app_line || "No app yet"), row("Model", model[0], model[1])),
      run,
      told ? [h("h3", {}, "What it is told"), h("div", { class: "ab-box" }, told)] : null,
      h("h3", {}, "Skills"), h("a", { class: "ab-box ab-link", href: `#/agents/${a.id}/skills`, onclick: closeAbout }, x.skills_line || "General QA", icon("chev", "sm")),
      h("div", { class: "ab-foot" }, h("p", { class: "sub" }, "To change anything here, say it in Chat, for example “rename this agent to Checkout QA”."),
        a.id === "default" ? null : h("button", { type: "button", class: "btn", "data-fk": "remove", onclick: () => removeAgent(a) }, "Remove agent"))].flat().filter(Boolean);
  }
  // The tab (e7d): rows, what it is told, running now, remove.
  return [
    h("h2", { id: "about-title" }, `About ${a.name}`),
    h("dl", { class: "ab-rows" }, row("Name", a.name, "say “rename this agent to …” in Chat"), row("Tests", x.app_line || "No app yet"), row("Model", model[0], model[1]),
      [h("dt", {}, "Skills"), h("dd", {}, h("a", { class: "ab-link", href: `#/agents/${a.id}/skills` }, x.skills_line || "General QA", icon("chev", "sm")))]),
    h("h3", {}, "What it is told"), h("div", { class: "ab-box" }, told || "Nothing yet.", h("small", {}, "To change it, say it in Chat, for example “always use the test account”.")),
    run,
    a.id === "default" ? null : [h("h3", {}, "Remove"), h("div", { class: "ab-box ab-rm" }, h("span", {}, "Remove this agent · Its chats, tests and history are kept for 7 days. You can undo it."),
      h("button", { type: "button", class: "btn danger", "data-fk": "remove", onclick: () => removeAgent(a) }, "Remove agent"))]].flat().filter(Boolean);
}

// E7: the About tab, kept up to date while it is open (Running now comes and goes).
let aboutTab = null;
function aboutPage(id, box) {
  clearTimeout(aboutTab);
  const draw1 = () => {
    if (!box.isConnected) return;
    const x = byId(id);
    if (!x) return;
    const keep = box.contains(document.activeElement) ? document.activeElement.dataset.fk : null;
    box.replaceChildren(h("div", { class: "about-tab" }, ...aboutParts(x, true)));
    if (keep) box.querySelector(`[data-fk="${keep}"]`)?.focus();
    aboutTab = setTimeout(async () => { await load(); draw1(); }, 1500);
  };
  draw1();
}

function drawAbout() {
  if (!about) return;
  const x = byId(about.id);
  if (!x) { closeAbout(); return; }
  const a = x.agent;
  const panel = document.getElementById("about-panel");
  const keep = panel.contains(document.activeElement) ? document.activeElement.dataset.fk : null;
  panel.replaceChildren(...[
    h("div", { class: "ab-head" }, h("h2", { id: "about-title" }, `About ${a.name}`),
      h("button", { type: "button", class: "iconbtn", "aria-label": "Close", "data-fk": "close", onclick: closeAbout }, icon("close", "sm"))),
    ...aboutParts(x, false)]);
  if (keep) panel.querySelector(`[data-fk="${keep}"]`)?.focus();
  else if (keep === null && !panel.contains(document.activeElement)) panel.querySelector('[data-fk="close"]').focus();
  // Live while it is open: the count, and the row goes when nothing runs.
  clearTimeout(about.timer);
  about.timer = setTimeout(async () => { await load(); drawAbout(); }, 1500);
}
function openAbout(id, opener) {
  closeAbout();
  about = { id, opener, timer: null };
  const scrim = h("div", { class: "scrim", id: "about-scrim", onclick: closeAbout });
  const panel = h("aside", { class: "about", id: "about-panel", role: "dialog", "aria-modal": "true", "aria-labelledby": "about-title" });
  panel.addEventListener("keydown", (e) => {
    if (e.key === "Escape") { e.preventDefault(); closeAbout(); return; }
    if (e.key !== "Tab") return;
    const items = [...panel.querySelectorAll("a[href], button:not([disabled])")];
    const first = items[0], last = items[items.length - 1];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  });
  document.body.append(scrim, panel);
  drawAbout();
}
// Stop all: the panel closes; the open chat says what happened (no Undo: a stopped test is run again).
async function stopAll(a) {
  let r;
  try { r = await api("/api/agents", { action: "stop_all", id: a.id }); } catch (e) { toast(e.message); return; }
  closeAbout();
  await load();
  if (document.getElementById("chat-log") && window.setChatNotice) window.setChatNotice(r); else toast(r.message, true);
}
// Remove agent: at once, kept 7 days, Undo in the sidebar toast.
async function removeAgent(a) {
  let r;
  try { r = await api("/api/agents", { action: "remove", id: a.id }); } catch (e) { toast(e.message); return; }
  closeAbout();
  localStorage.removeItem(KEY);
  location.hash = "#/agents/default/chat";
  await load();
  sideToast("Agent removed", r.undo, a.name);
}

// ---- chats: remove with Undo (FC6), from the trash button ----
let toastTimer = null;
async function removeChat(agent, c, title) {
  let r;
  try { r = await api("/api/chat", { agent, chat: c.id, action: "remove" }); } catch (e) { toast(e.message); return; }
  const cur = route();
  if (cur.chat === c.id) location.hash = `#/agents/${agent}/chat/new`;
  await load();
  sideToast(r.message === "Stopped and removed" ? "Stopped and removed" : "Chat removed", r.undo, title);
}

function sideToast(text, undo, title) {
  const side = document.getElementById("side");
  if (!side) return;
  side.querySelector(".stoast")?.remove();
  clearTimeout(toastTimer);
  const close = () => { box.remove(); };
  const box = h("div", { class: "stoast", role: "status" },
    h("div", { class: "stx" }, h("b", {}, text), h("small", {}, `“${title}” · Kept 7 days`)),
    undo ? h("button", { type: "button", class: "u", onclick: async () => {
      try { await api("/api/undo", { id: undo }); close(); await load(); toast(`Restored chat “${title}”`, true); } catch (e) { toast(e.message); }
    } }, "Undo") : null,
    h("button", { type: "button", class: "x", "aria-label": "Dismiss", onclick: close }, icon("close", "sm")));
  side.append(box);
  toastTimer = setTimeout(close, 20000);
}

// ---- narrow window: the sidebar as a drawer ----
function openDrawer(e) {
  lastFocus = e && e.currentTarget;
  document.body.classList.add("drawer");
  document.getElementById("menubtn")?.setAttribute("aria-expanded", "true");
  const side = document.getElementById("side");
  side.setAttribute("role", "dialog");
  side.setAttribute("aria-modal", "true");
  side.setAttribute("aria-label", "Menu");
  document.getElementById("scrim").hidden = false;
  (side.querySelector(".crow.on, .aghd.on, a") || side).focus();
}
function closeDrawer() {
  if (!document.body.classList.contains("drawer")) return;
  document.body.classList.remove("drawer");
  document.getElementById("menubtn")?.setAttribute("aria-expanded", "false");
  const side = document.getElementById("side");
  side.removeAttribute("role");
  side.removeAttribute("aria-modal");
  side.removeAttribute("aria-label");
  document.getElementById("scrim").hidden = true;
  const back = lastFocus && lastFocus.isConnected ? lastFocus : document.getElementById("menubtn");
  if (back) back.focus();
}
document.addEventListener("keydown", (e) => {
  if (!document.body.classList.contains("drawer")) return;
  if (e.key === "Escape") { e.preventDefault(); closeDrawer(); return; }
  if (e.key !== "Tab") return;
  // Focus stays in the drawer while it is open.
  const items = [...document.getElementById("side").querySelectorAll("a[href], button:not([disabled])")];
  if (!items.length) return;
  const first = items[0], last = items[items.length - 1];
  if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
});
window.addEventListener("DOMContentLoaded", () => {
  document.getElementById("scrim")?.addEventListener("click", closeDrawer);
  document.getElementById("menubtn")?.addEventListener("click", openDrawer);
  // Choosing a chat or a page closes the drawer.
  document.getElementById("side")?.addEventListener("click", (e) => { if (e.target.closest("a[href]")) setTimeout(closeDrawer); });
});

window.Shell = {
  // Called by the router on every page: which agent is open, then the frame is drawn again.
  frame() {
    const r = route();
    if (r.page === "agents" && r.agent) setAgent(r.agent);
    if (!data || chats.agent !== agentId()) load(); else draw();
  },
  refresh: load,
  agent: agentId,
  setAgent,
  agentData: (id) => byId(id || agentId()),
  openAbout,
  aboutPage,
  data: () => data,
  // A chat's own list entry (newest first): the chat to open for `#/agents/<id>/chat`.
  newestChat: () => (chats.agent === agentId() && chats.list.length ? chats.list[0].id : null),
  closeDrawer,
  // E10 (e10b–e10d): the one button on an agent's empty Schedules, History and Memory.
  toChat: () => ({ label: "Make a test in Chat", icon: "chat", onclick: () => { location.hash = `#/agents/${agentId()}/chat`; } }),
  // F1 (v0.7.5): the agent that tests the app in use (the Map's app): the open agent when it does,
  // else the one whose app it is ("Demo shop", not "My tester").
  appAgent: () => {
    const list = (data && data.agents) || [];
    const app = data && data.current_app;
    const open = byId(agentId());
    if (!app || (open && open.app_id === app)) return agentId();
    const owner = list.find((x) => x.app_id === app);
    return owner ? owner.agent.id : agentId();
  },
};
})();
