//! Core domain types for GoldWatcher.
//!
//! Prices are stored in the native unit of each market. Cross-market metrics
//! (COMEX basis and Shanghai premium) are derived from the London spot quote
//! and the latest USD/CNY reference rate.

use std::collections::BTreeMap;
use std::fmt;

use chrono::{DateTime, FixedOffset, Local, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};

pub const TROY_OUNCE_GRAMS: f64 = 31.103_476_8;
pub const BEIJING_OFFSET_SECS: i32 = 8 * 3600;

pub fn beijing_tz() -> FixedOffset {
    FixedOffset::east_opt(BEIJING_OFFSET_SECS).expect("valid UTC+8 offset")
}

pub fn now_beijing() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&beijing_tz())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MarketId {
    London,
    NewYork,
    Shanghai,
    ShanghaiTd,
    Shfe,
}

impl MarketId {
    pub const ALL: [Self; 5] = [
        Self::London,
        Self::NewYork,
        Self::Shanghai,
        Self::ShanghaiTd,
        Self::Shfe,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::London => "伦敦金现货",
            Self::NewYork => "COMEX 黄金",
            Self::Shanghai => "上海金 Au99.99",
            Self::ShanghaiTd => "黄金 T+D",
            Self::Shfe => "沪金主力",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::London => "伦敦金",
            Self::NewYork => "纽约金",
            Self::Shanghai => "上海金",
            Self::ShanghaiTd => "黄金 T+D",
            Self::Shfe => "沪金主力",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::London => "XAU/USD",
            Self::NewYork => "GC",
            Self::Shanghai => "Au99.99",
            Self::ShanghaiTd => "Au(T+D)",
            Self::Shfe => "AU",
        }
    }

    pub const fn region(self) -> &'static str {
        match self {
            Self::London => "伦敦 · LBMA",
            Self::NewYork => "纽约 · COMEX",
            Self::Shanghai | Self::ShanghaiTd => "上海 · SGE",
            Self::Shfe => "上海 · SHFE",
        }
    }

    pub const fn unit(self) -> &'static str {
        match self {
            Self::London | Self::NewYork => "美元/盎司",
            _ => "元/克",
        }
    }

    pub const fn currency_symbol(self) -> &'static str {
        match self {
            Self::London | Self::NewYork => "$",
            _ => "¥",
        }
    }

    pub const fn decimals(self) -> usize {
        2
    }

    /// Sina global-futures symbol used by the intraday chart endpoint.
    pub const fn history_symbol(self) -> Option<&'static str> {
        match self {
            Self::London => Some("XAU"),
            Self::NewYork => Some("GC"),
            _ => None,
        }
    }

    /// Whether the market is trading, taking exchange holidays and session
    /// exceptions into account when available.
    pub fn is_open_with(self, now: DateTime<FixedOffset>, calendar: Option<&CalendarBook>) -> bool {
        crate::schedule::market_open(self, now, calendar)
    }

    pub fn fmt_price(self, value: f64) -> String {
        format!(
            "{}{}",
            self.currency_symbol(),
            fmt_num(value, self.decimals())
        )
    }

    pub fn fmt_signed(self, value: f64) -> String {
        let sign = if value > 0.0 {
            "+"
        } else if value < 0.0 {
            "-"
        } else {
            ""
        };
        format!(
            "{}{}{}",
            sign,
            self.currency_symbol(),
            fmt_num(value.abs(), self.decimals())
        )
    }
}

impl fmt::Display for MarketId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SessionId {
    London,
    NewYork,
    ShanghaiDay,
    ShanghaiNight,
    TokyoDay,
    TokyoNight,
    India,
    Dubai,
}

