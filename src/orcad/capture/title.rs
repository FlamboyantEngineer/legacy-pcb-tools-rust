//! The facts in a title block.

use std::collections::BTreeMap;

use super::stream::Properties;

/// The fields of the model from those of a title block, which it also keeps under their own names.
pub(super) fn title_fields(
    properties: &Properties,
    value: &dyn Fn(&str) -> Option<String>,
) -> BTreeMap<String, String> {
    let mut fields: BTreeMap<String, String> = properties.iter().cloned().collect();
    let known = [
        ("title", "Title"),
        ("revision", "RevCode"),
        ("company", "OrgName"),
        ("date", "Page Modify Date"),
        ("sheet_number", "Page Number"),
        ("sheet_count", "Page Count"),
        ("comment1", "Doc"),
        ("comment2", "OrgAddr1"),
        ("comment3", "OrgAddr2"),
        ("comment4", "OrgAddr3"),
        ("comment5", "OrgAddr4"),
    ];
    for (key, name) in known {
        if let Some(value) = value(name).filter(|v| !v.trim().is_empty()) {
            fields.insert(key.to_owned(), value);
        }
    }
    fields
}

/// A time in seconds since 1970 as title blocks write a date.
pub(super) fn date(seconds: u32) -> String {
    const DAYS: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    const MONTHS: [(&str, u32); 12] = [
        ("January", 31),
        ("February", 28),
        ("March", 31),
        ("April", 30),
        ("May", 31),
        ("June", 30),
        ("July", 31),
        ("August", 31),
        ("September", 30),
        ("October", 31),
        ("November", 30),
        ("December", 31),
    ];
    let mut days = seconds / 86_400;
    let weekday = DAYS.get(days as usize % 7).copied().unwrap_or_default();
    let mut year = 1970;
    // Until 2106, where the seconds end, every fourth year is a leap year but 2100.
    let is_leap = |year: u32| year.is_multiple_of(4) && year != 2100;
    while days >= 365 + u32::from(is_leap(year)) {
        days -= 365 + u32::from(is_leap(year));
        year += 1;
    }
    for (index, (month, len)) in MONTHS.into_iter().enumerate() {
        let len = len + u32::from(index == 1 && is_leap(year));
        if days < len {
            return format!("{weekday}, {month} {:02}, {year}", days + 1);
        }
        days -= len;
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::date;

    #[test]
    fn a_date_is_written_as_in_a_title_block() {
        // LG-CAPTURE-5.3
        assert_eq!(date(0), "Thursday, January 01, 1970");
        assert_eq!(date(951_782_400), "Tuesday, February 29, 2000");
        assert_eq!(date(1_394_000_000), "Wednesday, March 05, 2014");
    }
}
