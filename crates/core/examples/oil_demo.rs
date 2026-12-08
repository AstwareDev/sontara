//! Writes the desktop UI's demo oil figures (desktop/ui/js/demo-oil.js), so
//! the browser preview shows every map:
//!
//!     cargo run -p sontara-core --example oil_demo > desktop/ui/js/demo-oil.js

fn main() {
    let r = sontara_core::oil::sample();
    let json = serde_json::to_string(&r).expect("a report is plain data");
    println!("// Sample oil figures for the browser demo, from sontara_core::oil::sample().");
    println!("// Made up but realistic; the real app asks the sources.");
    println!("export const OIL = {json};");
}
