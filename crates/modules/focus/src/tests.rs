use super::*;
#[test]
fn arithmetic() {
    for (s, v) in [
        ("50,000×10%", 5000.),
        ("200+10%−5%", 209.),
        ("2^3^2", 512.),
        ("-2^2", -4.),
        ("7%4", 3.),
        ("sqrt(9)÷.5", 6.),
        ("log(100)+ln(e)", 3.),
        ("abs(-2)+ceil(.1)+floor(.9)+round(.5)", 4.),
        ("cos(pi)+sin(0)+tan(0)", -1.),
    ] {
        assert_eq!(calc::evaluate(s), Ok(v), "{s}")
    }
    for s in ["", "1/0", "2%0", "9^999", "sqrt(-1)", "1,23", "()", "2+", "1/0^0/0"] {
        assert!(calc::evaluate(s).is_err(), "{s}")
    }
    for n in [100, 101] {
        assert_eq!(calc::evaluate(&format!("{}2{}", "(".repeat(n), ")".repeat(n))).is_ok(), n == 100)
    }
    assert!(calc::evaluate(&"1".repeat(501)).is_err());
    assert_eq!(calc::show(-12345.60), "-12,345.6");
    assert_eq!(calc::show(0.003), "0.003");
    assert_eq!(calc::show(0.1 + 0.2), "0.3");
}
#[test]
fn conversions() -> AppResult<()> {
    for (s, t) in [("3평 m2", (3., "평", "m2")), ("5 ft in cm", (5., "ft", "cm")), ("100km mi", (100., "km", "mi"))] {
        assert_eq!(units::parse(s)?, t)
    }
    for u in units::list() {
        assert!((units::convert(1., u.id, u.symbol)? - 1.).abs() < 1e-9)
    }
    assert_eq!(units::convert(1., "MiB", "KB")?, 1048.576);
    assert!((units::convert(32., "F", "C")?).abs() < 1e-9);
    assert!(units::convert(-1., "K", "C").is_err());
    assert!(units::convert(1., "m", "g").is_err());
    Ok(())
}
#[test]
fn calendar() -> AppResult<()> {
    use days::*;
    for n in Date(1900, 1, 1).num()..=Date(2200, 12, 31).num() {
        assert_eq!(Date::at(n).num(), n)
    }
    for (date, repeat, today, want, diff) in [
        ("2024-02-29", "yearly", "2025-02-27", "2025-02-28", 1),
        ("2024-01-31", "monthly", "2024-02-01", "2024-02-29", 28),
        ("2024-01-31", "weekly", "2024-02-01", "2024-02-07", 6),
        ("2024-01-31", "none", "2024-02-01", "2024-01-31", -1),
    ] {
        let d = Day { id: String::new(), title: String::new(), date: date.into(), repeat: repeat.into(), zone: None };
        assert_eq!(next(&d, today)?, (want.into(), diff))
    }
    assert!(Date::parse("2100-02-29").is_err());
    Ok(())
}
#[test]
fn checklist() {
    let h = habits::Habit {
        id: String::new(),
        title: String::new(),
        weekdays: [true, false, false, false, true, false, false],
        done: ["2024-01-05".into()].into(),
    };
    assert_eq!(habits::streak(&h, "2024-01-08"), 1);
    assert_eq!(habits::streak(&h, "2024-01-09"), 0);
    assert_eq!(habits::week(&h, "2024-01-07"), [Some(false), None, None, None, Some(true), None, None]);
    let n = [("a".into(), "메모\n회의 A".into()), ("b".into(), "회의 A".into()), ("c".into(), "회의 a".into())];
    assert_eq!(notes::search(&n, "ㅎㅇ A"), ["b", "a"])
}
#[test]
fn ledger() -> AppResult<()> {
    use usage::*;
    let mut l = Ledger::default();
    l.exclude(&["skip".into()]);
    for (at_unix, kind) in [
        (-10, Front("a".into())),
        (10, Idle),
        (20, Locked),
        (30, Active),
        (35, Asleep),
        (40, Unlocked),
        (50, Awake),
        (49, Idle),
        (60, Front("skip".into())),
        (70, Stopped),
    ] {
        l.hear(Event { at_unix, kind })
    }
    let l = Ledger::restore(&l.snapshot())?;
    assert!(Ledger::restore("bad").is_err());
    assert_eq!(l.day("1969-12-31", 0).total, 10);
    assert_eq!(
        l.day("1970-01-01", 0),
        Day { apps: vec![("a".into(), 20)], total: 20, longest_break: 40, hours: at_midnight(20) }
    );
    Ok(())
}
#[test]
fn exceptions() -> AppResult<()> {
    let s = "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:회\r\n 의\\,실\r\nDTSTART:20240101T160000Z
DURATION:PT1H30M
RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4
EXDATE:20240103T160000Z
END:VEVENT
BEGIN:VEVENT
UID:a
RECURRENCE-ID:20240108T160000Z
DTSTART:20240109T100000Z
END:VEVENT
BEGIN:VEVENT
UID:a
RECURRENCE-ID:20240110T160000Z
STATUS:CANCELLED
END:VEVENT";
    let v = ics::events(s, "2024-01-01", "2024-01-31", |_| 540)?;
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].day, "2024-01-02");
    assert_eq!(v[0].title, "회의,실");
    assert_eq!(v[0].end_unix, v[0].start_unix.map(|t| t + 5400));
    assert_eq!(v[1].day, "2024-01-09");
    Ok(())
}
#[test]
fn recurrence() -> AppResult<()> {
    for (rule, count, partial) in [
        ("DAILY;INTERVAL=2;UNTIL=20240105", 3, false),
        ("MONTHLY;BYMONTHDAY=31", 7, false),
        ("YEARLY;BYMONTH=2", 1, true),
        ("YEARLY", 1, false),
    ] {
        let start = if rule.starts_with("MONTHLY") { "20240131" } else { "20240101" };
        let v = ics::events(
            &format!("BEGIN:VEVENT\nDTSTART;VALUE=DATE:{start}\nRRULE:FREQ={rule}\nEND:VEVENT"),
            "2024-01-01",
            "2024-12-31",
            |_| -300,
        )?;
        assert_eq!(v.len(), count);
        assert!(v[0].all_day);
        assert_eq!(v[0].partial, partial)
    }
    Ok(())
}
#[test]
fn daylight() -> AppResult<()> {
    let s = "BEGIN:VTIMEZONE
TZID:East
BEGIN:STANDARD
DTSTART:20231105T020000
TZOFFSETFROM:-0400
TZOFFSETTO:-0500
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:20230312T020000
TZOFFSETFROM:-0500
TZOFFSETTO:-0400
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU
END:DAYLIGHT
END:VTIMEZONE
BEGIN:VEVENT
DTSTART;TZID=East:20240309T090000
RRULE:FREQ=DAILY;COUNT=2
END:VEVENT";
    let v = ics::events(s, "2024-03-09", "2024-03-10", |_| 0)?;
    assert_eq!(v[1].start_unix, v[0].start_unix.map(|t| t + 23 * 3600));
    Ok(())
}
#[test]
fn limits() {
    for s in [
        "x".repeat(5 * 1024 * 1024 + 1),
        "BEGIN:VEVENT\nEND:VEVENT\n".repeat(20001),
        "BEGIN:VEVENT\nDTSTART:20000101\nRRULE:FREQ=DAILY;COUNT=2001\nEND:VEVENT".into(),
    ] {
        assert_eq!(
            ics::events(&s, "2000-01-01", "2010-01-01", |_| 0).err().map(|e| e.code),
            Some(ol_core::ErrorCode::InvalidInput)
        )
    }
}
#[test]
fn floating() -> AppResult<()> {
    let v = ics::events(
        "BEGIN:VEVENT\nDTSTART:19700101T090000\nDTEND:19700101T100000\nLOCATION:A\\;B\nEND:VEVENT",
        "1970-01-01",
        "1970-01-01",
        |_| 540,
    )?;
    assert_eq!(v[0].start_unix, Some(0));
    assert_eq!(v[0].end_unix, Some(3600));
    assert_eq!(v[0].location, "A;B");
    Ok(())
}

