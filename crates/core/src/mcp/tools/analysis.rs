//! Macro analysis: comparing two measures across countries, and the heatmap.

use serde_json::{Value, json};

use super::{Answer, Env, int_of, tool};
use crate::econ::{self, Gauge, Report, compare};

const GAUGES: [&str; 6] = ["growth", "inflation", "jobs", "income", "debt", "balance"];

pub(super) fn definitions() -> Vec<Value> {
    vec![tool(
        "compare_macro",
        "Compare countries on two measures",
        "Puts every country's latest figures for two measures side by side, as the desktop app's Compare page does. \
`scatter` (default) gives the correlation r, the slope of the best-fit line, how many countries it covers, and which ones sit furthest above and below the line (income per person is compared on a log scale); \
`country` adds one country's figures against the line. `heatmap` lists countries with all six measures and where each stands among the rest. \
Measures: growth, inflation, jobs (unemployment), income (per person), debt (public, % of GDP), balance (current account, % of GDP). Latest World Bank figures: the year differs by country. Correlation is not causation.",
        json!({
            "view": {"type": "string", "enum": ["scatter", "heatmap"], "default": "scatter"},
            "x": {"type": "string", "enum": GAUGES, "default": "income", "description": "The measure across (scatter)."},
            "y": {"type": "string", "enum": GAUGES, "default": "growth", "description": "The measure up (scatter)."},
            "country": {"type": "string", "description": "A country to point out: a name or two-letter code, e.g. \"Armenia\" or \"AM\"."},
            "sort": {"type": "string", "enum": GAUGES, "default": "income", "description": "The measure the heatmap is sorted by, highest first."},
            "limit": {"type": "integer", "minimum": 1, "maximum": 70, "default": 20, "description": "Countries listed in the heatmap, and outliers per side (up to 10) in the scatter."}
        }),
        &[],
    )]
}

fn gauge_arg(a: &Value, key: &str, default: Gauge) -> Result<Gauge, String> {
    match a[key].as_str() {
        None => Ok(default),
        Some(s) => Gauge::parse(s).ok_or_else(|| format!("`{key}` must be one of {}, not `{s}`", GAUGES.join(", "))),
    }
}

/// A country by two-letter code, or by (part of) its name.
fn find_nation<'a>(r: &'a Report, q: &str) -> Option<&'a econ::Nation> {
    let q = q.trim();
    r.nations.iter().find(|n| n.code.eq_ignore_ascii_case(q) || n.name.eq_ignore_ascii_case(q)).or_else(|| {
        (q.len() >= 3).then(|| r.nations.iter().find(|n| n.name.to_lowercase().contains(&q.to_lowercase()))).flatten()
    })
}

fn label(g: Gauge) -> String {
    format!("{} ({}{})", g.name(), g.unit(), if g == Gauge::Income { ", log scale" } else { "" })
}

fn fig(g: Gauge, v: f64) -> String {
    econ::number(v, g.unit())
}

impl Env {
    pub(super) async fn compare_macro(&self, a: &Value) -> Result<Answer, String> {
        let view = a["view"].as_str().unwrap_or("scatter");
        if !["scatter", "heatmap"].contains(&view) {
            return Err(format!("`view` must be scatter or heatmap, not `{view}`"));
        }
        let x = gauge_arg(a, "x", Gauge::Income)?;
        let y = gauge_arg(a, "y", Gauge::Growth)?;
        let sort = gauge_arg(a, "sort", Gauge::Income)?;
        let limit = int_of(a, "limit", 20, 1, 70)? as usize;
        let country = a["country"].as_str().map(str::trim).filter(|s| !s.is_empty());
        if view == "scatter" && x == y {
            return Err("`x` and `y` must be two different measures".into());
        }
        let report = self.econ_report().await?;
        if let Some(c) = country
            && find_nation(&report, c).is_none()
        {
            return Err(format!(
                "no country called \"{c}\" among the {} in the World Bank figures",
                report.nations.len()
            ));
        }
        Ok(if view == "heatmap" {
            heatmap_answer(&report, sort, limit)
        } else {
            scatter_answer(&report, x, y, country, limit.min(10))
        })
    }
}

