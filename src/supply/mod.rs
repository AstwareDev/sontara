//! The supply chain map: who each company depends on, and who depends on it.
//!
//! Two sources feed it:
//! - A curated set shipped inside the app (`links.toml`). Every link names
//!   its source and how sure it is, from "filed" (a regulatory filing) down
//!   to "inferred" (follows from how the industry works).
//! - Finnhub's supplier and customer lists, when the Finnhub plan includes
//!   them. These are automatic and unchecked, so they rank last and say so.
//!
//! Links always point the way goods flow: supplier ──▶ customer.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sector {
    Lab,
    Cloud,
    Site,
    Power,
    Servers,
    Chips,
    Memory,
    Foundry,
    Equipment,
    /// Companies that only come from Finnhub.
    #[serde(other)]
    Other,
}

impl Sector {
    pub fn label(self) -> &'static str {
        match self {
            Sector::Lab => "AI lab",
            Sector::Cloud => "cloud",
            Sector::Site => "sites",
            Sector::Power => "power",
            Sector::Servers => "servers",
            Sector::Chips => "chips",
            Sector::Memory => "memory",
            Sector::Foundry => "foundry",
            Sector::Equipment => "equipment",
            Sector::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strength {
    Critical,
    Major,
    Minor,
}

impl Strength {
    pub fn label(self) -> &'static str {
        match self {
            Strength::Critical => "critical",
            Strength::Major => "major",
            Strength::Minor => "minor",
        }
    }

    /// A three-step meter: ▰▰▰ critical, ▰▰▱ major, ▰▱▱ minor.
    pub fn meter(self) -> &'static str {
        match self {
            Strength::Critical => "▰▰▰",
            Strength::Major => "▰▰▱",
            Strength::Minor => "▰▱▱",
        }
    }
}

/// How sure a link is, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Filed,
    Announced,
    /// Named in the company's own annual report, found automatically.
    Extracted,
    Reported,
    Inferred,
    /// From Finnhub's automatic lists; not checked by anyone.
    Finnhub,
}

