use crate::text::fold_with_offsets;
use anyhow::Result;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use std::fmt;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Day {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Day {
    pub fn new(year: i32, month: u32, day: u32) -> Option<Day> {
        let fits = (1..=12).contains(&month) && day >= 1 && day <= length(year, month);
        fits.then_some(Day { year, month: month as u8, day: day as u8 })
    }

    pub fn parse(text: &str) -> Option<Day> {
        let mut parts = text.split('-');
        let day = Day::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?)?;
        parts.next().is_none().then_some(day)
    }

    pub fn number(self) -> i64 {
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let of_era = year - era * 400;
        let month = i64::from(self.month);
        let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }

    pub fn from_number(number: i64) -> Day {
        let shifted = number + 719_468;
        let era = shifted.div_euclid(146_097);
        let of_era = shifted - era * 146_097;
        let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let part = (5 * of_year + 2) / 153;
        let month = if part < 10 { part + 3 } else { part - 9 };
        Day {
            year: (year_of_era + era * 400 + i64::from(month <= 2)) as i32,
            month: month as u8,
            day: (of_year - (153 * part + 2) / 5 + 1) as u8,
        }
    }
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

fn length(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Pay,
    Due,
    Ends,
    Renews,
    Meet,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Pay => "pay",
            Kind::Due => "due",
            Kind::Ends => "ends",
            Kind::Renews => "renews",
            Kind::Meet => "meet",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub day: Day,
    pub other: Option<Day>,
    pub is_month: bool,
    pub kind: Kind,
    pub label: String,
    pub line: String,
    pub at: usize,
    pub len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    DayFirst,
    MonthFirst,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Means {
    Is(Kind),
    Nothing,
    By,
    Until,
    Closing,
}

const MONTH: &str = r"(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\.?";
const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAY: &str = r"(3[01]|[12]\d|0?[1-9])";
const YEAR: &str = r"((?:19|20)\d\d)";

const PAY: &[&str] = &[
    "payment due(?: date| on| by)?",
    "payment is due(?: on| by)?",
    "payments? (?:is |are )?due",
    "amount due by",
    "pay by",
    "paid by",
    "payable (?:by|on or before|on|before)",
    "paid (?:on or before|no later than|before)",
    "payment deadline",
    "payment date",
    "next payment(?: date| due)?",
    "(?:balance|total|rent|bill|invoice|fee|premium) (?:is )?due(?: date| on| by)?",
    "auto ?pay(?: date| on)?",
    "will be (?:charged|debited|billed) on",
    "next (?:billing|charge)(?: date)?",
    "han thanh toan",
    "han dong (?:tien|phi|hoc phi)",
    "han tra (?:no|tien|gop)",
    "thanh toan truoc(?: ngay)?",
    "thanh toan cham nhat",
    "ngay den han thanh toan",
    "ngay thanh toan(?: tiep theo)?",
    "dong tien truoc(?: ngay)?",
];
const DUE: &[&str] = &[
    "due date", "due (?:on|by|no later than)", "due", "deadline", "dead line", "no later than", "not later than", "(?:in )?no event later than", "at the latest", "on or before",
    "(?:submit|submitted|return|returned|respond|reply|rsvp|apply|cancel|complete|completed|received|register|file|filed|enroll|claim|redeem|confirm) (?:by|before)",
    "rsvp", "closing date", "applications? close", "last (?:day|date) (?:to|for|of) \\w+", "final date",
    "han nop(?: \\w+){0,2}", "han chot", "han cuoi", "thoi han nop", "cham nhat(?: la)?", "khong qua(?: ngay)?", "den han", "ngay den han",
    "han dang ky", "han hoan thanh", "phai nop truoc", "nop truoc(?: ngay)?",
];
const DATE_DUE: &[&str] = &["date due", "date de(?:parture|adline)"];
const CLOSING: &[&str] = &[
    "ends?(?: at| as of)?",
    "ending(?: at| as of)?",
    "conclud(?:es?|ing)",
    "terminat(?:es?|ing)(?: as of)?",
    "expir(?:es?|ing) (?:at|as of)",
    "up to and including",
    "to and including",
    "through to",
    "ket thuc",
    "cham dut",
];
const ENDS: &[&str] = &[
    "expir(?:es?|y|ing|ation)(?: date| on)?", "date of expir(?:y|ation)", "exp\\.? date", "exp",
    "valid (?:until|till|through|thru|to|up to)", "good (?:until|till|through|thru)", "best before", "best by", "use by",
    "(?:terminates?|terminating|termination|ends?|ending|concludes?|lapses?) (?:date|on|at midnight on|at the close of business on)", "end date", "termination date",
    "(?:warranty|guarantee|lease|contract|policy|coverage|cover|subscription|membership|trial|term|tenancy|visa|permit|offer) (?:ends|expires|until|through|end date|end)",
    "(?:in|full) (?:force|effect) (?:until|through|to|till)", "effective (?:until|through)", "(?:continue|remain in effect|extend|extended) (?:until|through|to)",
    "het han(?: ngay| vao)?", "ngay het han", "han su dung", "hsd", "co gia tri (?:den|toi)(?: het)?", "gia tri den",
    "(?:co )?hieu luc (?:den|toi)(?: het)?", "thoi han (?:den|toi)", "bao hanh (?:den|toi)", "het (?:han )?bao hanh", "han bao hanh",
    "ngay ket thuc", "ket thuc (?:ngay|vao)", "cham dut(?: vao)? ngay", "den het ngay", "han (?:the|visa|ho chieu|cu tru|hop dong)",
];
const RENEWS: &[&str] = &[
    "(?:auto(?:matically)?[- ]?)?renew(?:s|ed|al)?(?: date| on| by)?",
    "renewal is due",
    "ngay gia han",
    "gia han (?:ngay|truoc|vao)",
    "tu dong gia han",
];
const MEET: &[&str] = &[
    "appointment(?: date)?", "departs?", "departure(?: date)?", "depart(?:ing|s)? on", "check[- ]?in(?: date)?", "boarding",
    "(?:exam|test|interview|hearing|court|event|travel|flight|surgery|visit|moving|inspection|graduation|wedding)(?: date| day| is| is on| on| appearance)", "(?:exam|interview|hearing|surgery|inspection|graduation|wedding)", "scheduled (?:for|on)",
    "ngay hen", "lich hen", "ngay tai kham", "tai kham", "hen kham", "khoi hanh", "ngay bay", "ngay thi", "lich thi", "ngay phong van", "ngay kham", "nhan phong", "ngay di",
];
const NOTHING: &[&str] = &[
    "due diligence", "due to", "due course", "not (?:before|prior to)", "(?:no|not) earlier than", "on (?:or|and) after", "khong truoc(?: ngay)?",
    "(?:invoice|issue|issued|order|statement|bill|billing|purchase|print|printed|start|starting|effective|commencement|report|document|letter|contract|agreement|policy|signature|service|delivery|ship|shipping|posting|transaction|file|filing|publication|release|created|creation|modified|revision|review|sale|receipt|current|today'?s|begin|beginning)(?: date)",
    "date of (?:issue|birth|purchase|invoice|service|receipt|this \\w+)", "date issued", "issued(?: on)?", "dated(?: as of)?", "as of", "born(?: on)?", "dob",
    "printed(?: on)?", "created(?: on)?", "updated(?: on)?", "last (?:updated|modified|revised|reviewed)(?: on)?", "revised(?: on)?", "signed(?: on)?", "entered into(?: as of| on)?",
    "from", "since", "beginning(?: on)?", "starting(?: on)?", "starts?(?: on)?", "commenc(?:es?|ing)(?: on)?", "effective(?: as of| on)?", "paid on", "received on", "ordered on", "purchased on", "retrieved(?: on)?", "accessed(?: on)?", "published(?: on)?", "date",
    "ngay (?:lap|cap|sinh|ky|xuat|in|mua|bat dau|dat|giao|nhan|hoa don|tao|dang|ban hanh|phat hanh)", "(?:ke )?tu ngay", "hom nay", "ngay",
];
const BY: &[&str] = &["by", "before", "prior to", "truoc", "truoc ngay"];
const UNTIL: &[&str] = &["until", "till", "through", "thru", "den", "den ngay", "toi ngay"];

fn any_of(phrases: &[&str]) -> Regex {
    let mut sorted: Vec<&str> = phrases.to_vec();
    sorted.sort_by_key(|phrase| std::cmp::Reverse(phrase.len()));
    let joined = sorted.join("|").replace(' ', r"[ \t\u{a0}]+");
    Regex::new(&format!(r"\b(?:{joined})\b")).expect("the phrases are fixed")
}

fn fixed(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern is fixed")
}

static LABELS: LazyLock<Vec<(Means, Regex)>> = LazyLock::new(|| {
    vec![
        (Means::Is(Kind::Pay), any_of(PAY)),
        (Means::Is(Kind::Due), any_of(DUE)),
        (Means::Is(Kind::Due), any_of(DATE_DUE)),
        (Means::Is(Kind::Ends), any_of(ENDS)),
        (Means::Closing, any_of(CLOSING)),
        (Means::Is(Kind::Renews), any_of(RENEWS)),
        (Means::Is(Kind::Meet), any_of(MEET)),
        (Means::Nothing, any_of(NOTHING)),
        (Means::By, any_of(BY)),
        (Means::Until, any_of(UNTIL)),
    ]
});

static ISO: LazyLock<Regex> =
    LazyLock::new(|| fixed(&format!(r"\b{YEAR} ?([-/.]) ?(0?[1-9]|1[0-2]) ?([-/.]) ?{DAY}(?:\b|t\d)")));
static NUMBERS: LazyLock<Regex> =
    LazyLock::new(|| fixed(&format!(r"\b{DAY} ?([-/.]) ?{DAY} ?([-/.]) ?((?:19|20)?\d\d)\b")));
static DAY_MONTH: LazyLock<Regex> = LazyLock::new(|| {
    fixed(&format!(r"\b{DAY}(?:st|nd|rd|th)?\s*(?:day\s+)?(?:of\s+)?[-\s,]*\b{MONTH}[-\s,]*{YEAR}\b"))
});
static MONTH_DAY: LazyLock<Regex> =
    LazyLock::new(|| fixed(&format!(r"\b{MONTH}[-\s]*{DAY}(?:st|nd|rd|th)?\s*,?[-\s]*{YEAR}\b")));
static SPOKEN: LazyLock<Regex> =
    LazyLock::new(|| fixed(&format!(r"\b(?:ngay\s+)?{DAY}\s+thang\s+(0?[1-9]|1[0-2])\s*,?\s*(?:nam\s+)?{YEAR}\b")));
static MONTH_ONLY: LazyLock<Regex> = LazyLock::new(|| fixed(&format!(r"\b{MONTH}\s*,?\s*{YEAR}\b")));
static MONTH_SPOKEN: LazyLock<Regex> =
    LazyLock::new(|| fixed(&format!(r"\bthang\s+(0?[1-9]|1[0-2])\s*(?:/|-|,|\s)\s*(?:nam\s+)?{YEAR}\b")));
static MONTH_NUMBER: LazyLock<Regex> = LazyLock::new(|| fixed(&format!(r"\b(0[1-9]|1[0-2])/{YEAR}\b")));

static TOUCHING: LazyLock<Regex> = LazyLock::new(|| {
    fixed(concat!(
        r"^[\s:;,\-–—|()\[\]*_.#=/]*(?:(?:the|on|of|is|by|at|in|a|ngay|la|vao|luc|het|toi|truoc|",
        r"mon|tue|tues|wed|thu|thur|thurs|fri|sat|sun|monday|tuesday|wednesday|thursday|friday|saturday|sunday|",
        r"thu (?:hai|ba|tu|nam|sau|bay)|chu nhat|midnight|noon|close of business|end of(?: the)? (?:day|business)|",
        r"\d{1,2}(?:[:h]\d{2})?\s*(?:am|pm|a\.m\.?|p\.m\.?|h|gio)?|gmt|utc|est|edt|cst|cdt|mst|mdt|pst|pdt|et|ct|pt)",
        r"[\s:;,\-–—|()\[\]*_.#=/]*)*$"
    ))
});
static SENTENCE_END: LazyLock<Regex> = LazyLock::new(|| fixed(r"[.!?;]\s+\S|\n\s*\n"));
static SHORTENED: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"\b(?:dr|mr|mrs|ms|prof|st|no|vs|approx|inc|ltd|co|corp|tp|q|p|bs|ths|gs|pgs|\d+|\w)$"));
static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
    fixed(r"\b(?:years?|quarters?|months?|weeks?|periods?)\s+(?:ending|ended|ends)(?:\s+(?:on|at|as of))?$")
});
static JOINED: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"(?:\b(?:on|at|is|by|before|than|until|till|through|to|for|of|ngay|vao|luc|la|mon|tue|wed|thu|fri|sat|sun|monday|tuesday|wednesday|thursday|friday|saturday|sunday)|[:–—-])[\s,]*$",
    )
});
static MONEY: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"\b(?:pay|payment|payable|paid|invoice|amount|balance|rent|fee|fees|bill|premium|tuition|instal?lment|loan|tax|usd|vnd|thanh toan|hoa don|tien|hoc phi|so tien|cong no|tra gop)\b|[$€£₫]",
    )
});
static TERM: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"\b(?:valid|validity|lease|term|period|contract|agreement|policy|coverage|covered|covers|warranty|guarantee|insurance|insured|subscription|membership|licen[cs]e|visa|permit|effect|effective|force|offer|tenancy|trial|continue|continues|remain|remains|expire|terminate|extend|extended|extends|hop dong|thoi han|hieu luc|bao hanh|bao hiem|thue|gia tri|goi cuoc|khuyen mai|uu dai|ap dung|the|visa|tam tru)\b",
    )
});
static MUST: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"\b(?:must|shall|please|required|requires?|need|needs|have to|has to|should|due|submit|return|pay|respond|reply|register|confirm|complete|phai|vui long|nop|thanh toan|gui|hoan thanh|dang ky|tra|xac nhan|yeu cau|can|de nghi|bo sung)\b",
    )
});
static AFTER: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"^[\s:,\-–—()]*(?:is |are |la |will be )?(?:the |our |your )?(?:final |last )?(deadline|due date|last day|closing date|cut-?off|expiry date|expiration date|han chot|han cuoi|han nop|ngay het han|het han)\b",
    )
});
static RANGE: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"^[\s,()]*(?:and )?(?:ending |ends |expiring |expires )?(?:to|until|till|through|thru|up to|and including|on|den|den ngay|den het ngay|toi|toi ngay|–|—|-)[\s,()]*(?:and including |the |on |ngay )?$",
    )
});

