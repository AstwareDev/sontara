//! Comparing two measures across countries, and the heatmap of all of them.
//!
//! The desktop's Compare page draws each country as a dot (one measure up,
//! another across) with a least-squares line through them and its `r`. This
//! is the same arithmetic without the drawing, so an assistant can ask for it.
//! Income per person is compared on a log scale (a country ten times richer
//! is one step along), as the page does.

use serde::Serialize;

use super::{Gauge, Report};

/// A straight line through the dots, by least squares.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Fit {
    pub n: usize,
    /// Pearson correlation, -1 to 1.
    pub r: f64,
    /// How much y moves for one step of x (of log10 x when x is income).
    pub slope: f64,
    pub intercept: f64,
    pub r_squared: f64,
}

/// The line through (x, y), or None with fewer than 3 points or no spread in either.
pub fn fit(xs: &[f64], ys: &[f64]) -> Option<Fit> {
    let n = xs.len();
    if n < 3 || n != ys.len() {
        return None;
    }
    let mx = xs.iter().sum::<f64>() / n as f64;
    let my = ys.iter().sum::<f64>() / n as f64;
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    let syy: f64 = ys.iter().map(|y| (y - my).powi(2)).sum();
    let sxy: f64 = xs.iter().zip(ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    if sxx <= 0.0 || syy <= 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    let r = sxy / (sxx * syy).sqrt();
    Some(Fit { n, r, slope, intercept: my - slope * mx, r_squared: r * r })
}

/// "very weak" to "very strong", with the sign.
pub fn describe(r: f64) -> String {
    let a = r.abs();
    let strength = match a {
        a if a < 0.2 => "very weak",
        a if a < 0.4 => "weak",
        a if a < 0.6 => "moderate",
        a if a < 0.8 => "strong",
        _ => "very strong",
    };
    format!("{strength} {}", if r < 0.0 { "negative" } else { "positive" })
}

/// A country with how far it is from the line.
pub type Off<'a> = (&'a Dot, f64);

/// One country with both figures.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dot {
    pub code: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    /// The year (or period) of each latest figure.
    pub x_period: String,
    pub y_period: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    pub x: Gauge,
    pub y: Gauge,
    pub dots: Vec<Dot>,
    /// Fitted on log10 of income when either side is income.
    pub fit: Option<Fit>,
}

fn is_log(g: Gauge) -> bool {
    g == Gauge::Income
}

fn tf(g: Gauge, v: f64) -> f64 {
    if is_log(g) { v.max(1.0).log10() } else { v }
}

/// Every country that has both latest figures, and the line through them.
pub fn compare(report: &Report, x: Gauge, y: Gauge) -> Comparison {
    let dots: Vec<Dot> = report
        .nations
        .iter()
        .filter_map(|n| {
            let (xv, xp) = report.figure(x, &n.code)?;
            let (yv, yp) = report.figure(y, &n.code)?;
            Some(Dot {
                code: n.code.clone(),
                name: n.name.clone(),
                x: xv,
                y: yv,
                x_period: xp.into(),
                y_period: yp.into(),
            })
        })
        .collect();
    let xs: Vec<f64> = dots.iter().map(|d| tf(x, d.x)).collect();
    let ys: Vec<f64> = dots.iter().map(|d| tf(y, d.y)).collect();
    Comparison { x, y, fit: fit(&xs, &ys), dots }
}

impl Comparison {
    /// What the line predicts for y at this x, in y's own units.
    pub fn predicted(&self, x: f64) -> Option<f64> {
        let f = self.fit?;
        let v = f.intercept + f.slope * tf(self.x, x);
        Some(if is_log(self.y) { 10f64.powf(v) } else { v })
    }

    /// How far a country sits from the line: y minus the prediction, in y's
    /// units, or, when y is income, the factor above or below (2.0 is twice).
    pub fn residual(&self, d: &Dot) -> Option<f64> {
        let p = self.predicted(d.x)?;
        Some(if is_log(self.y) { d.y / p } else { d.y - p })
    }

