//! Where each image of the library stands: days, and rows of cards below them.
use shared::timestamp::Date;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// In a narrow window the chosen image is above the others and scrolls with them.
    Detail,
    /// None for an entry without a readable time.
    Day(Option<Date>),
    Cards {
        /// The unsaved latest capture takes the first place.
        unsaved: bool,
        entries: Range<usize>,
    },
    /// There is more than the list keeps.
    Limit,
}

/// `days` are the days of the entries, newest first.
pub(super) fn rows(
    days: impl Iterator<Item = Option<Date>>,
    unsaved: Option<Date>,
    columns: usize,
) -> Vec<Row> {
    let columns = columns.max(1);
    let mut rows = Vec::new();
    let mut current = None;
    if let Some(today) = unsaved {
        rows.extend([Row::Day(Some(today)), Row::Cards { unsaved: true, entries: 0..0 }]);
        current = Some(Some(today));
    }
    for (index, day) in days.enumerate() {
        if current != Some(day) {
            current = Some(day);
            rows.push(Row::Day(day));
        }
        match rows.last_mut() {
            Some(Row::Cards { unsaved, entries })
                if entries.len() + usize::from(*unsaved) < columns =>
            {
                entries.end = index + 1;
            }
            _ => rows.push(Row::Cards { unsaved: false, entries: index..index + 1 }),
        }
    }
    rows
}

pub(super) fn row_of(rows: &[Row], entry: usize) -> Option<usize> {
    rows.iter()
        .position(|row| matches!(row, Row::Cards { entries, .. } if entries.contains(&entry)))
}

/// The entry below or above in the same column, or the nearest one of a shorter row.
pub(super) fn neighbor(rows: &[Row], entry: usize, down: bool) -> usize {
    let Some(row) = row_of(rows, entry) else {
        return entry;
    };
    let place = |row: &Row| match row {
        Row::Cards { unsaved, entries } if !entries.is_empty() => {
            Some((usize::from(*unsaved), entries.clone()))
        }
        _ => None,
    };
    let Some((offset, entries)) = place(&rows[row]) else {
        return entry;
    };
    let column = offset + entry - entries.start;
    let next = if down {
        rows[row + 1..].iter().find_map(place)
    } else {
        rows[..row].iter().rev().find_map(place)
    };
    next.map_or(entry, |(offset, entries)| {
        (entries.start + column.saturating_sub(offset)).min(entries.end - 1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_start_new_rows_and_arrow_keys_keep_their_column() {
        let day = |day| Some(Date::constant(2026, 12, day));
        let days = [day(30), day(30), day(29), day(29), day(29), day(29), None];
        let rows = rows(days.into_iter(), day(30), 3);
        let cards = |unsaved, entries| Row::Cards { unsaved, entries };
        assert_eq!(
            rows,
            [
                Row::Day(day(30)),
                cards(true, 0..2),
                Row::Day(day(29)),
                cards(false, 2..5),
                cards(false, 5..6),
                Row::Day(None),
                cards(false, 6..7),
            ]
        );
        assert_eq!(neighbor(&rows, 1, true), 4, "third column");
        assert_eq!(neighbor(&rows, 4, true), 5, "a shorter row");
        assert_eq!(neighbor(&rows, 4, false), 1);
        assert_eq!(neighbor(&rows, 2, false), 0, "beside the unsaved capture");
        assert_eq!(neighbor(&rows, 6, true), 6);
        assert_eq!(neighbor(&rows, 0, false), 0);
        assert_eq!(row_of(&rows, 5), Some(4));
        assert!(super::rows(std::iter::empty(), None, 3).is_empty());
    }
}