#[derive(Clone, Copy, Debug)]
struct Written {
    start: usize,
    end: usize,
    day: Day,
    other: Option<Day>,
    is_month: bool,
}

#[derive(Clone, Copy, Debug)]
struct Label {
    start: usize,
    end: usize,
    means: Means,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub order: Order,
    pub is_sure: bool,
}

fn number(text: &str) -> u32 {
    text.parse().unwrap_or(0)
}

fn month_named(name: &str) -> u32 {
    MONTHS.iter().position(|month| name.starts_with(month)).map_or(0, |at| at as u32 + 1)
}

fn is_vietnamese(text: &str) -> bool {
    text.chars()
        .filter(|c| matches!(c, 'đ' | 'Đ' | 'ư' | 'Ư' | 'ơ' | 'Ơ' | 'ạ' | 'ế' | 'ộ' | 'ợ' | 'ấ' | 'ả'))
        .take(2)
        .count()
        == 2
}

pub fn reading(pieces: &[String], at_home: Order) -> Reading {
    let (mut day_first, mut month_first) = (0, 0);
    for piece in pieces {
        for found in NUMBERS.captures_iter(piece).take(400) {
            let (first, second) = (number(&found[1]), number(&found[3]));
            if &found[2] == "." && &found[4] == "." && found[5].len() == 4 {
                day_first += usize::from(second <= 12);
            } else if first > 12 && second <= 12 {
                day_first += 1;
            } else if second > 12 && first <= 12 {
                month_first += 1;
            }
        }
    }
    match (day_first, month_first) {
        (0, 0) if pieces.iter().any(|piece| is_vietnamese(piece)) => Reading { order: Order::DayFirst, is_sure: true },
        (0, 0) => Reading { order: at_home, is_sure: false },
        (_, 0) => Reading { order: Order::DayFirst, is_sure: true },
        (0, _) => Reading { order: Order::MonthFirst, is_sure: true },
        (days, months) if days > months => Reading { order: Order::DayFirst, is_sure: false },
        (days, months) if months > days => Reading { order: Order::MonthFirst, is_sure: false },
        _ => Reading { order: at_home, is_sure: false },
    }
}

