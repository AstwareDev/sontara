// Bitcoin address intelligence: who might own an address?
//
// Everything on the chain is public but unnamed. Analysts put names on
// addresses with a few well-known tricks, and this file does the same
// ones, in the open, with the evidence shown:
//
//   1. Known labels        a short list of addresses whose owners publish
//                          or are widely documented (exchanges' cold
//                          wallets, the genesis block, ...), plus
//                          WalletExplorer's name for the wallet when it
//                          has one.
//   2. Common-input rule   when coins from several addresses are spent
//                          together in one transaction, one party signed
//                          for all of them. So those addresses are one
//                          wallet. (Not applied to CoinJoin-looking
//                          transactions, which are built to break it.)
//   3. Who it deals with   an address that pays or is paid by a labelled
//                          exchange is probably its customer.
//   4. How it behaves      a coinbase payout means mining; hundreds of
//                          outputs at once means a service paying people;
//                          big balance, almost never spends: cold storage
//                          or a long-term holder.
//
// The answer is a guess with a confidence, never proof, and it only ever
// names organisations that are publicly documented. Source for the chain:
// mempool.space (free, no key, fast); the Rust side reads it for us.

import { get } from "./whales-data.js";

const MS = "https://mempool.space/api";
const WE = "https://www.walletexplorer.com/api/1/address-lookup";

/** kind: exchange, custody, historic, mining, service, government, fund. */
export const LABELS = {
  "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa": { name: "Genesis block address (Satoshi)", kind: "historic", note: "Receives the first block's 50 BTC, which can never be spent. People still send small tributes." },
  "34xp4vRoCGJym3xR7yCVPFHoCNxv4Twseo": { name: "Binance cold wallet", kind: "exchange" },
  "3M219KR5vEneNb47ewrPfWyb5jQ2DjxRP6": { name: "Binance cold wallet", kind: "exchange" },
  bc1qgdjqv0av3q56jvd82tkdjpy7gdp9ut8tlqmgrpmv24sq90ecnvqqjwvw97: { name: "Bitfinex cold wallet", kind: "exchange" },
  bc1ql49ydapnjafl5t2cp9zqpjwe6pdgmxy98859v2: { name: "Robinhood", kind: "exchange" },
  "1FeexV6bAHb8ybZjqQMjJrcCrHGW9sb6uF": { name: "Mt. Gox theft (2011), dormant", kind: "historic" },
};

export const KIND_NAME = {
  exchange: "Exchange",
  custody: "Custodian or cold storage",
  historic: "Historic",
  mining: "Miner or mining pool",
  service: "Payment service",
  government: "Government",
  fund: "Fund or company",
  holder: "Long-term holder",
  user: "Individual or small business",
  unknown: "Unknown",
};

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const BTC = 1e8;

/** The kind of script an address is, with what that hints about its age. */
export function addrType(a) {
  if (/^bc1p/i.test(a)) return { name: "Taproot (P2TR)", since: 2021, note: "Created after the Nov 2021 upgrade." };
  if (/^bc1q/i.test(a)) return { name: "Native SegWit (P2WPKH/P2WSH)", since: 2017, note: "Created after SegWit (2017); common for modern wallets and exchanges." };
  if (/^3/.test(a)) return { name: "Script hash (P2SH)", since: 2012, note: "Often multisig or wrapped SegWit: typical for custody and exchanges." };
  if (/^1/.test(a)) return { name: "Legacy (P2PKH)", since: 2009, note: "The original format; old holders and early miners use it." };
  return { name: "Unknown format", since: null, note: "" };
}

export const isBtcAddress = (s) => /^(bc1[a-z0-9]{20,90}|[13][a-km-zA-HJ-NP-Z1-9]{25,40})$/.test(String(s).trim());

async function pages(addr, max = 3) {
  const out = [];
  let last = "";
  for (let i = 0; i < max; i++) {
    let part;
    try {
      part = await get(`${MS}/address/${addr}/txs${last ? "/chain/" + last : ""}`);
    } catch (e) {
      if (!out.length) throw e;
      return { txs: out, complete: false }; // keep what was read
    }
    out.push(...part);
    if (part.length < 25) return { txs: out, complete: true };
    last = part[part.length - 1].txid;
    await wait(250);
  }
  return { txs: out, complete: false };
}

