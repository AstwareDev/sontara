//! Writes the desktop UI's demo Congress trades (desktop/ui/js/demo-congress.js),
//! so the browser preview shows every page:
//!
//!     cargo run -p sontara-core --example congress_demo > desktop/ui/js/demo-congress.js

fn main() {
    let r = sontara_core::congress::sample();
    let json = serde_json::to_string(&r).expect("a report is plain data");
    println!("// Sample Congress trades for the browser demo, from sontara_core::congress::sample().");
    println!("// Made up; the real app asks Capitol Trades and the Congress Trading Monitor.");
    println!("export const CONGRESS = {json};");
}
