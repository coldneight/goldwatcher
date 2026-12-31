//! Live market data adapters.
//!
//! Public endpoints are used so the app works without an API key. Sina Finance
//! provides the multi-market snapshot and intraday series; the Shanghai Gold
//! Exchange graph endpoint provides the Au99.99 intraday curve; ExchangeRate-API
//! supplies the USD/CNY reference rate. Gold-API is used as a fallback for spot
//! gold if the primary endpoint is unavailable.

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use regex::Regex;
use serde::Deserialize;

use crate::model::{
    beijing_tz, now_beijing, CalendarRegion, DayOverride, FxRates, LocalWindow, MarketClosure,
    MarketId, NightClosure, PricePoint, Quote, TradingCalendar,
};

const SINA_QUOTE_URL: &str = "https://hq.sinajs.cn/list=hf_XAU,hf_GC,gds_AU9999,gds_AUTD,nf_AU0";
const SINA_HISTORY_URL: &str =
    "https://stock2.finance.sina.com.cn/futures/api/jsonp.php/var%20_{symbol}_/GlobalFuturesService.getGlobalFuturesMinLine?symbol={symbol}";
const SGE_CHART_URL: &str = "https://www.sge.com.cn/graph/quotations";
const SGE_CALENDAR_SEARCH_URL: &str = "https://www.sge.com.cn/xwzx/ssjg?p=1&focus=%25E5%25B9%25B4%25E5%25BA%25A6%25E9%2583%25A8%25E5%2588%2586%25E8%258A%2582%25E5%2581%2587%25E6%2597%25A5%25E4%25BC%2591%25E5%25B8%2582%25E5%25AE%2589%25E6%258E%2592";
const SGE_NOTICE_LIST_URL: &str = "https://www.sge.com.cn/jjsnotice?cflag=1&p={page}";
const SGE_BASE_URL: &str = "https://www.sge.com.cn";
const GOLD_API_URL: &str = "https://api.gold-api.com/price/XAU";
const FX_URL: &str = "https://open.er-api.com/v6/latest/USD";
const CALENDAR_REFRESH_SECS: u64 = 6 * 3600;

