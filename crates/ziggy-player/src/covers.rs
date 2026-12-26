//! Cover art for the screen: loaded when a row comes into view, a fixed number kept in memory.
//!
//! Slint asks a list's model only for the rows on screen, so `CoverModel` asks for a cover when
//! its row is read. A cover that arrives redraws the rows that show it and nothing else.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{Image, Model, ModelNotify, ModelTracker};
use tokio::sync::mpsc::UnboundedSender;

/// Covers kept in memory. At 160 px each is about 100 KB. A screen shows at most about 16, so
/// this leaves room to scroll back without loading them again.
pub const KEEP: usize = 80;

/// A cover that failed is tried again after this long, then twice as long each time.
const RETRY_FIRST: Duration = Duration::from_secs(15);
const RETRY_MOST: Duration = Duration::from_secs(600);

struct Failed {
    retry_at: Instant,
    wait: Duration,
}

pub struct Covers {
    /// Each cover with when it was last used, to let the least recent go first.
    ready: HashMap<String, (Image, u64)>,
    uses: u64,
    requested: HashSet<String>,
    failed: HashMap<String, Failed>,
    /// Covers shown outside lists (now playing, a page's header), which need a full render.
    singles: HashSet<String>,
    requests: UnboundedSender<String>,
}

impl Covers {
    pub fn new(requests: UnboundedSender<String>) -> Self {
        Covers {
            ready: HashMap::new(),
            uses: 0,
            requested: HashSet::new(),
            failed: HashMap::new(),
            singles: HashSet::new(),
            requests,
        }
    }

    /// Starts a full render, which names the single covers it shows again.
    pub fn begin_render(&mut self) {
        self.singles.clear();
    }

    /// A cover shown outside a list.
    pub fn single(&mut self, url: &Option<String>) -> Option<Image> {
        self.singles.insert(url.clone()?);
        self.get(url)
    }

    /// The cover if it's in memory; otherwise it's asked for, once.
    pub fn get(&mut self, url: &Option<String>) -> Option<Image> {
        let url = url.as_ref()?;
        self.uses += 1;
        if let Some((image, used)) = self.ready.get_mut(url) {
            *used = self.uses;
            return Some(image.clone());
        }
        // A failed cover waits for `retry`.
        if !self.failed.contains_key(url) && self.requested.insert(url.clone()) {
            let _ = self.requests.send(url.clone());
        }
        None
    }

    /// Keeps a loaded cover. True when it's shown outside a list.
    pub fn insert(&mut self, url: String, image: Image) -> bool {
        self.requested.remove(&url);
        self.failed.remove(&url);
        self.uses += 1;
        let single = self.singles.contains(&url);
        self.ready.insert(url, (image, self.uses));
        while self.ready.len() > KEEP {
            let oldest = self
                .ready
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(url, _)| url.clone());
            match oldest {
                Some(url) => self.ready.remove(&url),
                None => break,
            };
        }
        single
    }

    /// The loader passed this one over because newer ones were wanted; it may be asked again.
    pub fn skipped(&mut self, url: &str) {
        self.requested.remove(url);
    }

    pub fn fail(&mut self, url: String, now: Instant) {
        self.requested.remove(&url);
        let wait = self
            .failed
            .get(&url)
            .map_or(RETRY_FIRST, |f| (f.wait * 2).min(RETRY_MOST));
        let retry_at = now + wait;
        self.failed.insert(url, Failed { retry_at, wait });
    }

    /// Asks again for failed covers whose wait is over, if `shown` says one is on screen.
    /// The rest are forgotten, and asked for as usual when their row comes back.
    pub fn retry(&mut self, now: Instant, shown: impl Fn(&str) -> bool) {
        let due: Vec<String> = self
            .failed
            .iter()
            .filter(|(url, f)| now >= f.retry_at && !self.requested.contains(*url))
            .map(|(url, _)| url.clone())
            .collect();
        for url in due {
            if self.singles.contains(&url) || shown(&url) {
                self.requested.insert(url.clone());
                let _ = self.requests.send(url);
            } else {
                self.failed.remove(&url);
            }
        }
    }
}

/// A row of a list with covers.
pub trait CoverRow: Clone + PartialEq + 'static {
    /// What the row is on screen.
    type Data: Clone + 'static;
    fn cover(&self) -> &Option<String>;
    fn data(&self, image: Option<Image>) -> Self::Data;
}

/// A list whose covers are looked up as its rows are read.
pub struct CoverModel<R: CoverRow> {
    rows: RefCell<Vec<R>>,
    covers: Rc<RefCell<Covers>>,
    notify: ModelNotify,
}