fn dates(folded: &str, reading: Reading) -> Vec<Written> {
    let mut all: Vec<Written> = Vec::new();
    let mut add = |start: usize, end: usize, day: Option<Day>, other: Option<Day>, is_month: bool| {
        if let Some(day) = day {
            all.push(Written { start, end, day, other, is_month });
        }
    };
    for found in ISO.captures_iter(folded) {
        if found[2] == found[4] {
            let (from, to) = (found.get(1).map_or(0, |m| m.start()), found.get(5).map_or(0, |m| m.end()));
            add(from, to, Day::new(number(&found[1]) as i32, number(&found[3]), number(&found[5])), None, false);
        }
    }
    for found in NUMBERS.captures_iter(folded) {
        if found[2] != found[4] || (found[5].len() == 2 && &found[2] != "/") {
            continue;
        }
        let year = match (found[5].len(), number(&found[5])) {
            (2, short) if (15..=69).contains(&short) => 2000 + short as i32,
            (4, year) => year as i32,
            _ => continue,
        };
        let (first, second) = (number(&found[1]), number(&found[3]));
        let (by_day, by_month) = (Day::new(year, second, first), Day::new(year, first, second));
        let (day, other) = match reading.order {
            _ if &found[2] == "." => (by_day.or(by_month), None),
            Order::DayFirst if by_day.is_some() => (by_day, by_month),
            Order::MonthFirst if by_month.is_some() => (by_month, by_day),
            _ => (by_day.or(by_month), None),
        };
        let other = other.filter(|other| !reading.is_sure && Some(*other) != day);
        let whole = found.get(0).map_or((0, 0), |m| (m.start(), m.end()));
        add(whole.0, whole.1, day, other, false);
    }
    for found in DAY_MONTH.captures_iter(folded) {
        let whole = found.get(0).map_or((0, 0), |m| (m.start(), m.end()));
        add(
            whole.0,
            whole.1,
            Day::new(number(&found[3]) as i32, month_named(&found[2]), number(&found[1])),
            None,
            false,
        );
    }
    for found in MONTH_DAY.captures_iter(folded) {
        let whole = found.get(0).map_or((0, 0), |m| (m.start(), m.end()));
        add(
            whole.0,
            whole.1,
            Day::new(number(&found[3]) as i32, month_named(&found[1]), number(&found[2])),
            None,
            false,
        );
    }
    for found in SPOKEN.captures_iter(folded) {
        let whole = found.get(0).map_or((0, 0), |m| (m.start(), m.end()));
        add(whole.0, whole.1, Day::new(number(&found[3]) as i32, number(&found[2]), number(&found[1])), None, false);
    }
    for (pattern, is_named) in [(&*MONTH_ONLY, true), (&*MONTH_SPOKEN, false), (&*MONTH_NUMBER, false)] {
        for found in pattern.captures_iter(folded) {
            let month = if is_named { month_named(&found[1]) } else { number(&found[1]) };
            let year = number(&found[2]) as i32;
            let whole = found.get(0).map_or((0, 0), |m| (m.start(), m.end()));
            add(whole.0, whole.1, Day::new(year, month, length(year, month)), None, true);
        }
    }
    all.sort_by_key(|date| (date.start, date.is_month, std::cmp::Reverse(date.end)));
    let mut kept: Vec<Written> = Vec::new();
    for date in all {
        match kept.last_mut() {
            Some(last) if date.start < last.end => {
                if last.is_month && !date.is_month {
                    *last = date;
                }
            }
            _ => kept.push(date),
        }
    }
    kept
}