#[derive(Debug, Clone)]
pub struct FeedSnapshot {
    pub quotes: BTreeMap<MarketId, Quote>,
    pub fx: Option<FxRates>,
    pub fetched_at: DateTime<Local>,
    pub latency_ms: u128,
    pub source: String,
    pub warning: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HistoryPayload {
    pub market: MarketId,
    pub points: Result<Vec<PricePoint>, String>,
}

#[derive(Debug, Clone)]
pub struct CalendarPayload {
    pub results: Vec<(CalendarRegion, Result<TradingCalendar, String>)>,
    pub fetched_at: DateTime<Local>,
}

#[derive(Debug, Clone)]
pub enum FeedEvent {
    Snapshot(FeedSnapshot),
    History(HistoryPayload),
    Calendar(CalendarPayload),
}

pub enum WorkerCmd {
    Refresh,
    SetPollSecs(u64),
    FetchHistory(MarketId),
    FetchCalendar,
    Shutdown,
}

pub struct FeedWorker {
    pub events: Receiver<FeedEvent>,
    commands: Sender<WorkerCmd>,
}

impl FeedWorker {
    pub fn spawn(poll_secs: u64) -> Self {
        let (event_tx, event_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        thread::spawn(move || worker_loop(poll_secs, event_tx, cmd_rx));
        Self {
            events: event_rx,
            commands: cmd_tx,
        }
    }

    pub fn refresh_now(&self) {
        let _ = self.commands.send(WorkerCmd::Refresh);
    }

    pub fn set_poll_secs(&self, secs: u64) {
        let _ = self.commands.send(WorkerCmd::SetPollSecs(secs));
    }

    pub fn fetch_history(&self, market: MarketId) {
        let _ = self.commands.send(WorkerCmd::FetchHistory(market));
    }

    pub fn fetch_calendar(&self) {
        let _ = self.commands.send(WorkerCmd::FetchCalendar);
    }
}

impl Drop for FeedWorker {
    fn drop(&mut self) {
        let _ = self.commands.send(WorkerCmd::Shutdown);
    }
}

fn worker_loop(poll_secs: u64, tx: Sender<FeedEvent>, rx: Receiver<WorkerCmd>) {
    let client = match MarketClient::new() {
        Ok(client) => client,
        Err(err) => {
            let _ = tx.send(FeedEvent::Snapshot(FeedSnapshot {
                quotes: BTreeMap::new(),
                fx: None,
                fetched_at: Local::now(),
                latency_ms: 0,
                source: "初始化失败".to_owned(),
                warning: Some(err),
            }));
            return;
        }
    };
    let mut interval = Duration::from_secs(poll_secs.clamp(15, 300));
    let mut last_fetch = Instant::now()
        .checked_sub(interval)
        .unwrap_or_else(Instant::now);
    let mut fx: Option<FxRates> = None;
    let mut force = true;
    let mut next_calendar = Instant::now();
    let mut last_calendar_spawn: Option<Instant> = None;

    loop {
        if force || last_fetch.elapsed() >= interval {
            force = false;
            let snapshot = fetch_snapshot(&client, fx.as_ref());
            if let Some(new_fx) = snapshot.fx.clone() {
                fx = Some(new_fx);
            }
            if tx.send(FeedEvent::Snapshot(snapshot)).is_err() {
                break;
            }
            last_fetch = Instant::now();
        }

        if Instant::now() >= next_calendar {
            // Calendar sources can be slow or geo-blocked; run them on a
            // separate thread so quote refreshes are never held up.
            if last_calendar_spawn.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
                spawn_calendar_fetch(tx.clone());
                last_calendar_spawn = Some(Instant::now());
            }
            next_calendar = Instant::now() + Duration::from_secs(CALENDAR_REFRESH_SECS);
        }

        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(WorkerCmd::Refresh) => force = true,
            Ok(WorkerCmd::SetPollSecs(secs)) => {
                interval = Duration::from_secs(secs.clamp(15, 300));
            }
            Ok(WorkerCmd::FetchHistory(market)) => {
                let _ = tx.send(FeedEvent::History(fetch_history(&client, market)));
            }
            Ok(WorkerCmd::FetchCalendar) => next_calendar = Instant::now(),
            Ok(WorkerCmd::Shutdown) => break,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn spawn_calendar_fetch(tx: Sender<FeedEvent>) {
    thread::spawn(move || {
        let payload = match MarketClient::new() {
            Ok(client) => fetch_calendars(&client),
            Err(err) => CalendarPayload {
                results: CalendarRegion::ALL
                    .into_iter()
                    .map(|region| (region, Err(err.clone())))
                    .collect(),
                fetched_at: Local::now(),
            },
        };
        let _ = tx.send(FeedEvent::Calendar(payload));
    });
}

fn fetch_calendars(client: &MarketClient) -> CalendarPayload {
    let results = thread::scope(|scope| {
        let handles: Vec<_> = CalendarRegion::ALL
            .into_iter()
            .map(|region| (region, scope.spawn(move || client.fetch_calendar(region))))
            .collect();
        handles
            .into_iter()
            .map(|(region, handle)| {
                let result = handle
                    .join()
                    .unwrap_or_else(|_| Err("休市日历线程异常".to_owned()));
                (region, result)
            })
            .collect()
    });
    CalendarPayload {
        results,
        fetched_at: Local::now(),
    }
}

fn fetch_snapshot(client: &MarketClient, previous_fx: Option<&FxRates>) -> FeedSnapshot {
    let started = Instant::now();
    let mut warnings = Vec::new();
    let mut source_parts = Vec::new();

    // The two quote sources are fetched concurrently so that the fastest
    // timestamp wins without adding network latency to the refresh cycle.
    let (sina_result, spot_result) = std::thread::scope(|scope| {
        let sina = scope.spawn(|| client.fetch_sina_quotes());
        let spot = scope.spawn(|| client.fetch_gold_api());
        let sina = sina
            .join()
            .unwrap_or_else(|_| Err("行情线程异常".to_owned()));
        let spot = spot
            .join()
            .unwrap_or_else(|_| Err("现货线程异常".to_owned()));
        (sina, spot)
    });

    let mut quotes = match sina_result {
        Ok(quotes) => {
            source_parts.push("新浪财经");
            quotes
        }
        Err(err) => {
            warnings.push(format!("新浪行情不可用：{err}"));
            BTreeMap::new()
        }
    };

    let sina_london = quotes.get(&MarketId::London).cloned();
    match spot_result {
        Ok(spot) => {
            let prefer_spot = match (spot.as_of, sina_london.as_ref().and_then(|q| q.as_of)) {
                (Some(spot_ts), Some(sina_ts)) => spot_ts >= sina_ts,
                (Some(_), None) => true,
                (None, _) => sina_london.is_none(),
            };
            if prefer_spot {
                let mut merged = if let Some(sina) = &sina_london {
                    spot.merged_with(sina)
                } else {
                    spot
                };
                if sina_london.is_some() {
                    merged.source = "Gold-API 秒级 + 新浪统计".to_owned();
                }
                source_parts.push("Gold-API 秒级现货");
                quotes.insert(MarketId::London, merged);
            }
        }
        Err(err) => {
            if !quotes.contains_key(&MarketId::London) {
                warnings.push(format!("现货秒级源不可用：{err}"));
            }
        }
    }

    let needs_fx = previous_fx
        .map(|fx| (Local::now() - fx.updated_at).num_seconds() > 6 * 3600)
        .unwrap_or(true);
    let fx = if needs_fx {
        match client.fetch_fx() {
            Ok(rate) => {
                source_parts.push("ExchangeRate-API");
                Some(rate)
            }
            Err(err) => {
                warnings.push(format!("汇率源不可用：{err}"));
                previous_fx.cloned()
            }
        }
    } else {
        previous_fx.cloned()
    };

    if quotes.is_empty() {
        warnings.push("当前没有可用报价，正在自动重试".to_owned());
    } else {
        let missing: Vec<&str> = MarketId::ALL
            .iter()
            .filter(|market| !quotes.contains_key(market))
            .map(|market| market.short_name())
            .collect();
        if !missing.is_empty() {
            warnings.push(format!("{}行情暂缺", missing.join("、")));
        }
    }

    FeedSnapshot {
        quotes,
        fx,
        fetched_at: Local::now(),
        latency_ms: started.elapsed().as_millis(),
        source: if source_parts.is_empty() {
            "离线".to_owned()
        } else {
            source_parts.join(" · ")
        },
        warning: (!warnings.is_empty()).then(|| warnings.join("；")),
    }
}

fn fetch_history(client: &MarketClient, market: MarketId) -> HistoryPayload {
    let points = match market {
        MarketId::London | MarketId::NewYork => client.fetch_sina_history(market),
        MarketId::Shanghai => client.fetch_sge_history(),
        _ => Ok(Vec::new()),
    };
    HistoryPayload { market, points }
}

pub struct MarketClient {
    http: reqwest::blocking::Client,
}

impl MarketClient {
    pub fn new() -> Result<Self, String> {
        let http = reqwest::blocking::Client::builder()
            .user_agent("GoldWatcher/0.1 (+https://github.com/goldwatcher)")
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| format!("创建 HTTP 客户端失败：{e}"))?;
        Ok(Self { http })
    }

    pub fn fetch_sina_quotes(&self) -> Result<BTreeMap<MarketId, Quote>, String> {
        let response = self
            .http
            .get(SINA_QUOTE_URL)
            .header("Referer", "https://finance.sina.com.cn/")
            .header("Accept", "*/*")
            .send()
            .map_err(|e| format!("网络错误：{e}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        let bytes = response.bytes().map_err(|e| format!("读取响应失败：{e}"))?;
        let text = String::from_utf8_lossy(&bytes);
        parse_sina_quotes(&text).map_err(|e| format!("解析失败：{e}"))
    }

    pub fn fetch_gold_api(&self) -> Result<Quote, String> {
        #[derive(Deserialize)]
        struct GoldApiResponse {
            price: f64,
            #[serde(default)]
            updated_at: String,
        }
        let response = self
            .http
            .get(GOLD_API_URL)
            .send()
            .map_err(|e| format!("网络错误：{e}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        let payload: GoldApiResponse = response.json().map_err(|e| format!("解析失败：{e}"))?;
        if !payload.price.is_finite() || payload.price <= 0.0 {
            return Err("返回价格无效".to_owned());
        }
        let mut quote = Quote::new(MarketId::London, payload.price);
        quote.source = "Gold-API 秒级".to_owned();
        if let Ok(dt) = DateTime::parse_from_rfc3339(&payload.updated_at) {
            quote.as_of = Some(dt.with_timezone(&beijing_tz()));
            quote.updated_at = dt.with_timezone(&Local);
        } else {
            quote.updated_at = Local::now();
        }
        Ok(quote)
    }

    pub fn fetch_fx(&self) -> Result<FxRates, String> {
        #[derive(Deserialize)]
        struct FxResponse {
            result: String,
            rates: HashMap<String, f64>,
            time_last_update_unix: Option<i64>,
        }
        let response = self
            .http
            .get(FX_URL)
            .send()
            .map_err(|e| format!("网络错误：{e}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        let payload: FxResponse = response.json().map_err(|e| format!("解析失败：{e}"))?;
        if payload.result != "success" {
            return Err("汇率服务返回失败状态".to_owned());
        }
        let get = |key: &str| {
            payload
                .rates
                .get(key)
                .copied()
                .filter(|v| v.is_finite() && *v > 0.0)
        };
        let usd_cny = get("CNY").ok_or_else(|| "缺少 CNY 汇率".to_owned())?;
        Ok(FxRates {
            usd_cny,
            usd_jpy: get("JPY").unwrap_or(0.0),
            usd_inr: get("INR").unwrap_or(0.0),
            updated_at: payload
                .time_last_update_unix
                .and_then(|ts| Local.timestamp_opt(ts, 0).single())
                .unwrap_or_else(Local::now),
            source: "ExchangeRate-API".to_owned(),
        })
    }

    pub fn fetch_sina_history(&self, market: MarketId) -> Result<Vec<PricePoint>, String> {
        let symbol = market
            .history_symbol()
            .ok_or_else(|| "该市场没有分钟线接口".to_owned())?;
        let url = SINA_HISTORY_URL.replace("{symbol}", symbol);
        let response = self
            .http
            .get(url)
            .header("Referer", "https://finance.sina.com.cn/")
            .send()
            .map_err(|e| format!("网络错误：{e}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        let text = response.text().map_err(|e| format!("读取响应失败：{e}"))?;
        let json = json_object_slice(&text).ok_or_else(|| "响应不是有效 JSONP".to_owned())?;
        parse_sina_history(json)
    }

    pub fn fetch_sge_history(&self) -> Result<Vec<PricePoint>, String> {
        let response = self
            .http
            .get(SGE_CHART_URL)
            .header("Referer", "https://www.sge.com.cn/")
            .send()
            .map_err(|e| format!("网络错误：{e}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        let payload: SgeChart = response.json().map_err(|e| format!("解析失败：{e}"))?;
        parse_sge_history(&payload)
    }

    pub fn fetch_calendar(&self, region: CalendarRegion) -> Result<TradingCalendar, String> {
        match self.fetch_calendar_once(region) {
            Ok(calendar) => Ok(calendar),
            Err(first) => {
                thread::sleep(Duration::from_millis(250));
                self.fetch_calendar_once(region).map_err(|_| first)
            }
        }
    }

    fn fetch_calendar_once(&self, region: CalendarRegion) -> Result<TradingCalendar, String> {
        match region {
            CalendarRegion::China => self.fetch_sge_calendar(),
            CalendarRegion::NewYork => self.fetch_comex_calendar(),
            CalendarRegion::London => self.fetch_london_calendar(),
            CalendarRegion::Tokyo => self.fetch_jpx_calendar(),
            CalendarRegion::India => self.fetch_mcx_calendar(),
            CalendarRegion::Dubai => self.fetch_dgcx_calendar(),
        }
    }

    pub fn fetch_sge_calendar(&self) -> Result<TradingCalendar, String> {
        let current = now_beijing().year();
        let wanted = [current, current + 1];
        let mut links = parse_sge_calendar_links(&self.get_text(SGE_CALENDAR_SEARCH_URL)?);
        if !links.iter().any(|(_, _, link_year)| *link_year == current) {
            // The site search is the fast path; fall back to scanning the
            // notice list when its markup changes or an older notice is missing.
            for page in 1..=8 {
                let url = SGE_NOTICE_LIST_URL.replace("{page}", &page.to_string());
                let Ok(html) = self.get_text(&url) else {
                    continue;
                };
                links.extend(parse_sge_calendar_links(&html));
                if links.iter().any(|(_, _, link_year)| *link_year == current) {
                    break;
                }
            }
        }

        let mut seen_years = Vec::new();
        let mut parts = Vec::new();
        let mut url = String::new();
        for (path, title, year) in links {
            if !wanted.contains(&year) || seen_years.contains(&year) {
                continue;
            }
            let link = if path.starts_with("http") {
                path
            } else {
                format!("{SGE_BASE_URL}{path}")
            };
            let Ok(html) = self.get_text(&link) else {
                continue;
            };
            if let Ok(calendar) = parse_sge_calendar_notice(&html, &link, &title) {
                seen_years.push(year);
                url = link;
                parts.push(calendar);
            }
        }
        if parts.is_empty() {
            return Err("未找到上金所年度休市公告".to_owned());
        }
        Ok(merge_calendars(
            CalendarRegion::China,
            "上海黄金交易所年度休市安排",
            "上海黄金交易所",
            &url,
            parts,
        ))
    }

    pub fn fetch_comex_calendar(&self) -> Result<TradingCalendar, String> {
        let current = now_beijing().year();
        let years = [current, current + 1];
        let mut parts = Vec::new();
        let mut errors = Vec::new();
        let mut fallback = false;
        for year in years {
            let url =
                format!("https://marketsopen.today/api/v1/markets/COMEX/holidays?year={year}");
            match self
                .get_text(&url)
                .and_then(|text| parse_markets_open_holidays(&text, year))
            {
                Ok((closures, overrides, notes)) => parts.push(TradingCalendar {
                    region: CalendarRegion::NewYork,
                    title: "COMEX / CME 休市日历".into(),
                    source: "Markets Open（CC BY 4.0，基于 CME 官方日程）".into(),
                    url: "https://marketsopen.today/comex".into(),
                    years: vec![year],
                    closures,
                    night_closures: Vec::new(),
                    overrides,
                    notes,
                    fetched_at: Local::now(),
                }),
                Err(err) => {
                    errors.push(err);
                    fallback = true;
                    parts.push(TradingCalendar {
                        region: CalendarRegion::NewYork,
                        title: "COMEX / CME 休市日历".into(),
                        source: "内置规则（CME 新年 / 耶稣受难日 / 圣诞节）".into(),
                        url: "https://www.cmegroup.com/trading-hours.html".into(),
                        years: vec![year],
                        closures: cme_baseline(year),
                        night_closures: Vec::new(),
                        overrides: Vec::new(),
                        notes: vec!["该年度未取到在线日历，使用内置规则。".into()],
                        fetched_at: Local::now(),
                    });
                }
            }
        }
        if parts.iter().all(|part| part.source.starts_with("内置规则")) {
            return Err(errors.join("；"));
        }
        Ok(merge_calendars(
            CalendarRegion::NewYork,
            "COMEX / CME 休市日历",
            if fallback {
                "Markets Open（CC BY 4.0）/ 内置规则回退"
            } else {
                "Markets Open（CC BY 4.0，基于 CME 官方日程）"
            },
            "https://marketsopen.today/comex",
            parts,
        ))
    }

    pub fn fetch_london_calendar(&self) -> Result<TradingCalendar, String> {
        let current = now_beijing().year();
        let years = [current, current + 1];
        let text = self.get_text("https://www.gov.uk/bank-holidays.json")?;
        let closures = parse_gov_uk_holidays(&text, &years)?;
        Ok(TradingCalendar {
            region: CalendarRegion::London,
            title: "伦敦银行假日".into(),
            source: "GOV.UK Bank Holidays".into(),
            url: "https://www.gov.uk/bank-holidays".into(),
            years: years.to_vec(),
            closures,
            night_closures: Vec::new(),
            overrides: Vec::new(),
            notes: vec!["LBMA 黄金定盘价在英国银行假日暂停。".into()],
            fetched_at: Local::now(),
        })
    }

    pub fn fetch_jpx_calendar(&self) -> Result<TradingCalendar, String> {
        let current = now_beijing().year();
        let years = [current, current + 1];
        let html =
            self.get_text("https://www.jpx.co.jp/derivatives/rules/holidaytrading/index.html")?;
        let closures = parse_jpx_holiday_closures(&html, &years)?;
        let mut covered: Vec<i32> = closures.iter().map(|closure| closure.date.year()).collect();
        covered.sort_unstable();
        covered.dedup();
        Ok(TradingCalendar {
            region: CalendarRegion::Tokyo,
            title: "JPX / OSE 衍生品休市日历".into(),
            source: "JPX 祝日取引（官方）".into(),
            url: "https://www.jpx.co.jp/derivatives/rules/holidaytrading/".into(),
            years: covered,
            closures,
            night_closures: Vec::new(),
            overrides: Vec::new(),
            notes: vec!["祝日取引実施日按开市处理。".into()],
            fetched_at: Local::now(),
        })
    }

    pub fn fetch_mcx_calendar(&self) -> Result<TradingCalendar, String> {
        let current = now_beijing().year();
        let years = [current, current + 1];
        match self.fetch_mcx_aion_calendar(&years) {
            Ok(calendar) => Ok(calendar),
            Err(aion_error) => {
                if let Ok(html) = self.get_text(
                    "https://www.mcxindia.com/market-operations/trading-surveillance/trading-holidays",
                ) {
                    if let Ok(closures) = parse_mcx_holidays(&html, &years) {
                        if !closures.is_empty() {
                            return Ok(TradingCalendar {
                                region: CalendarRegion::India,
                                title: "MCX 休市日历".into(),
                                source: "MCX 官方交易假日页面".into(),
                                url: "https://www.mcxindia.com/market-operations/trading-surveillance/trading-holidays".into(),
                                years: years.to_vec(),
                                closures,
                                night_closures: Vec::new(),
                                overrides: Vec::new(),
                                notes: vec![
                                    "仅纳入全日休市；分时段休市以交易所公告为准。".into(),
                                ],
                                fetched_at: Local::now(),
                            });
                        }
                    }
                }
                Err(aion_error)
            }
        }
    }

    fn fetch_mcx_aion_calendar(&self, years: &[i32]) -> Result<TradingCalendar, String> {
        let mut parts = Vec::new();
        let mut errors = Vec::new();
        for year in years {
            let url = format!(
                "https://raw.githubusercontent.com/AION-Analytics-India/aion-indian-market-calendar/main/src/aion_indian_market_calendar/data/holidays_{year}.json"
            );
            match self
                .get_text(&url)
                .and_then(|text| parse_aion_mcx_holidays(&text, *year))
            {
                Ok((closures, overrides)) => parts.push(TradingCalendar {
                    region: CalendarRegion::India,
                    title: "MCX 休市日历".into(),
                    source: "AION Analytics India（汇总 MCX 官方通告）".into(),
                    url: "https://github.com/AION-Analytics-India/aion-indian-market-calendar"
                        .into(),
                    years: vec![*year],
                    closures,
                    night_closures: Vec::new(),
                    overrides,
                    notes: vec!["分时段休市与特殊交易日按 AION 汇总的 MCX 公告处理。".into()],
                    fetched_at: Local::now(),
                }),
                Err(err) => errors.push(err),
            }
        }
        if parts.is_empty() {
            return Err(if errors.is_empty() {
                "MCX 休市日历不可用".to_owned()
            } else {
                errors.join("；")
            });
        }
        Ok(merge_calendars(
            CalendarRegion::India,
            "MCX 休市日历",
            "AION Analytics India（汇总 MCX 官方通告）",
            "https://github.com/AION-Analytics-India/aion-indian-market-calendar",
            parts,
        ))
    }

    pub fn fetch_dgcx_calendar(&self) -> Result<TradingCalendar, String> {
        let current = now_beijing().year();
        let years = [current, current + 1];
        let mut closures = Vec::new();
        let mut source = "内置规则（新年 / 耶稣受难日 / 圣诞节）".to_owned();
        let mut url = "https://www.dgcx.ae/dgcx/exchange-holidays".to_owned();
        let mut notes = Vec::new();
        if let Ok(html) = self.get_text("https://www.dgcx.ae/dgcx/exchange-holidays") {
            if let Ok(found) = parse_dgcx_holidays(&html, &years) {
                if !found.is_empty() {
                    closures = found;
                    source = "DGCX 官方节假日页面".to_owned();
                    url = "https://www.dgcx.ae/dgcx/exchange-holidays".to_owned();
                }
            }
        }
        let mut fallback = closures.is_empty();
        for year in years {
            if !closures.iter().any(|closure| closure.date.year() == year) {
                closures.extend(dgcx_baseline(year));
                fallback = true;
            }
        }
        closures.sort_by_key(|closure| closure.date);
        closures.dedup_by_key(|closure| closure.date);
        if closures.is_empty() {
            return Err("DGCX 休市日历不可用".to_owned());
        }
        if fallback {
            notes.push("部分或全部年份使用内置规则；DGCX 可能另行公告临时休市。".to_owned());
        }
        Ok(TradingCalendar {
            region: CalendarRegion::Dubai,
            title: "DGCX 休市日历".into(),
            source,
            url,
            years: years.to_vec(),
            closures,
            night_closures: Vec::new(),
            overrides: Vec::new(),
            notes,
            fetched_at: Local::now(),
        })
    }

    fn get_text(&self, url: &str) -> Result<String, String> {
        let response = self
            .http
            .get(url)
            .header("Referer", "https://www.sge.com.cn/")
            .header("Accept", "*/*")
            .send()
            .map_err(|e| format!("网络错误：{e}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        response.text().map_err(|e| format!("读取响应失败：{e}"))
    }
}

fn parse_sge_calendar_links(html: &str) -> Vec<(String, String, i32)> {
    static LINK_RE: OnceLock<Regex> = OnceLock::new();
    let re = LINK_RE.get_or_init(|| {
        Regex::new(r#"(?is)<a[^>]+href="([^"]+)"[^>]*>(.*?)</a>"#).expect("valid link regex")
    });
    let year_re = Regex::new(r"关于(\d{4})年度部分节假日休市安排").expect("valid regex");
    let mut links = Vec::new();
    for capture in re.captures_iter(html) {
        let Some(href) = capture.get(1) else {
            continue;
        };
        if !href.as_str().starts_with("/jjsnotice/") {
            continue;
        }
        let Some(inner) = capture.get(2) else {
            continue;
        };
        let title = html_to_text(inner.as_str());
        if title.contains("年度部分节假日休市安排") {
            if let Some(year) = year_re
                .captures(&title)
                .and_then(|caps| caps.get(1))
                .and_then(|year| year.as_str().parse::<i32>().ok())
            {
                links.push((href.as_str().to_owned(), title, year));
            }
        }
    }
    links
}

fn html_spaced(html: &str) -> String {
    static SCRIPT_RE: OnceLock<Regex> = OnceLock::new();
    static STYLE_RE: OnceLock<Regex> = OnceLock::new();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let script = SCRIPT_RE
        .get_or_init(|| Regex::new(r"(?is)<script\b[^>]*>.*?</script>").expect("valid regex"));
    let style =
        STYLE_RE.get_or_init(|| Regex::new(r"(?is)<style\b[^>]*>.*?</style>").expect("valid"));
    let tag = TAG_RE.get_or_init(|| Regex::new(r"(?is)<[^>]+>").expect("valid regex"));
    let stripped = script.replace_all(html, " ");
    let stripped = style.replace_all(&stripped, " ");
    let stripped = tag.replace_all(&stripped, " ");
    let unescaped = unescape_html(&stripped);
    unescaped.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn html_to_text(html: &str) -> String {
    let spaced = html_spaced(html);
    let normalized = spaced.replace('(', "（").replace(')', "）");
    normalized.split_whitespace().collect()
}

fn unescape_html(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&ldquo;", "“")
        .replace("&rdquo;", "”")
        .replace("&#160;", " ")
}

fn parse_iso_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok()
}

fn month_number(raw: &str) -> Option<u32> {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.get(0..3)? {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn parse_dmy(day: &str, month: &str, year: &str) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(
        year.trim().parse::<i32>().ok()?,
        month_number(month)?,
        day.trim().parse::<u32>().ok()?,
    )
}

fn parse_clock_minutes(raw: &str) -> Option<u16> {
    let raw = raw.trim();
    let mut parts = raw.split(':');
    let hour = parts.next()?.parse::<u16>().ok()?;
    let minute = parts.next()?.parse::<u16>().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

fn html_table_rows(html: &str) -> Vec<Vec<String>> {
    static ROW_RE: OnceLock<Regex> = OnceLock::new();
    static CELL_RE: OnceLock<Regex> = OnceLock::new();
    let row_re =
        ROW_RE.get_or_init(|| Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").expect("valid regex"));
    let cell_re = CELL_RE
        .get_or_init(|| Regex::new(r"(?is)<t[dh]\b[^>]*>(.*?)</t[dh]>").expect("valid regex"));
    let mut rows = Vec::new();
    for row in row_re.captures_iter(html) {
        let Some(body) = row.get(1) else {
            continue;
        };
        let cells: Vec<String> = cell_re
            .captures_iter(body.as_str())
            .filter_map(|cell| cell.get(1).map(|value| html_spaced(value.as_str())))
            .collect();
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    rows
}

type ParsedCalendar = (Vec<MarketClosure>, Vec<DayOverride>, Vec<String>);

fn parse_markets_open_holidays(text: &str, _year: i32) -> Result<ParsedCalendar, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("COMEX 日历解析失败：{e}"))?;
    let holidays = value
        .get("holidays")
        .and_then(|value| value.as_array())
        .ok_or_else(|| "COMEX 日历缺少 holidays".to_owned())?;
    let mut closures = Vec::new();
    for holiday in holidays {
        let name = holiday
            .get("zh")
            .and_then(|value| value.as_str())
            .filter(|name| !name.is_empty())
            .or_else(|| holiday.get("name").and_then(|value| value.as_str()))
            .unwrap_or("休市")
            .to_owned();
        let start = holiday
            .get("start")
            .and_then(|value| value.as_str())
            .and_then(parse_iso_date);
        let end = holiday
            .get("end")
            .and_then(|value| value.as_str())
            .and_then(parse_iso_date)
            .or(start);
        let (Some(mut start), Some(end)) = (start, end) else {
            continue;
        };
        if end < start || (end - start).num_days() > 60 {
            continue;
        }
        while start <= end {
            closures.push(MarketClosure {
                date: start,
                name: name.clone(),
            });
            start += chrono::Duration::days(1);
        }
    }
    let mut overrides = Vec::new();
    let mut notes = Vec::new();
    if let Some(items) = value.get("half_days").and_then(|value| value.as_array()) {
        for item in items {
            let Some(date) = item
                .get("date")
                .and_then(|value| value.as_str())
                .and_then(parse_iso_date)
            else {
                continue;
            };
            let name = item
                .get("zh")
                .and_then(|value| value.as_str())
                .filter(|name| !name.is_empty())
                .or_else(|| item.get("name").and_then(|value| value.as_str()))
                .unwrap_or("提前收盘")
                .to_owned();
            notes.push(format!("提前收盘 {date} {name}"));
            if let Some(close_min) = item
                .get("close_time")
                .and_then(|value| value.as_str())
                .and_then(parse_clock_minutes)
            {
                overrides.push(DayOverride {
                    date,
                    name,
                    windows: vec![LocalWindow {
                        open_min: 17 * 60,
                        close_min,
                        open_day_offset: -1,
                        close_day_offset: 0,
                    }],
                });
            }
        }
    }
    closures.sort_by_key(|closure| closure.date);
    closures.dedup_by_key(|closure| closure.date);
    overrides.sort_by_key(|item| item.date);
    overrides.dedup_by_key(|item| item.date);
    Ok((closures, overrides, notes))
}

fn parse_gov_uk_holidays(text: &str, years: &[i32]) -> Result<Vec<MarketClosure>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("英国银行假日解析失败：{e}"))?;
    let events = value
        .get("england-and-wales")
        .and_then(|value| value.get("events"))
        .and_then(|value| value.as_array())
        .ok_or_else(|| "英国银行假日缺少 events".to_owned())?;
    let mut closures = Vec::new();
    for event in events {
        let Some(date) = event
            .get("date")
            .and_then(|value| value.as_str())
            .and_then(parse_iso_date)
        else {
            continue;
        };
        if !years.contains(&date.year()) {
            continue;
        }
        let name = event
            .get("title")
            .and_then(|value| value.as_str())
            .unwrap_or("银行假日")
            .to_owned();
        closures.push(MarketClosure { date, name });
    }
    closures.sort_by_key(|closure| closure.date);
    closures.dedup_by_key(|closure| closure.date);
    if closures.is_empty() {
        return Err("未解析到英国银行假日".to_owned());
    }
    Ok(closures)
}

fn parse_jpx_holiday_closures(html: &str, years: &[i32]) -> Result<Vec<MarketClosure>, String> {
    let rows = html_table_rows(html);
    let year_re = Regex::new(r"(\d{4})年").expect("valid regex");
    let date_re = Regex::new(r"(\d{1,2})月(\d{1,2})日").expect("valid regex");
    let mut current_year = None;
    let mut seen_years = Vec::new();
    let mut closures = Vec::new();
    for cells in rows {
        for cell in &cells {
            if let Some(capture) = year_re.captures(cell) {
                if let Some(year) = capture
                    .get(1)
                    .and_then(|value| value.as_str().parse::<i32>().ok())
                {
                    current_year = Some(year);
                    seen_years.push(year);
                }
            }
        }
        let Some(year) = current_year else {
            continue;
        };
        if !years.contains(&year) {
            continue;
        }
        let mut date = None;
        for cell in &cells {
            if let Some(capture) = date_re.captures(cell) {
                date = capture
                    .get(1)
                    .and_then(|value| value.as_str().parse::<u32>().ok())
                    .zip(
                        capture
                            .get(2)
                            .and_then(|value| value.as_str().parse::<u32>().ok()),
                    )
                    .and_then(|(month, day)| NaiveDate::from_ymd_opt(year, month, day));
                break;
            }
        }
        let Some(date) = date else {
            continue;
        };
        if !cells.join(" ").contains("実施しない") {
            continue;
        }
        let name = cells
            .iter()
            .find_map(|cell| {
                if cell.is_empty()
                    || date_re.is_match(cell)
                    || year_re.is_match(cell)
                    || cell.contains("実施")
                    || cell.contains("確定")
                    || cell.contains("予定")
                    || cell.contains("注")
                    || matches!(
                        cell.as_str(),
                        "月" | "火" | "水" | "木" | "金" | "土" | "日"
                    )
                {
                    None
                } else {
                    Some(cell.clone())
                }
            })
            .unwrap_or_else(|| "休市".to_owned());
        closures.push(MarketClosure { date, name });
    }
    for year in seen_years {
        if years.contains(&year) {
            if let Some(date) = NaiveDate::from_ymd_opt(year, 1, 1) {
                closures.push(MarketClosure {
                    date,
                    name: "元旦".into(),
                });
            }
        }
    }
    closures.sort_by_key(|closure| closure.date);
    closures.dedup_by_key(|closure| closure.date);
    if closures.is_empty() {
        return Err("JPX 休市日历解析失败".to_owned());
    }
    Ok(closures)
}

fn parse_mcx_holidays(html: &str, years: &[i32]) -> Result<Vec<MarketClosure>, String> {
    let rows = html_table_rows(html);
    let date_re = Regex::new(r"(\d{1,2})\s+([A-Za-z]{3,9})\s+(\d{4})").expect("valid regex");
    let mut closures = Vec::new();
    for cells in rows {
        let row_text = cells.join(" ");
        let Some(capture) = date_re.captures(&row_text) else {
            continue;
        };
        let Some(date) = parse_dmy(
            capture.get(1).map(|value| value.as_str()).unwrap_or(""),
            capture.get(2).map(|value| value.as_str()).unwrap_or(""),
            capture.get(3).map(|value| value.as_str()).unwrap_or(""),
        ) else {
            continue;
        };
        if !years.contains(&date.year()) {
            continue;
        }
        let lower = row_text.to_ascii_lowercase();
        let closed = lower.matches("closed").count();
        let open = lower.matches("open").count();
        if closed == 0 || open > 0 {
            continue;
        }
        let name = cells
            .iter()
            .find_map(|cell| {
                let trimmed = cell.trim();
                if trimmed.is_empty() || date_re.is_match(trimmed) {
                    return None;
                }
                let lower = trimmed.to_ascii_lowercase();
                if lower == "closed" || lower == "open" {
                    return None;
                }
                if trimmed.chars().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                if matches!(
                    trimmed,
                    "Mon"
                        | "Tue"
                        | "Wed"
                        | "Thu"
                        | "Fri"
                        | "Sat"
                        | "Sun"
                        | "Monday"
                        | "Tuesday"
                        | "Wednesday"
                        | "Thursday"
                        | "Friday"
                        | "Saturday"
                        | "Sunday"
                ) {
                    return None;
                }
                Some(trimmed.to_owned())
            })
            .unwrap_or_else(|| "休市".to_owned());
        closures.push(MarketClosure { date, name });
    }
    closures.sort_by_key(|closure| closure.date);
    closures.dedup_by_key(|closure| closure.date);
    Ok(closures)
}

fn parse_aion_mcx_holidays(
    text: &str,
    year: i32,
) -> Result<(Vec<MarketClosure>, Vec<DayOverride>), String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("MCX 日历解析失败：{e}"))?;
    let events = value
        .get("events")
        .and_then(|value| value.as_array())
        .ok_or_else(|| "MCX 日历缺少 events".to_owned())?;
    let mut closures = Vec::new();
    let mut overrides = Vec::new();
    for event in events {
        let applies = event
            .get("applies_to")
            .and_then(|value| value.as_array())
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some("MCX")));
        if !applies {
            continue;
        }
        let category = event.get("category").and_then(|value| value.as_str());
        let Some(date) = event
            .get("start")
            .and_then(|value| value.as_str())
            .and_then(|value| value.get(0..10))
            .and_then(parse_iso_date)
        else {
            continue;
        };
        if date.year() != year {
            continue;
        }
        let name = event
            .get("name")
            .and_then(|value| value.as_str())
            .unwrap_or("休市")
            .to_owned();
        match category {
            Some("EXCHANGE_HOLIDAY") => closures.push(MarketClosure { date, name }),
            Some("MARKET_SCHEDULE") | Some("SPECIAL_TRADING_SESSION") => {
                let windows: Vec<LocalWindow> = event
                    .get("session_override")
                    .and_then(|value| value.as_array())
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                let market = item.get("market").and_then(|value| value.as_str());
                                if let Some(market) = market {
                                    if market != "MCX" {
                                        return None;
                                    }
                                }
                                let open_min = item
                                    .get("open")
                                    .and_then(|value| value.as_str())
                                    .and_then(parse_clock_minutes)?;
                                let close_min = item
                                    .get("close")
                                    .and_then(|value| value.as_str())
                                    .and_then(parse_clock_minutes)?;
                                // The pre-open auction (08:45-08:59) is not a
                                // continuous trading window.
                                if close_min <= 9 * 60 {
                                    return None;
                                }
                                Some(LocalWindow {
                                    open_min,
                                    close_min,
                                    open_day_offset: 0,
                                    close_day_offset: 0,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !windows.is_empty() {
                    overrides.push(DayOverride {
                        date,
                        name,
                        windows,
                    });
                }
            }
            _ => {}
        }
    }
    closures.sort_by_key(|closure| closure.date);
    closures.dedup_by_key(|closure| closure.date);
    overrides.sort_by_key(|item| item.date);
    overrides.dedup_by_key(|item| item.date);
    if closures.is_empty() {
        return Err(format!("{year} 年 MCX 休市日历为空"));
    }
    Ok((closures, overrides))
}

fn parse_dgcx_holidays(html: &str, years: &[i32]) -> Result<Vec<MarketClosure>, String> {
    let rows = html_table_rows(html);
    let date_re = Regex::new(r"(\d{1,2})-([A-Za-z]{3})-(\d{4})").expect("valid regex");
    let mut closures = Vec::new();
    for cells in rows {
        let row_text = cells.join(" ");
        let Some(capture) = date_re.captures(&row_text) else {
            continue;
        };
        let Some(date) = parse_dmy(
            capture.get(1).map(|value| value.as_str()).unwrap_or(""),
            capture.get(2).map(|value| value.as_str()).unwrap_or(""),
            capture.get(3).map(|value| value.as_str()).unwrap_or(""),
        ) else {
            continue;
        };
        if !years.contains(&date.year()) {
            continue;
        }
        let name = cells
            .iter()
            .find_map(|cell| {
                if let Some(found) = date_re.find(cell) {
                    let prefix = cell[..found.start()].trim();
                    if !prefix.is_empty() {
                        return Some(prefix.to_owned());
                    }
                }
                if cell.is_empty() || date_re.is_match(cell) {
                    return None;
                }
                let trimmed = cell.trim();
                if trimmed.chars().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                Some(trimmed.to_owned())
            })
            .unwrap_or_else(|| "休市".to_owned());
        closures.push(MarketClosure { date, name });
    }
    closures.sort_by_key(|closure| closure.date);
    closures.dedup_by_key(|closure| closure.date);
    Ok(closures)
}

fn easter_sunday(year: i32) -> Option<NaiveDate> {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(year, month as u32, day as u32)
}

fn good_friday(year: i32) -> Option<NaiveDate> {
    easter_sunday(year).map(|date| date - chrono::Duration::days(2))
}

fn observed_us_holiday(date: NaiveDate) -> NaiveDate {
    match date.weekday() {
        chrono::Weekday::Sat => date - chrono::Duration::days(1),
        chrono::Weekday::Sun => date + chrono::Duration::days(1),
        _ => date,
    }
}

fn cme_baseline(year: i32) -> Vec<MarketClosure> {
    let mut closures = Vec::new();
    if let Some(date) = NaiveDate::from_ymd_opt(year, 1, 1) {
        closures.push(MarketClosure {
            date: observed_us_holiday(date),
            name: "元旦".into(),
        });
    }
    if let Some(date) = good_friday(year) {
        closures.push(MarketClosure {
            date,
            name: "耶稣受难日".into(),
        });
    }
    if let Some(date) = NaiveDate::from_ymd_opt(year, 12, 25) {
        closures.push(MarketClosure {
            date: observed_us_holiday(date),
            name: "圣诞节".into(),
        });
    }
    closures
}

fn dgcx_baseline(year: i32) -> Vec<MarketClosure> {
    let mut closures = Vec::new();
    if let Some(date) = NaiveDate::from_ymd_opt(year, 1, 1) {
        closures.push(MarketClosure {
            date,
            name: "New Year's Day".into(),
        });
    }
    if let Some(date) = good_friday(year) {
        closures.push(MarketClosure {
            date,
            name: "Good Friday".into(),
        });
    }
    if let Some(date) = NaiveDate::from_ymd_opt(year, 12, 25) {
        closures.push(MarketClosure {
            date,
            name: "Christmas Day".into(),
        });
    }
    closures
}

fn merge_calendars(
    region: CalendarRegion,
    title: &str,
    source: &str,
    url: &str,
    parts: Vec<TradingCalendar>,
) -> TradingCalendar {
    let mut years = Vec::new();
    let mut closures = Vec::new();
    let mut night_closures = Vec::new();
    let mut overrides = Vec::new();
    let mut notes = Vec::new();
    for part in parts {
        years.extend(part.years);
        closures.extend(part.closures);
        night_closures.extend(part.night_closures);
        overrides.extend(part.overrides);
        notes.extend(part.notes);
    }
    years.sort_unstable();
    years.dedup();
    closures.sort_by_key(|closure| closure.date);
    closures.dedup_by_key(|closure| closure.date);
    night_closures.sort_by_key(|closure| closure.date);
    night_closures.dedup_by_key(|closure| closure.date);
    overrides.sort_by_key(|item| item.date);
    overrides.dedup_by_key(|item| item.date);
    notes.dedup();
    TradingCalendar {
        region,
        title: title.to_owned(),
        source: source.to_owned(),
        url: url.to_owned(),
        years,
        closures,
        night_closures,
        overrides,
        notes,
        fetched_at: Local::now(),
    }
}

fn parse_sge_calendar_notice(
    html: &str,
    url: &str,
    fallback_title: &str,
) -> Result<TradingCalendar, String> {
    let text = html_to_text(html);
    let title_re = Regex::new(r"关于(\d{4})年度部分节假日休市安排的公告").expect("valid regex");
    let (year, title) = title_re
        .captures(&text)
        .and_then(|caps| {
            let year = caps.get(1)?.as_str().parse::<i32>().ok()?;
            Some((year, caps.get(0)?.as_str().to_owned()))
        })
        .or_else(|| {
            let caps = title_re.captures(fallback_title)?;
            let year = caps.get(1)?.as_str().parse::<i32>().ok()?;
            Some((year, fallback_title.to_owned()))
        })
        .ok_or_else(|| "休市公告缺少年度信息".to_owned())?;

    let marker = "休市安排公告如下";
    let start = text
        .find(marker)
        .map(|index| index + marker.len())
        .ok_or_else(|| "休市公告缺少正文".to_owned())?;
    let tail = &text[start..];
    let end = tail
        .find("请各会员单位")
        .or_else(|| tail.find("特此公告"))
        .unwrap_or(tail.len());
    let body = &tail[..end];

    let section_re = Regex::new(r"([一二三四五六七八九十]+)、([^：]+)：").expect("valid regex");
    let mut sections = Vec::new();
    for capture in section_re.captures_iter(body) {
        let Some(whole) = capture.get(0) else {
            continue;
        };
        let Some(name) = capture.get(2) else {
            continue;
        };
        sections.push((whole.start(), whole.end(), name.as_str().to_owned()));
    }
    if sections.is_empty() {
        return Err("休市公告格式无法识别".to_owned());
    }

    let range_re = Regex::new(
        r"(?:(\d{4})年)?(\d{1,2})月(\d{1,2})日(?:（[^）]*）)?(?:至(?:(\d{4})年)?(\d{1,2})月(\d{1,2})日(?:（[^）]*）)?)?休市",
    )
    .expect("valid regex");
    let night_re = Regex::new(
        r"(?:(\d{4})年)?(\d{1,2})月(\d{1,2})日（[^）]*）(?:晚上|当晚)(?:无夜市交易|不进行夜盘交易)",
    )
    .expect("valid regex");

    let mut closures = Vec::new();
    let mut night_closures = Vec::new();
    for (index, (_, section_end, name)) in sections.iter().enumerate() {
        let section_start = sections
            .get(index + 1)
            .map(|(start, _, _)| *start)
            .unwrap_or(body.len());
        let section = &body[*section_end..section_start];

        for capture in range_re.captures_iter(section) {
            let Some(month) = capture.get(2).and_then(|m| m.as_str().parse::<u32>().ok()) else {
                continue;
            };
            let Some(day) = capture.get(3).and_then(|d| d.as_str().parse::<u32>().ok()) else {
                continue;
            };
            let start_year = capture
                .get(1)
                .and_then(|y| y.as_str().parse::<i32>().ok())
                .unwrap_or(year);
            let Some(mut start_date) = NaiveDate::from_ymd_opt(start_year, month, day) else {
                continue;
            };
            let mut end_date = start_date;
            if let (Some(end_month), Some(end_day)) = (
                capture.get(5).and_then(|m| m.as_str().parse::<u32>().ok()),
                capture.get(6).and_then(|d| d.as_str().parse::<u32>().ok()),
            ) {
                let end_year = capture
                    .get(4)
                    .and_then(|y| y.as_str().parse::<i32>().ok())
                    .unwrap_or(start_year);
                let Some(mut candidate) = NaiveDate::from_ymd_opt(end_year, end_month, end_day)
                else {
                    continue;
                };
                if capture.get(4).is_none() && candidate < start_date {
                    if let Some(rolled) = NaiveDate::from_ymd_opt(end_year + 1, end_month, end_day)
                    {
                        candidate = rolled;
                    }
                }
                if candidate < start_date {
                    continue;
                }
                end_date = candidate;
            }
            if (end_date - start_date).num_days() > 60 {
                continue;
            }
            while start_date <= end_date {
                closures.push(MarketClosure {
                    date: start_date,
                    name: name.clone(),
                });
                start_date += chrono::Duration::days(1);
            }
        }

        for capture in night_re.captures_iter(section) {
            let Some(month) = capture.get(2).and_then(|m| m.as_str().parse::<u32>().ok()) else {
                continue;
            };
            let Some(day) = capture.get(3).and_then(|d| d.as_str().parse::<u32>().ok()) else {
                continue;
            };
            let night_year = capture
                .get(1)
                .and_then(|y| y.as_str().parse::<i32>().ok())
                .unwrap_or(year);
            if let Some(date) = NaiveDate::from_ymd_opt(night_year, month, day) {
                night_closures.push(NightClosure {
                    date,
                    name: name.clone(),
                });
            }
        }
    }

    closures.sort_by_key(|closure| closure.date);
    closures.dedup_by_key(|closure| closure.date);
    night_closures.sort_by_key(|closure| closure.date);
    night_closures.dedup_by_key(|closure| closure.date);
    if closures.is_empty() {
        return Err("休市公告没有解析到休市日期".to_owned());
    }

    Ok(TradingCalendar {
        region: CalendarRegion::China,
        title,
        source: "上海黄金交易所".into(),
        url: url.to_owned(),
        years: vec![year],
        closures,
        night_closures,
        overrides: Vec::new(),
        notes: Vec::new(),
        fetched_at: Local::now(),
    })
}

fn json_object_slice(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    (end > start).then(|| &text[start..=end])
}

pub fn parse_sina_quotes(text: &str) -> Result<BTreeMap<MarketId, Quote>, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let Some((symbol, rest)) = line.split_once('=') else {
            continue;
        };
        let symbol = symbol
            .trim()
            .trim_start_matches("var ")
            .trim_start_matches("hq_str_");
        let market = match symbol {
            "hf_XAU" => MarketId::London,
            "hf_GC" => MarketId::NewYork,
            "gds_AU9999" => MarketId::Shanghai,
            "gds_AUTD" => MarketId::ShanghaiTd,
            "nf_AU0" => MarketId::Shfe,
            _ => continue,
        };
        let Some(first_quote) = rest.find('"') else {
            continue;
        };
        let Some(last_quote) = rest.rfind('"') else {
            continue;
        };
        if last_quote <= first_quote {
            continue;
        }
        let payload = &rest[first_quote + 1..last_quote];
        if payload.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = payload.split(',').collect();
        match market {
            MarketId::Shfe => {
                let price = field(&fields, 8);
                let prev = field(&fields, 5);
                let open = field(&fields, 2);
                let high = field(&fields, 3);
                let low = field(&fields, 4);
                let Some(price) = price.filter(|p| *p > 0.0) else {
                    continue;
                };
                let mut q = Quote::new(market, price);
                q.prev_close = prev.unwrap_or(f64::NAN);
                q.open = open.unwrap_or(f64::NAN);
                q.high = high.unwrap_or(f64::NAN);
                q.low = low.unwrap_or(f64::NAN);
                q.bid = field(&fields, 6);
                q.ask = field(&fields, 7);
                q.volume = field(&fields, 14);
                q.quote_time = fields.get(1).and_then(|raw| parse_hhmmss(raw));
                q.as_of = parse_source_datetime(
                    fields.get(17).copied().unwrap_or_default(),
                    q.quote_time.as_deref().unwrap_or_default(),
                );
                q.source = "新浪财经 · SHFE".to_owned();
                out.insert(market, q);
            }
            _ => {
                let price = field(&fields, 0);
                let Some(price) = price.filter(|p| *p > 0.0) else {
                    continue;
                };
                let mut q = Quote::new(market, price);
                match market {
                    MarketId::London => {
                        q.prev_close = field(&fields, 7).unwrap_or(f64::NAN);
                        q.open = field(&fields, 8).unwrap_or(f64::NAN);
                        q.bid = field(&fields, 1);
                        q.ask = field(&fields, 2);
                    }
                    MarketId::NewYork => {
                        q.prev_close = field(&fields, 8).unwrap_or(f64::NAN);
                        q.open = field(&fields, 3).unwrap_or(f64::NAN);
                        q.bid = field(&fields, 1);
                        q.ask = field(&fields, 2);
                        q.volume = field(&fields, 14);
                    }
                    MarketId::Shanghai | MarketId::ShanghaiTd => {
                        q.prev_close = field(&fields, 7).unwrap_or(f64::NAN);
                        q.open = field(&fields, 3).unwrap_or(f64::NAN);
                        q.bid = field(&fields, 2);
                        q.ask = field(&fields, 2);
                        q.volume = field(&fields, 9);
                    }
                    MarketId::Shfe => unreachable!(),
                }
                q.high = field(&fields, 4).unwrap_or(f64::NAN);
                q.low = field(&fields, 5).unwrap_or(f64::NAN);
                q.quote_time = fields
                    .get(6)
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                q.as_of = parse_source_datetime(
                    fields.get(12).copied().unwrap_or_default(),
                    q.quote_time.as_deref().unwrap_or_default(),
                );
                q.source = "新浪财经".to_owned();
                out.insert(market, q);
            }
        }
    }
    if out.is_empty() {
        Err("没有解析到任何行情".to_owned())
    } else {
        Ok(out)
    }
}

fn parse_source_datetime(date: &str, time: &str) -> Option<DateTime<chrono::FixedOffset>> {
    let date = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let time = NaiveTime::parse_from_str(time.trim(), "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(time.trim(), "%H:%M"))
        .ok()?;
    beijing_tz()
        .from_local_datetime(&date.and_time(time))
        .single()
}

fn field(fields: &[&str], index: usize) -> Option<f64> {
    fields
        .get(index)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn parse_hhmmss(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() != 6 || !raw.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!("{}:{}:{}", &raw[0..2], &raw[2..4], &raw[4..6]))
}

pub fn parse_sina_history(json: &str) -> Result<Vec<PricePoint>, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("分钟线 JSON 解析失败：{e}"))?;
    let rows = value
        .get("minLine_1d")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "缺少 minLine_1d 字段".to_owned())?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(fields) = row.as_array() else {
            continue;
        };
        if fields.len() < 6 {
            continue;
        }
        let price = fields
            .get(1)
            .and_then(|v| v.as_str())
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0);
        let Some(price) = price else {
            continue;
        };
        let datetime = fields
            .iter()
            .rev()
            .filter_map(|v| v.as_str())
            .find(|v| v.len() >= 19 && v.contains(' '))
            .and_then(|v| NaiveDateTime::parse_from_str(v, "%Y-%m-%d %H:%M:%S").ok());
        let ts = if let Some(dt) = datetime {
            beijing_tz()
                .from_local_datetime(&dt)
                .single()
                .map(|dt| dt.timestamp())
        } else {
            let date = fields
                .first()
                .and_then(|v| v.as_str())
                .and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok());
            let time = fields
                .get(5)
                .and_then(|v| v.as_str())
                .and_then(|v| NaiveTime::parse_from_str(v, "%H:%M").ok());
            match (date, time) {
                (Some(date), Some(time)) => beijing_tz()
                    .from_local_datetime(&date.and_time(time))
                    .single()
                    .map(|dt| dt.timestamp()),
                _ => None,
            }
        };
        if let Some(ts) = ts {
            out.push(PricePoint::new(ts, price));
        }
    }
    out.sort_by_key(|p| p.ts);
    out.dedup_by_key(|p| p.ts);
    Ok(out)
}

#[derive(Debug, Deserialize)]
struct SgeChart {
    #[serde(default)]
    times: Vec<String>,
    #[serde(default)]
    data: Vec<String>,
    #[serde(default)]
    delaystr: String,
    /// Last minute the exchange has actually printed. The `data` array keeps
    /// padding the rest of the session grid with a constant placeholder price.
    #[serde(default)]
    now: String,
}

fn parse_sge_history(chart: &SgeChart) -> Result<Vec<PricePoint>, String> {
    let count = chart.times.len().min(chart.data.len());
    if count == 0 {
        return Ok(Vec::new());
    }
    let delay = parse_sge_delay_datetime(&chart.delaystr);
    let delay_date = delay
        .map(|dt| dt.date())
        .unwrap_or_else(|| now_beijing().date_naive());
    // `now` is the last settled minute. Before the evening open the returned
    // grid started on the previous calendar day; afterwards it starts today.
    let now_clock = parse_sge_clock(&chart.now)
        .or_else(|| delay.map(|dt| dt.time()))
        .unwrap_or_else(|| now_beijing().time());
    let evening = NaiveTime::from_hms_opt(20, 0, 0).expect("valid time");
    let session_start = if now_clock >= evening {
        delay_date
    } else {
        delay_date - chrono::Duration::days(1)
    };

    let mut out = Vec::with_capacity(count);
    let mut date = session_start;
    let mut previous_time: Option<NaiveTime> = None;

    // Walk the full-session grid forwards: 20:00-23:59 belongs to the evening
    // of the session start, everything after 00:00 to the next day.
    for i in 0..count {
        let Some(time) = parse_sge_clock(&chart.times[i]) else {
            continue;
        };
        if let Some(previous) = previous_time {
            if time < previous {
                date += chrono::Duration::days(1);
            }
        }
        previous_time = Some(time);
        let Some(price) = chart.data[i].trim().parse::<f64>().ok() else {
            continue;
        };
        if !price.is_finite() || price <= 0.0 {
            continue;
        }
        if let Some(dt) = beijing_tz()
            .from_local_datetime(&date.and_time(time))
            .single()
        {
            out.push(PricePoint::new(dt.timestamp(), price));
        }
    }

    // Drop the placeholder tail: the endpoint always returns the whole
    // 20:00 -> 15:30 grid, filling minutes that have not traded yet with a
    // constant value (often far below the day's range). Keeping those points
    // drew a vertical cliff at the chart's right edge. Never trust anything
    // after the exchange's own clock, and never after ours either.
    let now_date = if now_clock >= evening {
        session_start
    } else {
        session_start + chrono::Duration::days(1)
    };
    let cutoff = beijing_tz()
        .from_local_datetime(&now_date.and_time(now_clock))
        .single()
        .map(|dt| dt.timestamp())
        .unwrap_or_else(|| now_beijing().timestamp())
        .min(now_beijing().timestamp());
    out.retain(|p| p.ts <= cutoff);
    out.sort_by_key(|p| p.ts);
    out.dedup_by_key(|p| p.ts);
    Ok(out)
}

fn parse_sge_clock(raw: &str) -> Option<NaiveTime> {
    let raw = raw.trim();
    NaiveTime::parse_from_str(raw, "%H:%M")
        .ok()
        .or_else(|| NaiveTime::parse_from_str(raw, "%H:%M:%S").ok())
}

fn parse_sge_delay_datetime(raw: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(raw.trim(), "%Y年%m月%d日 %H:%M:%S")
        .ok()
        .or_else(|| {
            let mut parts = raw.split_whitespace();
            let date =
                NaiveDate::parse_from_str(parts.next().unwrap_or(""), "%Y年%m月%d日").ok()?;
            let time = parts
                .next()
                .and_then(parse_sge_clock)
                .unwrap_or_else(|| NaiveTime::from_hms_opt(0, 0, 0).expect("valid time"));
            Some(date.and_time(time))
        })
}

/// Convert a USD/oz price to CNY/g, used in tests and diagnostics.
#[cfg(test)]
pub fn usd_oz_to_cny_g(usd_oz: f64, usd_cny: f64) -> f64 {
    usd_oz * usd_cny / crate::model::TROY_OUNCE_GRAMS
}

#[cfg(test)]
mod tests {
    use super::*;

    const SINA_FIXTURE: &str = r#"var hq_str_hf_XAU="4023.77,4024.260,4023.77,4024.12,4032.56,3986.78,16:52:00,4024.26,4025.41,0,0,0,2026-10-23,伦敦金（现货黄金）";
var hq_str_hf_GC="4039.523,,4038.300,4038.600,4047.800,4000.900,16:52:39,4060.400,4042.200,0,3,2,2026-10-23,纽约黄金,0";
var hq_str_gds_AU9999="864.00,0,863.16,864.00,883.98,856.01,15:29:58,880.30,874.50,1396300,100.00,695.00,2026-10-23,沪金99";
var hq_str_gds_AUTD="863.35,0,863.30,863.80,880.04,856.24,15:30:03,879.66,872.80,56720,2.00,10.00,2026-10-23,黄金延期";
var hq_str_nf_AU0="黄金连续,150000,880.000,881.000,858.080,864.360,864.160,864.360,864.360,869.200,886.380,1,1,198578.000,286554,沪,黄金,2026-10-23,1";
"#;

    #[test]
    fn parses_all_sina_markets() {
        let quotes = parse_sina_quotes(SINA_FIXTURE).expect("fixture should parse");
        assert_eq!(quotes.len(), 5);
        let london = &quotes[&MarketId::London];
        assert!((london.price - 4023.77).abs() < 1e-9);
        assert!((london.prev_close - 4024.26).abs() < 1e-9);
        assert!((london.change_pct().unwrap()).abs() < 0.02);
        assert_eq!(
            london
                .as_of
                .expect("source timestamp")
                .format("%H:%M")
                .to_string(),
            "16:52"
        );
        let ny = &quotes[&MarketId::NewYork];
        assert!((ny.open - 4038.6).abs() < 1e-9);
        assert!((ny.prev_close - 4042.2).abs() < 1e-9);
        let sh = &quotes[&MarketId::Shanghai];
        assert!((sh.price - 864.0).abs() < 1e-9);
        let shfe = &quotes[&MarketId::Shfe];
        assert!((shfe.price - 864.36).abs() < 1e-9);
        assert_eq!(shfe.quote_time.as_deref(), Some("15:00:00"));
    }

    #[test]
    fn parses_sina_minute_history() {
        let json = r#"{"minLine_1d":[["2026-10-23","4024.260","LIFFE","","06:00","4024.210","0","0","4024.620","2026-10-23 06:00:00"],["06:01","4025.59","0","0","4025.087","2026-10-23 06:01:00"],["06:02","4024.96","0","0","4025.046","2026-10-23 06:02:00"]]}"#;
        let points = parse_sina_history(json).expect("history should parse");
        assert_eq!(points.len(), 3);
        assert!((points[1].price - 4025.59).abs() < 1e-9);
        assert!(points[2].ts - points[1].ts == 60);
    }

    #[test]
    fn parses_sge_history_across_midnight() {
        let chart = SgeChart {
            times: vec![
                "23:59".into(),
                "00:00".into(),
                "09:00".into(),
                "15:30".into(),
            ],
            data: vec![
                "870.0".into(),
                "871.0".into(),
                "874.0".into(),
                "864.0".into(),
            ],
            delaystr: "2026年10月23日 15:45:00".into(),
            now: "15:30".into(),
        };
        let points = parse_sge_history(&chart).expect("SGE history should parse");
        assert_eq!(points.len(), 4);
        let first = points[0].time_beijing();
        let second = points[1].time_beijing();
        assert_eq!(first.date_naive().to_string(), "2026-10-22");
        assert_eq!(second.date_naive().to_string(), "2026-10-23");
        assert_eq!(
            points[3].time_beijing().format("%H:%M").to_string(),
            "15:30"
        );
    }

    #[test]
    fn drops_sge_future_placeholder_points() {
        // The exchange returns the complete 20:00 -> 15:30 grid and fills the
        // minutes that have not traded yet with a constant placeholder.
        let chart = SgeChart {
            times: vec![
                "20:00".into(),
                "20:01".into(),
                "20:02".into(),
                "20:03".into(),
                "20:04".into(),
            ],
            data: vec![
                "760.0".into(),
                "761.0".into(),
                "762.0".into(),
                "751.6".into(),
                "751.6".into(),
            ],
            delaystr: "2026年10月23日 20:01:58".into(),
            now: "20:01".into(),
        };
        let points = parse_sge_history(&chart).expect("SGE history should parse");
        assert_eq!(points.len(), 2);
        assert_eq!(points.last().map(|p| p.price), Some(761.0));
    }

    #[test]
    fn sge_evening_session_starts_today() {
        let chart = SgeChart {
            times: vec![
                "20:00".into(),
                "20:01".into(),
                "23:59".into(),
                "00:00".into(),
                "09:00".into(),
                "15:30".into(),
            ],
            data: vec![
                "760.0".into(),
                "761.0".into(),
                "762.0".into(),
                "763.0".into(),
                "764.0".into(),
                "765.0".into(),
            ],
            delaystr: "2026年10月23日 20:05:00".into(),
            now: "20:05".into(),
        };
        let points = parse_sge_history(&chart).expect("SGE history should parse");
        assert_eq!(points.len(), 2);
        assert_eq!(
            points[0].time_beijing().to_string(),
            "2026-10-23 20:00:00 +08:00"
        );
        assert_eq!(
            points[1].time_beijing().to_string(),
            "2026-10-23 20:01:00 +08:00"
        );
    }

    #[test]
    fn finds_sge_calendar_link_in_search_results() {
        let html = r#"<div class="searchContList">
            <h2><a class="fl" href="/jjsnotice/10007722">
            关于2027<font color='red'>年度部分节假日休市安排</font>的公告
            </a></h2>
            <p>2026-12-21 11:04:18</p>
        </div>"#;
        let links = parse_sge_calendar_links(html);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].0, "/jjsnotice/10007722");
        assert_eq!(links[0].1, "关于2027年度部分节假日休市安排的公告");
        assert_eq!(links[0].2, 2027);
    }

    #[test]
    fn parses_2027_sge_calendar_notice() {
        let text = "关于2027年度部分节假日休市安排的公告 来源:时间:2026-12-21 \
            按照《国务院办公厅关于2027年部分节假日安排的通知》，结合上海黄金交易所实际情况，\
            就2027年度部分节假日的休市安排公告如下：\
            一、元旦：1月1日（星期五，元旦）至1月3日（星期日）休市，\
            2026年12月31日（星期四）晚上无夜市交易。1月4日（星期一）起照常开市。\
            二、春节：2月5日(星期五，农历除夕)至2月13日（星期六，正月初八）休市。\
            1月31日（星期日）、2月14日（星期日）照常周末休市。\
            2月4日（星期四）晚上无夜市交易。2月15日（星期一）起照常开市。\
            三、清明节：4月3日（星期六）至4月5日（星期一，清明节）休市。\
            4月2日（星期五）晚上无夜市交易。4月6日（星期二）起照常开市。\
            四、劳动节：5月1日（星期六，劳动节）至5月5日（星期三）休市。\
            5月8日（星期六）照常周末休市。4月30日（星期五）晚上无夜市交易。\
            5月6日（星期四）起照常开市。\
            五、端午节：6月9日（星期三，端午节）休市。\
            6月8日（星期二）晚上无夜市交易。6月10日（星期四）起照常开市。\
            六、中秋节：9月15日（星期三，中秋节）休市。\
            9月14日（星期二）晚上无夜市交易。9月16日（星期四）起照常开市。\
            七、国庆节：10月1日（星期五，国庆节）至10月7日（星期四）休市。\
            9月26日（星期日）、10月9日（星期六）照常周末休市。\
            9月30日（星期四）晚上无夜市交易。10月8日（星期五）起照常开市。\
            请各会员单位和广大投资者据此妥善安排相关事宜。";
        let calendar =
            parse_sge_calendar_notice(text, "https://www.sge.com.cn/jjsnotice/10007722", "")
                .expect("2027 notice should parse");
        assert_eq!(calendar.years, vec![2027]);
        assert_eq!(calendar.closures.len(), 29);
        assert_eq!(
            calendar.closure_name(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
            Some("元旦")
        );
        assert_eq!(
            calendar.closure_name(NaiveDate::from_ymd_opt(2027, 2, 13).unwrap()),
            Some("春节")
        );
        assert_eq!(
            calendar.closure_name(NaiveDate::from_ymd_opt(2027, 2, 14).unwrap()),
            None
        );
        assert_eq!(calendar.night_closures.len(), 7);
        assert!(calendar.is_night_closed(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()));
        assert!(calendar.is_night_closed(NaiveDate::from_ymd_opt(2027, 9, 30).unwrap()));
        assert!(!calendar.is_night_closed(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()));
    }

    #[test]
    fn parses_2026_sge_calendar_notice() {
        let text = "关于2026年度部分节假日休市安排的公告 \
            就2026年度部分节假日的休市安排公告如下：\
            一、元旦：1月1日（星期四，元旦）至1月3日（星期六）休市，\
            2025年12月31日（星期三）晚上无夜市交易。1月4日（星期日）照常周末休市，\
            1月5日（星期一）起照常开市。\
            二、春节：2月15日(星期日，农历腊月二十八)至2月23日（星期一，正月初七）休市。\
            2月14日（星期六）、2月28日（星期六）照常周末休市。\
            2月13日（星期五）晚上无夜市交易。2月24日（星期二）起照常开市。\
            三、清明节：4月4日（星期六）至4月6日（星期一）休市。\
            4月3日（星期五）晚上无夜市交易。4月7日（星期二）起照常开市。\
            四、劳动节：5月1日（星期五，劳动节）至5月5日（星期二）休市。\
            5月9日（星期六）照常周末休市。4月30日（星期四）晚上无夜市交易。\
            5月6日（星期三）起照常开市。\
            五、端午节：6月19日（星期五，端午节）至6月21日（星期日）休市。\
            6月18日（星期四）晚上无夜市交易。6月22日（星期一）起照常开市。\
            六、中秋节：9月25日（星期五，中秋节）至9月27日（星期日）休市。\
            9月24日（星期四）晚上无夜市交易。9月28日（星期一）起照常开市。\
            七、国庆节：10月1日（星期四，国庆节）至10月7日（星期三）休市。\
            9月20日（星期日）、10月10日（星期六）照常周末休市。\
            9月30日（星期三）晚上无夜市交易。10月8日（星期四）起照常开市。\
            请各会员单位据此妥善安排相关事宜。";
        let calendar =
            parse_sge_calendar_notice(text, "https://www.sge.com.cn/jjsnotice/10007108", "")
                .expect("2026 notice should parse");
        assert_eq!(calendar.years, vec![2026]);
        assert_eq!(calendar.closures.len(), 33);
        assert_eq!(calendar.night_closures.len(), 7);
        assert!(calendar.is_night_closed(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap()));
        assert!(calendar.is_night_closed(NaiveDate::from_ymd_opt(2026, 9, 30).unwrap()));
        assert_eq!(
            calendar.closure_name(NaiveDate::from_ymd_opt(2026, 2, 23).unwrap()),
            Some("春节")
        );
    }

    #[test]
    fn parses_markets_open_holiday_and_half_day_records() {
        let text = r#"{
            "holidays": [
                {"start": "2026-01-01", "end": "2026-01-01", "name": "New Year's Day", "zh": "元旦"},
                {"start": "2026-12-25", "end": "2026-12-25", "name": "Christmas Day", "zh": "圣诞节"}
            ],
            "half_days": [
                {"date": "2026-01-19", "close_time": "13:30", "name": "Early close", "zh": "马丁·路德·金纪念日 · 提前收盘"}
            ]
        }"#;
        let (closures, overrides, notes) =
            parse_markets_open_holidays(text, 2026).expect("comex parse");
        assert_eq!(closures.len(), 2);
        assert_eq!(closures[0].name, "元旦");
        assert_eq!(closures[1].name, "圣诞节");
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("提前收盘"));
        assert!(notes[0].contains("2026-01-19"));
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0].windows[0].close_min, 13 * 60 + 30);
    }

