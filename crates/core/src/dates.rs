//! Date phrases in a search ("zoo last summer", "notes from march", "meeting before june"),
//! turned into a date range plus the rest of the query (PLAN.md §4).
//!
//! Hand-written: M0 found no crate that handles seasons, "in march", "before june" or a date
//! inside other words. Ambiguous words ("may", "march", "august", "spring", "fall", "sunday")
//! only count with a clear context: "in may", "may 2025", "last spring", "on sunday".
//! Phrases without a year mean the most recent past one ("last summer" in December is this
//! year's summer). Weeks start on Monday.

use chrono::{Datelike, Duration, Local, Months, NaiveDate, TimeZone, Weekday};

use crate::Millis;
use crate::notes::{DateField, DateRange};

/// A date phrase found in a query.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DateMatch {
    pub range: DateRange,
    /// The words that made it, as typed.
    pub phrase: String,
    /// Byte offsets of the phrase in the query.
    pub start: usize,
    pub end: usize,
}

/// A query split into its date phrase (if any) and the words left to search for.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedQuery {
    pub text: String,
    pub date: Option<DateMatch>,
}

/// Finds the first date phrase in `query`, as of `now` (local time).
pub fn parse_query(query: &str, now: Millis) -> ParsedQuery {
    let today = Local
        .timestamp_millis_opt(now)
        .single()
        .map_or_else(|| Local::now().date_naive(), |d| d.date_naive());
    parse_query_on(query, today)
}

/// [`parse_query`] for a given local date (tests).
pub fn parse_query_on(query: &str, today: NaiveDate) -> ParsedQuery {
    let toks = tokenize(query);
    let p = Parser { toks: &toks, today };
    for i in 0..toks.len() {
        if let Some((span, n)) = p.phrase(i) {
            let (start, end) = (toks[i].start, toks[i + n - 1].end);
            let rest = format!("{} {}", &query[..start], &query[end..]);
            return ParsedQuery {
                text: rest.split_whitespace().collect::<Vec<_>>().join(" "),
                date: Some(DateMatch {
                    range: DateRange {
                        start: span.0.map(local_ms),
                        end: span.1.map(local_ms),
                        field: DateField::Created,
                    },
                    phrase: query[start..end].to_owned(),
                    start,
                    end,
                }),
            };
        }
    }
    ParsedQuery {
        text: query.trim().to_owned(),
        date: None,
    }
}

/// Local midnight at the start of `d`, in milliseconds.
fn local_ms(d: NaiveDate) -> Millis {
    let midnight = d.and_hms_opt(0, 0, 0).expect("midnight exists");
    Local
        .from_local_datetime(&midnight)
        .earliest()
        // A DST change at midnight: take the first valid moment that day.
        .or_else(|| {
            Local
                .from_local_datetime(&(midnight + Duration::hours(1)))
                .earliest()
        })
        .map_or(0, |t| t.timestamp_millis())
}

#[derive(Debug)]
struct Tok {
    /// Lowercase, without surrounding punctuation.
    w: String,
    start: usize,
    end: usize,
}

fn tokenize(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut pos = 0;
    for raw in s.split_inclusive(char::is_whitespace) {
        let word = raw.trim_end();
        let lead = word.len()
            - word
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .len();
        let core = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-');
        let core = core.trim_matches('-');
        if !core.is_empty() {
            let start = pos + lead;
            out.push(Tok {
                w: core.to_lowercase(),
                start,
                end: start + core.len(),
            });
        }
        pos += raw.len();
    }
    out
}

/// `[start, end)` dates; either side open.
type Span = (Option<NaiveDate>, Option<NaiveDate>);

fn closed(a: NaiveDate, b: NaiveDate) -> Span {
    (Some(a), Some(b))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    fn parse(w: &str) -> Option<Self> {
        match w {
            "spring" => Some(Self::Spring),
            "summer" => Some(Self::Summer),
            "autumn" | "fall" => Some(Self::Autumn),
            "winter" => Some(Self::Winter),
            _ => None,
        }
    }

    /// Meteorological seasons (northern hemisphere); winter `y` runs from December `y`.
    fn span(self, y: i32) -> (NaiveDate, NaiveDate) {
        let d = |y, m| NaiveDate::from_ymd_opt(y, m, 1).expect("valid");
        match self {
            Self::Spring => (d(y, 3), d(y, 6)),
            Self::Summer => (d(y, 6), d(y, 9)),
            Self::Autumn => (d(y, 9), d(y, 12)),
            Self::Winter => (d(y, 12), d(y + 1, 3)),
        }
    }
}