impl Confidence {
    pub const ALL: [Confidence; 6] = [
        Confidence::Filed,
        Confidence::Announced,
        Confidence::Extracted,
        Confidence::Reported,
        Confidence::Inferred,
        Confidence::Finnhub,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Confidence::Filed => "filed",
            Confidence::Announced => "announced",
            Confidence::Extracted => "10-K quote",
            Confidence::Reported => "reported",
            Confidence::Inferred => "inferred",
            Confidence::Finnhub => "Finnhub",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Confidence::Filed => "●",
            Confidence::Announced => "◐",
            Confidence::Extracted => "◆",
            Confidence::Reported => "○",
            Confidence::Inferred => "◌",
            Confidence::Finnhub => "◇",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Confidence::Filed => "stated in a regulatory filing",
            Confidence::Announced => "announced by the companies",
            Confidence::Extracted => "named in the company's latest annual report, found automatically: read the quote",
            Confidence::Reported => "press reports, not confirmed by the companies",
            Confidence::Inferred => "follows from how the industry works; size unknown",
            Confidence::Finnhub => "automatic Finnhub data, not checked",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Company {
    pub id: String,
    pub name: String,
    pub role: String,
    pub sector: Sector,
    /// US symbol for live prices.
    #[serde(default)]
    pub quote: Option<String>,
    /// Home listing when it isn't a US one (`2330.TW`), shown as text.
    #[serde(default)]
    pub listing: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    /// Other names filings use for it ("Taiwan Semiconductor").
    #[serde(default)]
    pub aliases: Vec<String>,
}

impl Company {
    /// Names to look for in filings: the aliases, or else the name.
    pub fn terms(&self) -> Vec<&str> {
        if self.aliases.is_empty() {
            vec![self.name.as_str()]
        } else {
            self.aliases.iter().map(String::as_str).collect()
        }
    }

    /// A company we only know by its ticker (from Finnhub).
    pub fn bare(id: &str, name: &str, role: &str) -> Company {
        Company {
            id: id.to_string(),
            name: if name.is_empty() { id.to_string() } else { name.to_string() },
            role: role.to_string(),
            sector: Sector::Other,
            quote: Some(id.to_string()),
            listing: None,
            note: None,
            aliases: Vec::new(),
        }
    }

    /// Where its filings live, for checking a link at the source.
    pub fn filings_url(&self) -> Option<String> {
        self.quote.as_ref().map(|q| {
            format!("https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK={q}&owner=include&count=40")
        })
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Link {
    /// The supplier.
    pub from: String,
    /// The customer.
    pub to: String,
    pub what: String,
    pub strength: Strength,
    pub confidence: Confidence,
    pub source: String,
    #[serde(default)]
    pub share: Option<String>,
    pub date: String,
}

#[derive(Debug, Deserialize)]
pub struct Graph {
    pub as_of: String,
    #[serde(rename = "company")]
    pub companies: Vec<Company>,
    #[serde(rename = "link")]
    pub links: Vec<Link>,
}

/// One neighbour of a company and the link that joins them.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub other: Company,
    pub link: Link,
}

impl Graph {
    pub fn parse(text: &str) -> Result<Graph, String> {
        let g: Graph = toml::from_str(text).map_err(|e| e.to_string())?;
        g.check()?;
        Ok(g)
    }

    /// The map shipped with the app.
    pub fn curated() -> &'static Graph {
        static GRAPH: OnceLock<Graph> = OnceLock::new();
        GRAPH.get_or_init(|| Graph::parse(include_str!("links.toml")).expect("links.toml is checked by the tests"))
    }

    /// Every link must join two known, different companies, once.
    fn check(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for c in &self.companies {
            if !ids.insert(c.id.as_str()) {
                return Err(format!("company {} is listed twice", c.id));
            }
        }
        let mut pairs = HashSet::new();
        for l in &self.links {
            for end in [&l.from, &l.to] {
                if !ids.contains(end.as_str()) {
                    return Err(format!("link {} → {} names unknown company {end}", l.from, l.to));
                }
            }
            if l.from == l.to {
                return Err(format!("{} links to itself", l.from));
            }
            if !pairs.insert((l.from.as_str(), l.to.as_str())) {
                return Err(format!("link {} → {} is listed twice", l.from, l.to));
            }
        }
        Ok(())
    }

    pub fn company(&self, id: &str) -> Option<&Company> {
        self.companies.iter().find(|c| c.id == id)
    }

    /// Finds a company by key, US ticker, home listing or name, any case:
    /// `nvda`, `anthropic`, `2330.TW`, `sk hynix`.
    pub fn find(&self, query: &str) -> Option<&Company> {
        let q = query.trim();
        let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        let qs = squash(q);
        self.companies.iter().find(|c| {
            c.id.eq_ignore_ascii_case(q)
                || c.quote.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(q))
                || c.listing.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(q))
                || squash(&c.name) == qs
        })
    }

    /// Who `id` buys from (upstream) or sells to (downstream), strongest
    /// and surest first.
    pub fn edges(&self, id: &str, upstream: bool) -> Vec<Edge> {
        let mut out: Vec<Edge> = self
            .links
            .iter()
            .filter(|l| if upstream { l.to == id } else { l.from == id })
            .filter_map(|l| {
                let other = if upstream { &l.from } else { &l.to };
                Some(Edge { other: self.company(other)?.clone(), link: l.clone() })
            })
            .collect();
        sort_edges(&mut out);
        out
    }
}

pub fn sort_edges(edges: &mut [Edge]) {
    edges.sort_by(|a, b| {
        (a.link.strength, a.link.confidence, &a.other.name).cmp(&(b.link.strength, b.link.confidence, &b.other.name))
    });
}

/// One row of the tree view.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeRow {
    /// Box-drawing lead-in, like "│  ├─".
    pub prefix: String,
    pub depth: usize,
    pub edge: Edge,
    /// Already shown higher up; not expanded again.
    pub repeat: bool,
}

/// Walks the chain from `root`, up to `max_depth` steps, upstream (what
/// it needs, and what those need) or downstream. Each company is expanded
/// once; later appearances are marked as repeats so the tree stays finite.
pub fn tree(root: &str, upstream: bool, max_depth: usize, edges: &dyn Fn(&str, bool) -> Vec<Edge>) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([root.to_string()]);
    walk(root, upstream, 1, max_depth, "", &mut seen, &mut rows, edges);
    rows
}