#[test]
fn forgetting_the_past_keeps_the_present() {
    use usage::{Event, Kind, Ledger};
    let mut l = Ledger::new();
    let at = |d: i64, s: i64| d * 86_400 + s;
    for (t, k) in [
        (at(1, 0), Kind::Front("a".into())),
        (at(1, 100), Kind::Stopped),
        (at(2, 0), Kind::Front("b".into())),
        (at(2, 50), Kind::Idle),
        (at(2, 80), Kind::Active),
        (at(5, 10), Kind::Front("c".into())),
        (at(5, 40), Kind::Idle),
    ] {
        l.hear(Event { at_unix: t, kind: k });
    }
    let before = l.day("1970-01-06", 0);
    l.prune(at(5, 0));
    assert_eq!(l.day("1970-01-06", 0), before);
    assert_eq!(l.day("1970-01-03", 0).total, 0);
    let mut now = l.clone();
    now.touch(at(5, 100));
    assert_eq!(now.day("1970-01-06", 0).longest_break, 60);
}

fn at_midnight(seconds: i64) -> [i64; 24] {
    let mut h = [0; 24];
    h[0] = seconds;
    h
}

#[test]
fn time_is_split_at_the_hour() {
    use usage::{Event, Kind, Ledger};
    let mut l = Ledger::new();
    // From 01:50 to 03:10 in one app, in a zone nine hours ahead of UTC.
    let at = |h: i64, m: i64| 10 * 86_400 - 9 * 3600 + h * 3600 + m * 60;
    l.hear(Event { at_unix: at(1, 50), kind: Kind::Front("a".into()) });
    l.hear(Event { at_unix: at(3, 10), kind: Kind::Stopped });
    let d = l.day("1970-01-11", 540);
    assert_eq!((d.hours[1], d.hours[2], d.hours[3], d.total), (600, 3600, 600, 4800));
    assert_eq!(d.hours.iter().sum::<i64>(), d.total);
}