fn labels(folded: &str) -> Vec<Label> {
    let mut all: Vec<Label> = LABELS
        .iter()
        .flat_map(|(means, pattern)| {
            pattern.find_iter(folded).map(|found| Label { start: found.start(), end: found.end(), means: *means })
        })
        .collect();
    all.sort_by_key(|label| (label.start, std::cmp::Reverse(label.end)));
    let mut kept: Vec<Label> = Vec::new();
    for label in all {
        match kept.last() {
            Some(last) if label.start < last.end => {
                if label.end - label.start > last.end - last.start {
                    kept.pop();
                    kept.push(label);
                }
            }
            _ => kept.push(label),
        }
    }
    kept
}

struct Line {
    start: usize,
    end: usize,
    dates: Vec<usize>,
    labels: Vec<usize>,
}

fn lines(folded: &str, dates: &[Written], labels: &[Label]) -> Vec<Line> {
    let mut out = Vec::new();
    let mut start = 0;
    for part in folded.split_inclusive('\n') {
        let end = start + part.len();
        let within = |at: usize| at >= start && at < end;
        out.push(Line {
            start,
            end,
            dates: (0..dates.len()).filter(|&i| within(dates[i].start)).collect(),
            labels: (0..labels.len())
                .filter(|&i| within(labels[i].start) && matches!(labels[i].means, Means::Is(_) | Means::Nothing))
                .collect(),
        });
        start = end;
    }
    out
}

const IN_SENTENCE: usize = 90;
const AROUND: usize = 120;
const MAX_FOUND: usize = 200;
const MAX_LINE: usize = 260;

fn boundary(text: &str, mut at: usize, up: bool) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at = if up { at + 1 } else { at - 1 };
    }
    at
}

fn ends_sentence(gap: &str) -> bool {
    SENTENCE_END
        .find_iter(gap)
        .any(|end| !gap[end.start()..].starts_with('.') || !SHORTENED.is_match(&gap[..end.start()]))
}

fn around(folded: &str, from: usize, to: usize) -> &str {
    let start = boundary(folded, from.saturating_sub(AROUND), true);
    let end = boundary(folded, to + AROUND, false);
    let before = &folded[start..from];
    let start = boundary(folded, start + SENTENCE_END.find_iter(before).last().map_or(0, |m| m.end() - 1), false);
    let after = &folded[to..end];
    &folded[start.min(from)..to + SENTENCE_END.find(after).map_or(after.len(), |m| m.start())]
}

fn refined(kind: Kind, folded: &str, label: Label, date: Written) -> Kind {
    let context = around(folded, label.start.min(date.start), date.end.max(label.end));
    if kind == Kind::Due && MONEY.is_match(context) {
        Kind::Pay
    } else {
        kind
    }
}

fn in_order(folded: &str, dates: &[Written], labels: &[Label], index: usize) -> Option<Option<Label>> {
    let is_next = |i: usize| {
        let gap = &folded[dates[i].end..dates[i + 1].start];
        gap.len() <= 40
            && !gap.contains("\n\n")
            && !ends_sentence(gap)
            && !has_label(labels, dates[i].end, dates[i + 1].start)
    };
    let first = (0..=index).rev().take_while(|&i| i == index || is_next(i)).last()?;
    let from = if first == 0 { 0 } else { dates[first - 1].end };
    let before: Vec<Label> = labels
        .iter()
        .filter(|label| label.start >= from && label.end <= dates[first].start)
        .filter(|label| matches!(label.means, Means::Is(_) | Means::Nothing))
        .copied()
        .collect();
    let mut row = first;
    while row + 1 < dates.len() && is_next(row) {
        row += 1;
    }
    let count = row - first + 1;
    let is_column = |pair: &[Label]| {
        let gap = &folded[pair[0].end..pair[1].start];
        gap.len() <= 40 && !gap.contains(['.', ';']) && !gap.contains("\n\n")
    };
    let chain = 1 + before.windows(2).rev().take_while(|pair| is_column(pair)).count();
    let columns = if count % chain == 0 { chain } else { count };
    if count < 2
        || columns < 2
        || before.len() < columns
        || chain < columns
        || dates[first].start - before[before.len() - 1].end > 60
    {
        return None;
    }
    Some(Some(before[before.len() - columns + (index - first) % columns]))
}

fn has_label(labels: &[Label], from: usize, to: usize) -> bool {
    labels.iter().any(|label| {
        label.start >= from
            && label.end <= to
            && matches!(label.means, Means::Is(_) | Means::Nothing | Means::Until | Means::Closing)
    })
}