    #[test]
    fn parses_gov_uk_bank_holidays() {
        let text = r#"{
            "england-and-wales": {"events": [
                {"title": "Christmas Day", "date": "2026-12-25"},
                {"title": "Boxing Day", "date": "2026-12-28"},
                {"title": "Old", "date": "2020-01-01"}
            ]}
        }"#;
        let closures = parse_gov_uk_holidays(text, &[2026]).expect("uk parse");
        assert_eq!(closures.len(), 2);
        assert_eq!(closures[0].name, "Christmas Day");
        assert_eq!(closures[1].name, "Boxing Day");
    }

    #[test]
    fn parses_jpx_holiday_trading_table() {
        let html = r#"<table>
            <tr><th>祝日取引の対象日</th><th>実施有無</th><th>確定/予定</th></tr>
            <tr><td rowspan="3">2026年</td><td>1月2日</td><td>金</td><td>年始休業日</td><td>実施しない（注4）</td><td>確定</td></tr>
            <tr><td>1月12日</td><td>月</td><td>成人の日</td><td>実施する</td><td>確定</td></tr>
            <tr><td>12月31日</td><td>木</td><td>年末休業日</td><td>実施しない</td><td>確定</td></tr>
            <tr><td rowspan="2">2027年</td><td>1月2日</td><td>土</td><td>年始休業日</td><td>実施しない</td><td>確定</td></tr>
            <tr><td>1月11日</td><td>月</td><td>成人の日</td><td>実施する</td><td>確定</td></tr>
        </table>"#;
        let closures = parse_jpx_holiday_closures(html, &[2026, 2027]).expect("jpx parse");
        let dates: Vec<NaiveDate> = closures.iter().map(|closure| closure.date).collect();
        assert!(dates.contains(&NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()));
        assert!(dates.contains(&NaiveDate::from_ymd_opt(2026, 1, 2).unwrap()));
        assert!(dates.contains(&NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()));
        assert!(dates.contains(&NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()));
        assert!(!dates.contains(&NaiveDate::from_ymd_opt(2026, 1, 12).unwrap()));
        assert!(!dates.contains(&NaiveDate::from_ymd_opt(2027, 1, 11).unwrap()));
        assert_eq!(closures.len(), 5);
    }

