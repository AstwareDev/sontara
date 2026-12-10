//! Live market data.
//!
//! The network work runs on a small background tokio runtime. It sends
//! plain `Update` messages over a channel, and the UI loop picks them up on
//! each tick. The UI never waits on the network, so a slow or dead feed can
//! never freeze the screen.
//!
//! Each kind of data has an ordered list of sources. If one fails or goes
//! quiet, the next one takes over, and the screen shows which one is active.

pub mod alpaca;
pub mod binance;
pub mod bonds;
pub mod book;
pub mod coinbase;
pub mod crypto;
pub mod depth;
pub mod edgar;
pub mod financials;
pub mod finnhub;
pub mod fundamentals;
pub mod history;
pub mod keycheck;
pub mod logos;
pub mod movers;
pub mod news;
pub mod stocks;
pub mod supply;
pub mod venues;
pub mod yahoo;

use std::sync::mpsc;

use tokio::sync::{mpsc as tmpsc, watch};

use crate::range::Range;
use crate::secrets::KeyName;

/// Where a price came from. Shown next to prices so freshness is never a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum Source {
    Binance,
    Coinbase,
    Kraken,
    Okx,
    Bybit,
    Kucoin,
    Gate,
    Bitget,
    CryptoCom,
    Mexc,
    Alpaca,
    Finnhub,
    Yahoo,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Binance => "Binance",
            Source::Coinbase => "Coinbase",
            Source::Kraken => "Kraken",
            Source::Okx => "OKX",
            Source::Bybit => "Bybit",
            Source::Kucoin => "KuCoin",
            Source::Gate => "Gate.io",
            Source::Bitget => "Bitget",
            Source::CryptoCom => "Crypto.com",
            Source::Mexc => "MEXC",
            Source::Alpaca => "Alpaca",
            Source::Finnhub => "Finnhub",
            Source::Yahoo => "Yahoo",
        }
    }
}

/// The two live price feeds. Each has its own sources and fallback order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum Feed {
    Crypto,
    Stocks,
}

impl Feed {
    pub fn name(self) -> &'static str {
        match self {
            Feed::Crypto => "crypto",
            Feed::Stocks => "stocks",
        }
    }
}

/// Where the crypto order book comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub enum BookFrom {
    /// Binance, with Coinbase as the backup.
    #[default]
    Auto,
    /// One exchange, picked by name.
    One(Source),
    /// Every exchange at once, merged into one book.
    All,
}

/// The state of one feed, for the status line.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub enum FeedState {
    Connecting(Source),
    Live(Source),
    /// Every source failed; the text says why and when the next try is.
    Down(String),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub enum Update {
    Quote {
        symbol: String,
        price: f64,
        change_pct: f64,
        source: Source,
    },
    Feed(Feed, FeedState),
    /// The resting orders for the open ticker: many levels for crypto, the
    /// best bid and ask for stocks.
    Book {
        symbol: String,
        book: book::Book,
        source: Source,
    },
    /// Trades that just happened (time and sales).
    Prints {
        symbol: String,
        prints: Vec<book::Print>,
        source: Source,
    },
    /// State of the crypto order book connection.
    BookFeed(FeedState),
    /// State of one exchange's connection while the combined book is open.
    VenueFeed(Source, FeedState),
    /// One exchange's price summary for the exchange comparison.
    VenueTicker {
        symbol: String,
        source: Source,
        result: Result<venues::Ticker, String>,
    },
    /// Result of testing a key. Alpaca's two keys are tested as a pair and
    /// reported under `AlpacaId`.
    KeyCheck {
        key: KeyName,
        result: Result<(), String>,
    },
    History {
        symbol: String,
        range: Range,
        result: Result<history::History, String>,
    },
    News {
        symbol: String,
        result: Result<news::News, String>,
    },
    Movers(Result<movers::Movers, String>),
    Fundamentals {
        symbol: String,
        result: Result<fundamentals::Fundamentals, String>,
    },
    /// The quotable parts of a company's latest annual report.
    Filing {
        symbol: String,
        result: Result<edgar::Filing, String>,
    },
    /// Finnhub's supplier and customer lists.
    Peers {
        symbol: String,
        result: Result<Vec<crate::supply::Peer>, String>,
    },
    /// Quarterly sales and profits, recent filings and estimates.
    Financials {
        symbol: String,
        result: Result<financials::Financials, String>,
    },
    /// Revenue by product and region, outlook and announcements.
    Breakdown {
        symbol: String,
        result: Result<financials::Breakdown, String>,
    },
    /// Fuel stocks, strategic reserves and hub stocks.
    Oil(Result<crate::oil::Report, String>),
    /// Growth, prices and jobs from the World Bank, Eurostat and Armstat.
    Macro(Result<crate::econ::Report, String>),
    /// Stock trades reported by members of Congress.
    Congress(Result<crate::congress::Report, String>),
    /// The AAA corporate bond yield, for the Graham value.
    BondYield(Result<bonds::BondYield, String>),
    /// The AI analyst's report and predicted candles.
    Analyst {
        symbol: String,
        result: Result<crate::analyst::Forecast, String>,
    },
    /// A ticker's logo, or None when no source has one.
    Logo {
        symbol: String,
        logo: Option<logos::Logo>,
    },
}