fn scatter_answer(report: &Report, x: Gauge, y: Gauge, country: Option<&str>, outliers: usize) -> Answer {
    let c = compare::compare(report, x, y);
    let mut t = format!(
        "{} against {}: {} countries have both latest figures (the year differs by country).\n",
        label(y),
        label(x),
        c.dots.len()
    );
    let Some(f) = c.fit else {
        t.push_str("Too few countries, or no spread in one measure, to draw a line.\n");
        return Answer::new(t, json!({"x": x.word(), "y": y.word(), "countries": c.dots.len(), "fit": null}));
    };
    let step = if x == Gauge::Income {
        "per tenfold of income".to_string()
    } else {
        format!("per 1-point rise in {}", x.name().to_lowercase())
    };
    t.push_str(&format!(
        "Correlation r = {:+.2} ({}), R² = {:.2}. Best-fit line: {} {:+.2}{} {step}.\n",
        f.r,
        compare::describe(f.r),
        f.r_squared,
        y.name().to_lowercase(),
        f.slope,
        if y == Gauge::Income { " log10 steps" } else { "" }
    ));
    let (above, below) = c.outliers(outliers);
    let line = |d: &compare::Dot, r: f64| {
        let p = c.predicted(d.x).map_or_else(String::new, |p| format!(", line says {}", fig(y, p)));
        let off = if y == Gauge::Income { format!("{r:.1}x the line") } else { format!("{:+.1} from the line", r) };
        format!("- {} ({}: {}, {}: {}{p}; {off})\n", d.name, x.name(), fig(x, d.x), y.name(), fig(y, d.y))
    };
    t.push_str("\nFurthest above the line (more than the other measure predicts):\n");
    for (d, r) in &above {
        t.push_str(&line(d, *r));
    }
    t.push_str("\nFurthest below the line:\n");
    for (d, r) in &below {
        t.push_str(&line(d, *r));
    }
    let mut mark = Value::Null;
    if let Some(n) = country.and_then(|q| find_nation(report, q))
        && let Some(d) = c.dots.iter().find(|d| d.code == n.code)
    {
        // Ranked among the countries drawn (those with both figures), 1 for the highest.
        let rank = |g: Gauge, v: f64| c.dots.iter().filter(|o| (if g == x { o.x } else { o.y }) > v).count() + 1;
        let pred = c.predicted(d.x);
        let res = c.residual(d);
        t.push_str(&format!(
            "\n{}: {} {} (rank {} of {}), {} {} (rank {} of {})",
            d.name,
            x.name(),
            fig(x, d.x),
            rank(x, d.x),
            c.dots.len(),
            y.name(),
            fig(y, d.y),
            rank(y, d.y),
            c.dots.len()
        ));
        if let Some(p) = pred {
            t.push_str(&format!("; the line predicts {} for its {}", fig(y, p), x.name().to_lowercase()));
        }
        t.push_str(".\n");
        mark = json!({"code": d.code, "name": d.name, "x": d.x, "y": d.y, "x_period": d.x_period, "y_period": d.y_period,
            "x_rank": rank(x, d.x), "y_rank": rank(y, d.y), "predicted_y": pred, "residual": res});
    } else if let Some(q) = country {
        t.push_str(&format!("\n{q}: no figure for both measures.\n"));
    }
    t.push_str("\nSource: World Bank, latest year each country has. A correlation across countries says nothing about cause.\n");
    let dot =
        |(d, r): &(&compare::Dot, f64)| json!({"code": d.code, "name": d.name, "x": d.x, "y": d.y, "residual": r});
    let data = json!({
        "view": "scatter", "x": x.word(), "y": y.word(), "countries": c.dots.len(), "log_x": x == Gauge::Income, "log_y": y == Gauge::Income,
        "fit": f, "fit_strength": compare::describe(f.r),
        "above_line": above.iter().map(dot).collect::<Vec<_>>(),
        "below_line": below.iter().map(dot).collect::<Vec<_>>(),
        "country": mark,
        "dots": c.dots.iter().map(|d| json!({"code": d.code, "name": d.name, "x": d.x, "y": d.y})).collect::<Vec<_>>(),
    });
    Answer::new(t, data)
}