    /// The countries furthest above and below the line: (above, below).
    pub fn outliers(&self, n: usize) -> (Vec<Off<'_>>, Vec<Off<'_>>) {
        let mut v: Vec<(&Dot, f64)> = self.dots.iter().filter_map(|d| Some((d, self.residual(d)?))).collect();
        // For income the residual is a factor: 1.0 is on the line.
        let level = if is_log(self.y) { 1.0 } else { 0.0 };
        let dist = |r: f64| if is_log(self.y) { r.ln() } else { r };
        v.sort_by(|a, b| dist(b.1).total_cmp(&dist(a.1)).then(a.0.code.cmp(&b.0.code)));
        let above: Vec<_> = v.iter().filter(|(_, r)| *r > level).take(n).copied().collect();
        let below: Vec<_> = v.iter().rev().filter(|(_, r)| *r < level).take(n).copied().collect();
        (above, below)
    }
}

/// Share of the figures that are lower than `v`, 0 to 100.
pub fn percentile(all: &[f64], v: f64) -> f64 {
    if all.len() < 2 {
        return 50.0;
    }
    all.iter().filter(|w| **w < v).count() as f64 / (all.len() - 1) as f64 * 100.0
}

/// One country's row of the heatmap.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HeatRow {
    pub code: String,
    pub name: String,
    /// The latest figure per gauge, in `Gauge::ALL` order.
    pub values: Vec<Option<f64>>,
    /// Where each figure stands among all countries, 0 (worst) to 100 (best);
    /// None for inflation, where neither high nor low is better.
    pub scores: Vec<Option<f64>>,
}

