// Every country for the macro pages, not only the 36 the backend asks for.
//
// The Rust side (call "economy") reads the World Bank for 36 large
// economies, so the rest of the map stayed grey. Here, from the page and
// once a day, Sontara also reads:
//
//   IMF World Economic Outlook (DataMapper API)   all six figures for about
//       190 economies, free, no key: the main source for the others
//   World Bank Indicators API                     the same six figures, free,
//       no key: fills whatever the IMF lacks
//
// The backend's 36 stay as they are; the others are added beside them.

import { pub } from "./store.js";

const KEY = "sontara.macro.extra.v1";
const IMF = "https://www.imf.org/external/datamapper/api/v2/";
const WB = "https://api.worldbank.org/v2/country/all/indicator/";
const YEARS = 10;
// gauge: [IMF code, World Bank code, label, unit]
export const GAUGE_SRC = {
  growth: ["NGDP_RPCH", "NY.GDP.MKTP.KD.ZG", "Growth", "%"],
  inflation: ["PCPIPCH", "FP.CPI.TOTL.ZG", "Inflation", "%"],
  jobs: ["LUR", "SL.UEM.TOTL.ZS", "Unemployment", "%"],
  income: ["NGDPDPC", "NY.GDP.PCAP.CD", "Income per person", "US$"],
  debt: ["GGXWDG_NGDP", "GC.DOD.TOTL.GD.ZS", "Public debt", "% of GDP"],
  balance: ["BCA_NGDPD", "BN.CAB.XOKA.GD.ZS", "Current account", "% of GDP"],
};