fn heatmap_answer(report: &Report, sort: Gauge, limit: usize) -> Answer {
    let rows = compare::heatmap(report, sort, limit);
    let mut t = format!(
        "{} countries with at least four of the six measures, highest {} first.\n",
        rows.len(),
        sort.name().to_lowercase()
    );
    t.push_str("Each figure: value, then ▲ if it is among the best fifth of countries on that measure, ▼ if among the worst fifth (none for inflation).\n\n");
    for r in &rows {
        let cells: Vec<String> = Gauge::ALL
            .iter()
            .enumerate()
            .map(|(i, g)| match r.values[i] {
                None => format!("{} –", g.word()),
                Some(v) => {
                    let mark = match r.scores[i] {
                        Some(s) if s >= 80.0 => "▲",
                        Some(s) if s <= 20.0 => "▼",
                        _ => "",
                    };
                    format!("{} {}{mark}", g.word(), fig(*g, v))
                }
            })
            .collect();
        t.push_str(&format!("- {}: {}\n", r.name, cells.join(" · ")));
    }
    t.push_str("\nSource: World Bank, latest year each country has.\n");
    let data = json!({
        "view": "heatmap", "sorted_by": sort.word(),
        "measures": Gauge::ALL.iter().map(|g| json!({"key": g.word(), "name": g.name(), "unit": g.unit(), "higher_is_better": g.higher_is_better()})).collect::<Vec<_>>(),
        "countries": rows,
    });
    Answer::new(t, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scatter_reports_r_slope_and_outliers() {
        let r = econ::sample();
        let a = scatter_answer(&r, Gauge::Income, Gauge::Growth, Some("Armenia"), 3);
        assert!(a.text.contains("Correlation r ="), "{}", a.text);
        assert!(a.text.contains("Furthest above the line"));
        assert!(a.text.contains("Furthest below the line"));
        let d = a.data.unwrap();
        assert_eq!(d["x"], "income");
        assert!(d["log_x"].as_bool().unwrap());
        assert!(d["fit"]["r"].is_number());
        assert!(d["dots"].as_array().unwrap().len() >= 10);
        assert!(d["above_line"].as_array().unwrap().len() <= 3);
    }

    #[test]
    fn a_country_is_placed_against_the_line() {
        let r = econ::sample();
        let first = r.nations[0].name.clone();
        let a = scatter_answer(&r, Gauge::Debt, Gauge::Growth, Some(&first), 2);
        let d = a.data.unwrap();
        if !d["country"].is_null() {
            assert_eq!(d["country"]["name"], first.as_str());
            assert!(d["country"]["x_rank"].as_u64().unwrap() >= 1);
        }
        let missing = scatter_answer(&r, Gauge::Debt, Gauge::Growth, Some("Atlantis"), 2);
        assert!(missing.text.contains("Atlantis: no figure"));
        // A country's rank is among the countries compared, so it never exceeds their number.
        if !d["country"].is_null() {
            assert!(d["country"]["x_rank"].as_u64() <= d["countries"].as_u64());
            assert!(d["country"]["y_rank"].as_u64() <= d["countries"].as_u64());
        }
    }

    #[test]
    fn the_heatmap_lists_countries_with_scores() {
        let r = econ::sample();
        let a = heatmap_answer(&r, Gauge::Growth, 5);
        assert!(a.text.contains("highest growth first"), "{}", a.text);
        let d = a.data.unwrap();
        assert!(d["countries"].as_array().unwrap().len() <= 5);
        assert_eq!(d["measures"].as_array().unwrap().len(), 6);
        assert_eq!(d["sorted_by"], "growth");
    }

    #[test]
    fn countries_are_found_by_code_or_part_of_a_name() {
        let r = econ::sample();
        let n = &r.nations[0];
        assert!(find_nation(&r, &n.code.to_lowercase()).is_some());
        assert!(find_nation(&r, &n.name).is_some());
        assert!(find_nation(&r, "zz").is_none());
    }

    #[tokio::test]
    async fn bad_arguments_fail_before_any_network_call() {
        let env = Env::offline();
        assert!(env.compare_macro(&json!({"view": "pie"})).await.is_err());
        assert!(env.compare_macro(&json!({"x": "luck"})).await.is_err());
        assert!(env.compare_macro(&json!({"x": "debt", "y": "debt"})).await.is_err());
        assert!(env.compare_macro(&json!({"limit": "lots"})).await.is_err());
    }
}
