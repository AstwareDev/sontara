//! SEC EDGAR: the free, primary source for who a company depends on.
//!
//! US companies must say in their annual report (10-K, or 20-F for foreign
//! companies) when one customer is 10% or more of revenue, and when they
//! rely on a single or limited source for something important. This
//! module reads the company's latest annual report and pulls out exactly
//! those sentences, word for word, so the screen can quote them.
//!
//! Three requests, all free and keyless:
//! 1. sec.gov/files/company_tickers.json   ticker → CIK number (once per run)
//! 2. data.sec.gov/submissions/CIK….json   the company's filing list
//! 3. the latest 10-K / 20-F / 40-F document itself
//!
//! The SEC asks every program to identify itself. Sontara sends its name
//! and a contact: the maintainer's public GitHub address by default, or
//! the one set with the `sec` command (or `SONTARA_SEC_CONTACT`).

use std::collections::HashMap;
use std::time::Duration;

use serde::Deserialize;
use tokio::sync::OnceCell;

use super::keycheck::network;
use crate::supply::Graph;

const DOC_TIMEOUT: Duration = Duration::from_secs(45);
/// Annual reports are a few MB; anything far bigger is not worth reading.
const MAX_DOC_BYTES: usize = 25 * 1024 * 1024;

/// The quotable parts of one annual report.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Filing {
    pub form: String,
    /// YYYY-MM-DD.
    pub date: String,
    pub url: String,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum FindingKind {
    /// A customer's share of revenue ("Customer A accounted for 12%").
    Customer,
    /// Reliance on a single or limited source of supply.
    Supplier,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Finding {
    pub kind: FindingKind,
    /// The sentence, word for word.
    pub text: String,
    /// Companies from the curated map named in it (their keys).
    pub names: Vec<String>,
    /// Other companies it names by their legal name ("Hon Hai Precision
    /// Industry Co., Ltd."), which the curated map doesn't have.
    pub others: Vec<String>,
}

/// Used when no `sec` contact is set.
const DEFAULT_CONTACT: &str = "202496087+AstwareDev@users.noreply.github.com";

fn user_agent(contact: &str) -> String {
    let contact = contact.trim();
    if contact.is_empty() {
        // The app's own contact: the maintainer's public GitHub address, so
        // the SEC knows which program is asking. `sec` overrides it.
        format!("Sontara/{} {DEFAULT_CONTACT}", env!("CARGO_PKG_VERSION"))
    } else {
        format!("Sontara/{} {contact}", env!("CARGO_PKG_VERSION"))
    }
}

pub(crate) async fn get(client: &reqwest::Client, url: &str, contact: &str) -> Result<String, String> {
    let resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, user_agent(contact))
        .timeout(DOC_TIMEOUT)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => {}
        403 => {
            let body = resp.text().await.unwrap_or_default();
            return Err(refusal(&body, url));
        }
        404 => return Err("The SEC has no such filing.".into()),
        429 => return Err("The SEC asked Sontara to slow down; trying again later.".into()),
        c => return Err(format!("SEC error {c}.")),
    }
    let bytes = resp.bytes().await.map_err(network)?;
    if bytes.len() > MAX_DOC_BYTES {
        return Err("The filing is too large to read here.".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Why the SEC said no, in plain words. Its refusal page names the reason.
fn refusal(body: &str, url: &str) -> String {
    let host = url.split('/').nth(2).unwrap_or("sec.gov");
    if body.contains("Undeclared Automated Tool") {
        format!("{host} wants a contact for programs. Try your own email: sec you@example.com")
    } else if body.contains("Request Rate Threshold") {
        format!("{host} says too many requests from this network; trying again later.")
    } else {
        format!("{host} refused this network (403). Home connections usually work; some cloud servers are blocked.")
    }
}

#[derive(Deserialize)]
struct TickerRow {
    cik_str: u64,
    ticker: String,
}

static CIKS: OnceCell<HashMap<String, u64>> = OnceCell::const_new();

pub fn parse_tickers(text: &str) -> Result<HashMap<String, u64>, String> {
    let rows: HashMap<String, TickerRow> =
        serde_json::from_str(text).map_err(|_| "The SEC's ticker list couldn't be read.")?;
    Ok(rows.into_values().map(|r| (r.ticker.to_ascii_uppercase(), r.cik_str)).collect())
}

pub(crate) async fn cik(client: &reqwest::Client, ticker: &str, contact: &str) -> Result<u64, String> {
    let map = CIKS
        .get_or_try_init(|| async {
            parse_tickers(&get(client, "https://www.sec.gov/files/company_tickers.json", contact).await?)
        })
        .await?;
    // EDGAR writes class shares with a dash (BRK-B).
    let key = ticker.to_ascii_uppercase().replace('.', "-");
    map.get(&key).copied().ok_or_else(|| format!("{ticker} doesn't file with the SEC."))
}

#[derive(Deserialize)]
struct Submissions {
    filings: Filings,
}
#[derive(Deserialize)]
struct Filings {
    recent: Recent,
}
#[derive(Deserialize)]
struct Recent {
    form: Vec<String>,
    #[serde(rename = "accessionNumber")]
    accession: Vec<String>,
    #[serde(rename = "primaryDocument")]
    document: Vec<String>,
    #[serde(rename = "filingDate")]
    date: Vec<String>,
}

/// The newest annual report in a filing list: (form, date, document URL).
pub fn latest_annual(cik: u64, text: &str) -> Result<(String, String, String), String> {
    let s: Submissions = serde_json::from_str(text).map_err(|_| "The SEC's filing list couldn't be read.")?;
    let r = s.filings.recent;
    // The list is newest first. Amendments (10-K/A) are usually partial, so skip them.
    for i in 0..r.form.len() {
        let form = &r.form[i];
        if matches!(form.as_str(), "10-K" | "20-F" | "40-F") {
            let (Some(acc), Some(doc), Some(date)) = (r.accession.get(i), r.document.get(i), r.date.get(i)) else {
                continue;
            };
            let url = format!("https://www.sec.gov/Archives/edgar/data/{cik}/{}/{doc}", acc.replace('-', ""));
            return Ok((form.clone(), date.clone(), url));
        }
    }
    Err("No annual report in the SEC's recent filings.".into())
}

pub async fn fetch(client: &reqwest::Client, ticker: &str, contact: &str) -> Result<Filing, String> {
    let cik = cik(client, ticker, contact).await?;
    let list = get(client, &format!("https://data.sec.gov/submissions/CIK{cik:010}.json"), contact).await?;
    let (form, date, url) = latest_annual(cik, &list)?;
    let doc = get(client, &url, contact).await?;
    let text = tokio::task::spawn_blocking(move || plain_text(&doc)).await.map_err(|e| e.to_string())?;
    let findings = extract(&text, ticker);
    Ok(Filing { form, date, url, findings })
}

/// HTML (including inline XBRL) to plain text: tags dropped, common
/// entities decoded, runs of whitespace squeezed to one space.
pub fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 3);
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after = &rest[lt..];
        // Skip whole <script> and <style> blocks, and the hidden XBRL header.
        let lower: String = after.chars().take(12).collect::<String>().to_ascii_lowercase();
        let skip_to = ["<script", "<style", "<ix:header"].iter().find(|t| lower.starts_with(*t)).and_then(|t| {
            let close = format!("</{}", &t[1..]);
            after.to_ascii_lowercase().find(&close).map(|i| i + close.len())
        });
        let from = skip_to.unwrap_or(0);
        match after[from..].find('>') {
            Some(gt) => {
                out.push(' ');
                rest = &after[from + gt + 1..];
            }
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    let decoded = decode_entities(&out);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let end = tail.find(';').filter(|i| *i <= 10);
        let decoded = end.and_then(|e| {
            let name = &tail[1..e];
            let ch = match name {
                "nbsp" => Some(' '),
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "rsquo" | "lsquo" => Some('\''),
                "ldquo" | "rdquo" => Some('"'),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                _ if name.starts_with("#x") || name.starts_with("#X") => {
                    u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32)
                }
                _ if name.starts_with('#') => name[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            ch.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(if c == '\u{a0}' { ' ' } else { c });
                rest = &tail[e + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Splits on sentence ends: ". " followed by a capital, "; " or "? ".
pub(crate) fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i + 2 < b.len() {
        let end = b[i] == b'.' && b[i + 1] == b' ' && b[i + 2].is_ascii_uppercase()
            // "Inc. Apple" or "U.S. Customers": don't split after short abbreviations.
            && !text[start..i].rsplit(' ').next().is_some_and(|w| w.len() <= 3 && w.chars().next().is_some_and(|c| c.is_ascii_uppercase()));
        if end {
            out.push(text[start..=i].trim());
            start = i + 2;
        }
        i += 1;
    }
    out.push(text[start..].trim());
    out
}

const SUPPLY_WORDS: [&str; 8] = [
    "sole source",
    "sole-source",
    "single source",
    "single-source",
    "sole supplier",
    "single supplier",
    "limited number of suppliers",
    "limited number of third-party",
];

fn is_customer_concentration(lower: &str) -> bool {
    lower.contains('%')
        && lower.contains("customer")
        && (lower.contains("revenue") || lower.contains("net sales") || lower.contains("total sales"))
        && (lower.contains("accounted for") || lower.contains("represented") || lower.contains("comprised"))
}

fn is_supply_reliance(lower: &str) -> bool {
    SUPPLY_WORDS.iter().any(|w| lower.contains(w))
}

/// Words that mark a sentence about where things come from. Such a
/// sentence only counts when it names a company.
const SOURCING_WORDS: [&str; 12] = [
    "supplier",
    "vendor",
    "contract manufactur",
    "foundr",
    "manufactured by",
    "manufacture our",
    "assemble",
    "assembly",
    "outsourc",
    "we purchase",
    "we rely on",
    "we depend on",
];

fn is_sourcing(lower: &str) -> bool {
    SOURCING_WORDS.iter().any(|w| lower.contains(w))
}

/// Endings of legal company names in filings.
const SUFFIXES: [&str; 16] = [
    "Inc.",
    "Inc",
    "Incorporated",
    "Corporation",
    "Corp.",
    "Company",
    "Co.",
    "Co.,",
    "Ltd.",
    "Ltd",
    "Limited",
    "LLC",
    "plc",
    "N.V.",
    "AG",
    "S.A.",
];

/// Words that start a name but aren't part of one.
const NOT_NAMES: [&str; 8] = ["The", "Our", "We", "Such", "These", "Certain", "Other", "In"];

/// Legal company names in a sentence: up to five capitalised words ending
/// in a suffix like "Inc." or "Co., Ltd.".
pub fn legal_names(sentence: &str) -> Vec<String> {
    let words: Vec<&str> = sentence.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i].trim_end_matches([',', ';', ')', ':']);
        let w =
            if w.ends_with("Inc.") || w.ends_with("Ltd.") || w.ends_with("Co.") { w } else { w.trim_end_matches('.') };
        if i > 0 && SUFFIXES.contains(&w) {
            // Walk back over capitalised words (and "&", "of", "and").
            let mut start = i;
            while start > 0 && i - start < 6 {
                let prev = words[start - 1].trim_start_matches('(');
                let joins = matches!(prev, "&" | "of" | "and");
                let capital = prev.chars().next().is_some_and(|c| c.is_uppercase() || c.is_ascii_digit());
                let ends_clause = prev.ends_with('.') && !prev.ends_with("Co.") || prev.ends_with(';');
                if !(capital || joins) || ends_clause {
                    break;
                }
                start -= 1;
            }
            while start < i && matches!(words[start], "&" | "of" | "and") {
                start += 1;
            }
            while start < i && NOT_NAMES.contains(&words[start]) {
                start += 1;
            }
            // "Co., Ltd." ends the name one word later.
            let mut end = i;
            if w == "Co." && words.get(i + 1).is_some_and(|n| n.trim_end_matches([',', ';', ')']).starts_with("Ltd")) {
                end = i + 1;
            }
            if start < i {
                let name = words[start..=end]
                    .join(" ")
                    .trim_start_matches('(')
                    .trim_end_matches([',', ';', ')', ':'])
                    .to_string();
                if !out.contains(&name) {
                    out.push(name);
                }
            }
            i = end + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// The sentences that say who the company depends on, word for word, with
/// the companies they name. Kept: customer revenue shares, sole or limited
/// sources, and any sentence about suppliers, manufacturing or customers
/// that names a company. At most 30, the most useful first.
pub fn extract(text: &str, own_ticker: &str) -> Vec<Finding> {
    let graph = Graph::curated();
    let own = graph.find(own_ticker);
    let own_terms: Vec<&str> = own.map(|c| c.terms()).unwrap_or_default();
    let own_id = own.map(|c| c.id.clone());
    let mut found: Vec<Finding> = Vec::new();
    for s in sentences(text) {
        if s.len() < 40 || s.len() > 700 || found.iter().any(|f| f.text == s) {
            continue;
        }
        let lower = s.to_lowercase();
        let concentration = is_customer_concentration(&lower);
        let reliance = is_supply_reliance(&lower);
        let sourcing = is_sourcing(&lower);
        // Sentences about rivals name companies too, but they aren't links.
        let rivals = lower.contains("compet");
        let sourcing = sourcing && !rivals;
        let customer_talk = lower.contains("customer") && !rivals;
        if !(concentration || reliance || sourcing || customer_talk) {
            continue;
        }
        let names: Vec<String> = graph
            .companies
            .iter()
            .filter(|c| Some(&c.id) != own_id.as_ref())
            .filter(|c| c.terms().iter().any(|t| mentions(s, t)))
            .map(|c| c.id.clone())
            .collect();
        // Legal names the curated map doesn't already cover, and not the filer itself.
        let others: Vec<String> = legal_names(s)
            .into_iter()
            .filter(|n| !own_terms.iter().any(|t| n.contains(t)))
            .filter(|n| !graph.companies.iter().any(|c| c.terms().iter().any(|t| n.contains(t))))
            .collect();
        let named = !names.is_empty() || !others.is_empty();
        let kind = if concentration {
            FindingKind::Customer
        } else if reliance || (sourcing && named) {
            FindingKind::Supplier
        } else if customer_talk && named {
            FindingKind::Customer
        } else {
            continue;
        };
        found.push(Finding { kind, text: s.to_string(), names, others });
    }
    // Customer shares first, then sentences that name companies, then the rest.
    found.sort_by_key(|f| {
        let named = !f.names.is_empty() || !f.others.is_empty();
        (!(f.kind == FindingKind::Customer && f.text.contains('%')), !named)
    });
    found.truncate(30);
    found
}

/// Whole-word, case-sensitive: "Intel" matches "Intel's" but not "intelligence".
fn mentions(text: &str, term: &str) -> bool {
    let mut from = 0;
    while let Some(i) = text[from..].find(term) {
        let at = from + i;
        let before = text[..at].chars().next_back();
        let after = text[at + term.len()..].chars().next();
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        if edge(before) && edge(after) {
            return true;
        }
        from = at + term.len();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html_and_xbrl() {
        let html = r#"<html><head><style>p{x:1}</style></head><body><ix:header><ix:hidden>junk</ix:hidden></ix:header>
            <p>Sales&#160;to <b>Customer&nbsp;A</b> were 12% &amp; rising&#8217;s.</p><script>alert(1)</script></body></html>"#;
        assert_eq!(plain_text(html), "Sales to Customer A were 12% & rising’s.");
    }

    #[test]
    fn pulls_out_concentration_and_sole_sources() {
        let text = "We had a good year. Sales to one direct customer, Customer A, accounted for 12% of total revenue for fiscal year 2025. \
            We utilize foundries, such as Taiwan Semiconductor Manufacturing Company Limited and Samsung Electronics, to produce our chips, and we rely on a limited number of suppliers for memory. \
            Our artificial intelligence products help customers do many things with revenue. \
            We depend on Microsoft for 62% of our revenue, and Microsoft accounted for 62% of revenue from customers in 2024. \
            Intelligence is great and our sole source of joy is a sole source of pride that runs long.";
        let f = extract(text, "NVDA");
        assert_eq!(f.len(), 4, "{f:#?}");
        assert_eq!(f[0].kind, FindingKind::Customer);
        assert!(f.iter().any(|x| x.names == ["MSFT"] && x.kind == FindingKind::Customer));
        let supply = f.iter().find(|x| x.kind == FindingKind::Supplier && !x.names.is_empty()).unwrap();
        assert!(supply.names.contains(&"TSM".to_string()) && supply.names.contains(&"SAMSUNG".to_string()));
        // "Intelligence" isn't Intel, and NVIDIA doesn't count itself.
        assert!(f.iter().all(|x| !x.names.contains(&"INTC".to_string())));
    }

    #[test]
    fn finds_the_latest_annual_report() {
        let list = r#"{"cik":"1045810","filings":{"recent":{
            "form":["8-K","10-K/A","10-K","10-Q"],
            "accessionNumber":["0001-25-1","0001-25-2","0001045810-25-000023","0001-24-9"],
            "primaryDocument":["a.htm","b.htm","nvda-20250126.htm","q.htm"],
            "filingDate":["2025-05-28","2025-03-01","2025-02-26","2024-11-20"]}}}"#;
        let (form, date, url) = latest_annual(1045810, list).unwrap();
        assert_eq!((form.as_str(), date.as_str()), ("10-K", "2025-02-26"));
        assert_eq!(url, "https://www.sec.gov/Archives/edgar/data/1045810/000104581025000023/nvda-20250126.htm");
    }

    #[test]
    fn finds_legal_names() {
        let s = "We purchase panels from Acme Display Co., Ltd. and Widget Holdings, Inc., and the Company relies on Foo & Bar Corporation (\"Foo\").";
        assert_eq!(legal_names(s), ["Acme Display Co., Ltd.", "Widget Holdings, Inc.", "Foo & Bar Corporation"]);
        assert!(legal_names("Our products are sold worldwide by the Company.").is_empty());
    }

    #[test]
    fn names_any_supplier_in_sourcing_sentences() {
        let text = "Our iPhones are assembled by Hon Hai Precision Industry Co., Ltd. and Zeta Assembly Corporation in Asia. \
            We compete with Intel Corporation and Qualcomm Incorporated in many markets around the world. \
            Sales to our customers are made through many channels around the world every single day.";
        let f = extract(text, "AAPL");
        assert_eq!(f.len(), 1, "{f:#?}");
        assert_eq!(f[0].kind, FindingKind::Supplier);
        assert_eq!(f[0].names, ["FOXCONN"]);
        assert_eq!(f[0].others, ["Zeta Assembly Corporation"]);
    }

    #[test]
    fn explains_refusals() {
        let url = "https://data.sec.gov/submissions/CIK0001045810.json";
        assert!(refusal("Your Request Originates from an Undeclared Automated Tool", url).contains("sec you@"));
        assert!(refusal("<h1>Access Denied</h1>", url).starts_with("data.sec.gov refused this network"));
    }

    #[test]
    fn reads_the_ticker_list() {
        let m = parse_tickers(r#"{"0":{"cik_str":1045810,"ticker":"NVDA","title":"NVIDIA CORP"},"1":{"cik_str":1067983,"ticker":"BRK-B","title":"x"}}"#).unwrap();
        assert_eq!(m["NVDA"], 1045810);
        assert_eq!(m["BRK-B"], 1067983);
    }
}