impl SessionId {
    pub const ALL: [Self; 8] = [
        Self::London,
        Self::NewYork,
        Self::ShanghaiDay,
        Self::ShanghaiNight,
        Self::TokyoDay,
        Self::TokyoNight,
        Self::India,
        Self::Dubai,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::London => "伦敦盘",
            Self::NewYork => "纽约 COMEX",
            Self::ShanghaiDay => "上海日盘",
            Self::ShanghaiNight => "上海夜盘",
            Self::TokyoDay => "东京日盘",
            Self::TokyoNight => "东京夜盘",
            Self::India => "印度 MCX",
            Self::Dubai => "迪拜 DGCX",
        }
    }

    pub const fn schedule_text(self) -> &'static str {
        match self {
            Self::London => "08:00–17:00 伦敦时间",
            Self::NewYork => "17:00–次日 16:00 芝加哥时间",
            Self::ShanghaiDay => "09:00–15:30 北京时间",
            Self::ShanghaiNight => "20:00–次日 02:30 北京时间",
            Self::TokyoDay => "08:45–15:45 东京时间",
            Self::TokyoNight => "17:00–次日 06:00 东京时间",
            Self::India => "09:00–23:30 印度时间",
            Self::Dubai => "07:00–23:55 迪拜时间",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::London => "伦敦金市交易时段（伦敦时间）",
            Self::NewYork => "COMEX 电子盘交易时段（芝加哥时间）",
            Self::ShanghaiDay => "上海黄金交易所日盘（北京时间）",
            Self::ShanghaiNight => "上海黄金交易所夜盘（北京时间）",
            Self::TokyoDay => "东京 JPX / OSE 日盘（东京时间）",
            Self::TokyoNight => "东京 JPX / OSE 夜盘（东京时间）",
            Self::India => "印度 MCX 黄金交易时段（印度时间）",
            Self::Dubai => "迪拜 DGCX 黄金交易时段（迪拜时间）",
        }
    }

    pub fn is_open_with(self, now: DateTime<FixedOffset>, calendar: Option<&CalendarBook>) -> bool {
        crate::schedule::session_open(self, now, calendar)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CalendarRegion {
    China,
    NewYork,
    London,
    Tokyo,
    India,
    Dubai,
}

impl CalendarRegion {
    pub const ALL: [Self; 6] = [
        Self::China,
        Self::NewYork,
        Self::London,
        Self::Tokyo,
        Self::India,
        Self::Dubai,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::China => "中国（上金所 / 上期所）",
            Self::NewYork => "纽约 COMEX",
            Self::London => "伦敦 LBMA",
            Self::Tokyo => "东京 JPX / OSE",
            Self::India => "印度 MCX",
            Self::Dubai => "迪拜 DGCX",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::China => "中国",
            Self::NewYork => "纽约",
            Self::London => "伦敦",
            Self::Tokyo => "东京",
            Self::India => "印度",
            Self::Dubai => "迪拜",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketClosure {
    pub date: NaiveDate,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NightClosure {
    pub date: NaiveDate,
    pub name: String,
}

/// A trading window in the exchange's local time. Offsets are relative to the
/// trading date the window belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalWindow {
    pub open_min: u16,
    pub close_min: u16,
    pub open_day_offset: i8,
    pub close_day_offset: i8,
}

/// Per-date replacement for the product's usual windows. Used for exchange
/// early closes, partial sessions and special sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayOverride {
    pub date: NaiveDate,
    pub name: String,
    pub windows: Vec<LocalWindow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradingCalendar {
    pub region: CalendarRegion,
    pub title: String,
    pub source: String,
    pub url: String,
    #[serde(default)]
    pub years: Vec<i32>,
    #[serde(default)]
    pub closures: Vec<MarketClosure>,
    #[serde(default)]
    pub night_closures: Vec<NightClosure>,
    #[serde(default)]
    pub overrides: Vec<DayOverride>,
    #[serde(default)]
    pub notes: Vec<String>,
    pub fetched_at: DateTime<Local>,
}

impl Default for TradingCalendar {
    fn default() -> Self {
        Self {
            region: CalendarRegion::China,
            title: String::new(),
            source: String::new(),
            url: String::new(),
            years: Vec::new(),
            closures: Vec::new(),
            night_closures: Vec::new(),
            overrides: Vec::new(),
            notes: Vec::new(),
            fetched_at: Local::now(),
        }
    }
}

impl TradingCalendar {
    pub fn years_label(&self) -> String {
        let mut years = self.years.clone();
        years.sort_unstable();
        years.dedup();
        match years.as_slice() {
            [] => "—".to_owned(),
            [one] => one.to_string(),
            [first, second] if *second == *first + 1 => format!("{first}–{second}"),
            _ => years
                .iter()
                .map(|year| year.to_string())
                .collect::<Vec<_>>()
                .join("/"),
        }
    }

    pub fn override_for(&self, date: NaiveDate) -> Option<&DayOverride> {
        self.overrides
            .iter()
            .find(|item| item.date == date && !item.windows.is_empty())
    }

    pub fn closure_name(&self, date: NaiveDate) -> Option<&str> {
        self.closures
            .iter()
            .find(|closure| closure.date == date)
            .map(|closure| closure.name.as_str())
    }

    pub fn night_closure_name(&self, date: NaiveDate) -> Option<&str> {
        self.night_closures
            .iter()
            .find(|closure| closure.date == date)
            .map(|closure| closure.name.as_str())
    }

    #[cfg(test)]
    pub fn is_night_closed(&self, date: NaiveDate) -> bool {
        self.night_closure_name(date).is_some()
    }

    pub fn next_closure(&self, from: NaiveDate) -> Option<&MarketClosure> {
        self.closures
            .iter()
            .filter(|closure| closure.date >= from)
            .min_by_key(|closure| closure.date)
    }

    /// Contiguous closure span starting at `start`, e.g. 2027-01-01..=2027-01-03.
    pub fn closure_span(&self, start: NaiveDate) -> Option<(NaiveDate, NaiveDate, &str)> {
        let name = self.closure_name(start)?;
        let mut end = start;
        loop {
            let next = end + chrono::Duration::days(1);
            if self.closure_name(next) == Some(name) {
                end = next;
            } else {
                break;
            }
        }
        Some((start, end, name))
    }
}

const CALENDAR_SCHEMA: u32 = 2;

/// All exchange calendars currently in use.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarBook {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub calendars: BTreeMap<CalendarRegion, TradingCalendar>,
}

impl Default for CalendarBook {
    fn default() -> Self {
        Self {
            schema: CALENDAR_SCHEMA,
            calendars: BTreeMap::new(),
        }
    }
}

impl CalendarBook {
    pub fn migrate(&mut self) {
        if self.schema < CALENDAR_SCHEMA {
            self.calendars.clear();
            self.schema = CALENDAR_SCHEMA;
        }
    }

    pub fn insert(&mut self, calendar: TradingCalendar) {
        self.calendars.insert(calendar.region, calendar);
    }

    pub fn get(&self, region: CalendarRegion) -> Option<&TradingCalendar> {
        self.calendars.get(&region)
    }

    pub fn closure_name(&self, region: CalendarRegion, date: NaiveDate) -> Option<&str> {
        self.get(region)
            .and_then(|calendar| calendar.closure_name(date))
    }

    pub fn night_closure_name(&self, region: CalendarRegion, date: NaiveDate) -> Option<&str> {
        self.get(region)
            .and_then(|calendar| calendar.night_closure_name(date))
    }

    pub fn override_for(&self, region: CalendarRegion, date: NaiveDate) -> Option<&DayOverride> {
        self.get(region)
            .and_then(|calendar| calendar.override_for(date))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionAlert {
    pub id: String,
    pub name: String,
    pub session: SessionId,
    pub watch_open: bool,
    pub watch_close: bool,
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub notify: bool,
    #[serde(default = "default_true")]
    pub flash: bool,
    #[serde(default)]
    pub created_at: Option<DateTime<Local>>,
    #[serde(default)]
    pub last_triggered: Option<DateTime<Local>>,
    #[serde(default)]
    pub trigger_count: u64,
}

impl SessionAlert {
    pub fn new(session: SessionId, watch_open: bool, watch_close: bool) -> Self {
        let mut parts = Vec::new();
        if watch_open {
            parts.push("开盘");
        }
        if watch_close {
            parts.push("收盘");
        }
        Self {
            id: new_id(),
            name: format!("{} {}", session.name(), parts.join(" / ")),
            session,
            watch_open,
            watch_close,
            enabled: true,
            notify: true,
            flash: true,
            created_at: Some(Local::now()),
            last_triggered: None,
            trigger_count: 0,
        }
    }

    pub fn watch_text(&self) -> String {
        let mut parts = Vec::new();
        if self.watch_open {
            parts.push("开盘");
        }
        if self.watch_close {
            parts.push("收盘");
        }
        if parts.is_empty() {
            "未选择事件".to_owned()
        } else {
            parts.join(" + ")
        }
    }

    pub fn trigger_title(&self, opened: bool) -> String {
        format!(
            "{} · {}提醒",
            self.session.name(),
            if opened { "开盘" } else { "收盘" }
        )
    }

    pub fn trigger_message(&self, opened: bool, now: DateTime<FixedOffset>) -> String {
        format!(
            "{}已{}（北京时间 {}）",
            self.session.description(),
            if opened { "开盘" } else { "收盘" },
            now.format("%H:%M")
        )
    }

    pub fn watches(&self, opened: bool) -> bool {
        if opened {
            self.watch_open
        } else {
            self.watch_close
        }
    }
}

#[derive(Debug, Clone)]
pub struct Quote {
    #[allow(dead_code)]
    pub market: MarketId,
    pub price: f64,
    pub prev_close: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub bid: Option<f64>,
    pub ask: Option<f64>,
    pub volume: Option<f64>,
    pub quote_time: Option<String>,
    /// Timestamp reported by the data source, converted to UTC+8.
    pub as_of: Option<DateTime<FixedOffset>>,
    pub updated_at: DateTime<Local>,
    pub source: String,
}

impl Quote {
    pub fn new(market: MarketId, price: f64) -> Self {
        Self {
            market,
            price,
            prev_close: f64::NAN,
            open: f64::NAN,
            high: f64::NAN,
            low: f64::NAN,
            bid: None,
            ask: None,
            volume: None,
            quote_time: None,
            as_of: None,
            updated_at: Local::now(),
            source: String::new(),
        }
    }

    pub fn change(&self) -> Option<f64> {
        (self.prev_close.is_finite() && self.prev_close > 0.0)
            .then_some(self.price - self.prev_close)
    }

    pub fn change_pct(&self) -> Option<f64> {
        let prev = self.prev_close;
        (prev.is_finite() && prev > 0.0).then_some((self.price - prev) / prev * 100.0)
    }

    pub fn range_pct(&self) -> Option<f64> {
        (self.high.is_finite() && self.low.is_finite() && self.prev_close > 0.0)
            .then_some((self.high - self.low) / self.prev_close * 100.0)
    }

    pub fn is_valid(&self) -> bool {
        self.price.is_finite() && self.price > 0.0
    }

    pub fn age_secs(&self) -> i64 {
        (Local::now() - self.updated_at).num_seconds().max(0)
    }

    /// Age of the quote according to the source timestamp, not the fetch time.
    pub fn quote_age_secs(&self) -> Option<i64> {
        self.as_of
            .map(|ts| (now_beijing() - ts).num_seconds().max(0))
    }

    pub fn freshness_text(&self) -> String {
        match self.quote_age_secs() {
            Some(age) if age < 2 => "实时".to_owned(),
            Some(age) if age < 90 => format!("{age} 秒前"),
            Some(age) if age < 3_600 => format!("{} 分钟前", age / 60),
            Some(age) => format!("{} 小时前", age / 3_600),
            None => "时间未知".to_owned(),
        }
    }

    pub fn merged_with(self, fallback: &Quote) -> Quote {
        let mut out = self;
        if !out.prev_close.is_finite() || out.prev_close <= 0.0 {
            out.prev_close = fallback.prev_close;
        }
        if !out.open.is_finite() || out.open <= 0.0 {
            out.open = fallback.open;
        }
        if !out.high.is_finite() || out.high <= 0.0 {
            out.high = fallback.high;
        }
        if !out.low.is_finite() || out.low <= 0.0 {
            out.low = fallback.low;
        }
        if out.quote_time.is_none() {
            out.quote_time = fallback.quote_time.clone();
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct FxRates {
    pub usd_cny: f64,
    #[allow(dead_code)]
    pub usd_jpy: f64,
    #[allow(dead_code)]
    pub usd_inr: f64,
    pub updated_at: DateTime<Local>,
    pub source: String,
}

impl FxRates {
    pub fn is_valid(&self) -> bool {
        self.usd_cny.is_finite() && self.usd_cny > 0.0
    }
}

#[derive(Debug, Clone, Default)]
pub struct MarketMetrics {
    pub usd_cny: Option<f64>,
    pub comex_basis: Option<f64>,
    pub comex_basis_pct: Option<f64>,
    pub sge_premium_cny: Option<f64>,
    pub sge_premium_pct: Option<f64>,
}

impl MarketMetrics {
    pub fn derive(quotes: &BTreeMap<MarketId, Quote>, fx: Option<&FxRates>) -> Self {
        let mut out = Self::default();
        let london = quotes.get(&MarketId::London);
        let usd_cny = fx.filter(|f| f.is_valid()).map(|f| f.usd_cny);
        out.usd_cny = usd_cny;

        if let (Some(london), Some(new_york)) = (london, quotes.get(&MarketId::NewYork)) {
            if london.is_valid() && new_york.is_valid() {
                let basis = new_york.price - london.price;
                out.comex_basis = Some(basis);
                out.comex_basis_pct = Some(basis / london.price * 100.0);
            }
        }

        if let (Some(london), Some(shanghai), Some(rate)) =
            (london, quotes.get(&MarketId::Shanghai), usd_cny)
        {
            if london.is_valid() && shanghai.is_valid() {
                let international_cny_g = london.price * rate / TROY_OUNCE_GRAMS;
                if international_cny_g > 0.0 {
                    out.sge_premium_cny = Some(shanghai.price - international_cny_g);
                    out.sge_premium_pct =
                        Some((shanghai.price - international_cny_g) / international_cny_g * 100.0);
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ChartStyle {
    #[default]
    Area,
    Line,
    Baseline,
    Average,
}

impl ChartStyle {
    pub const ALL: [Self; 4] = [Self::Area, Self::Line, Self::Baseline, Self::Average];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Area => "面积",
            Self::Line => "折线",
            Self::Baseline => "涨跌",
            Self::Average => "均线",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Area => "渐变面积图，突出趋势",
            Self::Line => "纯折线，减少视觉干扰",
            Self::Baseline => "以昨收为基准，涨绿跌红",
            Self::Average => "价格线叠加 5 / 20 分钟均线",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ChartWindow {
    Hour1,
    #[default]
    Hour4,
    Today,
}

impl ChartWindow {
    pub const ALL: [Self; 3] = [Self::Hour1, Self::Hour4, Self::Today];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hour1 => "1 小时",
            Self::Hour4 => "4 小时",
            Self::Today => "今日",
        }
    }

    pub const fn seconds(self) -> i64 {
        match self {
            Self::Hour1 => 3_600,
            Self::Hour4 => 4 * 3_600,
            Self::Today => 86_400,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlertScope {
    Market { market: MarketId },
    ComexBasis,
    SgePremium,
    UsdCny,
}

impl Default for AlertScope {
    fn default() -> Self {
        Self::Market {
            market: MarketId::London,
        }
    }
}

impl AlertScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Market { market } => market.name(),
            Self::ComexBasis => "COMEX 基差",
            Self::SgePremium => "上海金溢价",
            Self::UsdCny => "美元 / 人民币",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Market { market } => market.short_name(),
            Self::ComexBasis => "COMEX 基差",
            Self::SgePremium => "上海金溢价",
            Self::UsdCny => "USD/CNY",
        }
    }

    pub fn is_market(self) -> bool {
        matches!(self, Self::Market { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AlertMetric {
    #[default]
    Price,
    DayChangePct,
}

impl AlertMetric {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Price => "价格",
            Self::DayChangePct => "日涨跌幅",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Above,
    Below,
}

impl Direction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Above => "高于 / 上破",
            Self::Below => "低于 / 跌破",
        }
    }

    pub fn matches(self, value: f64, threshold: f64) -> bool {
        match self {
            Self::Above => value >= threshold,
            Self::Below => value <= threshold,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Alert {
    pub id: String,
    pub name: String,
    pub scope: AlertScope,
    #[serde(default)]
    pub metric: AlertMetric,
    pub direction: Direction,
    pub threshold: f64,
    pub enabled: bool,
    #[serde(default)]
    pub repeat: bool,
    #[serde(default = "default_cooldown")]
    pub cooldown_secs: u64,
    #[serde(default = "default_true")]
    pub notify: bool,
    #[serde(default = "default_true")]
    pub flash: bool,
    #[serde(default)]
    pub created_at: Option<DateTime<Local>>,
    #[serde(default)]
    pub last_triggered: Option<DateTime<Local>>,
    #[serde(default)]
    pub last_triggered_value: Option<f64>,
    #[serde(default)]
    pub trigger_count: u64,
    #[serde(default)]
    pub last_condition: bool,
    #[serde(default)]
    pub last_value: Option<f64>,
}

fn default_cooldown() -> u64 {
    300
}
fn default_true() -> bool {
    true
}

impl Alert {
    pub fn new(
        name: impl Into<String>,
        scope: AlertScope,
        metric: AlertMetric,
        direction: Direction,
        threshold: f64,
    ) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            scope,
            metric,
            direction,
            threshold,
            enabled: true,
            repeat: false,
            cooldown_secs: 300,
            notify: true,
            flash: true,
            created_at: Some(Local::now()),
            last_triggered: None,
            last_triggered_value: None,
            trigger_count: 0,
            last_condition: false,
            last_value: None,
        }
    }

    pub fn threshold_text(&self) -> String {
        format_threshold(self.scope, self.metric, self.threshold)
    }

    pub fn condition_text(&self) -> String {
        let op = match self.direction {
            Direction::Above => "≥",
            Direction::Below => "≤",
        };
        format!("{} {} {}", self.metric_label(), op, self.threshold_text())
    }

    pub fn metric_label(&self) -> &'static str {
        match self.scope {
            AlertScope::Market { .. } => self.metric.label(),
            AlertScope::ComexBasis => "基差",
            AlertScope::SgePremium => "溢价",
            AlertScope::UsdCny => "汇率",
        }
    }

    pub fn value(
        &self,
        quotes: &BTreeMap<MarketId, Quote>,
        metrics: &MarketMetrics,
    ) -> Option<f64> {
        match self.scope {
            AlertScope::Market { market } => {
                let quote = quotes.get(&market)?;
                if !quote.is_valid() {
                    return None;
                }
                match self.metric {
                    AlertMetric::Price => Some(quote.price),
                    AlertMetric::DayChangePct => quote.change_pct(),
                }
            }
            AlertScope::ComexBasis => metrics.comex_basis,
            AlertScope::SgePremium => metrics.sge_premium_pct,
            AlertScope::UsdCny => metrics.usd_cny,
        }
    }

    pub fn current_text(
        &self,
        quotes: &BTreeMap<MarketId, Quote>,
        metrics: &MarketMetrics,
    ) -> String {
        self.value(quotes, metrics)
            .map(|v| format_value(self.scope, self.metric, v))
            .unwrap_or_else(|| "—".to_owned())
    }

    pub fn cooldown_ready(&self, now: DateTime<Local>) -> bool {
        match self.last_triggered {
            None => true,
            Some(previous) => {
                let elapsed = (now - previous).num_seconds().max(0) as u64;
                elapsed >= self.cooldown_secs
            }
        }
    }

    /// Returns a human-readable one-line reminder when this alert fires.
    pub fn trigger_message(&self, value: f64) -> String {
        let current = format_value(self.scope, self.metric, value);
        let relation = match (self.direction, self.metric) {
            (Direction::Above, AlertMetric::Price) => "已上破提醒值",
            (Direction::Below, AlertMetric::Price) => "已跌破提醒值",
            (Direction::Above, _) => "已高于提醒值",
            (Direction::Below, _) => "已低于提醒值",
        };
        let threshold = format_threshold(self.scope, self.metric, self.threshold);
        match self.scope {
            AlertScope::Market { .. } if self.metric == AlertMetric::Price => {
                format!("当前 {current}，{relation} {threshold}")
            }
            _ => format!("当前 {current}，{relation} {threshold}"),
        }
        .trim()
        .to_owned()
    }
}

fn new_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("a{:x}", nanos)
}

pub fn format_threshold(scope: AlertScope, metric: AlertMetric, value: f64) -> String {
    match (scope, metric) {
        (AlertScope::Market { market }, AlertMetric::Price) => market.fmt_price(value),
        (AlertScope::Market { .. }, AlertMetric::DayChangePct) => {
            format!("{:+.2}%", value)
        }
        (AlertScope::ComexBasis, _) => format!(
            "{}{}",
            if value >= 0.0 { "+" } else { "-" },
            market_dollar(value.abs())
        ),
        (AlertScope::SgePremium, _) => format!("{:+.2}%", value),
        (AlertScope::UsdCny, _) => format!("{:.4}", value),
    }
}

fn market_dollar(value: f64) -> String {
    format!("${}", fmt_num(value, 2))
}

pub fn format_value(scope: AlertScope, metric: AlertMetric, value: f64) -> String {
    format_threshold(scope, metric, value)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertEvent {
    pub id: String,
    pub alert_id: String,
    pub title: String,
    pub message: String,
    pub triggered_at: DateTime<Local>,
    pub value: f64,
    #[serde(default)]
    pub read: bool,
}

impl AlertEvent {
    pub fn new_session(alert: &SessionAlert, opened: bool) -> Self {
        let now = now_beijing();
        Self {
            id: new_id(),
            alert_id: alert.id.clone(),
            title: alert.trigger_title(opened),
            message: alert.trigger_message(opened, now),
            triggered_at: Local::now(),
            value: if opened { 1.0 } else { 0.0 },
            read: false,
        }
    }

    pub fn new(alert: &Alert, message: String, value: f64) -> Self {
        Self {
            id: new_id(),
            alert_id: alert.id.clone(),
            title: format!("{} · {}", alert.scope.short_label(), alert.metric_label()),
            message,
            triggered_at: Local::now(),
            value,
            read: false,
        }
    }

    pub fn new_notice(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            alert_id: "sge-calendar".into(),
            title: title.into(),
            message: message.into(),
            triggered_at: Local::now(),
            value: 0.0,
            read: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub poll_secs: u64,
    pub notifications: bool,
    pub flash: bool,
    pub auto_start: bool,
    pub selected_market: MarketId,
    pub chart_window: ChartWindow,
    #[serde(default)]
    pub chart_style: ChartStyle,
    pub alerts: Vec<Alert>,
    #[serde(default)]
    pub session_alerts: Vec<SessionAlert>,
    pub events: Vec<AlertEvent>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            poll_secs: 15,
            notifications: true,
            flash: true,
            auto_start: false,
            selected_market: MarketId::London,
            chart_window: ChartWindow::Hour4,
            chart_style: ChartStyle::Area,
            alerts: Vec::new(),
            session_alerts: Vec::new(),
            events: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PricePoint {
    pub ts: i64,
    pub price: f64,
}

impl PricePoint {
    pub fn new(ts: i64, price: f64) -> Self {
        Self { ts, price }
    }

    #[allow(dead_code)]
    pub fn time_beijing(&self) -> DateTime<FixedOffset> {
        beijing_tz()
            .timestamp_opt(self.ts, 0)
            .single()
            .unwrap_or_else(|| beijing_tz().timestamp_opt(0, 0).unwrap())
    }
}

const HISTORY_SCHEMA: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryStore {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub data: BTreeMap<MarketId, Vec<PricePoint>>,
}

impl Default for HistoryStore {
    fn default() -> Self {
        Self {
            schema: HISTORY_SCHEMA,
            data: BTreeMap::new(),
        }
    }
}

impl HistoryStore {
    /// Drop data written before the SGE placeholder-point fix; that cache may
    /// still contain the bogus flat tail at the current price level.
    pub fn migrate(&mut self) {
        if self.schema < HISTORY_SCHEMA {
            self.data.remove(&MarketId::Shanghai);
            self.schema = HISTORY_SCHEMA;
        }
    }

    pub fn push(&mut self, market: MarketId, point: PricePoint) {
        if !point.price.is_finite() || point.price <= 0.0 {
            return;
        }
        let now = Utc::now().timestamp();
        // Samples stamped in the future come from padded upstream series and
        // must never be mixed into the rendered timeline.
        if point.ts > now {
            return;
        }
        let entry = self.data.entry(market).or_default();
        let should_push = entry
            .last()
            .map(|last| point.ts - last.ts >= 30 || (point.price - last.price).abs() > f64::EPSILON)
            .unwrap_or(true);
        if should_push {
            // Insert in order instead of appending: a late sample would otherwise
            // sit after newer ones and break the chart's monotonic time axis.
            match entry.binary_search_by_key(&point.ts, |p| p.ts) {
                Ok(index) => entry[index] = point,
                Err(index) => entry.insert(index, point),
            }
        }
        let cutoff = now - 7 * 86_400;
        entry.retain(|p| p.ts >= cutoff);
        if entry.len() > 10_080 {
            let drain = entry.len() - 10_080;
            entry.drain(0..drain);
        }
    }

    pub fn seed(&mut self, market: MarketId, points: Vec<PricePoint>) {
        if points.is_empty() {
            return;
        }
        let now = Utc::now().timestamp();
        let entry = self.data.entry(market).or_default();
        // Fresh history must win over cached samples at the same timestamp:
        // an old cache may still contain placeholder points from an earlier
        // buggy seed, and keeping those would poison the chart forever.
        let mut merged: BTreeMap<i64, PricePoint> = entry
            .iter()
            .cloned()
            .map(|point| (point.ts, point))
            .collect();
        for point in points {
            if point.ts <= now && point.price.is_finite() && point.price > 0.0 {
                merged.insert(point.ts, point);
            }
        }
        let cutoff = now - 7 * 86_400;
        *entry = merged
            .into_values()
            .filter(|point| point.ts >= cutoff)
            .collect();
        if entry.len() > 10_080 {
            let drain = entry.len() - 10_080;
            entry.drain(0..drain);
        }
    }

    pub fn points(&self, market: MarketId, window: ChartWindow) -> Vec<PricePoint> {
        let now = Utc::now().timestamp();
        let cutoff = now - window.seconds();
        self.data
            .get(&market)
            .map(|points| {
                points
                    .iter()
                    .filter(|p| p.ts >= cutoff && p.ts <= now)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
}

pub fn fmt_num(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return "—".to_owned();
    }
    let raw = format!("{:.*}", decimals, value.abs());
    let (int_part, frac_part) = raw.split_once('.').unwrap_or((raw.as_str(), ""));
    let mut grouped = String::with_capacity(int_part.len() + int_part.len() / 3 + 4);
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let sign = if value < 0.0 { "-" } else { "" };
    if decimals == 0 {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}.{frac_part}")
    }
}

pub fn fmt_pct(value: f64) -> String {
    if value.is_finite() {
        format!("{:+.2}%", value)
    } else {
        "—".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_grouped_numbers() {
        assert_eq!(fmt_num(4023.77, 2), "4,023.77");
        assert_eq!(fmt_num(-12.5, 2), "-12.50");
        assert_eq!(fmt_num(0.0, 4), "0.0000");
    }

    #[test]
    fn derives_cross_market_metrics() {
        let mut quotes = BTreeMap::new();
        let mut london = Quote::new(MarketId::London, 4_000.0);
        london.prev_close = 3_980.0;
        let mut ny = Quote::new(MarketId::NewYork, 4_006.0);
        ny.prev_close = 3_990.0;
        let mut sh = Quote::new(MarketId::Shanghai, 870.0);
        sh.prev_close = 865.0;
        quotes.insert(MarketId::London, london);
        quotes.insert(MarketId::NewYork, ny);
        quotes.insert(MarketId::Shanghai, sh);
        let fx = FxRates {
            usd_cny: 6.7,
            usd_jpy: 150.0,
            usd_inr: 83.0,
            updated_at: Local::now(),
            source: "test".into(),
        };
        let m = MarketMetrics::derive(&quotes, Some(&fx));
        assert!((m.comex_basis.unwrap() - 6.0).abs() < 1e-9);
        let intl = 4_000.0 * 6.7 / TROY_OUNCE_GRAMS;
        assert!((m.sge_premium_cny.unwrap() - (870.0 - intl)).abs() < 1e-9);
    }

    #[test]
    fn alert_direction_is_inclusive() {
        assert!(Direction::Above.matches(10.0, 10.0));
        assert!(Direction::Below.matches(10.0, 10.0));
        assert!(!Direction::Above.matches(9.99, 10.0));
    }

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<FixedOffset> {
        beijing_tz()
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .single()
            .expect("valid test time")
    }

    fn day(y: i32, mo: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, mo, d).expect("valid test date")
    }

    fn calendar_fixture() -> CalendarBook {
        let mut book = CalendarBook::default();
        book.insert(TradingCalendar {
            region: CalendarRegion::China,
            title: "关于2027年度部分节假日休市安排的公告".into(),
            source: "上海黄金交易所".into(),
            url: "https://www.sge.com.cn/jjsnotice/10007722".into(),
            years: vec![2027],
            closures: vec![
                MarketClosure {
                    date: day(2027, 1, 1),
                    name: "元旦".into(),
                },
                MarketClosure {
                    date: day(2027, 1, 2),
                    name: "元旦".into(),
                },
                MarketClosure {
                    date: day(2027, 1, 3),
                    name: "元旦".into(),
                },
                MarketClosure {
                    date: day(2027, 2, 8),
                    name: "春节".into(),
                },
            ],
            night_closures: vec![
                NightClosure {
                    date: day(2026, 12, 31),
                    name: "元旦".into(),
                },
                NightClosure {
                    date: day(2027, 2, 5),
                    name: "春节".into(),
                },
            ],
            overrides: Vec::new(),
            notes: Vec::new(),
            fetched_at: Local::now(),
        });
        book
    }

    #[test]
    fn session_windows_match_beijing_schedule() {
        // 2026-10-23 is a Friday.
        assert!(SessionId::London.is_open_with(at(2026, 10, 23, 15, 0), None));
        assert!(!SessionId::London.is_open_with(at(2026, 10, 23, 14, 59), None));
        assert!(!SessionId::London.is_open_with(at(2026, 10, 24, 12, 0), None));

        assert!(SessionId::ShanghaiDay.is_open_with(at(2026, 10, 23, 9, 0), None));
        assert!(!SessionId::ShanghaiDay.is_open_with(at(2026, 10, 23, 15, 30), None));
        assert!(SessionId::ShanghaiNight.is_open_with(at(2026, 10, 23, 20, 0), None));
        assert!(!SessionId::ShanghaiNight.is_open_with(at(2026, 10, 24, 2, 30), None));
        assert!(SessionId::ShanghaiNight.is_open_with(at(2026, 10, 24, 2, 29), None));

        assert!(SessionId::NewYork.is_open_with(at(2026, 10, 23, 6, 0), None));
        assert!(!SessionId::NewYork.is_open_with(at(2026, 10, 24, 5, 0), None));
        assert!(!SessionId::NewYork.is_open_with(at(2026, 10, 25, 12, 0), None));
    }

    #[test]
    fn holiday_calendar_closes_china_sessions() {
        let cal = calendar_fixture();
        // New Year's Day closure, including the cancelled evening before it.
        assert!(!MarketId::Shanghai.is_open_with(at(2027, 1, 1, 10, 0), Some(&cal)));
        assert!(!MarketId::Shanghai.is_open_with(at(2026, 12, 31, 21, 0), Some(&cal)));
        assert!(!MarketId::Shanghai.is_open_with(at(2027, 1, 1, 1, 0), Some(&cal)));
        // SGE Au99.99 trades continuously through the lunch period.
        assert!(MarketId::Shanghai.is_open_with(at(2026, 12, 30, 10, 0), Some(&cal)));
        assert!(MarketId::Shanghai.is_open_with(at(2026, 12, 30, 12, 0), Some(&cal)));
        // Friday night runs into Saturday morning.
        assert!(MarketId::Shanghai.is_open_with(at(2026, 12, 26, 1, 0), Some(&cal)));
        // SHFE gold has a later night open and a lunch break.
        assert!(MarketId::Shfe.is_open_with(at(2026, 12, 30, 21, 0), Some(&cal)));
        assert!(!MarketId::Shfe.is_open_with(at(2026, 12, 30, 20, 30), Some(&cal)));
        assert!(MarketId::Shfe.is_open_with(at(2026, 12, 30, 10, 20), Some(&cal)));
        assert!(!MarketId::Shfe.is_open_with(at(2026, 12, 30, 12, 0), Some(&cal)));
        assert!(SessionId::ShanghaiDay.is_open_with(at(2026, 12, 30, 12, 0), Some(&cal)));
        assert!(SessionId::ShanghaiNight.is_open_with(at(2026, 12, 30, 21, 0), Some(&cal)));
        assert!(!SessionId::ShanghaiNight.is_open_with(at(2026, 12, 31, 21, 0), Some(&cal)));
    }

    #[test]
    fn calendar_book_migrates_legacy_cache() {
        let mut book = CalendarBook {
            schema: 0,
            calendars: BTreeMap::new(),
        };
        book.migrate();
        assert_eq!(book.schema, CALENDAR_SCHEMA);
    }

    #[test]
    fn calendar_reports_contiguous_closure_span() {
        let cal = calendar_fixture();
        let china = cal.get(CalendarRegion::China).expect("china calendar");
        assert_eq!(
            china.next_closure(day(2026, 12, 31)).map(|c| c.date),
            Some(day(2027, 1, 1))
        );
        let (start, end, name) = china.closure_span(day(2027, 1, 1)).expect("closure span");
        assert_eq!(
            (start, end, name),
            (day(2027, 1, 1), day(2027, 1, 3), "元旦")
        );
    }

    #[test]
    fn foreign_exchange_calendars_close_their_sessions() {
        let mut book = CalendarBook::default();
        book.insert(TradingCalendar {
            region: CalendarRegion::NewYork,
            title: "COMEX".into(),
            source: "test".into(),
            url: String::new(),
            years: vec![2026],
            closures: vec![MarketClosure {
                date: day(2026, 12, 25),
                name: "Christmas Day".into(),
            }],
            night_closures: Vec::new(),
            overrides: Vec::new(),
            notes: Vec::new(),
            fetched_at: Local::now(),
        });
        book.insert(TradingCalendar {
            region: CalendarRegion::Tokyo,
            title: "JPX".into(),
            source: "test".into(),
            url: String::new(),
            years: vec![2026],
            closures: vec![MarketClosure {
                date: day(2026, 12, 31),
                name: "Market holiday".into(),
            }],
            night_closures: Vec::new(),
            overrides: Vec::new(),
            notes: Vec::new(),
            fetched_at: Local::now(),
        });
        // COMEX closes on Christmas Day (Chicago date), while the early
        // Beijing hours of that date still belong to the previous session.
        assert!(MarketId::NewYork.is_open_with(at(2026, 12, 25, 1, 0), Some(&book)));
        assert!(!MarketId::NewYork.is_open_with(at(2026, 12, 25, 10, 0), Some(&book)));
        assert!(!SessionId::NewYork.is_open_with(at(2026, 12, 25, 10, 0), Some(&book)));
        assert!(!SessionId::TokyoDay.is_open_with(at(2026, 12, 31, 10, 0), Some(&book)));
        assert!(!SessionId::TokyoNight.is_open_with(at(2026, 12, 31, 20, 0), Some(&book)));
    }

    #[test]
    fn session_alert_message_mentions_open_close() {
        let alert = SessionAlert::new(SessionId::NewYork, true, true);
        let opened = alert.trigger_message(true, at(2026, 10, 23, 6, 0));
        assert!(opened.contains("开盘"));
        assert!(opened.contains("06:00"));
        let closed = alert.trigger_message(false, at(2026, 10, 24, 5, 0));
        assert!(closed.contains("收盘"));
        assert!(closed.contains("05:00"));
    }

    #[test]
    fn market_sessions_do_not_panic() {
        let now = now_beijing();
        for m in MarketId::ALL {
            let _ = m.is_open_with(now, None);
        }
    }

    #[test]
    fn history_store_ignores_future_and_keeps_order() {
        let now = Utc::now().timestamp();
        let mut store = HistoryStore::default();
        store.seed(
            MarketId::Shanghai,
            vec![
                PricePoint::new(now - 120, 760.0),
                // Placeholder value from the padded SGE series.
                PricePoint::new(now + 600, 751.6),
                PricePoint::new(now - 60, 761.0),
            ],
        );
        let points = store.points(MarketId::Shanghai, ChartWindow::Today);
        assert_eq!(points.len(), 2);
        assert!(points.windows(2).all(|pair| pair[0].ts < pair[1].ts));

        // A fresh exchange seed replaces cached placeholder values at the same
        // timestamp instead of being deduplicated away.
        store.seed(MarketId::Shanghai, vec![PricePoint::new(now - 60, 762.5)]);
        let points = store.points(MarketId::Shanghai, ChartWindow::Today);
        assert_eq!(points.len(), 2);
        assert_eq!(points.last().map(|p| p.price), Some(762.5));

        // A late sample (older than the tail) is inserted in chronological order.
        store.push(MarketId::Shanghai, PricePoint::new(now - 90, 760.5));
        let points = store.points(MarketId::Shanghai, ChartWindow::Today);
        assert_eq!(points.len(), 3);
        assert_eq!(points[1].ts, now - 90);
        assert!(points.windows(2).all(|pair| pair[0].ts < pair[1].ts));
    }

    #[test]
    fn history_store_points_never_return_future() {
        let now = Utc::now().timestamp();
        let mut store = HistoryStore::default();
        store.data.insert(
            MarketId::Shanghai,
            vec![
                PricePoint::new(now + 60, 751.6),
                PricePoint::new(now - 60, 767.2),
            ],
        );
        let points = store.points(MarketId::Shanghai, ChartWindow::Today);
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].price, 767.2);
    }

    #[test]
    fn history_store_migrates_placeholder_cache() {
        let mut store = HistoryStore {
            schema: 0,
            data: BTreeMap::from([
                (MarketId::Shanghai, vec![PricePoint::new(1, 751.6)]),
                (MarketId::London, vec![PricePoint::new(1, 4_000.0)]),
            ]),
        };
        store.migrate();
        assert!(!store.data.contains_key(&MarketId::Shanghai));
        assert!(store.data.contains_key(&MarketId::London));
        assert_eq!(store.schema, HISTORY_SCHEMA);
    }
}