fn beside(folded: &str, dates: &[Written], labels: &[Label], index: usize) -> Option<Option<(Kind, Label)>> {
    let date = dates[index];
    let from = if index == 0 { 0 } else { dates[index - 1].end };
    if date.is_month {
        let label = labels.iter().rev().find(|label| label.end <= date.start && label.start >= from).copied()?;
        let gap = &folded[label.end..date.start];
        let is_plain = matches!(label.means, Means::Is(Kind::Pay | Kind::Due | Kind::Ends | Kind::Renews));
        return match label.means {
            Means::Is(kind) if is_plain && gap.len() <= 30 && TOUCHING.is_match(gap) => {
                Some(Some((refined(kind, folded, label, date), label)))
            }
            _ => Some(None),
        };
    }
    if index > 0 && RANGE.is_match(&folded[from..date.start]) {
        let begin = dates[index - 1].start;
        let context = around(folded, begin, date.end);
        let stands = Label { start: begin, end: date.start, means: Means::Until };
        let label = labels
            .iter()
            .rev()
            .find(|label| label.end <= begin && begin - label.end <= IN_SENTENCE && matches!(label.means, Means::Is(_)))
            .copied()
            .or_else(|| {
                let from = boundary(folded, begin.saturating_sub(IN_SENTENCE), true);
                let term = TERM.find_iter(&folded[from..begin]).last()?;
                Some(Label { start: from + term.start(), end: from + term.end(), means: Means::Until })
            })
            .unwrap_or(stands);
        return Some(TERM.is_match(context).then_some((Kind::Ends, label)));
    }
    if let Some(label) = in_order(folded, dates, labels, index) {
        return Some(label.and_then(|label| match label.means {
            Means::Is(kind) => Some((refined(kind, folded, label, date), label)),
            _ => None,
        }));
    }
    let mut closest = labels.iter().rev().filter(|label| label.end <= date.start && label.start >= from);
    let label = closest.next().copied();
    if let Some(label) = label {
        let gap = &folded[label.end..date.start];
        let is_meeting = label.means == Means::Is(Kind::Meet);
        let touches = gap.len() <= 60 && TOUCHING.is_match(gap) && !(is_meeting && gap.contains('.'));
        let in_sentence = gap.len() <= IN_SENTENCE && !ends_sentence(gap);
        let in_sentence = in_sentence && JOINED.is_match(gap) && !JOINED.is_match(&folded[label.start..label.end]);
        if let Some(period) = PERIOD.find(&folded[boundary(folded, label.start.saturating_sub(24), true)..label.end]) {
            if touches && period.end() > 0 {
                return Some(None);
            }
        }
        match label.means {
            Means::Is(kind) if touches || in_sentence => {
                return Some(Some((refined(kind, folded, label, date), label)));
            }
            Means::Nothing if touches => {
                let earlier = closest.next().copied();
                if let Some(earlier) = earlier {
                    let between = &folded[earlier.end..label.start];
                    if let Means::Is(kind) = earlier.means {
                        if between.len() <= 12 && TOUCHING.is_match(between) {
                            return Some(Some((refined(kind, folded, earlier, date), earlier)));
                        }
                    }
                }
                return Some(None);
            }
            Means::Closing if touches => return Some(Some((Kind::Ends, label))),
            Means::By if touches => {
                let context = around(folded, label.start, date.end);
                return Some(MUST.is_match(context).then(|| (refined(Kind::Due, folded, label, date), label)));
            }
            Means::Until if touches => {
                let context = around(folded, label.start, date.end);
                return Some(TERM.is_match(context).then_some((Kind::Ends, label)));
            }
            _ => {}
        }
    }
    let after = &folded[date.end..boundary(folded, date.end + 60, false)];
    if let Some(found) = AFTER.captures(after).and_then(|found| found.get(1)) {
        let label = Label { start: date.end + found.start(), end: date.end + found.end(), means: Means::Is(Kind::Due) };
        let ends = ["expiry date", "expiration date", "ngay het han", "het han"].contains(&found.as_str());
        let kind = if ends { Kind::Ends } else { refined(Kind::Due, folded, label, date) };
        return Some(Some((kind, label)));
    }
    None
}

fn under_heading(folded: &str, lines: &[Line], labels: &[Label], at: usize, column: usize) -> Option<Label> {
    let count = lines[at].dates.len();
    let mut plain = 0;
    for line in lines[..at].iter().rev().take(80) {
        let words = folded[line.start..line.end].trim();
        if words.is_empty() {
            continue;
        }
        if !line.labels.is_empty() {
            let is_short = words.split_whitespace().count() <= 6 + 4 * count && !words.ends_with(['.', ',', ';']);
            let label = labels[line.labels[column.min(line.labels.len() - 1)]];
            let name = &folded[label.start..label.end];
            let is_name = !JOINED.is_match(name) && (label.means != Means::Is(Kind::Meet) || name.contains(' '));
            return (line.dates.is_empty() && line.labels.len() == count && is_short && is_name).then_some(label);
        }
        if line.dates.is_empty() {
            plain += 1;
            if plain > 3 || words.len() > 80 || words.ends_with('.') {
                return None;
            }
        } else {
            plain = 0;
        }
    }
    None
}

fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn quote(piece: &str, start: usize, end: usize, date: (usize, usize)) -> (String, usize, usize) {
    let spans = crate::answers::sentences(piece);
    let own = spans.iter().find(|span| span.start <= date.0 && span.end >= date.1);
    let (mut from, mut to) = own.map_or((start.min(date.0), end.max(date.1)), |span| (span.start, span.end));
    if start < from && from - start <= 80 {
        from = start;
    }
    to = to.max(date.1);
    let mut before = squeezed(&piece[from..date.0]);
    let shown = squeezed(&piece[date.0..date.1]);
    let mut after = squeezed(&piece[date.1..to]);
    let room = MAX_LINE.saturating_sub(shown.chars().count()) / 2;
    if before.chars().count() > room {
        let skip = before.chars().count() - room;
        before = format!("…{}", before.chars().skip(skip).collect::<String>());
    }
    if after.chars().count() > room {
        after = format!("{}…", after.chars().take(room).collect::<String>());
    }
    let gap = |yes: bool| if yes { " " } else { "" };
    let left = gap(!before.is_empty() && piece[..date.0].ends_with(char::is_whitespace));
    let right = gap(!after.is_empty() && piece[date.1..].starts_with(char::is_whitespace));
    let at = before.len() + left.len();
    (format!("{before}{left}{shown}{right}{after}"), at, shown.len())
}

pub fn scan(piece: &str, reading: Reading) -> Vec<Found> {
    let (folded, offsets) = fold_with_offsets(piece);
    let dates = dates(&folded, reading);
    if dates.is_empty() {
        return Vec::new();
    }
    let labels = labels(&folded);
    let lines = lines(&folded, &dates, &labels);
    let original = |at: usize| offsets.get(at).copied().unwrap_or(piece.len());
    let mut out: Vec<Found> = Vec::new();
    for (index, date) in dates.iter().enumerate() {
        let decided = beside(&folded, &dates, &labels, index).unwrap_or_else(|| {
            let at = lines.iter().position(|line| line.dates.contains(&index))?;
            let column = lines[at].dates.iter().position(|&i| i == index)?;
            let label = under_heading(&folded, &lines, &labels, at, column)?;
            match label.means {
                Means::Is(kind) => Some((refined(kind, &folded, label, *date), label)),
                _ => None,
            }
        });
        let Some((kind, label)) = decided else { continue };
        let place = (original(date.start), original(date.end));
        let named = (original(label.start), original(label.end));
        let (line, at, len) = quote(piece, named.0, named.1, place);
        let found = Found {
            day: date.day,
            other: date.other,
            is_month: date.is_month,
            kind,
            label: squeezed(&piece[named.0..named.1]),
            line,
            at,
            len,
        };
        if !out.iter().any(|known| known.day == found.day && known.kind == found.kind) {
            out.push(found);
        }
        if out.len() == MAX_FOUND {
            break;
        }
    }
    out
}

