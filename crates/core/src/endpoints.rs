//! URL construction for the FlatMMO public API.
//!
//! The native build talks to the real hosts; the web build goes through
//! same-origin `/api/...` paths (the FlatMMO market API and images send no
//! CORS headers, so the Cloudflare Pages worker proxies them).

use chrono::NaiveDate;

use crate::event::ImageKey;

#[derive(Debug, Clone)]
pub struct Hosts {
    /// Base ending at `/market` (e.g. `https://market.flatmmo.com/market`).
    pub market: String,
    /// Base for the static data JSONs (e.g. `https://flatmmo.com/data`).
    pub data: String,
    /// Base for images (e.g. `https://flatmmo.com/images`).
    pub images: String,
}

impl Hosts {
    pub fn native() -> Self {
        Hosts {
            market: "https://market.flatmmo.com/market".into(),
            data: "https://flatmmo.com/data".into(),
            images: "https://flatmmo.com/images".into(),
        }
    }

    pub fn web() -> Self {
        Hosts {
            market: "/api/market".into(),
            data: "/api/data".into(),
            images: "/api/img".into(),
        }
    }

    pub fn order_book_all(&self) -> String {
        format!("{}/listing/all/", self.market)
    }

    /// HTML page whose server-rendered "Recent trades" table is the only
    /// global trade feed the game exposes.
    pub fn market_view_all(&self) -> String {
        format!("{}/listing/all/view/", self.market)
    }

    pub fn history(&self, item: &str, start: NaiveDate, end: NaiveDate) -> String {
        format!(
            "{}/listing/history/{}/?date_start={}&date_end={}",
            self.market,
            item,
            start.format("%Y-%m-%d"),
            end.format("%Y-%m-%d"),
        )
    }

    pub fn items_json(&self) -> String {
        format!("{}/items.json", self.data)
    }

    pub fn recipes_json(&self) -> String {
        format!("{}/make-items.json", self.data)
    }

    pub fn monsters_json(&self) -> String {
        format!("{}/monsters.json", self.data)
    }

    pub fn image(&self, key: &ImageKey) -> String {
        format!("{}/{}", self.images, key.url_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_urls() {
        let h = Hosts::native();
        assert_eq!(
            h.order_book_all(),
            "https://market.flatmmo.com/market/listing/all/"
        );
        let d = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let e = NaiveDate::from_ymd_opt(2026, 6, 9).unwrap();
        assert_eq!(
            h.history("stardust", d, e),
            "https://market.flatmmo.com/market/listing/history/stardust/?date_start=2026-06-01&date_end=2026-06-09"
        );
        assert_eq!(
            h.image(&ImageKey::Monster("gorilla".into())),
            "https://flatmmo.com/images/npcs/gorilla_stand1.png"
        );
    }

    #[test]
    fn web_urls_are_same_origin() {
        let h = Hosts::web();
        assert_eq!(h.order_book_all(), "/api/market/listing/all/");
        assert_eq!(h.items_json(), "/api/data/items.json");
        assert_eq!(
            h.image(&ImageKey::Item("stardust".into())),
            "/api/img/items/stardust.png"
        );
    }
}