// ISO 3166 alpha-3 : alpha-2 : short name (plus the IMF's own codes for Kosovo and Palestine).
const ISO = new Map("ABW:AW:Aruba|AFG:AF:Afghanistan|AGO:AO:Angola|AIA:AI:Anguilla|ALA:AX:Åland Islands|ALB:AL:Albania|AND:AD:Andorra|ARE:AE:United Arab Emirates|ARG:AR:Argentina|ARM:AM:Armenia|ASM:AS:American Samoa|ATA:AQ:Antarctica|ATF:TF:French Southern Territories|ATG:AG:Antigua and Barbuda|AUS:AU:Australia|AUT:AT:Austria|AZE:AZ:Azerbaijan|BDI:BI:Burundi|BEL:BE:Belgium|BEN:BJ:Benin|BES:BQ:Bonaire, Sint Eustatius and Saba|BFA:BF:Burkina Faso|BGD:BD:Bangladesh|BGR:BG:Bulgaria|BHR:BH:Bahrain|BHS:BS:Bahamas|BIH:BA:Bosnia and Herzegovina|BLM:BL:Saint Barthélemy|BLR:BY:Belarus|BLZ:BZ:Belize|BMU:BM:Bermuda|BOL:BO:Bolivia|BRA:BR:Brazil|BRB:BB:Barbados|BRN:BN:Brunei|BTN:BT:Bhutan|BVT:BV:Bouvet Island|BWA:BW:Botswana|CAF:CF:Central African Republic|CAN:CA:Canada|CCK:CC:Cocos (Keeling) Islands|CHE:CH:Switzerland|CHL:CL:Chile|CHN:CN:China|CIV:CI:Côte d'Ivoire|CMR:CM:Cameroon|COD:CD:DR Congo|COG:CG:Congo|COK:CK:Cook Islands|COL:CO:Colombia|COM:KM:Comoros|CPV:CV:Cabo Verde|CRI:CR:Costa Rica|CUB:CU:Cuba|CUW:CW:Curaçao|CXR:CX:Christmas Island|CYM:KY:Cayman Islands|CYP:CY:Cyprus|CZE:CZ:Czechia|DEU:DE:Germany|DJI:DJ:Djibouti|DMA:DM:Dominica|DNK:DK:Denmark|DOM:DO:Dominican Republic|DZA:DZ:Algeria|ECU:EC:Ecuador|EGY:EG:Egypt|ERI:ER:Eritrea|ESH:EH:Western Sahara|ESP:ES:Spain|EST:EE:Estonia|ETH:ET:Ethiopia|FIN:FI:Finland|FJI:FJ:Fiji|FLK:FK:Falkland Islands (Malvinas)|FRA:FR:France|FRO:FO:Faroe Islands|FSM:FM:Micronesia|GAB:GA:Gabon|GBR:GB:United Kingdom|GEO:GE:Georgia|GGY:GG:Guernsey|GHA:GH:Ghana|GIB:GI:Gibraltar|GIN:GN:Guinea|GLP:GP:Guadeloupe|GMB:GM:Gambia|GNB:GW:Guinea-Bissau|GNQ:GQ:Equatorial Guinea|GRC:GR:Greece|GRD:GD:Grenada|GRL:GL:Greenland|GTM:GT:Guatemala|GUF:GF:French Guiana|GUM:GU:Guam|GUY:GY:Guyana|HKG:HK:Hong Kong|HMD:HM:Heard Island and McDonald Islands|HND:HN:Honduras|HRV:HR:Croatia|HTI:HT:Haiti|HUN:HU:Hungary|IDN:ID:Indonesia|IMN:IM:Isle of Man|IND:IN:India|IOT:IO:British Indian Ocean Territory|IRL:IE:Ireland|IRN:IR:Iran|IRQ:IQ:Iraq|ISL:IS:Iceland|ISR:IL:Israel|ITA:IT:Italy|JAM:JM:Jamaica|JEY:JE:Jersey|JOR:JO:Jordan|JPN:JP:Japan|KAZ:KZ:Kazakhstan|KEN:KE:Kenya|KGZ:KG:Kyrgyzstan|KHM:KH:Cambodia|KIR:KI:Kiribati|KNA:KN:St Kitts and Nevis|KOR:KR:South Korea|KWT:KW:Kuwait|LAO:LA:Laos|LBN:LB:Lebanon|LBR:LR:Liberia|LBY:LY:Libya|LCA:LC:St Lucia|LIE:LI:Liechtenstein|LKA:LK:Sri Lanka|LSO:LS:Lesotho|LTU:LT:Lithuania|LUX:LU:Luxembourg|LVA:LV:Latvia|MAC:MO:Macao|MAF:MF:Saint Martin (French part)|MAR:MA:Morocco|MCO:MC:Monaco|MDA:MD:Moldova|MDG:MG:Madagascar|MDV:MV:Maldives|MEX:MX:Mexico|MHL:MH:Marshall Islands|MKD:MK:North Macedonia|MLI:ML:Mali|MLT:MT:Malta|MMR:MM:Myanmar|MNE:ME:Montenegro|MNG:MN:Mongolia|MNP:MP:Northern Mariana Islands|MOZ:MZ:Mozambique|MRT:MR:Mauritania|MSR:MS:Montserrat|MTQ:MQ:Martinique|MUS:MU:Mauritius|MWI:MW:Malawi|MYS:MY:Malaysia|MYT:YT:Mayotte|NAM:NA:Namibia|NCL:NC:New Caledonia|NER:NE:Niger|NFK:NF:Norfolk Island|NGA:NG:Nigeria|NIC:NI:Nicaragua|NIU:NU:Niue|NLD:NL:Netherlands|NOR:NO:Norway|NPL:NP:Nepal|NRU:NR:Nauru|NZL:NZ:New Zealand|OMN:OM:Oman|PAK:PK:Pakistan|PAN:PA:Panama|PCN:PN:Pitcairn|PER:PE:Peru|PHL:PH:Philippines|PLW:PW:Palau|PNG:PG:Papua New Guinea|POL:PL:Poland|PRI:PR:Puerto Rico|PRK:KP:North Korea|PRT:PT:Portugal|PRY:PY:Paraguay|PSE:PS:Palestine|PYF:PF:French Polynesia|QAT:QA:Qatar|REU:RE:Réunion|ROU:RO:Romania|RUS:RU:Russia|RWA:RW:Rwanda|SAU:SA:Saudi Arabia|SDN:SD:Sudan|SEN:SN:Senegal|SGP:SG:Singapore|SGS:GS:South Georgia and the South Sandwich Islands|SHN:SH:Saint Helena, Ascension and Tristan da Cunha|SJM:SJ:Svalbard and Jan Mayen|SLB:SB:Solomon Islands|SLE:SL:Sierra Leone|SLV:SV:El Salvador|SMR:SM:San Marino|SOM:SO:Somalia|SPM:PM:Saint Pierre and Miquelon|SRB:RS:Serbia|SSD:SS:South Sudan|STP:ST:São Tomé and Príncipe|SUR:SR:Suriname|SVK:SK:Slovakia|SVN:SI:Slovenia|SWE:SE:Sweden|SWZ:SZ:Eswatini|SXM:SX:Sint Maarten (Dutch part)|SYC:SC:Seychelles|SYR:SY:Syria|TCA:TC:Turks and Caicos Islands|TCD:TD:Chad|TGO:TG:Togo|THA:TH:Thailand|TJK:TJ:Tajikistan|TKL:TK:Tokelau|TKM:TM:Turkmenistan|TLS:TL:Timor-Leste|TON:TO:Tonga|TTO:TT:Trinidad and Tobago|TUN:TN:Tunisia|TUR:TR:Türkiye|TUV:TV:Tuvalu|TWN:TW:Taiwan|TZA:TZ:Tanzania|UGA:UG:Uganda|UKR:UA:Ukraine|UMI:UM:United States Minor Outlying Islands|URY:UY:Uruguay|USA:US:United States|UZB:UZ:Uzbekistan|VAT:VA:Vatican|VCT:VC:St Vincent and the Grenadines|VEN:VE:Venezuela|VGB:VG:Virgin Islands, British|VIR:VI:Virgin Islands, U.S.|VNM:VN:Vietnam|VUT:VU:Vanuatu|WLF:WF:Wallis and Futuna|WSM:WS:Samoa|YEM:YE:Yemen|ZAF:ZA:South Africa|ZMB:ZM:Zambia|ZWE:ZW:Zimbabwe|UVK:XK:Kosovo|WBG:PS:Palestine".split("|").map((r) => { const [a3, a2, n] = r.split(":"); return [a3, { a2, n }]; }));
const NAMES = new Map([...ISO.values()].map(({ a2, n }) => [a2, n]));