pub const RULES: i64 = 1;

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS due(
    id INTEGER PRIMARY KEY,
    file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    other TEXT,
    is_month INTEGER NOT NULL,
    kind TEXT NOT NULL,
    page INTEGER,
    label TEXT NOT NULL,
    line TEXT NOT NULL,
    at INTEGER NOT NULL,
    len INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS due_day ON due(day);
CREATE INDEX IF NOT EXISTS due_file ON due(file);
CREATE TABLE IF NOT EXISTS due_seen(
    file INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    size INTEGER NOT NULL, mtime REAL NOT NULL, state TEXT NOT NULL, rules INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS due_done(path TEXT NOT NULL, day TEXT NOT NULL, kind TEXT NOT NULL, PRIMARY KEY(path, day, kind));
CREATE TABLE IF NOT EXISTS due_told(
    path TEXT NOT NULL, day TEXT NOT NULL, kind TEXT NOT NULL, ahead INTEGER NOT NULL, PRIMARY KEY(path, day, kind, ahead)
);
";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Row {
    pub id: i64,
    pub path: String,
    pub file_kind: String,
    pub page: Option<i64>,
    pub day: String,
    pub other: Option<String>,
    pub is_month: bool,
    pub kind: String,
    pub label: String,
    pub before: String,
    pub date: String,
    pub after: String,
    pub is_done: bool,
    pub copies: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Step {
    pub checked: usize,
    pub left: i64,
}

const WAITING: &str = "FROM files f LEFT JOIN due_seen s ON s.file = f.id
    WHERE f.kind IN ('doc', 'pdf', 'image', 'screenshot') AND f.state IN ('done', 'partial')
    AND (s.file IS NULL OR s.size != f.size OR abs(s.mtime - f.mtime) >= 1.0 OR s.state != f.state OR s.rules != ?)";

fn words_of(db: &Connection, file: i64) -> Result<Vec<(Option<i64>, String)>> {
    let mut select = db.prepare_cached(
        "SELECT s.kind, s.loc, f.original FROM segments s JOIN fts f ON f.rowid = s.id
         WHERE s.file = ? AND s.kind IN ('page', 'chunk', 'ocr') ORDER BY s.loc, s.id",
    )?;
    let rows = select.query_map([file], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<f64>>(1)?, row.get::<_, Option<String>>(2)?))
    })?;
    let mut out: Vec<(Option<i64>, String)> = Vec::new();
    for row in rows {
        let (kind, place, Some(words)) = row? else { continue };
        let page = place.filter(|_| kind == "page").map(|page| page as i64);
        match out.last_mut() {
            Some((last, text)) if *last == page => {
                text.push('\n');
                text.push_str(&words);
            }
            _ => out.push((page, words)),
        }
    }
    Ok(out)
}

