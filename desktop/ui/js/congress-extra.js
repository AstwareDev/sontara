// More Congress trades than the backend's one page of Capitol Trades, plus
// President Trump's own trades, kept on this computer for 180 days.
//
// The Rust side (call "congress") asks Capitol Trades for its newest page.
// Here, from the page, Sontara also reads once a day:
//
//   Congress Trading Monitor   House (Clerk), Senate (eFD) and executive
//     (kadoa-org, GitHub)      branch (OGE 278-T) filings as one JSON file,
//                              MIT, free, no key. Holds the newest 5,000
//                              rows (about 3 months), so older weeks come
//                              from the file's own history on GitHub (free
//                              GitHub API, 60 calls an hour without a key;
//                              Sontara needs at most 5, and only to fill a
//                              gap). Trump's rows are the President's OGE
//                              Form 278-T periodic transaction reports.
//   Capitol Trades             up to 10 more pages of its newest trades,
//                              free, no key (skipped if it refuses the app)
//
// Everything read is stored in IndexedDB (database "sontara-congress"), so
// the history keeps growing day by day even after a source drops old rows,
// and filings older than KEEP_DAYS are pruned. A trade reported by more than
// one source is shown once.

import { pub } from "./store.js";

const OLD_KEY = "sontara.congress.extra.v1"; // the earlier localStorage cache
const REPO = "kadoa-org/congress-trading-monitor";
const FILE = "public/data/trades.json";
const KADOA = `https://raw.githubusercontent.com/${REPO}/main/${FILE}`;
const KADOA_AT = (sha) => `https://raw.githubusercontent.com/${REPO}/${sha}/${FILE}`;
const COMMITS = (until) => `https://api.github.com/repos/${REPO}/commits?path=${encodeURIComponent(FILE)}&until=${until}T00:00:00Z&per_page=1`;
const CT = "https://bff.capitoltrades.com/trades";
export const KEEP_DAYS = 180; // filings older than this are pruned from the archive
const DAY = 864e5;
const MAX_STEPS = 5; // older snapshots read at most, per backfill

// ------------------------------------------------------------- normalise

const iso = (d) => (d ? String(d).slice(0, 10) : "");
const clean = (s) => String(s ?? "").replace(/\s+/g, " ").trim();
const PARTY = { democrat: "D", republican: "R", d: "D", r: "R", i: "I", independent: "I" };
const OWNER = { sp: "spouse", spouse: "spouse", jt: "joint", joint: "joint", dc: "child", child: "child", dependent: "child", dep: "child", self: "self" };
const kindOf = (t) => (/purch|buy|^p$/i.test(t) ? "buy" : /sale|sell|^s/i.test(t) ? "sell" : /exch|^e$/i.test(t) ? "exchange" : null);
const BRACKETS = [[1001, 15000], [15001, 50000], [50001, 100000], [100001, 250000], [250001, 500000], [500001, 1e6], [1000001, 5e6], [5000001, 25e6], [25000001, 50e6], [50000001, null]];
const bracket = (v) => BRACKETS.find(([lo, hi]) => v >= lo && (hi == null || v <= hi)) || [v, null];
const gapDays = (a, b) => (a && b ? Math.round((Date.parse(b) - Date.parse(a)) / DAY) : null);
// A day count from a source: a real number, or the gap between two dates. Never text,
// because it is written into the page.
const daysOf = (v, a, b) => (v != null && v !== "" && Number.isFinite(Number(v)) ? Math.round(Number(v)) : gapDays(a, b));
const tickerOf = (s) => {
  const t = String(s || "").trim().toUpperCase();
  return /^[A-Z][A-Z0-9.\-]{0,6}$/.test(t) && !/^(N\/?A|NONE|US)$/.test(t) ? t : null;
};
// His own filer id, or his exact name under a president's office: not "Donald Trump Jr".
const isTrump = (t) =>
  t.filer_id === "oge_donald_trump" ||
  (/^donald\s+(j\.?\s+)?trump$/i.test(clean(t.filer_name)) && /^\s*president/i.test(t.office || ""));

