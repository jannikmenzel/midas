mod trade_republic;

use crate::depot_import::RawTrade;
use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::import::{Parsed, Skipped};

pub type Orders = (Vec<RawTrade>, Vec<Skipped>);

pub struct Adapter {
    pub id: &'static str,
    pub name: &'static str,
    pub detect: fn(&[Vec<String>]) -> bool,
    pub bookings: fn(&[Vec<String>], &str) -> Parsed,
    pub orders: fn(&[Vec<String>]) -> Orders,
}

const ALL: &[Adapter] = &[trade_republic::ADAPTER];

pub fn detect(rows: &[Vec<String>]) -> Option<&'static Adapter> {
    ALL.iter().find(|a| (a.detect)(rows))
}

pub fn by_id(id: &str) -> AppResult<&'static Adapter> {
    ALL.iter()
        .find(|a| a.id == id)
        .ok_or_else(|| msg(tr!("Unknown file format", "Unbekanntes Dateiformat")))
}

pub(crate) fn header_of(rows: &[Vec<String>], wanted: &[&str]) -> Option<usize> {
    rows.iter().take(30).position(|r| {
        let cells: Vec<String> = r.iter().map(|c| c.trim().to_lowercase()).collect();
        wanted.iter().all(|w| cells.iter().any(|c| c == w))
    })
}
