// Faces for the Congress pages: official portraits of current members of Congress,
// and President Trump. Everything falls back to the letter-initials circle, so the
// app looks right offline, in the browser demo, and for names that do not match.
//
// Members: the unitedstates/congress-legislators data gives each person's bioguide id;
// portraits are the Congress's own (public domain) at unitedstates/images. The lookup is
// fetched once a day and kept, trimmed, in localStorage. Capitol Trades names differ from
// legal names ("Rohit Khanna" for Ro Khanna, middle initials, "Jr."), so a trade's name is
// matched on chamber + state + last name, with first names only used to tell two apart.
//
// Trump: assets/people/trump.jpg when it is bundled, then the official portrait on
// Wikimedia, then the initials.

const LEGS = "https://raw.githubusercontent.com/unitedstates/congress-legislators/gh-pages/legislators-current.json";
const PHOTO = (id) => `https://raw.githubusercontent.com/unitedstates/images/gh-pages/congress/225x275/${id}.jpg`;
const TRUMP_LOCAL = "assets/people/trump.jpg";
const TRUMP_WIKI = "https://upload.wikimedia.org/wikipedia/commons/thumb/5/56/Donald_Trump_official_portrait.jpg/330px-Donald_Trump_official_portrait.jpg";
const KEY = "sontara.people.v1";
const DAY = 864e5;

const norm = (s) => String(s || "").normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase()
  .replace(/\b(jr|sr|ii|iii|iv|dr|mr|mrs|ms|hon)\b\.?/g, " ").replace(/[^a-z\s]/g, " ").replace(/\s+/g, " ").trim();

let rows = []; // { b, f, k, l, s, c } bioguide, first, nickname, last, state, chamber
let ready = false;
const dead = new Set(); // image URLs that failed: not asked for again this session

try {
  const c = JSON.parse(localStorage.getItem(KEY) || "null");
  if (c && Array.isArray(c.rows)) { rows = c.rows; ready = true; }
} catch { /* no cache */ }

const compact = (d) => d.map((x) => {
  const t = x.terms[x.terms.length - 1];
  return { b: x.id.bioguide, f: norm(x.name.first), k: norm(x.name.nickname), l: norm(x.name.last), s: t.state, c: t.type === "sen" ? "Senate" : "House" };
});

/** Fetch the legislators lookup if the cached copy is over a day old. Resolves when done, never rejects. */
export async function loadPeople() {
  let at = 0;
  try { at = JSON.parse(localStorage.getItem(KEY) || "{}").at || 0; } catch { /* ignore */ }
  if (ready && Date.now() - at < DAY) return;
  try {
    const r = await fetch(LEGS);
    if (!r.ok) throw new Error(String(r.status));
    rows = compact(await r.json());
    ready = true;
    try { localStorage.setItem(KEY, JSON.stringify({ at: Date.now(), rows })); } catch { /* storage full */ }
    hydrate(document);
  } catch { /* offline, or host blocked: initials stay */ }
}

/** Portrait URL for a member, or "". */
export function photoFor(name, chamber, state) {
  const n = norm(name);
  if (!n || !rows.length) return "";
  const by = (list) => list.filter((x) => x.l && (n === x.l || n.endsWith(" " + x.l)));
  let c = by(rows.filter((x) => x.s === state && (!chamber || x.c === chamber)));
  if (!c.length) c = by(rows.filter((x) => x.s === state));
  if (c.length > 1) {
    const first = n.split(" ")[0];
    const f = c.filter((x) => x.f === first || (x.k && x.k === first) || x.f.startsWith(first) || first.startsWith(x.f));
    if (f.length) c = f;
  }
  return c.length === 1 || (c.length && c.every((x) => x.b === c[0].b)) ? PHOTO(c[0].b) : "";
}

const isTrump = (n) => /^donald\s+(j\.?\s+)?trump$/i.test(String(n || "").trim());
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const initials = (n) => n.split(/\s+/).filter(Boolean).map((w) => w[0]).slice(0, 2).join("");

/** The avatar circle: initials, and the portrait on top of them once it is known and loads. */
export function avatar(name, color, chamber, state, small = false) {
  return `<span class="mp-av${small ? " sm" : ""}" style="--c:${color}" data-n="${esc(name)}" data-ch="${esc(chamber || "")}" data-st="${esc(state || "")}">${esc(initials(name))}</span>`;
}

function fill(av) {
  av.dataset.h = "1";
  const n = av.dataset.n;
  const urls = isTrump(n) ? [TRUMP_LOCAL, TRUMP_WIKI] : [photoFor(n, av.dataset.ch, av.dataset.st)];
  const list = urls.filter((u) => u && !dead.has(u));
  if (!list.length) { av.dataset.h = ""; return; }
  const img = new Image();
  let i = 0;
  img.alt = "";
  img.decoding = "async";
  img.referrerPolicy = "no-referrer";
  img.onload = () => { av.classList.add("has-img"); av.appendChild(img); };
  img.onerror = () => { dead.add(list[i]); if (++i < list.length) img.src = list[i]; };
  img.src = list[0];
}

/** Put portraits into every avatar under root that does not have one yet. */
export function hydrate(root) {
  root.querySelectorAll(".mp-av[data-n]:not([data-h='1']):not(.has-img)").forEach(fill);
}

// Avatars are drawn as HTML strings all over the Congress pages: one observer fills them all.
let queued = false;
new MutationObserver(() => {
  if (queued) return;
  queued = true;
  requestAnimationFrame(() => { queued = false; hydrate(document); });
}).observe(document.documentElement, { childList: true, subtree: true });