impl<R: CoverRow> CoverModel<R> {
    pub fn new(covers: Rc<RefCell<Covers>>) -> Rc<Self> {
        Rc::new(CoverModel {
            rows: RefCell::default(),
            covers,
            notify: ModelNotify::default(),
        })
    }

    /// Takes the new rows, telling the screen only about those that changed, so the scroll
    /// position stays.
    pub fn sync(&self, rows: Vec<R>) {
        // Telling the screen reads rows back, so nothing may be borrowed by then.
        if self.rows.borrow().len() != rows.len() {
            *self.rows.borrow_mut() = rows;
            self.notify.reset();
            return;
        }
        let old = self.rows.replace(rows);
        let changed: Vec<usize> = self
            .rows
            .borrow()
            .iter()
            .zip(&old)
            .enumerate()
            .filter(|(_, (new, old))| new != old)
            .map(|(i, _)| i)
            .collect();
        for i in changed {
            self.notify.row_changed(i);
        }
    }

    /// Redraws the rows that show this cover.
    pub fn redraw_cover(&self, url: &str) {
        let showing: Vec<usize> = self
            .rows
            .borrow()
            .iter()
            .enumerate()
            .filter(|(_, r)| r.cover().as_deref() == Some(url))
            .map(|(i, _)| i)
            .collect();
        for i in showing {
            self.notify.row_changed(i);
        }
    }

    pub fn has_cover(&self, url: &str) -> bool {
        self.rows
            .borrow()
            .iter()
            .any(|r| r.cover().as_deref() == Some(url))
    }
}

impl<R: CoverRow> Model for CoverModel<R> {
    type Data = R::Data;

    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn row_data(&self, i: usize) -> Option<R::Data> {
        let row = self.rows.borrow().get(i).cloned()?;
        let image = self.covers.borrow_mut().get(row.cover());
        Some(row.data(image))
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    fn covers() -> (Covers, UnboundedReceiver<String>) {
        let (tx, rx) = unbounded_channel();
        (Covers::new(tx), rx)
    }

    fn url(i: usize) -> Option<String> {
        Some(format!("https://i.scdn.co/image/{i}"))
    }

    fn sent(rx: &mut UnboundedReceiver<String>) -> usize {
        std::iter::from_fn(|| rx.try_recv().ok()).count()
    }

    #[test]
    fn memory_stays_within_the_limit_and_the_least_used_goes_first() {
        let (mut c, _rx) = covers();
        for i in 0..KEEP {
            c.insert(url(i).unwrap(), Image::default());
        }
        assert!(c.get(&url(0)).is_some(), "used again, so it stays");
        c.insert(url(KEEP).unwrap(), Image::default());
        assert_eq!(c.ready.len(), KEEP);
        assert!(c.get(&url(0)).is_some());
        assert!(c.get(&url(1)).is_none(), "the least used went");
    }

    #[test]
    fn a_cover_is_asked_for_once_until_it_arrives_or_is_let_go() {
        let (mut c, mut rx) = covers();
        c.get(&url(1));
        c.get(&url(1));
        assert_eq!(sent(&mut rx), 1);
        c.skipped(&url(1).unwrap());
        c.get(&url(1));
        assert_eq!(
            sent(&mut rx),
            1,
            "one the loader skipped can be asked for again"
        );
    }

    #[test]
    fn a_failed_cover_is_tried_again_with_longer_waits() {
        let (mut c, mut rx) = covers();
        let start = Instant::now();
        c.get(&url(1));
        c.fail(url(1).unwrap(), start);
        assert_eq!(sent(&mut rx), 1);
        c.get(&url(1));
        c.retry(start + RETRY_FIRST / 2, |_| true);
        assert_eq!(sent(&mut rx), 0, "not yet");
        let second = start + RETRY_FIRST;
        c.retry(second, |_| true);
        c.retry(second, |_| true);
        assert_eq!(sent(&mut rx), 1, "once, while it's on its way");
        c.fail(url(1).unwrap(), second);
        c.retry(second + RETRY_FIRST, |_| true);
        assert_eq!(sent(&mut rx), 0, "the wait doubled");
        c.retry(second + RETRY_FIRST * 2, |_| true);
        assert_eq!(sent(&mut rx), 1);
    }

    #[test]
    fn a_failed_cover_no_longer_shown_is_not_fetched() {
        let (mut c, mut rx) = covers();
        let now = Instant::now();
        c.fail(url(1).unwrap(), now);
        c.retry(now + RETRY_FIRST, |_| false);
        assert_eq!(sent(&mut rx), 0);
        c.get(&url(1));
        assert_eq!(sent(&mut rx), 1, "asked for when its row comes back");
    }
}