const today = () => new Date().toLocaleDateString("en-CA");

async function json(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${new URL(url).host} answered ${r.status}`);
  return r.json();
}

/** IMF: { values: { CODE: { ISO3: { "2024": v } } } }, projections cut off. */
async function fromImf(code, first, lastYear) {
  const periods = Array.from({ length: lastYear - first + 1 }, (_, i) => first + i).join(",");
  const j = await json(`${IMF}${code}?periods=${periods}`);
  const out = new Map();
  for (const [a3, byYear] of Object.entries(j?.values?.[code] || {})) {
    const c = ISO.get(a3);
    if (!c || !byYear) continue;
    const pts = Object.entries(byYear).map(([y, v]) => ({ period: y, value: Number(v) })).filter((p) => +p.period <= lastYear && Number.isFinite(p.value)).sort((a, b) => a.period.localeCompare(b.period));
    if (pts.length) out.set(c.a2, pts);
  }
  return out;
}

/** World Bank: [meta, [{ country: { id: "AM" }, date: "2024", value }]]. */
async function fromWorldBank(code, first, lastYear) {
  const j = await json(`${WB}${code}?format=json&per_page=20000&date=${first}:${lastYear}`);
  const out = new Map();
  for (const row of j?.[1] || []) {
    const a2 = row.country?.id;
    if (!NAMES.has(a2) || row.value == null) continue;
    (out.get(a2) || out.set(a2, []).get(a2)).push({ period: String(row.date), value: Number(row.value) });
  }
  for (const pts of out.values()) pts.sort((a, b) => a.period.localeCompare(b.period));
  return out;
}

let cached = (() => {
  try {
    return JSON.parse(localStorage.getItem(KEY) || "null");
  } catch {
    return null;
  }
})();
let busy = null;

/** { nations, sources, problems }, renewed once a day. */
export function extraNations() {
  if (cached && cached.day === today()) return Promise.resolve(cached);
  if (busy) return busy;
  busy = (async () => {
    const lastYear = new Date().getFullYear() - 1; // the IMF's later years are forecasts
    const first = lastYear - YEARS + 1;
    const byCountry = new Map();
    const problems = [];
    const sources = { IMF: 0, "World Bank": 0 };
    for (const [g, [imf, wb, label, unit]] of Object.entries(GAUGE_SRC)) {
      const [a, b] = await Promise.allSettled([fromImf(imf, first, lastYear), fromWorldBank(wb, first, lastYear)]);
      if (a.status === "rejected") problems.push(`IMF ${label}: ${a.reason?.message ?? a.reason}`);
      if (b.status === "rejected") problems.push(`World Bank ${label}: ${b.reason?.message ?? b.reason}`);
      const im = a.status === "fulfilled" ? a.value : new Map();
      const wbm = b.status === "fulfilled" ? b.value : new Map();
      for (const a2 of new Set([...im.keys(), ...wbm.keys()])) {
        const fromI = im.get(a2);
        const pts = fromI?.length ? fromI : wbm.get(a2);
        if (!pts?.length) continue;
        const source = fromI?.length ? "IMF" : "World Bank";
        sources[source]++;
        const n = byCountry.get(a2) || { code: a2, name: NAMES.get(a2) || a2, series: [] };
        n.series.push([g, { label, unit, source, points: pts }]);
        byCountry.set(a2, n);
      }
    }
    const nations = [...byCountry.values()];
    if (!nations.length) {
      if (cached) return { ...cached, problems };
      return { nations: [], sources, problems, day: "" };
    }
    const next = { day: today(), at: Date.now(), nations, sources, problems };
    cached = next;
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {
      // Storage full: keep it for this session.
    }
    return next;
  })().finally(() => {
    busy = null;
    pub("macro-extra");
  });
  return busy;
}

/** The backend's nations, then every other country; a backend country
 * missing a figure gets it from here. */
export function mergeNations(base, more) {
  if (!more?.nations?.length) return base;
  const nations = base.nations.map((n) => ({ ...n, series: [...n.series] }));
  const have = new Map(nations.map((n) => [n.code, n]));
  let added = 0;
  for (const x of more.nations) {
    const n = have.get(x.code);
    if (!n) {
      nations.push(x);
      added++;
      continue;
    }
    for (const [g, s] of x.series) {
      const mine = n.series.find(([k]) => k === g);
      if (!mine) n.series.push([g, s]);
      else if (!mine[1].points?.length) mine[1] = s;
    }
  }
  return { ...base, nations, extra: { added, sources: more.sources, problems: more.problems } };
}