#[allow(clippy::too_many_arguments)]
fn walk(
    id: &str,
    upstream: bool,
    depth: usize,
    max_depth: usize,
    lead: &str,
    seen: &mut HashSet<String>,
    rows: &mut Vec<TreeRow>,
    edges: &dyn Fn(&str, bool) -> Vec<Edge>,
) {
    let list = edges(id, upstream);
    let n = list.len();
    for (i, e) in list.into_iter().enumerate() {
        let last = i + 1 == n;
        let repeat = !seen.insert(e.other.id.clone());
        let next = e.other.id.clone();
        rows.push(TreeRow {
            prefix: format!("{lead}{}", if last { "└─" } else { "├─" }), depth, edge: e, repeat
        });
        if !repeat && depth < max_depth {
            let lead = format!("{lead}{}", if last { "   " } else { "│  " });
            walk(&next, upstream, depth + 1, max_depth, &lead, seen, rows, edges);
        }
    }
}

/// A supplier or customer from Finnhub's automatic lists.
#[derive(Debug, Clone, PartialEq)]
pub struct Peer {
    pub symbol: String,
    pub name: String,
    pub industry: String,
    pub country: String,
    /// It buys from the company asked about.
    pub customer: bool,
    /// It sells to the company asked about.
    pub supplier: bool,
}

impl Peer {
    /// This peer as an edge of `root`, upstream if it is a supplier.
    pub fn edge(&self, root: &str, upstream: bool) -> Edge {
        let mut role = self.industry.clone();
        if !self.country.is_empty() {
            role = if role.is_empty() { self.country.clone() } else { format!("{role} · {}", self.country) };
        }
        let (from, to) =
            if upstream { (self.symbol.clone(), root.to_string()) } else { (root.to_string(), self.symbol.clone()) };
        Edge {
            other: Company::bare(&self.symbol, &self.name, &role),
            link: Link {
                from,
                to,
                what: if upstream { "Listed by Finnhub as a supplier" } else { "Listed by Finnhub as a customer" }
                    .into(),
                strength: Strength::Minor,
                confidence: Confidence::Finnhub,
                source: "Finnhub supply chain data (automatic; not checked)".into(),
                share: None,
                date: String::new(),
            },
        }
    }
}

/// Links read from the company's own annual report: a named customer in a
/// revenue-share sentence is downstream, a named company in a sole or
/// limited source sentence is upstream. Each carries its quote.
pub fn filing_edges(graph: &Graph, root: &str, filing: &crate::data::edgar::Filing, upstream: bool) -> Vec<Edge> {
    use crate::data::edgar::FindingKind;
    let want = if upstream { FindingKind::Supplier } else { FindingKind::Customer };
    let mut out: Vec<Edge> = Vec::new();
    for f in filing.findings.iter().filter(|f| f.kind == want) {
        for id in &f.names {
            let Some(c) = graph.company(id) else { continue };
            if out.iter().any(|e| &e.other.id == id) {
                continue;
            }
            let (from, to) = if upstream { (id.clone(), root.to_string()) } else { (root.to_string(), id.clone()) };
            out.push(Edge {
                other: c.clone(),
                link: Link {
                    from,
                    to,
                    what: format!("\"{}\"", f.text),
                    strength: Strength::Major,
                    confidence: Confidence::Extracted,
                    source: format!("{} filed {}", filing.form, filing.date),
                    share: None,
                    date: filing.date.get(..7).unwrap_or("").to_string(),
                },
            });
        }
    }
    out
}

/// Adds links the curated map doesn't already have, from other sources.
pub fn merge_edges(curated: Vec<Edge>, extra: Vec<Edge>) -> Vec<Edge> {
    let mut out = curated;
    for e in extra {
        let dup =
            out.iter().any(|k| k.other.id == e.other.id || (k.other.quote.is_some() && k.other.quote == e.other.quote));
        if !dup {
            out.push(e);
        }
    }
    sort_edges(&mut out);
    out
}

