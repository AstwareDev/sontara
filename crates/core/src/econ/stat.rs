//! JSON-stat, the table format both Eurostat and Armstat's PxWeb answer in.
//!
//! A table has dimensions (country, month, indicator…); each has an ordered
//! list of category codes, and the values run in one flat list, the last
//! dimension changing fastest.

use serde_json::Value;

pub struct Dim {
    pub id: String,
    pub codes: Vec<String>,
    pub labels: Vec<String>,
}

pub struct Cube {
    pub dims: Vec<Dim>,
    /// One slot per cell, `None` where the source has no figure.
    pub values: Vec<Option<f64>>,
}

pub struct Cell<'a> {
    pub codes: Vec<&'a str>,
    pub labels: Vec<&'a str>,
    pub value: f64,
}

pub fn parse(body: &str) -> Result<Cube, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "sent something that isn't a data table".to_string())?;
    // PxWeb wraps nothing; Eurostat neither. Some servers nest under "dataset".
    let v = if v.get("dimension").is_none() && v.get("dataset").is_some() { v["dataset"].clone() } else { v };
    let ids: Vec<String> = v["id"]
        .as_array()
        .ok_or("sent a table with no dimensions")?
        .iter()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect();
    let mut dims = Vec::new();
    for id in ids {
        let cat = &v["dimension"][&id]["category"];
        let mut pairs: Vec<(usize, String)> = match &cat["index"] {
            Value::Array(a) => a.iter().enumerate().filter_map(|(i, c)| Some((i, c.as_str()?.to_string()))).collect(),
            Value::Object(o) => o.iter().filter_map(|(c, i)| Some((i.as_u64()? as usize, c.clone()))).collect(),
            // A dimension with one category may leave the index out.
            _ => match cat["label"].as_object() {
                Some(o) => o.keys().enumerate().map(|(i, c)| (i, c.clone())).collect(),
                None => Vec::new(),
            },
        };
        pairs.sort();
        let codes: Vec<String> = pairs.into_iter().map(|(_, c)| c).collect();
        let labels = codes.iter().map(|c| cat["label"][c].as_str().unwrap_or(c).to_string()).collect();
        dims.push(Dim { id, codes, labels });
    }
    let total: usize = dims.iter().map(|d| d.codes.len()).product();
    let mut values = vec![None; total];
    match &v["value"] {
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate().take(total) {
                values[i] = x.as_f64();
            }
        }
        Value::Object(o) => {
            for (k, x) in o {
                if let (Ok(i), Some(x)) = (k.parse::<usize>(), x.as_f64())
                    && i < total
                {
                    values[i] = Some(x);
                }
            }
        }
        _ => return Err("sent a table with no figures".into()),
    }
    Ok(Cube { dims, values })
}

impl Cube {
    pub fn dim(&self, id: &str) -> Option<usize> {
        self.dims.iter().position(|d| d.id == id)
    }

    /// Every cell that has a figure.
    pub fn cells(&self) -> Vec<Cell<'_>> {
        let n = self.dims.len();
        let mut out = Vec::new();
        for (flat, value) in self.values.iter().enumerate() {
            let Some(value) = *value else { continue };
            let mut rest = flat;
            let mut at = vec![0usize; n];
            for d in (0..n).rev() {
                let len = self.dims[d].codes.len().max(1);
                at[d] = rest % len;
                rest /= len;
            }
            out.push(Cell {
                codes: (0..n).map(|d| self.dims[d].codes[at[d]].as_str()).collect(),
                labels: (0..n).map(|d| self.dims[d].labels[at[d]].as_str()).collect(),
                value,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_eurostat_shape() {
        let body = r#"{"version":"2.0","id":["geo","time"],"size":[2,3],
          "dimension":{"geo":{"category":{"index":{"DE":0,"FR":1},"label":{"DE":"Germany","FR":"France"}}},
                       "time":{"category":{"index":{"2025-01":0,"2025-02":1,"2025-03":2}}}},
          "value":{"0":2.1,"1":2.3,"3":1.8,"5":0.9}}"#;
        let cube = parse(body).unwrap();
        let cells = cube.cells();
        assert_eq!(cells.len(), 4);
        let fr_mar = cells.iter().find(|c| c.codes == ["FR", "2025-03"]).unwrap();
        assert_eq!(fr_mar.value, 0.9);
        assert_eq!(fr_mar.labels[0], "France");
        assert!(cells.iter().all(|c| c.codes != ["DE", "2025-03"]), "a hole stays a hole");
    }

    #[test]
    fn reads_pxweb_arrays() {
        let body = r#"{"id":["years","months"],"size":[1,2],
          "dimension":{"years":{"category":{"index":["0"],"label":{"0":"2025"}}},
                       "months":{"category":{"index":["0","1"],"label":{"0":"January","1":"February"}}}},
          "value":[104.5,null]}"#;
        let cube = parse(body).unwrap();
        let cells = cube.cells();
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].labels, ["2025", "January"]);
    }
}