#[test]
fn setting_the_clock_adds_and_loses_nothing_much() {
    use usage::{Event, Kind, Ledger};
    let front = |at_unix| Event { at_unix, kind: Kind::Front("a".into()) };
    let stop = |at_unix| Event { at_unix, kind: Kind::Stopped };
    // Ten minutes in, the clock jumps five hours ahead; five more minutes follow.
    let mut l = Ledger::new();
    l.hear(front(1000));
    l.clock_set(1600, 1600 + 18_000);
    l.hear(stop(1600 + 18_000 + 300));
    assert_eq!(l.day("1970-01-01", 0).total, 900);
    // Set back by an hour: counting goes on at once instead of waiting for the hour to pass.
    let mut l = Ledger::new();
    l.hear(front(10_000));
    l.clock_set(10_600, 7_000);
    l.hear(stop(7_300));
    assert_eq!(l.day("1970-01-01", 0).total, 300);
    // Nothing was being counted: nothing starts.
    let mut l = Ledger::new();
    l.hear(front(10));
    l.hear(stop(20));
    l.clock_set(30, 4_000);
    l.hear(stop(5_000));
    assert_eq!(l.day("1970-01-01", 0).total, 10);
}

#[test]
fn units_follow_their_definitions() -> AppResult<()> {
    for (n, from, to, want) in [
        (1.0, "in", "cm", 2.54),
        (1.0, "ft", "in", 12.0),
        (1.0, "mi", "m", 1609.344),
        (1.0, "lb", "g", 453.592_37),
        (1.0, "oz", "g", 28.349_523_125),
        (1.0, "kg", "g", 1000.0),
        (1.0, "h", "min", 60.0),
        (2.0, "min", "s", 120.0),
        (100.0, "C", "F", 212.0),
        (0.0, "K", "C", -273.15),
        (1.0, "GiB", "MiB", 1024.0),
        (1.0, "GB", "MB", 1000.0),
    ] {
        let got = units::convert(n, from, to)?;
        assert!((got - want).abs() < want.abs().max(1.0) * 1e-9, "{n} {from} = {got} {to}, not {want}");
    }
    Ok(())
}