fn month_of(w: &str) -> Option<u32> {
    Some(match w {
        "january" | "jan" => 1,
        "february" | "feb" => 2,
        "march" | "mar" => 3,
        "april" | "apr" => 4,
        "may" => 5,
        "june" | "jun" => 6,
        "july" | "jul" => 7,
        "august" | "aug" => 8,
        "september" | "sept" | "sep" => 9,
        "october" | "oct" => 10,
        "november" | "nov" => 11,
        "december" | "dec" => 12,
        _ => return None,
    })
}

/// Month names that are rarely anything else, so they count without context.
fn month_alone(w: &str) -> bool {
    matches!(
        w,
        "january"
            | "february"
            | "april"
            | "june"
            | "july"
            | "september"
            | "october"
            | "november"
            | "december"
    )
}

fn weekday_of(w: &str) -> Option<Weekday> {
    Some(match w {
        "monday" | "mon" => Weekday::Mon,
        "tuesday" | "tue" | "tues" => Weekday::Tue,
        "wednesday" | "wed" => Weekday::Wed,
        "thursday" | "thu" | "thurs" => Weekday::Thu,
        "friday" | "fri" => Weekday::Fri,
        "saturday" | "sat" => Weekday::Sat,
        "sunday" | "sun" => Weekday::Sun,
        _ => return None,
    })
}

fn number_of(w: &str) -> Option<u32> {
    if let Ok(n) = w.parse::<u32>() {
        return (1..=999).contains(&n).then_some(n);
    }
    Some(match w {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        _ => return None,
    })
}

fn year_of(w: &str) -> Option<i32> {
    (w.len() == 4)
        .then(|| w.parse::<i32>().ok())
        .flatten()
        .filter(|y| (1970..=2100).contains(y))
}

/// "14", "14th", "1st" → a day of the month.
fn day_of(w: &str) -> Option<u32> {
    let digits = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let suffix = &w[digits.len()..];
    if !matches!(suffix, "" | "st" | "nd" | "rd" | "th") {
        return None;
    }
    digits.parse::<u32>().ok().filter(|d| (1..=31).contains(d))
}

#[derive(Clone, Copy)]
enum Unit {
    Day,
    Week,
    Month,
    Year,
}

fn unit_of(w: &str) -> Option<Unit> {
    Some(match w {
        "day" | "days" => Unit::Day,
        "week" | "weeks" => Unit::Week,
        "month" | "months" => Unit::Month,
        "year" | "years" => Unit::Year,
        _ => return None,
    })
}

fn month_start(y: i32, m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, 1).expect("valid month")
}

fn month_span(y: i32, m: u32) -> (NaiveDate, NaiveDate) {
    let s = month_start(y, m);
    (s, s + Months::new(1))
}

fn year_span(y: i32) -> (NaiveDate, NaiveDate) {
    (month_start(y, 1), month_start(y + 1, 1))
}

fn week_span(d: NaiveDate) -> (NaiveDate, NaiveDate) {
    let s = d - Duration::days(i64::from(d.weekday().num_days_from_monday()));
    (s, s + Duration::days(7))
}

struct Parser<'a> {
    toks: &'a [Tok],
    today: NaiveDate,
}