    #[test]
    fn parses_mcx_full_day_holiday_rows() {
        let html = r#"<table>
            <tr><th>Holidays</th><th>Date</th><th>Morning Session</th><th>Evening Session</th></tr>
            <tr><td>REPUBLIC DAY</td><td>26 Jan 2026 (Mon)</td><td>Closed</td><td>Closed</td></tr>
            <tr><td>HOLI</td><td>03 Mar 2026 (Tue)</td><td>Closed</td><td>Open</td></tr>
        </table>"#;
        let closures = parse_mcx_holidays(html, &[2026]).expect("mcx parse");
        assert_eq!(closures.len(), 1);
        assert_eq!(
            closures[0].date,
            NaiveDate::from_ymd_opt(2026, 1, 26).unwrap()
        );
        assert_eq!(closures[0].name, "REPUBLIC DAY");
    }

    #[test]
    fn parses_aion_mcx_full_day_holidays() {
        let text = r#"{"events": [
            {"applies_to": ["MCX"], "category": "EXCHANGE_HOLIDAY", "start": "2026-01-26T00:00:00+05:30", "name": "Mcx Holiday: Republic Day"},
            {"applies_to": ["MCX"], "category": "MARKET_SCHEDULE", "start": "2026-05-01T00:00:00+05:30", "name": "Partial",
             "session_override": [
                {"market": "MCX", "open": "08:45:00", "close": "08:59:00"},
                {"market": "MCX", "open": "17:00:00", "close": "23:30:00"}
             ]},
            {"applies_to": ["NSE"], "category": "EXCHANGE_HOLIDAY", "start": "2026-01-01T00:00:00+05:30", "name": "NSE"}
        ]}"#;
        let (closures, overrides) = parse_aion_mcx_holidays(text, 2026).expect("aion parse");
        assert_eq!(closures.len(), 1);
        assert_eq!(
            closures[0].date,
            NaiveDate::from_ymd_opt(2026, 1, 26).unwrap()
        );
        assert_eq!(overrides.len(), 1);
        assert_eq!(
            overrides[0].date,
            NaiveDate::from_ymd_opt(2026, 5, 1).unwrap()
        );
        assert_eq!(overrides[0].windows.len(), 1);
        assert_eq!(overrides[0].windows[0].open_min, 17 * 60);
        assert_eq!(overrides[0].windows[0].close_min, 23 * 60 + 30);
    }

    #[test]
    fn parses_dgcx_holiday_table() {
        let html = r#"<table>
            <tr><th>Holiday Name</th><th>2026</th></tr>
            <tr><td>New Year's Day</td><td>01-Jan-2026, Thursday</td></tr>
            <tr><td>Good Friday</td><td>03-Apr-2026, Friday</td></tr>
            <tr><td>Christmas Day</td><td>25-Dec-2026, Friday</td></tr>
        </table>"#;
        let closures = parse_dgcx_holidays(html, &[2026]).expect("dgcx parse");
        assert_eq!(closures.len(), 3);
        assert_eq!(closures[0].name, "New Year's Day");
        assert_eq!(
            closures[1].date,
            NaiveDate::from_ymd_opt(2026, 4, 3).unwrap()
        );
        assert_eq!(closures[2].name, "Christmas Day");
    }

    #[test]
    fn computes_good_friday_for_known_years() {
        assert_eq!(
            good_friday(2026),
            Some(NaiveDate::from_ymd_opt(2026, 4, 3).unwrap())
        );
        assert_eq!(
            good_friday(2027),
            Some(NaiveDate::from_ymd_opt(2027, 3, 26).unwrap())
        );
    }

    #[test]
    fn converts_ounces_to_grams() {
        assert!((usd_oz_to_cny_g(4025.0, 6.688) - 865.45).abs() < 0.2);
    }
}