function fromKadoa(t) {
  if (!t || typeof t !== "object" || t.id == null) return null; // a row with no id cannot be kept
  const exec = t.branch === "executive";
  if (exec ? !isTrump(t) : t.branch && t.branch !== "congress") return null;
  const kind = kindOf(t.transaction_type || "");
  if (!kind) return null;
  const ticker = tickerOf(t.ticker);
  return {
    id: "cm-" + t.id,
    who: exec ? "trump" : "congress",
    name: exec ? "Donald J. Trump" : clean(t.filer_name),
    party: exec ? "R" : PARTY[String(t.party || "").toLowerCase()] || "I",
    chamber: exec ? "President" : t.chamber === "senate" ? "Senate" : "House",
    state: exec ? "" : String(t.state || "").toUpperCase(),
    ticker,
    asset: clean(t.asset_name) || ticker || "",
    type: clean(t.asset_type),
    kind,
    owner: OWNER[String(t.owner || "").toLowerCase()] || (exec ? "not stated" : "self"),
    low: Number(t.amount_range_low) || 0,
    high: t.amount_range_high == null ? null : Number(t.amount_range_high),
    traded: iso(t.transaction_date),
    filed: iso(t.filing_date),
    gap: daysOf(t.days_to_file, t.transaction_date, t.filing_date),
    url: t.doc_url || null,
    form: t.filing_type || (exec ? "278-T" : "PTR"),
    src: "Congress Trading Monitor",
  };
}

function fromCapitol(t) {
  if (!t || typeof t !== "object" || t._txId == null) return null;
  const kind = kindOf(t.txType || "");
  if (!kind) return null;
  const p = t.politician || {};
  // `sizeRangeLow/High` count shares, not dollars; `value` is the middle of the filed bracket.
  const [lo, hi] = bracket(Number(t.value) || 0);
  const tick = t.asset?.assetTicker ? tickerOf(String(t.asset.assetTicker).split(":")[0]) : null;
  return {
    id: "ct-" + t._txId,
    who: "congress",
    name: [p.nickname || p.firstName, p.lastName].filter(Boolean).join(" "),
    party: PARTY[String(p.party || "").toLowerCase()] || "I",
    chamber: String(t.chamber || p.chamber || "").toLowerCase() === "senate" ? "Senate" : "House",
    state: String(p._stateId || "").toUpperCase(),
    ticker: tick,
    asset: clean(t.issuer?.issuerName) || tick || "",
    type: clean(t.asset?.assetType),
    kind,
    owner: OWNER[String(t.owner || "self").toLowerCase()] || "self",
    low: Number(lo) || 0,
    high: hi == null ? null : Number(hi),
    traded: iso(t.txDate),
    filed: iso(t.pubDate || t.filingDate),
    gap: daysOf(t.reportingGap, t.txDate, t.pubDate),
    url: t.filingURL || null,
    form: "PTR",
    src: "Capitol Trades",
  };
}

// ---------------------------------------------------------------- fetch

async function json(url) {
  const r = await fetch(url, { cache: "no-store", signal: AbortSignal.timeout(30000) });
  if (!r.ok) throw new Error(`${new URL(url).host} answered ${r.status}`);
  return r.json();
}

const rowsOf = (all) => (Array.isArray(all) ? all : all?.trades || []);
// The oldest filing date of each branch in one Kadoa file.
function oldest(rows) {
  const o = {};
  for (const t of rows) {
    if (!t || typeof t !== "object") continue;
    const b = t.branch || "congress";
    const f = iso(t.filing_date);
    if (f && (!o[b] || f < o[b])) o[b] = f;
  }
  // The file covers everything filed after the later of the two.
  return [o.congress, o.executive].filter(Boolean).sort().pop() || "";
}

async function loadKadoa() {
  const raw = rowsOf(await json(KADOA));
  return { from: oldest(raw), rows: raw.map(fromKadoa).filter(Boolean) };
}

// Older copies of the same file, from its history on GitHub, until `since`.
async function backfill(until, since) {
  const out = [];
  let steps = 0;
  while (until > since && steps < MAX_STEPS) {
    steps++;
    const c = await json(COMMITS(addDays(until, 2)));
    if (!Array.isArray(c) || !c[0]?.sha) break;
    const raw = rowsOf(await json(KADOA_AT(c[0].sha)));
    out.push(...raw.map(fromKadoa).filter(Boolean));
    const from = oldest(raw);
    if (!from || from >= until) break; // no progress: stop
    until = from;
  }
  return { reached: until, rows: out, steps };
}

async function loadCapitol(since) {
  const out = [];
  for (let page = 1; page <= 10; page++) {
    const j = await json(`${CT}?pageSize=100&page=${page}`);
    const rows = (j.data || []).map(fromCapitol).filter(Boolean);
    out.push(...rows);
    if ((j.data || []).length < 100 || rows.some((t) => t.filed && t.filed < since)) break;
    await new Promise((r) => setTimeout(r, 700));
  }
  return out;
}

