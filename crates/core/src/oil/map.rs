//! The world map the oil screens draw on: country outlines (Natural Earth
//! 1:50m, public domain, simplified by `tools/worldmap.py`), where each
//! country's marker goes, and a flat projection.
//!
//! The terminal app draws it with Braille dots or as a picture; the desktop
//! app gets [`SOURCE`] as text and draws it with SVG.

use std::sync::OnceLock;

/// The outlines, as text. See `tools/worldmap.py` for the format.
pub const SOURCE: &str = include_str!("world.txt");

pub struct Shape {
    pub code: String,
    /// ISO 3166 three letters, as Our World in Data uses.
    pub iso3: String,
    pub name: String,
    /// Where the marker goes (longitude, latitude).
    pub marker: (f32, f32),
    pub rings: Vec<Vec<(f32, f32)>>,
    /// west, south, east, north.
    pub bbox: [f32; 4],
}

pub struct World {
    pub shapes: Vec<Shape>,
}

pub fn world() -> &'static World {
    static WORLD: OnceLock<World> = OnceLock::new();
    WORLD.get_or_init(|| parse(SOURCE))
}

pub fn parse(src: &str) -> World {
    let mut shapes: Vec<Shape> = Vec::new();
    for line in src.lines() {
        if let Some(rest) = line.strip_prefix("C ") {
            let mut parts = rest.splitn(4, ' ');
            let (Some(code), Some(lon), Some(lat), Some(name)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            shapes.push(Shape {
                code: code.to_string(),
                iso3: String::new(),
                name: name.to_string(),
                marker: (lon.parse().unwrap_or(0.0), lat.parse().unwrap_or(0.0)),
                rings: Vec::new(),
                bbox: [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
            });
        } else if let (Some(rest), Some(shape)) = (line.strip_prefix("A "), shapes.last_mut()) {
            shape.iso3 = rest.trim().to_string();
        } else if let (Some(rest), Some(shape)) = (line.strip_prefix("P "), shapes.last_mut()) {
            let ring: Vec<(f32, f32)> = rest
                .split(' ')
                .filter_map(|p| {
                    let (x, y) = p.split_once(',')?;
                    Some((x.parse().ok()?, y.parse().ok()?))
                })
                .collect();
            for &(x, y) in &ring {
                let b = &mut shape.bbox;
                *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
            shape.rings.push(ring);
        }
    }
    World { shapes }
}

impl World {
    pub fn find(&self, code: &str) -> Option<&Shape> {
        self.shapes.iter().find(|s| s.code.eq_ignore_ascii_case(code))
    }

    /// The two-letter code for a three-letter one (GBR → GB).
    pub fn iso2(&self, iso3: &str) -> Option<&str> {
        self.shapes.iter().find(|s| s.iso3.eq_ignore_ascii_case(iso3)).map(|s| s.code.as_str())
    }

    /// A country's name, or the code when the map doesn't know it.
    pub fn name<'a>(&'a self, code: &'a str) -> &'a str {
        self.find(code).map_or(code, |s| s.name.as_str())
    }

    /// The country under a point, by index into `shapes`.
    pub fn at(&self, lon: f32, lat: f32) -> Option<usize> {
        self.shapes.iter().position(|s| {
            let b = s.bbox;
            lon >= b[0]
                && lon <= b[2]
                && lat >= b[1]
                && lat <= b[3]
                && s.rings.iter().filter(|r| inside(r, lon, lat)).count() % 2 == 1
        })
    }
}

/// Even-odd point in polygon.
fn inside(ring: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut c = false;
    let n = ring.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (xi, yi) = ring[i];
        let (xj, yj) = ring[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            c = !c;
        }
        j = i;
    }
    c
}

/// A part of the world to show, in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub west: f32,
    pub east: f32,
    pub south: f32,
    pub north: f32,
}

impl View {
    /// Everything but Antarctica and the far north.
    pub const WORLD: View = View { west: -170.0, east: 190.0, south: -56.0, north: 78.0 };
    /// Europe, from Iceland and Portugal to Cyprus and Finland.
    pub const EUROPE: View = View { west: -24.0, east: 42.0, south: 34.0, north: 70.5 };

    /// Longitude is squeezed by the cosine of the middle latitude, so
    /// countries keep their shape on a flat map.
    fn squeeze(&self) -> f32 {
        ((self.south + self.north) / 2.0).to_radians().cos().max(0.3)
    }

    /// Width over height, in true proportions.
    pub fn aspect(&self) -> f32 {
        (self.east - self.west) * self.squeeze() / (self.north - self.south)
    }

    /// The same middle, grown along one side so it fills `w` × `h`
    /// (any units, as long as they are square) without stretching.
    pub fn fit(&self, w: f32, h: f32) -> View {
        let want = w / h.max(1.0);
        let mut v = *self;
        if want > self.aspect() {
            let half = (self.north - self.south) * want / self.squeeze() / 2.0;
            let mid = (self.west + self.east) / 2.0;
            (v.west, v.east) = (mid - half, mid + half);
        } else {
            let half = (self.east - self.west) * self.squeeze() / want / 2.0;
            let mid = (self.south + self.north) / 2.0;
            (v.south, v.north) = (mid - half, mid + half);
        }
        v
    }

    /// A point in `w` × `h` from the top left.
    pub fn project(&self, lon: f32, lat: f32, w: f32, h: f32) -> (f32, f32) {
        // Only the world map wraps round the date line (Alaska's Aleutians).
        let lon = if self.east - self.west > 300.0 && lon < self.west - 10.0 { lon + 360.0 } else { lon };
        ((lon - self.west) / (self.east - self.west) * w, (self.north - lat) / (self.north - self.south) * h)
    }

    /// The other way round.
    pub fn unproject(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
        let lon = self.west + x / w * (self.east - self.west);
        let lat = self.north - y / h * (self.north - self.south);
        // Not wrapped: the outlines of Russia's far east run past 180°.
        (lon, lat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_has_the_countries_oil_needs() {
        let w = world();
        assert!(w.shapes.len() > 150);
        for code in ["DE", "FR", "GB", "US", "CN", "JP", "KR", "IN", "HR", "LU", "LV", "MT", "CY", "GR", "NL"] {
            let s = w.find(code).unwrap_or_else(|| panic!("{code} missing from the map"));
            assert!(!s.rings.is_empty());
        }
    }

    #[test]
    fn finds_the_country_under_a_point() {
        let w = world();
        let at = |lon, lat| w.at(lon, lat).map(|i| w.shapes[i].code.as_str());
        assert_eq!(at(2.35, 48.85), Some("FR"));
        assert_eq!(at(13.4, 52.5), Some("DE"));
        assert_eq!(at(-0.1, 51.5), Some("GB"));
        assert_eq!(at(-30.0, 40.0), None, "the Atlantic");
    }

    #[test]
    fn views_fit_without_stretching() {
        let v = View::EUROPE.fit(300.0, 100.0);
        assert!((v.aspect() - 3.0).abs() < 0.01);
        assert_eq!((v.south, v.north), (View::EUROPE.south, View::EUROPE.north));
        let (x, y) = v.project(v.west, v.north, 300.0, 100.0);
        assert_eq!((x, y), (0.0, 0.0));
        let (lon, lat) = v.unproject(150.0, 50.0, 300.0, 100.0);
        assert!((lon - 9.0).abs() < 0.01 && (lat - 52.25).abs() < 0.01);
    }
}