impl Parser<'_> {
    fn w(&self, i: usize) -> Option<&str> {
        self.toks.get(i).map(|t| t.w.as_str())
    }

    /// A date phrase starting at token `i`: a date, optionally after a preposition, or a
    /// "from X to Y" range. Returns the span and how many tokens it used.
    fn phrase(&self, i: usize) -> Option<(Span, usize)> {
        let first = self.w(i)?;
        // Ranges first: they are the longest.
        if matches!(first, "from" | "between")
            && let Some((a, n)) = self.atom(i + 1, true)
            && matches!(
                self.w(i + 1 + n),
                Some("to" | "and" | "until" | "till" | "-")
            )
            && let Some((b, m)) = self.atom(i + 2 + n, true)
            && a.0 <= b.0
        {
            return Some(((a.0, b.1), 2 + n + m));
        }
        let open = |s: Span, n: usize, which: &str| -> Option<(Span, usize)> {
            let span = match which {
                "before" => (None, s.0),
                "until" | "till" => (None, s.1),
                "after" => (s.1, None),
                "since" => (s.0, None),
                _ => s,
            };
            Some((span, n + 1))
        };
        match first {
            "in" | "from" | "during" | "on" | "of" | "since" | "after" | "before" | "until"
            | "till" => {
                // "in the summer"
                let skip = usize::from(self.w(i + 1) == Some("the"));
                if let Some((s, n)) = self.atom(i + 1 + skip, true) {
                    return open(s, n + skip, first);
                }
                None
            }
            _ => self.atom(i, false),
        }
    }

    /// A single date or period at token `i`. `context`: a preposition came before, so
    /// ambiguous words ("may", "march", bare seasons) count.
    fn atom(&self, i: usize, context: bool) -> Option<(Span, usize)> {
        let today = self.today;
        let w0 = self.w(i)?;
        let w1 = self.w(i + 1);
        let w2 = self.w(i + 2);

        // 2025-07-14
        if w0.len() == 10
            && let Ok(d) = NaiveDate::parse_from_str(w0, "%Y-%m-%d")
        {
            return Some((closed(d, d + Duration::days(1)), 1));
        }

        match w0 {
            "today" => return Some((closed(today, today + Duration::days(1)), 1)),
            "yesterday" => return Some((closed(today - Duration::days(1), today), 1)),
            "this" | "last" => {
                let last = w0 == "last";
                let next = w1?;
                if let Some(u) = unit_of(next) {
                    if next.ends_with('s') {
                        return None; // "last days"
                    }
                    let span = match u {
                        Unit::Day => return None,
                        Unit::Week => {
                            let (s, e) = week_span(today);
                            if last {
                                (s - Duration::days(7), s)
                            } else {
                                (s, e)
                            }
                        }
                        Unit::Month => {
                            let (s, e) = month_span(today.year(), today.month());
                            if last {
                                (s - Months::new(1), s)
                            } else {
                                (s, e)
                            }
                        }
                        Unit::Year => {
                            let y = today.year() - i32::from(last);
                            year_span(y)
                        }
                    };
                    return Some((closed(span.0, span.1), 2));
                }
                if last
                    && let Some(n) = number_of(next)
                    && let Some(u) = w2.and_then(unit_of)
                {
                    return Some((self.past(n, u), 3)); // "last 3 days"
                }
                if let Some(s) = Season::parse(next) {
                    return Some((
                        self.season(s, if last { Pick::LastDone } else { Pick::This }),
                        2,
                    ));
                }
                if let Some(m) = month_of(next) {
                    let y = if last {
                        // the latest one before this month
                        if m < today.month() {
                            today.year()
                        } else {
                            today.year() - 1
                        }
                    } else {
                        today.year()
                    };
                    let (s, e) = month_span(y, m);
                    return Some((closed(s, e), 2));
                }
                if let Some(wd) = weekday_of(next) {
                    let mut d = today - Duration::days(1);
                    if !last {
                        d = today;
                    }
                    while d.weekday() != wd {
                        d -= Duration::days(1);
                    }
                    return Some((closed(d, d + Duration::days(1)), 2));
                }
                return None;
            }
            "past" => {
                if let Some(u) = w1.and_then(unit_of) {
                    return Some((self.past(1, u), 2)); // "past week"
                }
                if let Some(n) = w1.and_then(number_of)
                    && let Some(u) = w2.and_then(unit_of)
                {
                    return Some((self.past(n, u), 3));
                }
                return None;
            }
            _ => {}
        }

        // "3 weeks ago", "a year ago"
        if let Some(n) = number_of(w0)
            && let Some(u) = w1.and_then(unit_of)
            && w2 == Some("ago")
        {
            let span = match u {
                Unit::Day => {
                    let d = today - Duration::days(i64::from(n));
                    (d, d + Duration::days(1))
                }
                Unit::Week => week_span(today - Duration::days(7 * i64::from(n))),
                Unit::Month => {
                    let d = today - Months::new(n);
                    month_span(d.year(), d.month())
                }
                Unit::Year => year_span(today.year() - n as i32),
            };
            return Some((closed(span.0, span.1), 3));
        }

        // "14 july 2025", "14th of july", "14 july"
        if let Some(day) = day_of(w0) {
            let (of, mi) = if w1 == Some("of") {
                (1, i + 2)
            } else {
                (0, i + 1)
            };
            if let Some(m) = self.w(mi).and_then(month_of) {
                let year = self.w(mi + 1).and_then(year_of);
                if let Some(d) = self.day_in(day, m, year) {
                    return Some((
                        closed(d, d + Duration::days(1)),
                        2 + of + usize::from(year.is_some()),
                    ));
                }
            }
        }

        if let Some(m) = month_of(w0) {
            // "july 14", "july 14th 2025"
            if let Some(day) = w1.and_then(day_of)
                && w1.is_some_and(|w| w.len() <= 4)
            {
                let year = w2.and_then(year_of);
                if let Some(d) = self.day_in(day, m, year) {
                    return Some((
                        closed(d, d + Duration::days(1)),
                        2 + usize::from(year.is_some()),
                    ));
                }
            }
            // "may 2025"
            if let Some(y) = w1.and_then(year_of) {
                let (s, e) = month_span(y, m);
                return Some((closed(s, e), 2));
            }
            // "in may", "july"
            if context || month_alone(w0) {
                let y = if m <= today.month() {
                    today.year()
                } else {
                    today.year() - 1
                };
                let (s, e) = month_span(y, m);
                return Some((closed(s, e), 1));
            }
            return None;
        }

        if let Some(s) = Season::parse(w0) {
            if let Some(y) = w1.and_then(year_of) {
                let (a, b) = s.span(y);
                return Some((closed(a, b), 2));
            }
            if context {
                return Some((self.season(s, Pick::Latest), 1));
            }
            return None;
        }

        if let Some(y) = year_of(w0) {
            let (s, e) = year_span(y);
            return Some((closed(s, e), 1));
        }

        if context && let Some(wd) = weekday_of(w0) {
            // "on monday": the most recent one, today included
            let mut d = today;
            while d.weekday() != wd {
                d -= Duration::days(1);
            }
            return Some((closed(d, d + Duration::days(1)), 1));
        }
        None
    }

    /// The last `n` units up to today: "past week" is the last 7 days.
    fn past(&self, n: u32, u: Unit) -> Span {
        let end = self.today + Duration::days(1);
        let start = match u {
            Unit::Day => end - Duration::days(i64::from(n)),
            Unit::Week => end - Duration::days(7 * i64::from(n)),
            Unit::Month => end - Months::new(n),
            Unit::Year => end - Months::new(12 * n),
        };
        closed(start, end)
    }

    /// Day `day` of month `m`: in `year`, or the most recent one up to today.
    fn day_in(&self, day: u32, m: u32, year: Option<i32>) -> Option<NaiveDate> {
        match year {
            Some(y) => NaiveDate::from_ymd_opt(y, m, day),
            None => {
                let this = NaiveDate::from_ymd_opt(self.today.year(), m, day)?;
                if this <= self.today {
                    Some(this)
                } else {
                    NaiveDate::from_ymd_opt(self.today.year() - 1, m, day)
                }
            }
        }
    }

    fn season(&self, s: Season, pick: Pick) -> Span {
        let today = self.today;
        let y = today.year();
        // Candidates around today, latest first.
        let spans = [s.span(y), s.span(y - 1), s.span(y - 2)];
        let span = match pick {
            // finished before today
            Pick::LastDone => spans.into_iter().find(|&(_, e)| e <= today),
            // started by today (the current one if we are in it)
            Pick::Latest => spans.into_iter().find(|&(st, _)| st <= today),
            // the one we are in, else this calendar year's
            Pick::This => spans
                .into_iter()
                .find(|&(st, e)| st <= today && today < e)
                .or(Some(s.span(y))),
        }
        .unwrap_or_else(|| s.span(y - 1));
        closed(span.0, span.1)
    }
}

