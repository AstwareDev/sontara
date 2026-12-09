//! Writes the desktop UI's demo macro figures (desktop/ui/js/demo-macro.js),
//! so the browser preview shows every page:
//!
//!     cargo run -p sontara-core --example macro_demo > desktop/ui/js/demo-macro.js

fn main() {
    let r = sontara_core::econ::sample();
    let json = serde_json::to_string(&r).expect("a report is plain data");
    println!("// Sample macro figures for the browser demo, from sontara_core::econ::sample().");
    println!("// Made up but realistic; the real app asks the World Bank, Eurostat and Armstat.");
    println!("export const MACRO = {json};");
}