// -------------------------------------------------------------- archive

const DB = "sontara-congress";
let dbp = null;
const mem = { trades: new Map(), meta: new Map() }; // if IndexedDB is unavailable

function db() {
  dbp ||= new Promise((ok, no) => {
    const q = indexedDB.open(DB, 1);
    q.onupgradeneeded = () => {
      const d = q.result;
      if (!d.objectStoreNames.contains("trades")) d.createObjectStore("trades", { keyPath: "id" });
      if (!d.objectStoreNames.contains("meta")) d.createObjectStore("meta");
    };
    q.onsuccess = () => ok(q.result);
    q.onerror = () => no(q.error);
    q.onblocked = () => no(new Error("archive blocked"));
  }).catch((e) => {
    console.warn("[congress] IndexedDB unavailable, keeping trades in memory", e);
    return null;
  });
  return dbp;
}

async function run(store, mode, fn) {
  const d = await db();
  if (!d) return fn(null, mem[store]);
  return new Promise((ok, no) => {
    const t = d.transaction(store, mode);
    const req = fn(t.objectStore(store), null);
    t.oncomplete = () => ok(req && "result" in req ? req.result : req);
    t.onerror = () => no(t.error);
    t.onabort = () => no(t.error || new Error("archive write aborted"));
  });
}

const allTrades = () => run("trades", "readonly", (s, m) => (s ? s.getAll() : [...m.values()]));
const getMeta = () => run("meta", "readonly", (s, m) => (s ? s.get("state") : m.get("state"))).then((v) => v || {});
const setMeta = (v) => run("meta", "readwrite", (s, m) => (s ? s.put(v, "state") : m.set("state", v)));
const putTrades = (rows, drop) => run("trades", "readwrite", (s, m) => {
  for (const r of rows) s ? s.put(r) : m.set(r.id, r);
  for (const id of drop) s ? s.delete(id) : m.delete(id);
});

// ---------------------------------------------------------------- daily

let extra = null;
let busy = null;
const today = () => new Date().toLocaleDateString("en-CA");
const addDays = (d, n) => new Date(Date.parse(d + "T00:00:00Z") + n * DAY).toISOString().slice(0, 10);
const dayOf = (t) => t.filed || t.traded || "";

function split(rows, meta) {
  const congress = [];
  const trump = [];
  for (const t of rows) (t.who === "trump" ? trump : congress).push(t);
  const newest = (a, b) => dayOf(b).localeCompare(dayOf(a)) || (b.traded || "").localeCompare(a.traded || "");
  congress.sort(newest);
  trump.sort((a, b) => (b.traded || "").localeCompare(a.traded || "") || (b.filed || "").localeCompare(a.filed || ""));
  const days = rows.map(dayOf).filter(Boolean).sort();
  return {
    day: meta.day || "",
    at: meta.at || 0,
    trades: congress,
    trump,
    sources: meta.sources || {},
    problems: meta.problems || [],
    archive: { count: rows.length, from: days[0] || "", to: days[days.length - 1] || "", since: meta.coveredFrom || "" },
  };
}