#[derive(Clone, Copy)]
enum Pick {
    LastDone,
    Latest,
    This,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sunday 6 December 2026.
    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// (dates as [start, end) or open, remaining text, phrase)
    fn parse(q: &str) -> (Span, String, String) {
        let p = parse_query_on(q, today());
        let m = p.date.unwrap_or_else(|| panic!("no date in {q:?}"));
        let back =
            |ms: Option<Millis>| ms.map(|ms| Local.timestamp_millis_opt(ms).unwrap().date_naive());
        ((back(m.range.start), back(m.range.end)), p.text, m.phrase)
    }

    fn no_date(q: &str) {
        let p = parse_query_on(q, today());
        assert!(
            p.date.is_none(),
            "{q:?} should have no date, got {:?}",
            p.date
        );
        assert_eq!(p.text, q.trim());
    }

    #[test]
    fn the_plan_table() {
        // PLAN.md §4
        assert_eq!(
            parse("zoo last summer"),
            (
                closed(d(2026, 6, 1), d(2026, 9, 1)),
                "zoo".into(),
                "last summer".into()
            )
        );
        assert_eq!(
            parse("notes from march").0,
            closed(d(2026, 3, 1), d(2026, 4, 1))
        );
        assert_eq!(parse("notes from march").1, "notes");
        assert_eq!(
            parse("yesterday"),
            (
                closed(d(2026, 12, 5), d(2026, 12, 6)),
                "".into(),
                "yesterday".into()
            )
        );
        assert_eq!(
            parse("meeting before june"),
            (
                (None, Some(d(2026, 6, 1))),
                "meeting".into(),
                "before june".into()
            )
        );
        assert_eq!(parse("2025").0, closed(d(2025, 1, 1), d(2026, 1, 1)));
        // 15 November is a Sunday: its week is Mon 9 – Sun 15.
        assert_eq!(
            parse("3 weeks ago").0,
            closed(d(2026, 11, 9), d(2026, 11, 16))
        );
    }