/// Work the UI asks the background side to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// The AAA corporate bond yield (FRED), for the Graham value.
    BondYield,
    CheckAlpaca {
        key_id: String,
        secret: String,
    },
    CheckFinnhub {
        key: String,
    },
    /// Keys were saved: reconnect the stock feed with them.
    ReloadKeys,
    /// Price history for the chart.
    History {
        symbol: String,
        range: Range,
    },
    /// Headlines for a ticker.
    News {
        symbol: String,
    },
    /// The market's top gainers and losers.
    Movers,
    /// Company numbers for Key stats.
    Fundamentals {
        symbol: String,
    },
    /// A company's latest 10-K or 20-F from SEC EDGAR.
    Filing {
        symbol: String,
        /// Who to tell the SEC is asking (an email), from the config.
        contact: String,
    },
    /// Finnhub's supply chain lists (paid plans).
    Peers {
        symbol: String,
    },
    /// A company's sales, profits and plans: answered with a quick
    /// `Update::Financials`, then a slower `Update::Breakdown`.
    Company {
        symbol: String,
        contact: String,
    },
    /// Oil stocks and reserves (EuroOilWatch, UKOilWatch, World Oil Monitor).
    Oil,
    /// Ask the AI analyst about a ticker: it reads `candles` (daily bars),
    /// the news and the theories, and forecasts the next candles.
    Analyst {
        symbol: String,
        candles: Vec<history::Candle>,
        graham: Option<f64>,
        settings: crate::analyst::Settings,
    },
    /// Macroeconomic figures (World Bank, Eurostat, Armstat).
    Macro,
    /// Stock trades reported by members of Congress.
    Congress,
    /// A company or coin logo (from the disk cache when it is there).
    Logo {
        symbol: String,
    },
}

/// A price as the UI keeps it.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct LiveQuote {
    pub price: f64,
    pub change_pct: f64,
    pub source: Source,
}

/// Owns the background runtime. Dropping it stops every feed.
pub struct Hub {
    pub updates: mpsc::Receiver<Update>,
    crypto_symbols: watch::Sender<Vec<String>>,
    stock_symbols: watch::Sender<Vec<String>>,
    /// The ticker whose order book and trades are on screen, if any.
    book_symbol: watch::Sender<Option<String>>,
    /// Which exchange (or all of them) the crypto order book follows.
    book_from: watch::Sender<BookFrom>,
    /// The coin whose prices the exchange comparison shows, while open.
    compare_symbol: watch::Sender<Option<String>>,
    /// Bumped when API keys change, so the stock feed reconnects with them.
    keys_changed: watch::Sender<u64>,
    requests: tmpsc::UnboundedSender<Request>,
    _runtime: tokio::runtime::Runtime,
}

impl Hub {
    pub fn start(crypto_symbols: Vec<String>, stock_symbols: Vec<String>) -> anyhow::Result<Self> {
        // rustls needs a crypto backend chosen once per process. "ring" builds
        // on Linux and Windows without extra tools.
        let _ = rustls::crypto::ring::default_provider().install_default();

        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let (tx, rx) = mpsc::channel();
        let (crypto_tx, crypto_rx) = watch::channel(crypto_symbols);
        let (stock_tx, stock_rx) = watch::channel(stock_symbols);
        let (keys_tx, keys_rx) = watch::channel(0);
        let (book_tx, book_rx) = watch::channel(None);
        let (from_tx, from_rx) = watch::channel(BookFrom::Auto);
        let (compare_tx, compare_rx) = watch::channel(None);
        let (req_tx, req_rx) = tmpsc::unbounded_channel();
        runtime.spawn(crypto::run(crypto_rx, tx.clone()));
        runtime.spawn(stocks::run(stock_rx, keys_rx, book_rx.clone(), tx.clone()));
        runtime.spawn(depth::run(book_rx, from_rx, tx.clone()));
        runtime.spawn(depth::tickers(compare_rx, tx.clone()));
        runtime.spawn(serve_requests(req_rx, tx));
        Ok(Self {
            updates: rx,
            crypto_symbols: crypto_tx,
            stock_symbols: stock_tx,
            book_symbol: book_tx,
            book_from: from_tx,
            compare_symbol: compare_tx,
            keys_changed: keys_tx,
            requests: req_tx,
            _runtime: runtime,
        })
    }

    /// Called when the watchlist or open ticker changes; feeds resubscribe
    /// only if their own list actually changed.
    pub fn set_symbols(&self, crypto: Vec<String>, stocks: Vec<String>) {
        for (sender, list) in [(&self.crypto_symbols, crypto), (&self.stock_symbols, stocks)] {
            sender.send_if_modified(|cur| {
                let changed = *cur != list;
                *cur = list;
                changed
            });
        }
    }