/// The countries with at least four of the six figures, sorted by `sort`
/// (highest first), at most `limit`.
pub fn heatmap(report: &Report, sort: Gauge, limit: usize) -> Vec<HeatRow> {
    let spreads: Vec<Vec<f64>> = Gauge::ALL.iter().map(|g| report.spread(*g)).collect();
    let value = |n: &super::Nation, g: Gauge| n.get(g).and_then(|s| s.latest()).map(|p| p.value);
    let mut rows: Vec<HeatRow> = report
        .nations
        .iter()
        .filter(|n| Gauge::ALL.iter().filter(|g| value(n, **g).is_some()).count() >= 4)
        .map(|n| {
            let values: Vec<Option<f64>> = Gauge::ALL.iter().map(|g| value(n, *g)).collect();
            let scores = Gauge::ALL
                .iter()
                .zip(&spreads)
                .zip(&values)
                .map(|((g, all), v)| {
                    let p = percentile(all, (*v)?);
                    g.higher_is_better().map(|up| if up { p } else { 100.0 - p })
                })
                .collect();
            HeatRow { code: n.code.clone(), name: n.name.clone(), values, scores }
        })
        .collect();
    let at = Gauge::ALL.iter().position(|g| *g == sort).unwrap_or(0);
    rows.sort_by(|a, b| {
        let (x, y) = (a.values[at].unwrap_or(f64::NEG_INFINITY), b.values[at].unwrap_or(f64::NEG_INFINITY));
        y.total_cmp(&x).then(a.name.cmp(&b.name))
    });
    rows.truncate(limit);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::econ::sample;

    #[test]
    fn a_perfect_line_has_r_of_one_and_its_slope() {
        let xs = [1.0, 2.0, 3.0, 4.0];
        let ys = [3.0, 5.0, 7.0, 9.0];
        let f = fit(&xs, &ys).unwrap();
        assert!((f.r - 1.0).abs() < 1e-12);
        assert!((f.slope - 2.0).abs() < 1e-12);
        assert!((f.intercept - 1.0).abs() < 1e-12);
        let down = fit(&xs, &[9.0, 7.0, 5.0, 3.0]).unwrap();
        assert!((down.r + 1.0).abs() < 1e-12);
        assert_eq!(describe(down.r), "very strong negative");
    }

    #[test]
    fn no_line_without_enough_points_or_spread() {
        assert!(fit(&[1.0, 2.0], &[1.0, 2.0]).is_none());
        assert!(fit(&[1.0, 1.0, 1.0], &[1.0, 2.0, 3.0]).is_none());
        assert!(fit(&[1.0, 2.0, 3.0], &[5.0, 5.0, 5.0]).is_none());
        assert!(fit(&[1.0, 2.0, 3.0], &[1.0, 2.0]).is_none());
    }

    #[test]
    fn strength_words_follow_the_size_of_r() {
        assert_eq!(describe(0.05), "very weak positive");
        assert_eq!(describe(-0.3), "weak negative");
        assert_eq!(describe(0.5), "moderate positive");
        assert_eq!(describe(-0.7), "strong negative");
    }

    #[test]
    fn comparing_the_sample_world_gives_dots_and_a_line() {
        let r = sample();
        let c = compare(&r, Gauge::Income, Gauge::Growth);
        assert!(c.dots.len() >= 10, "{}", c.dots.len());
        let f = c.fit.unwrap();
        assert_eq!(f.n, c.dots.len());
        assert!((-1.0..=1.0).contains(&f.r));
        // Income is on a log scale: richer countries are one step per tenfold.
        let again = compare(&r, Gauge::Growth, Gauge::Income);
        assert_eq!(again.dots.len(), c.dots.len());
        // Every country's residual is the distance from the line, and the lists are sorted.
        let (above, below) = c.outliers(3);
        assert!(above.windows(2).all(|w| w[0].1 >= w[1].1));
        assert!(below.windows(2).all(|w| w[0].1 <= w[1].1));
        assert!(above.iter().all(|(_, r)| *r > 0.0) && below.iter().all(|(_, r)| *r < 0.0));
    }

    #[test]
    fn residuals_against_income_are_factors() {
        let dots = vec![
            Dot {
                code: "A".into(),
                name: "A".into(),
                x: 1.0,
                y: 1000.0,
                x_period: "2024".into(),
                y_period: "2024".into(),
            },
            Dot {
                code: "B".into(),
                name: "B".into(),
                x: 2.0,
                y: 10_000.0,
                x_period: "2024".into(),
                y_period: "2024".into(),
            },
            Dot {
                code: "C".into(),
                name: "C".into(),
                x: 3.0,
                y: 100_000.0,
                x_period: "2024".into(),
                y_period: "2024".into(),
            },
            Dot {
                code: "D".into(),
                name: "D".into(),
                x: 4.0,
                y: 2_000_000.0,
                x_period: "2024".into(),
                y_period: "2024".into(),
            },
        ];
        let ys: Vec<f64> = dots.iter().map(|d| d.y.log10()).collect();
        let xs: Vec<f64> = dots.iter().map(|d| d.x).collect();
        let c = Comparison { x: Gauge::Growth, y: Gauge::Income, fit: fit(&xs, &ys), dots };
        let d = &c.dots[3];
        let r = c.residual(d).unwrap();
        assert!(r > 1.0, "D is above the line: {r}");
        let (above, _) = c.outliers(1);
        assert_eq!(above[0].0.code, "D");
    }

    #[test]
    fn percentiles_rank_from_the_bottom() {
        let all = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(percentile(&all, 1.0), 0.0);
        assert_eq!(percentile(&all, 5.0), 100.0);
        assert_eq!(percentile(&all, 3.0), 50.0);
        assert_eq!(percentile(&[7.0], 7.0), 50.0);
    }

    #[test]
    fn the_heatmap_sorts_and_scores_in_the_better_direction() {
        let r = sample();
        let rows = heatmap(&r, Gauge::Income, 5);
        assert!(rows.len() <= 5 && !rows.is_empty());
        let inc = Gauge::ALL.iter().position(|g| *g == Gauge::Income).unwrap();
        assert!(rows.windows(2).all(|w| w[0].values[inc] >= w[1].values[inc]));
        let debt = Gauge::ALL.iter().position(|g| *g == Gauge::Debt).unwrap();
        let infl = Gauge::ALL.iter().position(|g| *g == Gauge::Inflation).unwrap();
        assert!(rows.iter().all(|row| row.scores[infl].is_none()));
        let all = heatmap(&r, Gauge::Debt, 100);
        // Lower debt scores better.
        let low = all
            .iter()
            .filter(|x| x.values[debt].is_some())
            .min_by(|a, b| a.values[debt].unwrap().total_cmp(&b.values[debt].unwrap()))
            .unwrap();
        let high = all
            .iter()
            .filter(|x| x.values[debt].is_some())
            .max_by(|a, b| a.values[debt].unwrap().total_cmp(&b.values[debt].unwrap()))
            .unwrap();
        assert!(low.scores[debt].unwrap() > high.scores[debt].unwrap());
    }
}