    #[test]
    fn relative_periods() {
        assert_eq!(parse("today").0, closed(d(2026, 12, 6), d(2026, 12, 7)));
        assert_eq!(
            parse("this week").0,
            closed(d(2026, 11, 30), d(2026, 12, 7))
        );
        assert_eq!(
            parse("last week").0,
            closed(d(2026, 11, 23), d(2026, 11, 30))
        );
        assert_eq!(parse("this month").0, closed(d(2026, 12, 1), d(2027, 1, 1)));
        assert_eq!(
            parse("last month").0,
            closed(d(2026, 11, 1), d(2026, 12, 1))
        );
        assert_eq!(parse("last year").0, closed(d(2025, 1, 1), d(2026, 1, 1)));
        assert_eq!(
            parse("past 3 days").0,
            closed(d(2026, 12, 4), d(2026, 12, 7))
        );
        assert_eq!(
            parse("last 2 weeks").0,
            closed(d(2026, 11, 23), d(2026, 12, 7))
        );
        assert_eq!(
            parse("past month").0,
            closed(d(2026, 11, 7), d(2026, 12, 7))
        );
        assert_eq!(
            parse("two days ago").0,
            closed(d(2026, 12, 4), d(2026, 12, 5))
        );
        assert_eq!(
            parse("a month ago").0,
            closed(d(2026, 11, 1), d(2026, 12, 1))
        );
        assert_eq!(parse("a year ago").0, closed(d(2025, 1, 1), d(2026, 1, 1)));
    }