    /// Which ticker's order book to follow (None: no book on screen).
    pub fn set_book(&self, symbol: Option<String>) {
        self.book_symbol.send_if_modified(|cur| {
            let changed = *cur != symbol;
            *cur = symbol;
            changed
        });
    }

    /// Which exchange (or all) the crypto order book follows.
    pub fn set_book_from(&self, from: BookFrom) {
        self.book_from.send_if_modified(|cur| {
            let changed = *cur != from;
            *cur = from;
            changed
        });
    }

    /// The coin to compare across exchanges (None: comparison not on screen).
    pub fn set_compare(&self, symbol: Option<String>) {
        self.compare_symbol.send_if_modified(|cur| {
            let changed = *cur != symbol;
            *cur = symbol;
            changed
        });
    }

    pub fn request(&self, r: Request) {
        if r == Request::ReloadKeys {
            self.keys_changed.send_modify(|n| *n += 1);
        } else {
            let _ = self.requests.send(r);
        }
    }
}

async fn serve_requests(mut rx: tmpsc::UnboundedReceiver<Request>, tx: mpsc::Sender<Update>) {
    let client = keycheck::client();
    while let Some(req) = rx.recv().await {
        // Each request runs on its own task, so a slow chart download never
        // delays a key check, and the other way round.
        let (client, tx) = (client.clone(), tx.clone());
        tokio::spawn(async move {
            let update = match req {
                Request::CheckAlpaca { key_id, secret } => Update::KeyCheck {
                    key: KeyName::AlpacaId,
                    result: keycheck::alpaca(&client, &key_id, &secret).await,
                },
                Request::CheckFinnhub { key } => {
                    Update::KeyCheck { key: KeyName::Finnhub, result: keycheck::finnhub(&client, &key).await }
                }
                Request::History { symbol, range } => {
                    let keys = keys().await;
                    let result = history::fetch(&client, &symbol, range, keys.alpaca).await;
                    Update::History { symbol, range, result }
                }
                Request::News { symbol } => {
                    let result = news::fetch(&client, &symbol, &keys().await).await;
                    Update::News { symbol, result }
                }
                Request::Movers => Update::Movers(movers::fetch(&client, keys().await.alpaca).await),
                Request::Fundamentals { symbol } => {
                    let result = fundamentals::fetch(&client, &symbol, keys().await.finnhub).await;
                    Update::Fundamentals { symbol, result }
                }
                Request::Filing { symbol, contact } => {
                    let result = edgar::fetch(&client, &symbol, &contact).await;
                    Update::Filing { symbol, result }
                }
                Request::Peers { symbol } => {
                    let result = supply::fetch(&client, &symbol, keys().await.finnhub).await;
                    Update::Peers { symbol, result }
                }
                Request::Company { symbol, contact } => {
                    // The numbers arrive first; the documents take longer.
                    let key = keys().await.finnhub;
                    let numbers = async {
                        let result = financials::fetch(&client, &symbol, &contact, key).await;
                        let _ = send(&tx, Update::Financials { symbol: symbol.clone(), result });
                    };
                    let split = financials::fetch_breakdown(&client, &symbol, &contact);
                    let ((), result) = tokio::join!(numbers, split);
                    Update::Breakdown { symbol, result }
                }
                Request::Oil => Update::Oil(crate::oil::fetch(&client).await),
                Request::Macro => Update::Macro(crate::econ::fetch(&client).await),
                Request::Congress => Update::Congress(crate::congress::fetch(&client).await),
                Request::BondYield => Update::BondYield(bonds::aaa(&client).await),
                Request::Analyst { symbol, candles, graham, settings } => {
                    let long = crate::analyst::client();
                    let headlines =
                        news::fetch(&client, &symbol, &keys().await).await.map(|n| n.items).unwrap_or_default();
                    let crypto = crypto::is_crypto(&symbol);
                    let evidence = crate::analyst::Evidence {
                        symbol: &symbol,
                        candles: &candles,
                        headlines: &headlines,
                        graham,
                        crypto,
                    };
                    let result = crate::analyst::analyze(&long, &settings, &evidence).await;
                    Update::Analyst { symbol, result }
                }
                Request::Logo { symbol } => {
                    let logo = logos::cached(&client, &symbol).await;
                    Update::Logo { symbol, logo }
                }
                Request::ReloadKeys => return,
            };
            let _ = send(&tx, update);
        });
    }
}

/// Reads the stored keys off the async threads (the keyring can block).
async fn keys() -> stocks::Keys {
    tokio::task::spawn_blocking(stocks::load_keys).await.unwrap_or_default()
}

/// A shared "send or stop" helper: when the UI is gone, feeds shut down.
pub(crate) fn send(tx: &mpsc::Sender<Update>, u: Update) -> Result<(), Closed> {
    tx.send(u).map_err(|_| Closed)
}

#[derive(Debug)]
pub struct Closed;