async function refresh() {
  const since = new Date(Date.now() - KEEP_DAYS * DAY).toISOString().slice(0, 10);
  const meta = await getMeta();
  const problems = [];
  const sources = {};
  const fresh = [];

  // The cache older versions kept in localStorage: move it into the archive once,
  // and forget it only after the archive has it.
  let migrated = false;
  try {
    const old = JSON.parse(localStorage.getItem(OLD_KEY) || "null");
    const rows = (old?.trades || []).filter((t) => t && typeof t === "object" && t.id != null);
    if (rows.length) fresh.push(...rows.map((t) => ({ who: "congress", ...t, gap: daysOf(t.gap) })));
    migrated = old != null;
  } catch {
    // nothing to move
  }

  const [k, c] = await Promise.allSettled([loadKadoa(), loadCapitol(since)]);
  if (k.status === "fulfilled") {
    fresh.push(...k.value.rows);
    sources["Congress Trading Monitor"] = k.value.rows.filter((t) => t.who === "congress").length;
    sources["Trump 278-T"] = k.value.rows.filter((t) => t.who === "trump").length;
    // Fill the weeks the current file no longer holds: the first time, or
    // after a gap (Sontara closed longer than the file reaches back).
    const from = k.value.from;
    const gap = Boolean(meta.day && from && meta.day < from);
    const short = !meta.coveredFrom || meta.coveredFrom > addDays(since, 3);
    const tried = meta.triedOn && meta.triedOn > addDays(today(), -7); // retry a short backfill weekly
    if (from && from > since && (gap || (short && !tried))) {
      meta.triedOn = today();
      try {
        const b = await backfill(from, since);
        fresh.push(...b.rows);
        if (b.rows.length) sources["GitHub history"] = b.rows.length;
        meta.coveredFrom = b.reached <= addDays(since, 3) ? since : b.reached;
      } catch (e) {
        problems.push(`GitHub history: ${e?.message ?? e}`);
      }
    } else if (from && from <= since) meta.coveredFrom = since;
  } else problems.push(`Congress Trading Monitor: ${k.reason?.message ?? k.reason}`);
  if (c.status === "fulfilled") sources["Capitol Trades (more pages)"] = c.value.length;
  else problems.push(`Capitol Trades (more pages): ${c.reason?.message ?? c.reason}`);
  if (c.status === "fulfilled") fresh.push(...c.value);

  // Merge into the archive and prune what is older than KEEP_DAYS.
  const have = await allTrades();
  const keep = (t) => dayOf(t) >= since;
  const drop = have.filter((t) => !keep(t)).map((t) => t.id);
  const add = fresh.filter(keep);
  await putTrades(add, drop);
  if (migrated) localStorage.removeItem(OLD_KEY);
  const ok = k.status === "fulfilled" || c.status === "fulfilled";
  const next = { ...meta, day: ok ? today() : meta.day || "", at: Date.now(), sources: ok ? sources : meta.sources || {}, problems };
  await setMeta(next);
  return split(await allTrades(), next);
}

/** What is on hand now (the archive, before today's renewal finishes). */
export const extraNow = () => extra;

/** The extra trades, renewed once a day. Resolves to
 * { trades, trump, sources, problems, at, archive: { count, from, to } }. */
export function extraTrades() {
  if (extra && extra.day === today()) return Promise.resolve(extra);
  if (busy) return busy;
  busy = (async () => {
    if (!extra) {
      // Show what the archive holds right away, then renew if it is old.
      const meta = await getMeta();
      const rows = await allTrades();
      if (rows.length) {
        extra = split(rows, meta);
        pub("congress-extra");
        if (meta.day === today()) return extra;
      }
    }
    try {
      extra = await refresh();
    } catch (e) {
      if (!extra) throw e;
      extra = { ...extra, problems: [...(extra.problems || []), String(e?.message ?? e)] };
    }
    return extra;
  })().finally(() => {
    busy = null;
    pub("congress-extra");
  });
  return busy;
}

// ---------------------------------------------------------------- merge

const last = (name) => String(name).toLowerCase().replace(/\b(jr|sr|ii|iii|iv)\b\.?/g, "").replace(/[^a-z ]/g, " ").trim().split(/\s+/).pop() || "";
const same = (t) => `${last(t.name)}|${t.ticker || String(t.asset).toLowerCase().slice(0, 12)}|${t.traded}|${t.kind}|${t.low}`;

/** Backend trades first, then the others; a trade seen in several sources
 * counts once (as many times as the source that lists it most often).
 * Trump's trades come back apart, as `trump`. */
export function merge(backend, more) {
  const groups = new Map();
  const bySource = (list, tag) => {
    const seen = new Map();
    for (const t of list) {
      const k = same(t);
      const n = (seen.get(k) || 0) + 1;
      seen.set(k, n);
      const g = groups.get(k) || [];
      if (g.length < n) g.push({ ...t, src: t.src || tag });
      groups.set(k, g);
    }
  };
  bySource(backend.trades || [], backend.source || "Capitol Trades");
  const perSource = new Map();
  for (const t of more?.trades || []) (perSource.get(t.src) || perSource.set(t.src, []).get(t.src)).push(t);
  for (const [src, list] of perSource) bySource(list, src);
  const trades = [...groups.values()].flat().sort((a, b) => (b.filed || "").localeCompare(a.filed || "") || (b.traded || "").localeCompare(a.traded || ""));
  return {
    ...backend,
    trades,
    trump: more?.trump || [],
    extra: more ? { sources: more.sources, problems: more.problems, at: more.at, backend: (backend.trades || []).length, archive: more.archive } : null,
  };
}