/// Adds Finnhub peers that the curated map doesn't already have.
pub fn merge(curated: Vec<Edge>, peers: &[Peer], root: &str, upstream: bool) -> Vec<Edge> {
    let extra = peers
        .iter()
        .filter(|p| (if upstream { p.supplier } else { p.customer }) && p.symbol != root)
        .map(|p| p.edge(root, upstream))
        .collect();
    merge_edges(curated, extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_map_is_consistent() {
        let g = Graph::curated();
        assert!(g.companies.len() >= 40 && g.links.len() >= 60, "{} {}", g.companies.len(), g.links.len());
        for l in &g.links {
            assert!(!l.source.trim().is_empty() && !l.what.trim().is_empty(), "{l:?}");
            assert!(l.date.len() == 7 && l.date.as_bytes()[4] == b'-', "date as YYYY-MM: {l:?}");
            assert_ne!(l.confidence, Confidence::Finnhub, "curated links can't claim to be from Finnhub");
        }
        for c in &g.companies {
            let linked = g.links.iter().any(|l| l.from == c.id || l.to == c.id);
            assert!(linked, "{} has no links", c.id);
        }
    }

    #[test]
    fn bad_maps_are_refused() {
        let base = "as_of = \"2026-01\"\n[[company]]\nid = \"A\"\nname = \"A\"\nrole = \"\"\nsector = \"chips\"\n";
        let link = |to: &str| {
            format!(
                "[[link]]\nfrom = \"A\"\nto = \"{to}\"\nwhat = \"x\"\nstrength = \"major\"\nconfidence = \"filed\"\nsource = \"s\"\ndate = \"2025-01\"\n"
            )
        };
        assert!(Graph::parse(&format!("{base}{}", link("B"))).unwrap_err().contains("unknown company B"));
        assert!(Graph::parse(&format!("{base}{}", link("A"))).unwrap_err().contains("itself"));
    }

    #[test]
    fn finds_by_ticker_listing_or_name() {
        let g = Graph::curated();
        assert_eq!(g.find("nvda").unwrap().id, "NVDA");
        assert_eq!(g.find("Anthropic").unwrap().id, "ANTHROPIC");
        assert_eq!(g.find("2330.tw").unwrap().id, "TSM");
        assert_eq!(g.find("sk hynix").unwrap().id, "SKHYNIX");
        assert!(g.find("nope").is_none());
    }

    #[test]
    fn the_ai_chain_runs_from_lab_to_optics() {
        // Anthropic ← cloud ← NVIDIA ← TSMC ← ASML ← Zeiss, as in the request.
        let g = Graph::curated();
        let rows = tree("ANTHROPIC", true, 6, &|id, up| g.edges(id, up));
        let ids: Vec<&str> = rows.iter().map(|r| r.edge.other.id.as_str()).collect();
        for id in ["AMZN", "NVDA", "TSM", "ASML", "ZEISS", "TAIPOWER"] {
            assert!(ids.contains(&id), "{id} missing from {ids:?}");
        }
        let zeiss = rows.iter().find(|r| r.edge.other.id == "ZEISS").unwrap();
        assert!(zeiss.depth >= 4, "Zeiss sits deep in the chain");
        // Each company is expanded once.
        let expanded = rows.iter().filter(|r| !r.repeat).map(|r| &r.edge.other.id).collect::<Vec<_>>();
        let unique: HashSet<_> = expanded.iter().collect();
        assert_eq!(expanded.len(), unique.len());
    }

    #[test]
    fn strongest_and_surest_come_first() {
        let up = Graph::curated().edges("NVDA", true);
        assert_eq!(up[0].other.id, "TSM", "a critical, filed link leads");
        assert!(up.windows(2).all(|w| w[0].link.strength <= w[1].link.strength));
    }

    #[test]
    fn finnhub_peers_add_only_new_names() {
        let g = Graph::curated();
        let peers = vec![
            Peer {
                symbol: "TSM".into(),
                name: "TSMC".into(),
                industry: String::new(),
                country: String::new(),
                customer: false,
                supplier: true,
            },
            Peer {
                symbol: "COHR".into(),
                name: "Coherent".into(),
                industry: "Optics".into(),
                country: "US".into(),
                customer: false,
                supplier: true,
            },
            Peer {
                symbol: "SMCI".into(),
                name: "Supermicro".into(),
                industry: String::new(),
                country: String::new(),
                customer: true,
                supplier: false,
            },
        ];
        let up = merge(g.edges("NVDA", true), &peers, "NVDA", true);
        assert_eq!(up.iter().filter(|e| e.other.id == "TSM").count(), 1, "TSMC isn't doubled");
        let cohr = up.iter().find(|e| e.other.id == "COHR").unwrap();
        assert_eq!(cohr.link.confidence, Confidence::Finnhub);
        assert_eq!(up.last().unwrap().other.id, "COHR", "unchecked data ranks last");
        assert_eq!(cohr.other.role, "Optics · US");
    }
}