/** Builds a dossier on one address. `onStep` hears progress for the UI. */
export async function investigate(addr, onStep = () => {}) {
  addr = String(addr).trim();
  if (!isBtcAddress(addr)) throw new Error("That does not look like a Bitcoin address.");
  onStep("Reading the address");
  const info = await get(`${MS}/address/${addr}`);
  const cs = info.chain_stats || {};
  const balance = (cs.funded_txo_sum - cs.spent_txo_sum + (info.mempool_stats?.funded_txo_sum || 0) - (info.mempool_stats?.spent_txo_sum || 0)) / BTC;
  const received = cs.funded_txo_sum / BTC;
  const sent = cs.spent_txo_sum / BTC;
  onStep("Reading its transactions");
  let txs = [];
  let complete = true;
  try {
    ({ txs, complete } = await pages(addr, cs.tx_count > 200 ? 4 : 3));
  } catch (e) {
    if (!txs.length && cs.tx_count > 0) throw e;
  }

  const cp = new Map(); // counterparty -> { in: sats received from it, out: sats sent to it, n }
  const cluster = new Map(); // co-spent address -> times seen
  let coinbase = 0;
  let maxOut = 0;
  let sends = 0;
  let recvs = 0;
  let cjSkipped = 0;
  const flow = new Map(); // month -> net BTC
  const times = [];
  const bump = (m, k, key, sats) => {
    const x = m.get(k) || { in: 0, out: 0, n: 0 };
    x[key] += sats;
    x.n += 1;
    m.set(k, x);
  };
  for (const t of txs) {
    const ins = t.vin || [];
    const outs = t.vout || [];
    const mine = ins.filter((v) => v.prevout?.scriptpubkey_address === addr);
    const got = outs.filter((o) => o.scriptpubkey_address === addr).reduce((a, o) => a + o.value, 0);
    const gave = mine.reduce((a, v) => a + (v.prevout?.value || 0), 0);
    const when = t.status?.block_time ? t.status.block_time * 1000 : null;
    if (when) {
      times.push(when);
      const m = new Date(when).toISOString().slice(0, 7);
      flow.set(m, (flow.get(m) || 0) + (got - gave) / BTC);
    }
    if (ins.some((v) => v.is_coinbase) && got) coinbase++;
    if (mine.length) {
      sends++;
      maxOut = Math.max(maxOut, outs.length);
      // Recipients: outputs that are not this address.
      for (const o of outs) if (o.scriptpubkey_address && o.scriptpubkey_address !== addr) bump(cp, o.scriptpubkey_address, "out", o.value);
      // Common-input rule, unless it looks like a CoinJoin: many equal outputs.
      const vals = outs.map((o) => o.value);
      const top = Math.max(0, ...Object.values(vals.reduce((a, v) => ((a[v] = (a[v] || 0) + 1), a), {})));
      const coinjoin = ins.length >= 5 && top >= 5;
      if (coinjoin) cjSkipped++;
      else {
        const others = new Set(ins.map((v) => v.prevout?.scriptpubkey_address).filter((x) => x && x !== addr));
        for (const o of others) cluster.set(o, (cluster.get(o) || 0) + 1);
      }
    }
    if (got) {
      recvs++;
      // What each sender paid to this address: its share of the inputs.
      const totalIn = ins.reduce((a, v) => a + (v.prevout?.value || 0), 0) || 1;
      for (const v of ins) {
        const a = v.prevout?.scriptpubkey_address;
        if (a && a !== addr) bump(cp, a, "in", (got * (v.prevout?.value || 0)) / totalIn);
      }
    }
  }

  // Labels for everyone seen, here and at WalletExplorer for the address.
  const labelOf = (a) => LABELS[a] || null;
  onStep("Looking for names");
  let we = null;
  try {
    const r = await get(`${WE}?address=${addr}&caller=sontara`);
    if (r?.found && r.label) we = { name: r.label, wallet: r.wallet_id };
  } catch {
    // WalletExplorer is a bonus; the dossier stands without it.
  }
  const own = labelOf(addr);
  const counter = [...cp.entries()]
    .map(([a, v]) => ({ addr: a, ...v, total: v.in + v.out, label: labelOf(a) }))
    .sort((a, b) => b.total - a.total)
    .slice(0, 12);
  const clusterList = [...cluster.entries()]
    .map(([a, n]) => ({ addr: a, n, label: labelOf(a) }))
    .sort((a, b) => b.n - a.n);
  const clusterNamed = clusterList.find((c) => c.label);
  const touchesNamed = counter.find((c) => c.label && c.label.kind === "exchange");

  // Evidence and a verdict.
  const ev = [];
  const type = addrType(addr);
  const first = times.length ? Math.min(...times) : null;
  const lastAt = times.length ? Math.max(...times) : null;
  const sentAt = txs.filter((t) => (t.vin || []).some((v) => v.prevout?.scriptpubkey_address === addr) && t.status?.block_time).map((t) => t.status.block_time * 1000);
  const lastSend = sentAt.length ? Math.max(...sentAt) : null;
  const years = (ms) => (Date.now() - ms) / (365.25 * 864e5);
  const score = { exchange: 0, custody: 0, mining: 0, service: 0, holder: 0, user: 0, historic: 0 };
  let name = null;
  let source = null;

  if (own) {
    name = own.name;
    source = "Public label";
    score[own.kind] = (score[own.kind] || 0) + 100;
    ev.push({ w: 3, t: `Listed as ${own.name} in Sontara's label list.${own.note ? " " + own.note : ""}` });
  }
  if (we) {
    name = name || we.name;
    source = source || "WalletExplorer";
    score.exchange += /exchange|\.com|bit|coin|kraken|binance|okx|huobi|bybit/i.test(we.name) ? 60 : 25;
    score.service += 15;
    ev.push({ w: 3, t: `WalletExplorer groups this address into the wallet "${we.name}"${we.wallet ? ` (${we.wallet})` : ""}.` });
  }
  if (clusterNamed) {
    name = name || `${clusterNamed.label.name} (same wallet)`;
    source = source || "Co-spending";
    score[clusterNamed.label.kind] = (score[clusterNamed.label.kind] || 0) + 70;
    ev.push({ w: 3, t: `Spent together with ${clusterNamed.label.name}'s address in ${clusterNamed.n} transaction${clusterNamed.n > 1 ? "s" : ""}: one signer controls both.` });
  } else if (clusterList.length) {
    ev.push({ w: 2, t: `${clusterList.length} other address${clusterList.length > 1 ? "es were" : " was"} spent together with it, so they are probably one wallet (common-input rule).` });
  }
  if (cjSkipped) ev.push({ w: 1, t: `${cjSkipped} transaction${cjSkipped > 1 ? "s look" : " looks"} like a CoinJoin (many equal outputs) and were not used to link addresses.` });
  if (touchesNamed) {
    score.user += 25;
    ev.push({ w: 2, t: `Deals directly with ${touchesNamed.label.name}: likely a customer, or a deposit address of that exchange.` });
  }
  if (coinbase) {
    score.mining += 80;
    ev.push({ w: 3, t: `${coinbase} of its transactions are mining rewards (coinbase): a miner or pool payout address.` });
  }
  if (maxOut >= 40) {
    score.service += 55;
    score.exchange += 25;
    ev.push({ w: 3, t: `Pays up to ${maxOut} addresses in a single transaction: batching, which exchanges and payment services do.` });
  }
  if (cs.tx_count > 3000) {
    score.exchange += 45;
    ev.push({ w: 2, t: `${cs.tx_count.toLocaleString("en-US")} transactions on one address: far beyond personal use.` });
  }
  if (balance >= 100 && (lastSend ? years(lastSend) > 2 : complete || cs.tx_count > txs.length) && sends <= 3) {
    score.holder += 60;
    ev.push({ w: 2, t: `Holds ${fmtBtc(balance)} and ${lastSend ? "has not spent since " + new Date(lastSend).getFullYear() : complete ? "has never spent" : "did not spend in the " + txs.length + " latest transactions"}: a long-term holder or cold storage.` });
  }
  if (type.name.startsWith("Script hash") && balance >= 1000) {
    score.custody += 40;
    ev.push({ w: 1, t: "A script-hash address with a large balance: usually multisig, as custodians and exchanges use." });
  }
  if (balance < 5 && cs.tx_count < 60 && !coinbase) {
    score.user += 40;
    ev.push({ w: 1, t: "Small balance and a short history: looks like an ordinary wallet." });
  }
  if (first && years(first) > 8) ev.push({ w: 1, t: `Active since ${new Date(first).getFullYear()}${complete ? "" : " or earlier"}: an early adopter's address.` });
  if (recvs && sends && cs.tx_count > 0 && sends / Math.max(1, recvs + sends) < 0.15 && balance > 10) ev.push({ w: 1, t: "Mostly receives and rarely spends: accumulating." });
  ev.push({ w: 0, t: `${type.name}. ${type.note}` });

  const ranked = Object.entries(score).filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1]);
  const [kind, top] = ranked[0] || ["unknown", 0];
  const second = ranked[1]?.[1] || 0;
  const confidence = Math.max(0, Math.min(95, Math.round(top > 0 ? 30 + Math.min(60, top * 0.55) - second * 0.15 : 0)));
  const verdict = {
    kind: top ? kind : "unknown",
    label: name || (top ? KIND_NAME[kind] : "No identity found"),
    source: source || (top ? "Behaviour" : null),
    confidence: top ? confidence : 0,
  };

  return {
    addr, type, balance, received, sent, txCount: cs.tx_count, partial: !complete, scanned: txs.length,
    first, lastAt, lastSend, verdict, ev: ev.sort((a, b) => b.w - a.w), counter, cluster: clusterList.slice(0, 12), clusterSize: clusterList.length + 1,
    flow: [...flow.entries()].sort((a, b) => (a[0] < b[0] ? -1 : 1)), mined: coinbase, at: Date.now(),
  };
}

/** Balances of the labelled addresses: a rich list that needs no key. */
export async function curatedRich() {
  const out = [];
  for (const [addr, l] of Object.entries(LABELS)) {
    try {
      const i = await get(`${MS}/address/${addr}`);
      const c = i.chain_stats || {};
      out.push({ addr, btc: (c.funded_txo_sum - c.spent_txo_sum) / BTC, label: l.name });
    } catch {
      // Skip what cannot be read.
    }
    await wait(200);
  }
  return out.filter((r) => r.btc > 0).sort((a, b) => b.btc - a.btc);
}

const fmtBtc = (v) => (v >= 1000 ? Math.round(v).toLocaleString("en-US") : v.toFixed(v >= 10 ? 1 : 4)) + " BTC";