pub fn look(db: &mut Connection, limit: usize, at_home: Order) -> Result<Step> {
    let files: Vec<(i64, i64, f64, String)> = db
        .prepare(&format!("SELECT f.id, f.size, f.mtime, f.state {WAITING} ORDER BY f.id LIMIT ?"))?
        .query_map(params![RULES, limit as i64], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let transaction = db.transaction()?;
    for (file, size, mtime, state) in &files {
        let parts = words_of(&transaction, *file)?;
        let texts: Vec<String> = parts.iter().map(|(_, text)| text.clone()).collect();
        let reading = reading(&texts, at_home);
        transaction.execute("DELETE FROM due WHERE file = ?", [file])?;
        let mut kept: Vec<(Day, Kind)> = Vec::new();
        for (page, text) in &parts {
            for found in scan(text, reading) {
                if kept.contains(&(found.day, found.kind)) || kept.len() >= MAX_FOUND {
                    continue;
                }
                kept.push((found.day, found.kind));
                transaction.execute(
                    "INSERT INTO due(file, day, other, is_month, kind, page, label, line, at, len)
                     VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    params![
                        file,
                        found.day.to_string(),
                        found.other.map(|day| day.to_string()),
                        found.is_month,
                        found.kind.as_str(),
                        page,
                        found.label,
                        found.line,
                        found.at as i64,
                        found.len as i64
                    ],
                )?;
            }
        }
        transaction.execute(
            "INSERT OR REPLACE INTO due_seen(file, size, mtime, state, rules) VALUES(?, ?, ?, ?, ?)",
            params![file, size, mtime, state, RULES],
        )?;
    }
    transaction.commit()?;
    let left = db.query_row(&format!("SELECT COUNT(*) {WAITING}"), [RULES], |row| row.get(0))?;
    Ok(Step { checked: files.len(), left })
}

fn split(line: &str, at: usize, len: usize) -> Option<(String, String, String)> {
    Some((line.get(..at)?.into(), line.get(at..at + len)?.into(), line.get(at + len..)?.into()))
}

pub fn list_all(db: &Connection, from: Day, to: Option<Day>, with_done: bool) -> Result<Vec<Row>> {
    let last = to.map_or_else(|| "9999-12-31".to_string(), |day| day.to_string());
    let mut select = db.prepare(
        "SELECT d.id, f.path, f.kind, d.page, d.day, d.other, d.is_month, d.kind, d.label, d.line, d.at, d.len,
                EXISTS(SELECT 1 FROM due_done o WHERE o.path = f.path AND o.day = d.day AND o.kind = d.kind)
         FROM due d JOIN files f ON f.id = d.file
         WHERE d.day >= ? AND d.day <= ? AND f.state IN ('done', 'partial') ORDER BY d.day, f.path, d.id",
    )?;
    let rows = select.query_map(params![from.to_string(), last], |row| {
        let line: String = row.get(9)?;
        let (at, len) = (row.get::<_, i64>(10)? as usize, row.get::<_, i64>(11)? as usize);
        let (before, date, after) = split(&line, at, len).unwrap_or((String::new(), line, String::new()));
        Ok(Row {
            id: row.get(0)?,
            path: row.get(1)?,
            file_kind: row.get(2)?,
            page: row.get(3)?,
            day: row.get(4)?,
            other: row.get(5)?,
            is_month: row.get(6)?,
            kind: row.get(7)?,
            label: row.get(8)?,
            before,
            date,
            after,
            is_done: row.get(12)?,
            copies: 0,
        })
    })?;
    let mut out = rows.collect::<rusqlite::Result<Vec<Row>>>()?;
    out.retain(|row| with_done || !row.is_done);
    Ok(out)
}

pub fn list(db: &Connection, from: Day, to: Option<Day>, with_done: bool) -> Result<Vec<Row>> {
    let mut out: Vec<Row> = Vec::new();
    for row in list_all(db, from, to, with_done)? {
        let same = |known: &&mut Row| {
            (&known.kind, known.is_done) == (&row.kind, row.is_done)
                && (&known.before, &known.date, &known.after) == (&row.before, &row.date, &row.after)
        };
        match out.iter_mut().rev().take_while(|known| known.day == row.day).find(same) {
            Some(known) => known.copies += 1,
            None => out.push(row),
        }
    }
    Ok(out)
}

fn copies_of(db: &Connection, id: i64) -> Result<Vec<(String, String, String)>> {
    let mut select = db.prepare(
        "SELECT f.path, d.day, d.kind FROM due d JOIN files f ON f.id = d.file
         JOIN due own ON own.id = ? AND own.day = d.day AND own.kind = d.kind AND own.line = d.line",
    )?;
    let rows = select.query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn set_done(db: &Connection, id: i64, is_done: bool) -> Result<()> {
    for (path, day, kind) in copies_of(db, id)? {
        let change = if is_done {
            "INSERT OR IGNORE INTO due_done(path, day, kind) VALUES(?, ?, ?)"
        } else {
            "DELETE FROM due_done WHERE path = ? AND day = ? AND kind = ?"
        };
        db.execute(change, params![path, day, kind])?;
    }
    Ok(())
}

pub const AHEAD: [i64; 3] = [7, 1, 0];

pub fn to_tell(db: &Connection, today: Day) -> Result<Vec<(Row, i64)>> {
    let last = Day::from_number(today.number() + AHEAD[0]);
    let mut out = Vec::new();
    for row in list(db, today, Some(last), false)? {
        let Some(day) = Day::parse(&row.day) else { continue };
        let left = day.number() - today.number();
        let Some(ahead) = AHEAD.iter().rev().copied().find(|ahead| left <= *ahead) else { continue };
        let is_told = db
            .query_row(
                "SELECT 1 FROM due_told WHERE path = ? AND day = ? AND kind = ? AND ahead <= ?",
                params![row.path, row.day, row.kind, ahead],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !is_told {
            out.push((row, left));
        }
    }
    Ok(out)
}

pub fn told(db: &Connection, rows: &[(Row, i64)]) -> Result<()> {
    for (row, left) in rows {
        let Some(ahead) = AHEAD.iter().rev().copied().find(|ahead| left <= ahead) else { continue };
        for (path, day, kind) in copies_of(db, row.id)? {
            db.execute(
                "INSERT OR IGNORE INTO due_told(path, day, kind, ahead) VALUES(?, ?, ?, ?)",
                params![path, day, kind, ahead],
            )?;
        }
    }
    Ok(())
}

pub fn clear(db: &Connection) -> Result<()> {
    db.execute_batch("DELETE FROM due; DELETE FROM due_seen;")?;
    Ok(())
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace(['\r', '\n'], " ")
}

fn folded_line(line: &str) -> String {
    let mut out = String::new();
    let mut room = 74;
    for c in line.chars() {
        if c.len_utf8() > room {
            out.push_str("\r\n ");
            room = 73;
        }
        room -= c.len_utf8();
        out.push(c);
    }
    out.push_str("\r\n");
    out
}

pub fn calendar(rows: &[Row], today: Day) -> String {
    let stamp = today.to_string().replace('-', "");
    let mut out =
        String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//nhxzjt//Effodio//EN\r\nCALSCALE:GREGORIAN\r\n");
    for row in rows {
        let Some(day) = Day::parse(&row.day) else { continue };
        let name = std::path::Path::new(&row.path).file_name().map(|name| name.to_string_lossy().into_owned());
        let mark = blake3::hash(format!("{}|{}|{}", row.path, row.day, row.kind).as_bytes()).to_hex();
        let next = Day::from_number(day.number() + 1).to_string().replace('-', "");
        let title = format!("{}: {}", row.label, name.unwrap_or_default());
        out.push_str("BEGIN:VEVENT\r\n");
        out.push_str(&folded_line(&format!("UID:{}@effodio", &mark[..32])));
        out.push_str(&format!("DTSTAMP:{stamp}T000000Z\r\n"));
        out.push_str(&format!("DTSTART;VALUE=DATE:{}\r\nDTEND;VALUE=DATE:{next}\r\n", row.day.replace('-', "")));
        out.push_str(&folded_line(&format!("SUMMARY:{}", escaped(&title))));
        out.push_str(&folded_line(&format!(
            "DESCRIPTION:{}",
            escaped(&format!("{}{}{}", row.before, row.date, row.after))
        )));
        out.push_str("TRANSP:TRANSPARENT\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-P1D\r\n");
        out.push_str(&folded_line(&format!("DESCRIPTION:{}", escaped(&title))));
        out.push_str("END:VALARM\r\nEND:VEVENT\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}

#[cfg(windows)]
pub fn at_home() -> Order {
    use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IDATE};
    let mut value = [0u16; 4];
    let read = unsafe { GetLocaleInfoEx(std::ptr::null(), LOCALE_IDATE, value.as_mut_ptr(), value.len() as i32) };
    if read > 0 && value[0] == u16::from(b'0') {
        Order::MonthFirst
    } else {
        Order::DayFirst
    }
}

#[cfg(not(windows))]
pub fn at_home() -> Order {
    Order::DayFirst
}

#[cfg(windows)]
pub fn today() -> Day {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut now = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    Day { year: i32::from(now.wYear), month: now.wMonth as u8, day: now.wDay as u8 }
}

#[cfg(not(windows))]
pub fn today() -> Day {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    Day::from_number((now.as_secs() / 86_400) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Reading = Reading { order: Order::MonthFirst, is_sure: false };

    fn read(text: &str) -> Vec<(String, Kind)> {
        let how = reading(&[text.to_string()], Order::MonthFirst);
        scan(text, how).into_iter().map(|found| (found.day.to_string(), found.kind)).collect()
    }

    fn one(text: &str) -> (String, Kind) {
        let all = read(text);
        assert_eq!(all.len(), 1, "{text}: {all:?}");
        all.into_iter().next().unwrap()
    }

    #[test]
    fn a_day_and_its_number_are_the_same_thing() {
        assert_eq!(Day::new(1970, 1, 1).unwrap().number(), 0);
        for number in (-200_000..200_000).step_by(37) {
            assert_eq!(Day::from_number(number).number(), number);
        }
        assert_eq!(Day::from_number(Day::new(2027, 12, 31).unwrap().number() + 1).to_string(), "2028-01-01");
        assert_eq!(Day::new(2027, 2, 29), None);
        assert_eq!(Day::parse("2028-02-29"), Day::new(2028, 2, 29));
        assert_eq!(Day::parse("2028-2"), None);
    }

    #[test]
    fn english_sentences_say_what_is_due() {
        for (text, day, kind) in [
            ("Please pay by 5 p.m. on Friday, January 8, 2027.", "2027-01-08", Kind::Pay),
            ("Amount due: $310.00. Due date: Jan 8, 2027", "2027-01-08", Kind::Pay),
            ("Essay due 3rd of March, 2027, at noon", "2027-03-03", Kind::Due),
            ("Applications must reach us before 14 May 2027.", "2027-05-14", Kind::Due),
            ("May 14, 2027 is the last day to register.", "2027-05-14", Kind::Due),
            ("This lease runs from February 1, 2026 through January 31, 2027.", "2027-01-31", Kind::Ends),
            ("Passport. Date of issue 05 JAN 2020 Date of expiry 04 JAN 2030", "2030-01-04", Kind::Ends),
            ("Warranty valid until March 2028", "2028-03-31", Kind::Ends),
            ("Your plan auto-renews on 2027-06-30.", "2027-06-30", Kind::Renews),
            ("Your appointment with Dr. Lee is on 12 Feb 2027 at 9.", "2027-02-12", Kind::Meet),
        ] {
            assert_eq!(one(text), (day.to_string(), kind), "{text}");
        }
    }

    #[test]
    fn vietnamese_sentences_say_what_is_due() {
        for (text, day, kind) in [
            ("Hạn thanh toán: 05/01/2027. Vui lòng thanh toán đúng hạn.", "2027-01-05", Kind::Pay),
            ("Nộp báo cáo chậm nhất ngày 7 tháng 2 năm 2027.", "2027-02-07", Kind::Due),
            ("Vui lòng nộp hồ sơ trước ngày 15/03/2027.", "2027-03-15", Kind::Due),
            ("Hợp đồng thuê nhà có hiệu lực từ ngày 01/02/2026 đến ngày 31/01/2027.", "2027-01-31", Kind::Ends),
            ("Bảo hành đến 12/03/2028 tại mọi cửa hàng.", "2028-03-12", Kind::Ends),
            ("Lịch tái khám: 15 tháng 2 năm 2027", "2027-02-15", Kind::Meet),
        ] {
            assert_eq!(one(text), (day.to_string(), kind), "{text}");
        }
    }

    #[test]
    fn dates_nothing_depends_on_are_left_out() {
        for text in [
            "The festival ended on 3 May 2027.",
            "Date of birth: 04/02/1990",
            "Invoice date: January 5, 2027",
            "Report created on 2027-01-05, last updated 2027-02-05.",
            "Visit us at the fair, 3/12/2027",
            "Sales for the quarter ending March 31, 2027 rose by a tenth.",
            "The due diligence session was held on May 21, 2027.",
            "IBM shall pay the fee on each first day, but not before July 1, 2027.",
            "From April to June 2027 the mission will study the sun.",
            "Version 1.12.27 fixes the clock.",
            "",
        ] {
            assert_eq!(read(text), [], "{text}");
        }
    }

    #[test]
    fn columns_of_a_table_keep_their_meaning() {
        let bill = "Invoice No. Invoice date Due date\nINV-1 14/12/2026 13/01/2027";
        assert_eq!(read(bill), [("2027-01-13".to_string(), Kind::Pay)]);
        let work = "Bài tập   Hạn nộp\nBài 1   05/02/2027\nBài 2   19/02/2027";
        assert_eq!(read(work), [("2027-02-05".to_string(), Kind::Due), ("2027-02-19".to_string(), Kind::Due)]);
    }

    #[test]
    fn the_order_of_day_and_month_is_taken_from_the_file_or_said_to_be_open() {
        let open = scan("Expiry date: 04/03/2031", HERE);
        assert_eq!((open[0].day.to_string(), open[0].other), ("2031-04-03".into(), Day::new(2031, 3, 4)));
        let told = "Issued 25/12/2026. Expiry date: 04/03/2031";
        assert_eq!(reading(&[told.into()], Order::MonthFirst), Reading { order: Order::DayFirst, is_sure: true });
        let sure = scan(told, reading(&[told.into()], Order::MonthFirst));
        assert_eq!((sure[0].day.to_string(), sure[0].other), ("2031-03-04".into(), None));
        assert_eq!(reading(&["Gültig bis 04.03.2031".into()], Order::MonthFirst).order, Order::DayFirst);
    }

    #[test]
    fn the_line_is_the_file_word_for_word_with_the_date_marked() {
        let text = "Dear tenant,\n\nThe lease ends on\n31 January 2027 unless renewed. Kind regards";
        let found = &scan(text, HERE)[0];
        assert_eq!(found.line, "The lease ends on 31 January 2027 unless renewed.");
        assert_eq!(&found.line[found.at..found.at + found.len], "31 January 2027");
        let long = format!("Note {} pay by May 3, 2027 {}", "word ".repeat(200), "more ".repeat(200));
        let found = &scan(&long, HERE)[0];
        assert!(found.line.chars().count() <= MAX_LINE + 4 && found.line.starts_with('…') && found.line.ends_with('…'));
        assert_eq!(&found.line[found.at..found.at + found.len], "May 3, 2027");
    }

    #[test]
    fn a_sentence_may_open_with_any_sign() {
        for sign in ["“", "‘", "•", "→", "…", "–", "✓", "期", "😀", "\u{fffd}"] {
            for (text, day, kind) in [
                (format!("Thank you. {sign}Amount due: $310.00 by 12 January 2027"), "2027-01-12", Kind::Pay),
                (
                    format!("Read this! {sign} The warranty is valid until 31 January 2027. {sign} Bye"),
                    "2027-01-31",
                    Kind::Ends,
                ),
                (
                    format!("Kính gửi quý khách. {sign} Hạn thanh toán: 25/01/2027. {sign}Xin cảm ơn"),
                    "2027-01-25",
                    Kind::Pay,
                ),
            ] {
                assert_eq!(one(&text), (day.to_string(), kind), "{text}");
            }
        }
    }

    proptest::proptest! {
        #[test]
        fn any_text_is_read_without_harm(text in "(\\PC|due |ngày |đến |until |by |\\. “|; •|\\? 期|12/03/2027|3 May 2027|/|\\.|0|1|2027|May |\\n| ){0,80}") {
            for found in scan(&text, HERE) {
                proptest::prop_assert!(found.line.get(found.at..found.at + found.len).is_some());
                proptest::prop_assert!(Day::new(found.day.year, found.day.month.into(), found.day.day.into()).is_some());
            }
        }
    }
}
