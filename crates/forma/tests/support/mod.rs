#![cfg(test)]

pub fn fonts() -> forma_layout::FontBook {
    forma_layout::FontBook::new("en-US", []).expect("bundled Inter font")
}
