//! Armstat, Armenia's statistics committee, through ArmStatBank's PxWeb
//! interface (statbank.armstat.am/api/v1/en).
//!
//! A PxWeb table is asked what it holds first (its variables and their
//! values), then asked for a slice of itself. Values are picked by the
//! words they carry, not by position, so a table that reorders its values
//! still gives the right figures, and one that renames them is reported.

use serde_json::{Value, json};

use super::{Point, Series, stat};
use crate::data::keycheck::network;

const BASE: &str = "https://statbank.armstat.am/api/v1/en/ArmStatBank";
const SOURCE: &str = "Armstat";

/// Which values of one variable to ask for.
pub enum Pick {
    /// The last n, which for years is the most recent n.
    Latest(usize),
    /// The one whose text contains these words (any case).
    Text(&'static str),
}

pub struct Variable {
    pub code: String,
    pub values: Vec<String>,
    pub texts: Vec<String>,
}

pub fn parse_meta(body: &str) -> Result<Vec<Variable>, String> {
    let v: Value =
        serde_json::from_str(body).map_err(|_| "sent something that isn't a table description".to_string())?;
    let vars = v["variables"].as_array().ok_or("sent a table with no variables")?;
    let strings = |x: &Value| -> Vec<String> {
        x.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default()
    };
    Ok(vars
        .iter()
        .filter_map(|x| {
            Some(Variable {
                code: x["code"].as_str()?.to_string(),
                values: strings(&x["values"]),
                texts: strings(&x["valueTexts"]),
            })
        })
        .collect())
}

/// The query body: the picked values of the named variables, everything of the rest.
pub fn query(vars: &[Variable], picks: &[(&str, Pick)]) -> Result<Value, String> {
    let mut out = Vec::new();
    for var in vars {
        let chosen: Vec<String> = match picks.iter().find(|(c, _)| *c == var.code) {
            None => var.values.clone(),
            Some((_, Pick::Latest(n))) => var.values[var.values.len().saturating_sub(*n)..].to_vec(),
            Some((_, Pick::Text(words))) => {
                let want = words.to_lowercase();
                let at = var
                    .texts
                    .iter()
                    .position(|t| t.to_lowercase().contains(&want))
                    .ok_or_else(|| format!("its \"{}\" no longer has a value like \"{words}\"", var.code))?;
                vec![var.values.get(at).cloned().ok_or("sent values and names that don't match")?]
            }
        };
        out.push(json!({"code": var.code, "selection": {"filter": "item", "values": chosen}}));
    }
    Ok(json!({"query": out, "response": {"format": "json-stat2"}}))
}

async fn table(client: &reqwest::Client, path: &str, picks: &[(&str, Pick)]) -> Result<stat::Cube, String> {
    let url = format!("{BASE}/{path}");
    let resp = client.get(&url).send().await.map_err(network)?;
    if !resp.status().is_success() {
        return Err(format!("answered with error {}", resp.status().as_u16()));
    }
    let meta = parse_meta(&resp.text().await.map_err(network)?)?;
    let body = query(&meta, picks)?;
    let resp = client.post(&url).json(&body).send().await.map_err(network)?;
    if !resp.status().is_success() {
        return Err(format!("answered with error {}", resp.status().as_u16()));
    }
    stat::parse(&resp.text().await.map_err(network)?)
}

fn month_number(name: &str) -> Option<u32> {
    const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let lower = name.trim().to_lowercase();
    M.iter().position(|m| lower.starts_with(m)).map(|i| i as u32 + 1)
}

/// A (years, months) cube as a monthly series, oldest first.
pub fn monthly(cube: &stat::Cube, label: &str) -> Series {
    let (Some(y), Some(m)) = (cube.dim("years"), cube.dim("months")) else { return Series::default() };
    let mut points: Vec<Point> = cube
        .cells()
        .into_iter()
        .filter_map(|c| {
            let year: u32 = c.labels[y].trim().parse().ok()?;
            let month = month_number(c.labels[m])?;
            Some(Point { period: format!("{year}-{month:02}"), value: c.value })
        })
        .collect();
    points.sort_by(|a, b| a.period.cmp(&b.period));
    points.dedup_by(|a, b| a.period == b.period);
    Series { label: label.into(), unit: "%".into(), source: SOURCE.into(), points }
}

/// Armstat publishes "compared with a year ago" as an index (104.5 means
/// 4.5% up) in some tables and as a percentage change in others. If the
/// figures sit around 100 they are an index; take the 100 off.
pub fn as_change(mut s: Series) -> Series {
    let mut abs: Vec<f64> = s.points.iter().map(|p| p.value.abs()).collect();
    abs.sort_by(f64::total_cmp);
    if abs.get(abs.len() / 2).is_some_and(|m| *m > 50.0) {
        for p in &mut s.points {
            p.value = (p.value - 100.0).clamp(-100.0, 1000.0);
            p.value = (p.value * 10.0).round() / 10.0;
        }
    }
    s
}

pub async fn fetch(client: &reqwest::Client) -> Result<(Vec<Series>, Vec<String>), String> {
    let (prices, activity) = tokio::join!(
        table(
            client,
            "1 Econnomy and finance/12 Consumer Prices/1.2.1 Monthly indicators/EF-cpi-mi3.px",
            &[("years", Pick::Latest(3)), ("period", Pick::Text("each month"))],
        ),
        table(
            client,
            "1 Econnomy and finance/15 National Accounts/EF-NA-01.px",
            &[("years", Pick::Latest(3)), ("indicators", Pick::Text("to the same month of previous year"))],
        ),
    );
    let mut series = Vec::new();
    let mut problems = Vec::new();
    for (label, got) in [("Consumer prices, year on year", prices), ("Economic activity, year on year", activity)] {
        match got {
            Ok(cube) => {
                let s = as_change(monthly(&cube, label));
                if s.points.is_empty() {
                    problems.push(format!("Armstat ({label}): no figures"));
                } else {
                    series.push(s);
                }
            }
            Err(e) => problems.push(format!("Armstat ({label}): {e}")),
        }
    }
    if series.is_empty() {
        return Err(problems.join(" "));
    }
    Ok((series, problems))
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = r#"{"title":"CPI","variables":[
      {"code":"months","text":"months","values":["0","1"],"valueTexts":["January","February"]},
      {"code":"years","text":"years","values":["0","1","2","3"],"valueTexts":["2023","2024","2025","2026"]},
      {"code":"period","text":"period","values":["0","1"],"valueTexts":["Cumulative to the same period of previous year"," Each month current year to similar month previous year"]}]}"#;

    #[test]
    fn picks_values_by_their_words() {
        let vars = parse_meta(META).unwrap();
        let q = query(&vars, &[("years", Pick::Latest(2)), ("period", Pick::Text("each month"))]).unwrap();
        let sel = |code: &str| {
            let item = q["query"].as_array().unwrap().iter().find(|v| v["code"] == code).unwrap();
            item["selection"]["values"].clone()
        };
        assert_eq!(sel("years"), json!(["2", "3"]));
        assert_eq!(sel("period"), json!(["1"]));
        assert_eq!(sel("months"), json!(["0", "1"]), "what isn't picked is all of it");
        assert_eq!(q["response"]["format"], "json-stat2");
    }

    #[test]
    fn a_renamed_value_is_reported_not_guessed() {
        let vars = parse_meta(META).unwrap();
        let e = query(&vars, &[("period", Pick::Text("quarterly"))]).err().unwrap();
        assert!(e.contains("quarterly"), "{e}");
    }

    #[test]
    fn index_figures_become_changes() {
        let body = r#"{"id":["years","months"],"size":[1,2],
          "dimension":{"years":{"category":{"index":["0"],"label":{"0":"2025"}}},
                       "months":{"category":{"index":["0","1"],"label":{"0":"January","1":"February"}}}},
          "value":[104.5,103.9]}"#;
        let s = as_change(monthly(&stat::parse(body).unwrap(), "x"));
        assert_eq!(s.points[0].period, "2025-01");
        assert_eq!(s.points[0].value, 4.5);
        assert_eq!(s.points[1].value, 3.9);
        // Already a change: left alone.
        let body = body.replace("104.5", "4.5").replace("103.9", "3.9");
        let s = as_change(monthly(&stat::parse(&body).unwrap(), "x"));
        assert_eq!(s.points[1].value, 3.9);
    }
}