    #[test]
    fn months_days_and_years() {
        assert_eq!(parse("may 2025").0, closed(d(2025, 5, 1), d(2025, 6, 1)));
        assert_eq!(parse("in may").0, closed(d(2026, 5, 1), d(2026, 6, 1)));
        assert_eq!(parse("july").0, closed(d(2026, 7, 1), d(2026, 8, 1)));
        assert_eq!(parse("december").0, closed(d(2026, 12, 1), d(2027, 1, 1)));
        assert_eq!(
            parse("last december").0,
            closed(d(2025, 12, 1), d(2026, 1, 1))
        );
        assert_eq!(parse("last march").0, closed(d(2026, 3, 1), d(2026, 4, 1)));
        assert_eq!(parse("14 july").0, closed(d(2026, 7, 14), d(2026, 7, 15)));
        assert_eq!(
            parse("14th of july 2024").0,
            closed(d(2024, 7, 14), d(2024, 7, 15))
        );
        assert_eq!(
            parse("july 14 2025").0,
            closed(d(2025, 7, 14), d(2025, 7, 15))
        );
        // a day later in the year than today means last year's
        assert_eq!(parse("dec 25").0, closed(d(2025, 12, 25), d(2025, 12, 26)));
        assert_eq!(
            parse("2025-07-14").0,
            closed(d(2025, 7, 14), d(2025, 7, 15))
        );
        assert_eq!(parse("2023 tax return").1, "tax return");
    }

    #[test]
    fn seasons() {
        assert_eq!(
            parse("last winter").0,
            closed(d(2025, 12, 1), d(2026, 3, 1))
        );
        // we are in winter now
        assert_eq!(
            parse("this winter").0,
            closed(d(2026, 12, 1), d(2027, 3, 1))
        );
        assert_eq!(parse("summer 2025").0, closed(d(2025, 6, 1), d(2025, 9, 1)));
        assert_eq!(
            parse("in the autumn").0,
            closed(d(2026, 9, 1), d(2026, 12, 1))
        );
        assert_eq!(
            parse("during spring").0,
            closed(d(2026, 3, 1), d(2026, 6, 1))
        );
        // In July, last summer is the year before.
        let july = NaiveDate::from_ymd_opt(2026, 7, 10).unwrap();
        let p = parse_query_on("last summer", july).date.unwrap();
        assert_eq!(p.range.start, Some(local_ms(d(2025, 6, 1))));
    }

    #[test]
    fn open_ranges_and_spans() {
        assert_eq!(parse("since june").0, (Some(d(2026, 6, 1)), None));
        assert_eq!(parse("after june").0, (Some(d(2026, 7, 1)), None));
        assert_eq!(parse("until june").0, (None, Some(d(2026, 7, 1))));
        assert_eq!(parse("before 2020").0, (None, Some(d(2020, 1, 1))));
        assert_eq!(
            parse("from march to may").0,
            closed(d(2026, 3, 1), d(2026, 6, 1))
        );
        assert_eq!(
            parse("between 2023 and 2024").0,
            closed(d(2023, 1, 1), d(2025, 1, 1))
        );
        assert_eq!(parse("trips from march to may").1, "trips");
    }

    #[test]
    fn weekdays_need_context() {
        // Today is Sunday.
        assert_eq!(
            parse("last monday").0,
            closed(d(2026, 11, 30), d(2026, 12, 1))
        );
        assert_eq!(parse("on sunday").0, closed(d(2026, 12, 6), d(2026, 12, 7)));
        assert_eq!(
            parse("last sunday").0,
            closed(d(2026, 11, 29), d(2026, 11, 30))
        );
        no_date("sunday roast");
    }

    #[test]
    fn ambiguous_words_stay_words() {
        no_date("I may go");
        no_date("march for climate");
        no_date("spring cleaning");
        no_date("fall colours");
        no_date("august heat");
        no_date("summer reading list");
        no_date("the last days");
        no_date("page 14");
        no_date("1 day");
        no_date("");
    }

    #[test]
    fn phrase_offsets_and_punctuation() {
        let p = parse_query_on("Zoo, last Summer!", today());
        let m = p.date.unwrap();
        assert_eq!(m.phrase, "last Summer");
        assert_eq!(p.text, "Zoo, !");
        assert_eq!(&"Zoo, last Summer!"[m.start..m.end], "last Summer");
        assert_eq!(m.range.field, DateField::Created);
    }
}
