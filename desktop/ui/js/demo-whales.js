// Made-up whale data for the browser preview (no network, no Tauri). The
// app never shows it: Whales only loads this when no source answers and it
// is not running inside Sontara.

let seed = 7;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
const hex = (n) => Array.from({ length: n }, () => "0123456789abcdef"[(rnd() * 16) | 0]).join("");
const NAMES = [null, null, "Skew", null, "Machi", null, null, "Qwatio", null, null, "0xSun", null, null, "Ansem", null];

export function WHALES() {
  seed = 7;
  const now = Date.now();
  const prices = { BTC: 96400, ETH: 3610, SOL: 214, HYPE: 31.2, XRP: 2.31, DOGE: 0.38, SUI: 4.4, AVAX: 41, LINK: 22.8 };
  const board = Array.from({ length: 90 }, (_, i) => {
    const value = 90e6 * Math.pow(0.93, i) * (0.6 + rnd() * 0.8);
    const month = value * (rnd() * 0.5 - 0.17);
    const all = value * (rnd() * 3 - 0.3);
    return {
      addr: "0x" + hex(40), name: NAMES[i % NAMES.length], value,
      day: month * 0.1, week: month * 0.4, month, all,
      roiDay: rnd() * 0.04 - 0.012, roiWeek: rnd() * 0.12 - 0.04, roiMonth: month / value, roiAll: all / value,
      vlmMonth: value * (3 + rnd() * 30),
    };
  });
  const positions = {};
  const coinList = Object.keys(prices).filter((c) => c !== "ETH" || true);
  for (const w of board.slice(0, 30)) {
    const ps = [];
    for (let k = 0; k < 1 + ((rnd() * 4) | 0); k++) {
      const coin = coinList[(rnd() * 6) | 0];
      const size = (w.value * (0.2 + rnd() * 0.7)) / prices[coin] * (rnd() > 0.42 ? 1 : -1);
      ps.push({ coin, size, value: Math.abs(size) * prices[coin], entry: prices[coin] * (0.9 + rnd() * 0.2), liq: prices[coin] * (size > 0 ? 0.6 : 1.5), upnl: (rnd() - 0.4) * w.value * 0.1, lev: 3 + ((rnd() * 17) | 0), roe: rnd() * 0.3 });
    }
    positions[w.addr] = { at: now, equity: w.value, ps: ps.sort((a, b) => b.value - a.value) };
  }
  const transfers = Array.from({ length: 60 }, (_, i) => {
    const chain = rnd() > 0.45 ? "BTC" : "ETH";
    const amount = chain === "BTC" ? 500 + rnd() * rnd() * 9000 : 5000 + rnd() * rnd() * 80000;
    return { chain, hash: hex(64), time: now - rnd() * 23.5 * 3600e3, amount, usd: amount * prices[chain], ins: 1 + ((rnd() * 6) | 0), outs: 1 + ((rnd() * 4) | 0), fee: 3 + rnd() * 40, from: "0x" + hex(40), to: "0x" + hex(40) };
  }).sort((a, b) => b.time - a.time);
  const rich = [
    ["34xp4vRoCGJym3xR7yCVPFHoCNxv4Twseo", 248597], ["bc1qgdjqv0av3q56jvd82tkdjpy7gdp9ut8tlqmgrpmv24sq90ecnvqqjwvw97", 140575],
    ["1FeexV6bAHb8ybZjqQMjJrcCrHGW9sb6uF", 79957], ["3M219KR5vEneNb47ewrPfWyb5jQ2DjxRP6", 71441], ["bc1ql49ydapnjafl5t2cp9zqpjwe6pdgmxy98859v2", 62000],
  ].map(([addr, btc]) => ({ addr, btc }));
  while (rich.length < 100) rich.push({ addr: (rnd() > 0.5 ? "bc1q" : "3") + hex(34), btc: 60000 * Math.pow(0.955, rich.length) * (0.7 + rnd() * 0.5) });
  rich.sort((a, b) => b.btc - a.btc);
  const treasuries = [
    ["Strategy", "MSTR", "US", 640000], ["MARA Holdings", "MARA", "US", 50000], ["United States", null, "US", 198000], ["China", null, "CN", 190000], ["United Kingdom", null, "GB", 61000],
    ["Riot Platforms", "RIOT", "US", 19000], ["Metaplanet", "3350", "JP", 30800], ["Tesla", "TSLA", "US", 11500], ["Coinbase", "COIN", "US", 14500], ["Hut 8", "HUT", "CA", 10200], ["Galaxy Digital", "GLXY", "US", 17000], ["Bhutan", null, "BT", 11000],
  ].map(([name, symbol, country, amount], i) => ({ name, symbol, country, coin: "BTC", kind: symbol ? "company" : "government", amount, usd: amount * prices.BTC, cost: amount * prices.BTC * (0.55 + rnd() * 0.4), share: (amount / 21e6) * 100 }));
  const hours = 7 * 24;
  const mk = (base) => {
    let v = base;
    return Array.from({ length: hours + 1 }, () => (v *= 1 + (rnd() - 0.5) * 0.05));
  };
  const coins = {};
  for (const c of ["BTC", "ETH", "SOL", "HYPE", "XRP"]) coins[c] = { long: mk(900 / (prices[c] / 1000 + 0.3)), short: mk(500 / (prices[c] / 1000 + 0.3)) };
  const events = Array.from({ length: 80 }, () => {
    const w = board[(rnd() * 30) | 0];
    const coin = ["BTC", "ETH", "SOL", "HYPE", "XRP"][(rnd() * 5) | 0];
    const dir = ["Open Long", "Close Long", "Open Short", "Close Short", "Long > Short"][(rnd() * 5) | 0];
    const ntl = 50e3 + rnd() * rnd() * 20e6;
    return { addr: w.addr, coin, dir, time: now - rnd() * 7 * 864e5, sz: ntl / prices[coin], ntl, pnl: dir.startsWith("Close") ? (rnd() - 0.4) * ntl * 0.08 : 0, liq: rnd() > 0.96, px: prices[coin] };
  }).sort((a, b) => b.time - a.time);
  return { board, positions, prices, transfers, rich, treasuries, history: { at: now, t0: now - hours * 3600e3, hours, coins }, events };
}
