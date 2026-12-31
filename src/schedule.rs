//! Timezone-aware product trading schedules.
//!
//! The calendars in `CalendarBook` store date-level exceptions (holidays,
//! partial sessions, early closes). This module combines those exceptions with
//! each product's regular local-time sessions and evaluates them in UTC, so
//! daylight saving and overnight sessions are handled consistently.

use chrono::{
    DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc, Weekday,
};
use chrono_tz::Tz;

use crate::model::{beijing_tz, CalendarBook, CalendarRegion, LocalWindow, MarketId, SessionId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductId {
    SgeAu9999,
    SgeTd,
    ShfeAu,
    ComexGc,
    JpxGold,
    McxGold,
    DgcxGold,
    LondonSpot,
    LbmaGold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Day,
    Night,
}

#[derive(Debug, Clone, Copy)]
pub struct SessionSpec {
    pub open_min: u16,
    pub close_min: u16,
    pub open_day_offset: i8,
    pub close_day_offset: i8,
    pub kind: SessionKind,
}

pub struct ProductSchedule {
    pub region: CalendarRegion,
    pub tz: Tz,
    pub sessions: &'static [SessionSpec],
}

const SGE_DAY: SessionSpec = SessionSpec {
    open_min: 9 * 60,
    close_min: 15 * 60 + 30,
    open_day_offset: 0,
    close_day_offset: 0,
    kind: SessionKind::Day,
};
const SGE_NIGHT: SessionSpec = SessionSpec {
    open_min: 20 * 60,
    close_min: 2 * 60 + 30,
    open_day_offset: 0,
    close_day_offset: 1,
    kind: SessionKind::Night,
};
const SHFE_DAY_1: SessionSpec = SessionSpec {
    open_min: 9 * 60,
    close_min: 11 * 60 + 30,
    open_day_offset: 0,
    close_day_offset: 0,
    kind: SessionKind::Day,
};
const SHFE_DAY_2: SessionSpec = SessionSpec {
    open_min: 13 * 60 + 30,
    close_min: 15 * 60,
    open_day_offset: 0,
    close_day_offset: 0,
    kind: SessionKind::Day,
};
const SHFE_NIGHT: SessionSpec = SessionSpec {
    open_min: 21 * 60,
    close_min: 2 * 60 + 30,
    open_day_offset: 0,
    close_day_offset: 1,
    kind: SessionKind::Night,
};
const COMEX_SESSION: SessionSpec = SessionSpec {
    open_min: 17 * 60,
    close_min: 16 * 60,
    open_day_offset: -1,
    close_day_offset: 0,
    kind: SessionKind::Day,
};
const JPX_DAY: SessionSpec = SessionSpec {
    open_min: 8 * 60 + 45,
    close_min: 15 * 60 + 45,
    open_day_offset: 0,
    close_day_offset: 0,
    kind: SessionKind::Day,
};
const JPX_NIGHT: SessionSpec = SessionSpec {
    open_min: 17 * 60,
    close_min: 6 * 60,
    open_day_offset: 0,
    close_day_offset: 1,
    kind: SessionKind::Night,
};
const MCX_SESSION: SessionSpec = SessionSpec {
    open_min: 9 * 60,
    close_min: 23 * 60 + 30,
    open_day_offset: 0,
    close_day_offset: 0,
    kind: SessionKind::Day,
};
const DGCX_SESSION: SessionSpec = SessionSpec {
    open_min: 7 * 60,
    close_min: 23 * 60 + 55,
    open_day_offset: 0,
    close_day_offset: 0,
    kind: SessionKind::Day,
};
const LONDON_SPOT_SESSION: SessionSpec = SessionSpec {
    open_min: 0,
    close_min: 0,
    open_day_offset: 0,
    close_day_offset: 1,
    kind: SessionKind::Day,
};
const LBMA_SESSION: SessionSpec = SessionSpec {
    open_min: 8 * 60,
    close_min: 17 * 60,
    open_day_offset: 0,
    close_day_offset: 0,
    kind: SessionKind::Day,
};

const SGE_SESSIONS: &[SessionSpec] = &[SGE_DAY, SGE_NIGHT];
const SHFE_SESSIONS: &[SessionSpec] = &[SHFE_DAY_1, SHFE_DAY_2, SHFE_NIGHT];
const COMEX_SESSIONS: &[SessionSpec] = &[COMEX_SESSION];
const JPX_SESSIONS: &[SessionSpec] = &[JPX_DAY, JPX_NIGHT];
const MCX_SESSIONS: &[SessionSpec] = &[MCX_SESSION];
const DGCX_SESSIONS: &[SessionSpec] = &[DGCX_SESSION];
const LONDON_SPOT_SESSIONS: &[SessionSpec] = &[LONDON_SPOT_SESSION];
const LBMA_SESSIONS: &[SessionSpec] = &[LBMA_SESSION];

pub fn market_product(market: MarketId) -> ProductId {
    match market {
        MarketId::London => ProductId::LondonSpot,
        MarketId::NewYork => ProductId::ComexGc,
        MarketId::Shanghai => ProductId::SgeAu9999,
        MarketId::ShanghaiTd => ProductId::SgeTd,
        MarketId::Shfe => ProductId::ShfeAu,
    }
}

fn product_schedule(product: ProductId) -> ProductSchedule {
    match product {
        ProductId::SgeAu9999 | ProductId::SgeTd => ProductSchedule {
            region: CalendarRegion::China,
            tz: chrono_tz::Asia::Shanghai,
            sessions: SGE_SESSIONS,
        },
        ProductId::ShfeAu => ProductSchedule {
            region: CalendarRegion::China,
            tz: chrono_tz::Asia::Shanghai,
            sessions: SHFE_SESSIONS,
        },
        ProductId::ComexGc => ProductSchedule {
            region: CalendarRegion::NewYork,
            tz: chrono_tz::America::Chicago,
            sessions: COMEX_SESSIONS,
        },
        ProductId::JpxGold => ProductSchedule {
            region: CalendarRegion::Tokyo,
            tz: chrono_tz::Asia::Tokyo,
            sessions: JPX_SESSIONS,
        },
        ProductId::McxGold => ProductSchedule {
            region: CalendarRegion::India,
            tz: chrono_tz::Asia::Kolkata,
            sessions: MCX_SESSIONS,
        },
        ProductId::DgcxGold => ProductSchedule {
            region: CalendarRegion::Dubai,
            tz: chrono_tz::Asia::Dubai,
            sessions: DGCX_SESSIONS,
        },
        ProductId::LondonSpot => ProductSchedule {
            region: CalendarRegion::London,
            tz: chrono_tz::Europe::London,
            sessions: LONDON_SPOT_SESSIONS,
        },
        ProductId::LbmaGold => ProductSchedule {
            region: CalendarRegion::London,
            tz: chrono_tz::Europe::London,
            sessions: LBMA_SESSIONS,
        },
    }
}

pub fn market_open(
    market: MarketId,
    now: DateTime<FixedOffset>,
    calendar: Option<&CalendarBook>,
) -> bool {
    is_open(market_product(market), now, calendar, None)
}

pub fn session_open(
    session: SessionId,
    now: DateTime<FixedOffset>,
    calendar: Option<&CalendarBook>,
) -> bool {
    let (product, filter) = match session {
        SessionId::London => (ProductId::LbmaGold, Some(SessionKind::Day)),
        SessionId::NewYork => (ProductId::ComexGc, None),
        SessionId::ShanghaiDay => (ProductId::SgeAu9999, Some(SessionKind::Day)),
        SessionId::ShanghaiNight => (ProductId::SgeAu9999, Some(SessionKind::Night)),
        SessionId::TokyoDay => (ProductId::JpxGold, Some(SessionKind::Day)),
        SessionId::TokyoNight => (ProductId::JpxGold, Some(SessionKind::Night)),
        SessionId::India => (ProductId::McxGold, None),
        SessionId::Dubai => (ProductId::DgcxGold, None),
    };
    is_open(product, now, calendar, filter)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleState {
    pub open: bool,
    pub date: Option<NaiveDate>,
    pub reason: Option<String>,
    /// The date has some trading windows but the current instant is outside
    /// them because of a partial-day override.
    pub partial: bool,
}

fn region_product(region: CalendarRegion) -> ProductId {
    match region {
        CalendarRegion::China => ProductId::SgeAu9999,
        CalendarRegion::NewYork => ProductId::ComexGc,
        CalendarRegion::London => ProductId::LbmaGold,
        CalendarRegion::Tokyo => ProductId::JpxGold,
        CalendarRegion::India => ProductId::McxGold,
        CalendarRegion::Dubai => ProductId::DgcxGold,
    }
}

pub fn region_local_date(region: CalendarRegion, now: DateTime<FixedOffset>) -> NaiveDate {
    let product = region_product(region);
    let schedule = product_schedule(product);
    now.with_timezone(&schedule.tz).date_naive()
}

pub fn region_state(
    region: CalendarRegion,
    now: DateTime<FixedOffset>,
    calendar: Option<&CalendarBook>,
) -> ScheduleState {
    product_state(region_product(region), now, calendar, None)
}

pub fn product_state(
    product: ProductId,
    now: DateTime<FixedOffset>,
    calendar: Option<&CalendarBook>,
    filter: Option<SessionKind>,
) -> ScheduleState {
    let schedule = product_schedule(product);
    let now_utc = now.with_timezone(&Utc);
    let local_date = now_utc.with_timezone(&schedule.tz).date_naive();
    for offset in -2..=2 {
        let trading_date = local_date + Duration::days(offset);
        if open_on_trading_date(&schedule, trading_date, now_utc, calendar, filter) {
            return ScheduleState {
                open: true,
                date: Some(trading_date),
                reason: None,
                partial: false,
            };
        }
    }
    let region_calendar = calendar.and_then(|book| book.get(schedule.region));
    for offset in -2..=2 {
        let trading_date = local_date + Duration::days(offset);
        if let Some(override_day) = region_calendar.and_then(|item| item.override_for(trading_date))
        {
            if base_contains(&schedule, trading_date, now_utc, filter) {
                return ScheduleState {
                    open: false,
                    date: Some(trading_date),
                    reason: Some(override_day.name.clone()),
                    partial: true,
                };
            }
            continue;
        }
        if let Some(closure) = region_calendar.and_then(|item| item.closure_name(trading_date)) {
            if base_contains(&schedule, trading_date, now_utc, filter) {
                return ScheduleState {
                    open: false,
                    date: Some(trading_date),
                    reason: Some(closure.to_owned()),
                    partial: false,
                };
            }
            continue;
        }
        if let Some(reason) =
            night_closure_reason(&schedule, trading_date, now_utc, region_calendar, filter)
        {
            return ScheduleState {
                open: false,
                date: Some(trading_date),
                reason: Some(reason),
                partial: true,
            };
        }
    }
    ScheduleState {
        open: false,
        date: None,
        reason: None,
        partial: false,
    }
}

fn base_contains(
    schedule: &ProductSchedule,
    trading_date: NaiveDate,
    now_utc: DateTime<Utc>,
    filter: Option<SessionKind>,
) -> bool {
    schedule.sessions.iter().any(|session| {
        if filter.is_some_and(|kind| kind != session.kind) {
            return false;
        }
        let window = LocalWindow {
            open_min: session.open_min,
            close_min: session.close_min,
            open_day_offset: session.open_day_offset,
            close_day_offset: session.close_day_offset,
        };
        window_contains(schedule.tz, trading_date, window, now_utc, None)
    })
}

fn night_closure_reason(
    schedule: &ProductSchedule,
    trading_date: NaiveDate,
    now_utc: DateTime<Utc>,
    region_calendar: Option<&crate::model::TradingCalendar>,
    filter: Option<SessionKind>,
) -> Option<String> {
    let calendar = region_calendar?;
    schedule.sessions.iter().find_map(|session| {
        if session.kind != SessionKind::Night {
            return None;
        }
        if filter.is_some_and(|kind| kind != session.kind) {
            return None;
        }
        let window = LocalWindow {
            open_min: session.open_min,
            close_min: session.close_min,
            open_day_offset: session.open_day_offset,
            close_day_offset: session.close_day_offset,
        };
        if !window_contains(schedule.tz, trading_date, window, now_utc, None) {
            return None;
        }
        let open_date = trading_date + Duration::days(session.open_day_offset as i64);
        calendar.night_closure_name(open_date).map(str::to_owned)
    })
}

fn is_open(
    product: ProductId,
    now: DateTime<FixedOffset>,
    calendar: Option<&CalendarBook>,
    filter: Option<SessionKind>,
) -> bool {
    let schedule = product_schedule(product);
    let now_utc = now.with_timezone(&Utc);
    let local_date = now_utc.with_timezone(&schedule.tz).date_naive();
    for offset in -2..=2 {
        let trading_date = local_date + Duration::days(offset);
        if open_on_trading_date(&schedule, trading_date, now_utc, calendar, filter) {
            return true;
        }
    }
    false
}

fn open_on_trading_date(
    schedule: &ProductSchedule,
    trading_date: NaiveDate,
    now_utc: DateTime<Utc>,
    calendar: Option<&CalendarBook>,
    filter: Option<SessionKind>,
) -> bool {
    let region_calendar = calendar.and_then(|book| book.get(schedule.region));
    if let Some(override_day) = region_calendar.and_then(|item| item.override_for(trading_date)) {
        return override_day
            .windows
            .iter()
            .any(|window| window_contains(schedule.tz, trading_date, *window, now_utc, None));
    }
    if region_calendar.is_some_and(|item| item.closure_name(trading_date).is_some()) {
        return false;
    }
    if !matches!(
        trading_date.weekday(),
        Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu | Weekday::Fri
    ) {
        return false;
    }
    schedule.sessions.iter().any(|session| {
        if filter.is_some_and(|kind| kind != session.kind) {
            return false;
        }
        if session.kind == SessionKind::Night {
            let open_date = trading_date + Duration::days(session.open_day_offset as i64);
            if region_calendar.is_some_and(|item| item.night_closure_name(open_date).is_some()) {
                return false;
            }
        }
        let window = LocalWindow {
            open_min: session.open_min,
            close_min: session.close_min,
            open_day_offset: session.open_day_offset,
            close_day_offset: session.close_day_offset,
        };
        window_contains(schedule.tz, trading_date, window, now_utc, None)
    })
}

fn window_contains(
    tz: Tz,
    trading_date: NaiveDate,
    window: LocalWindow,
    now_utc: DateTime<Utc>,
    _filter: Option<SessionKind>,
) -> bool {
    let open_date = trading_date + Duration::days(window.open_day_offset as i64);
    let close_date = trading_date + Duration::days(window.close_day_offset as i64);
    let Some(open) = local_to_utc(tz, open_date, window.open_min) else {
        return false;
    };
    let Some(close) = local_to_utc(tz, close_date, window.close_min) else {
        return false;
    };
    open < close && now_utc >= open && now_utc < close
}

fn local_to_utc(tz: Tz, date: NaiveDate, minutes: u16) -> Option<DateTime<Utc>> {
    if minutes >= 24 * 60 {
        return None;
    }
    let time = NaiveTime::from_hms_opt(minutes as u32 / 60, minutes as u32 % 60, 0)?;
    tz.from_local_datetime(&date.and_time(time))
        .earliest()
        .map(|value| value.with_timezone(&Utc))
}

/// Format the product's regular windows for the current venue-local date in
/// Beijing time. This is used by the compact "global sessions" strip.
pub fn beijing_range_today(
    product: ProductId,
    now: DateTime<FixedOffset>,
    calendar: Option<&CalendarBook>,
) -> String {
    let schedule = product_schedule(product);
    let local_date = now.with_timezone(&schedule.tz).date_naive();
    let region_calendar = calendar.and_then(|book| book.get(schedule.region));
    if let Some(override_day) = region_calendar.and_then(|item| item.override_for(local_date)) {
        return format_windows(&schedule, local_date, &override_day.windows);
    }
    let windows: Vec<LocalWindow> = schedule
        .sessions
        .iter()
        .map(|session| LocalWindow {
            open_min: session.open_min,
            close_min: session.close_min,
            open_day_offset: session.open_day_offset,
            close_day_offset: session.close_day_offset,
        })
        .collect();
    format_windows(&schedule, local_date, &windows)
}

fn format_windows(
    schedule: &ProductSchedule,
    trading_date: NaiveDate,
    windows: &[LocalWindow],
) -> String {
    let mut parts = Vec::new();
    for window in windows {
        let open_date = trading_date + Duration::days(window.open_day_offset as i64);
        let close_date = trading_date + Duration::days(window.close_day_offset as i64);
        let (Some(open), Some(close)) = (
            local_to_utc(schedule.tz, open_date, window.open_min),
            local_to_utc(schedule.tz, close_date, window.close_min),
        ) else {
            continue;
        };
        let open = open.with_timezone(&beijing_tz());
        let close = close.with_timezone(&beijing_tz());
        let open_day = open.date_naive();
        let close_day = close.date_naive();
        let open_text = open.format("%H:%M").to_string();
        let close_text = close.format("%H:%M").to_string();
        let suffix = if close_day == open_day + Duration::days(1) {
            "次日 "
        } else {
            ""
        };
        parts.push(format!("{open_text}–{suffix}{close_text}"));
    }
    parts.join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DayOverride;

    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<FixedOffset> {
        beijing_tz()
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .expect("valid test time")
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    fn calendar(
        region: CalendarRegion,
        closures: Vec<crate::model::MarketClosure>,
        nights: Vec<crate::model::NightClosure>,
        overrides: Vec<DayOverride>,
    ) -> CalendarBook {
        let mut book = CalendarBook::default();
        book.insert(crate::model::TradingCalendar {
            region,
            title: "test".into(),
            source: "test".into(),
            url: String::new(),
            years: vec![2026],
            closures,
            night_closures: nights,
            overrides,
            notes: Vec::new(),
            fetched_at: chrono::Local::now(),
        });
        book
    }

    #[test]
    fn sge_sessions_and_night_closure() {
        assert!(SessionId::ShanghaiDay.is_open_with(at(2026, 12, 30, 12, 0), None));
        assert!(!SessionId::ShanghaiDay.is_open_with(at(2026, 12, 30, 15, 30), None));
        assert!(SessionId::ShanghaiNight.is_open_with(at(2026, 12, 30, 20, 0), None));
        assert!(SessionId::ShanghaiNight.is_open_with(at(2026, 12, 31, 2, 29), None));
        assert!(!SessionId::ShanghaiNight.is_open_with(at(2026, 12, 31, 2, 30), None));
        assert!(MarketId::Shanghai.is_open_with(at(2026, 12, 30, 21, 0), None));

        let book = calendar(
            CalendarRegion::China,
            Vec::new(),
            vec![crate::model::NightClosure {
                date: date(2026, 12, 30),
                name: "節前".into(),
            }],
            Vec::new(),
        );
        assert!(!SessionId::ShanghaiNight.is_open_with(at(2026, 12, 30, 21, 0), Some(&book)));
        assert!(!SessionId::ShanghaiNight.is_open_with(at(2026, 12, 31, 1, 0), Some(&book)));
    }

    #[test]
    fn comex_sessions_use_chicago_time_and_overrides() {
        // Winter: 16:00 CT close and 17:00 CT reopen.
        assert!(MarketId::NewYork.is_open_with(at(2026, 1, 15, 5, 30), None));
        assert!(!MarketId::NewYork.is_open_with(at(2026, 1, 15, 6, 0), None));
        assert!(MarketId::NewYork.is_open_with(at(2026, 1, 15, 7, 0), None));

        let book = calendar(
            CalendarRegion::NewYork,
            vec![crate::model::MarketClosure {
                date: date(2026, 12, 25),
                name: "Christmas".into(),
            }],
            Vec::new(),
            vec![DayOverride {
                date: date(2026, 1, 19),
                name: "MLK".into(),
                windows: vec![LocalWindow {
                    open_min: 17 * 60,
                    close_min: 13 * 60 + 30,
                    open_day_offset: -1,
                    close_day_offset: 0,
                }],
            }],
        );
        assert!(!MarketId::NewYork.is_open_with(at(2026, 12, 25, 10, 0), Some(&book)));
        assert!(MarketId::NewYork.is_open_with(at(2026, 12, 25, 1, 0), Some(&book)));
        assert!(MarketId::NewYork.is_open_with(at(2026, 1, 20, 3, 0), Some(&book)));
        assert!(!MarketId::NewYork.is_open_with(at(2026, 1, 20, 3, 30), Some(&book)));
    }

    #[test]
    fn mcx_partial_override_replaces_sessions() {
        let book = calendar(
            CalendarRegion::India,
            Vec::new(),
            Vec::new(),
            vec![DayOverride {
                date: date(2026, 5, 1),
                name: "Maharashtra Day".into(),
                windows: vec![LocalWindow {
                    open_min: 17 * 60,
                    close_min: 23 * 60 + 30,
                    open_day_offset: 0,
                    close_day_offset: 0,
                }],
            }],
        );
        assert!(!SessionId::India.is_open_with(at(2026, 5, 1, 12, 0), Some(&book)));
        assert!(SessionId::India.is_open_with(at(2026, 5, 1, 20, 0), Some(&book)));
        assert!(SessionId::India.is_open_with(at(2026, 5, 2, 1, 0), Some(&book)));
        assert!(!SessionId::India.is_open_with(at(2026, 5, 2, 2, 30), Some(&book)));
    }

    #[test]
    fn jpx_hours_and_holiday_closures() {
        assert!(SessionId::TokyoDay.is_open_with(at(2026, 12, 30, 7, 45), None));
        assert!(!SessionId::TokyoDay.is_open_with(at(2026, 12, 30, 14, 45), None));
        assert!(SessionId::TokyoNight.is_open_with(at(2026, 12, 30, 16, 0), None));
        assert!(SessionId::TokyoNight.is_open_with(at(2026, 12, 31, 4, 59), None));
        assert!(!SessionId::TokyoNight.is_open_with(at(2026, 12, 31, 5, 0), None));

        let book = calendar(
            CalendarRegion::Tokyo,
            vec![crate::model::MarketClosure {
                date: date(2026, 12, 31),
                name: "Market holiday".into(),
            }],
            Vec::new(),
            Vec::new(),
        );
        assert!(!SessionId::TokyoDay.is_open_with(at(2026, 12, 31, 10, 0), Some(&book)));
        // The early morning of 31 Dec is still the night session of 30 Dec.
        assert!(SessionId::TokyoNight.is_open_with(at(2026, 12, 31, 1, 0), Some(&book)));
    }

    #[test]
    fn london_session_follows_uk_daylight_saving() {
        assert!(SessionId::London.is_open_with(at(2026, 12, 31, 16, 0), None));
        assert!(!SessionId::London.is_open_with(at(2026, 12, 31, 15, 0), None));
        assert!(SessionId::London.is_open_with(at(2026, 7, 1, 15, 0), None));
        assert!(!SessionId::London.is_open_with(at(2026, 7, 1, 14, 0), None));
    }

    #[test]
    fn state_reports_holiday_and_partial_reasons() {
        let book = calendar(
            CalendarRegion::NewYork,
            vec![crate::model::MarketClosure {
                date: date(2026, 12, 25),
                name: "Christmas".into(),
            }],
            Vec::new(),
            vec![DayOverride {
                date: date(2026, 1, 19),
                name: "MLK".into(),
                windows: vec![LocalWindow {
                    open_min: 17 * 60,
                    close_min: 13 * 60 + 30,
                    open_day_offset: -1,
                    close_day_offset: 0,
                }],
            }],
        );
        let holiday = region_state(
            CalendarRegion::NewYork,
            at(2026, 12, 25, 10, 0),
            Some(&book),
        );
        assert!(!holiday.open);
        assert_eq!(holiday.reason.as_deref(), Some("Christmas"));
        assert!(!holiday.partial);
        assert!(region_state(CalendarRegion::NewYork, at(2026, 12, 25, 1, 0), Some(&book)).open);
        let early = region_state(CalendarRegion::NewYork, at(2026, 1, 20, 3, 30), Some(&book));
        assert!(!early.open);
        assert!(early.partial);
        assert_eq!(early.reason.as_deref(), Some("MLK"));

        let mcx = calendar(
            CalendarRegion::India,
            Vec::new(),
            Vec::new(),
            vec![DayOverride {
                date: date(2026, 5, 1),
                name: "Maharashtra Day".into(),
                windows: vec![LocalWindow {
                    open_min: 17 * 60,
                    close_min: 23 * 60 + 30,
                    open_day_offset: 0,
                    close_day_offset: 0,
                }],
            }],
        );
        let partial = region_state(CalendarRegion::India, at(2026, 5, 1, 12, 0), Some(&mcx));
        assert!(!partial.open);
        assert!(partial.partial);
        assert_eq!(partial.reason.as_deref(), Some("Maharashtra Day"));
    }

    #[test]
    fn display_ranges_are_in_beijing_time() {
        assert_eq!(
            beijing_range_today(ProductId::SgeAu9999, at(2026, 12, 31, 12, 0), None),
            "09:00–15:30 / 20:00–次日 02:30"
        );
        assert_eq!(
            beijing_range_today(ProductId::ComexGc, at(2026, 12, 31, 15, 0), None),
            "07:00–次日 06:00"
        );
        assert_eq!(
            beijing_range_today(ProductId::JpxGold, at(2026, 12, 31, 12, 0), None),
            "07:45–14:45 / 16:00–次日 05:00"
        );
        assert_eq!(
            beijing_range_today(ProductId::LbmaGold, at(2026, 12, 31, 12, 0), None),
            "16:00–次日 01:00"
        );
    }
}
