//! Links to an item's page on PoE2DB.

/// The PoE2DB page for an item or unique: apostrophes dropped, spaces as
/// underscores, everything else kept (accents, hyphens, "(Level 19)").
pub fn poe2db(name: &str) -> String {
    let mut url = String::from("https://poe2db.tw/us/");
    for c in name.trim().chars() {
        match c {
            '\'' | '\u{2019}' => {}
            ' ' => url.push('_'),
            c if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') => url.push(c),
            c => c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| url.push_str(&format!("%{b:02X}"))),
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each of these pages was checked to exist on 2026-12-16.
    #[test]
    fn builds_poe2db_addresses() {
        for (name, slug) in [
            ("Gemcutter's Prism", "Gemcutters_Prism"),
            ("Refined Uul-Netol's Catalyst", "Refined_Uul-Netols_Catalyst"),
            ("Mórrigan's Insight", "M%C3%B3rrigans_Insight"),
            ("Thaumaturgic Flux (Level 19)", "Thaumaturgic_Flux_%28Level_19%29"),
        ] {
            assert_eq!(poe2db(name), format!("https://poe2db.tw/us/{slug}"));
        }
    }

    #[test]
    fn a_name_cannot_leave_the_item_path() {
        assert_eq!(poe2db("../x?y#z"), "https://poe2db.tw/us/%2E%2E%2Fx%3Fy%23z");
    }
}
