//! Pages read while the cursor rests on a card that opens them, held for
//! the opening that follows, as Sonora reads them on hover: Enter on the
//! card then shows the page at once.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::OnceCell;
use tokio::time::Instant;

/// How long a page read ahead stands in for the read its opening makes:
/// one opened later is read afresh, as it may have changed.
const FRESH: Duration = Duration::from_secs(60);
/// How many pages read ahead are held at once, the oldest let go first.
const HELD: usize = 8;

/// A page a card opens, as the cursor resting on the card names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Peek {
    Album(String),
    Artist(String),
    Playlist(String),
}

impl Peek {
    pub fn kind(&self) -> music::MediaKind {
        match self {
            Peek::Album(_) => music::MediaKind::Album,
            Peek::Artist(_) => music::MediaKind::Artist,
            Peek::Playlist(_) => music::MediaKind::Playlist,
        }
    }
}

/// A read ahead, done or on its way: the opening that takes it waits for
/// it rather than reading the page a second time.
type Cell<T> = Arc<OnceCell<T>>;

/// Pages of one shape read ahead, each with when its read began.
pub struct Held<T>(Mutex<Vec<(Peek, Instant, Cell<T>)>>);

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Clone> Held<T> {
    /// Reads `peek` with `read` for the opening to come, unless a read of
    /// it is already held or on its way.
    pub async fn ahead<E>(
        &self,
        peek: &Peek,
        read: impl Future<Output = Result<T, E>>,
    ) -> Result<(), E> {
        let cell = self.cell(peek);
        cell.get_or_try_init(|| read).await.map(|_| ())
    }

    /// What `peek` opens: its read ahead, waited for if still on its way,
    /// or `read` where none is held. A playlist's is let go as it opens,
    /// so the next opening reads afresh, as its tracks come and go. An
    /// album's or an artist's is kept for the minute, as Sonora keeps them
    /// for the session: back on its card, or opening it again, asks the
    /// service nothing.
    pub async fn open<E>(
        &self,
        peek: &Peek,
        read: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        match self.opened(peek) {
            Some(cell) => cell.get_or_try_init(|| read).await.cloned(),
            None => read.await,
        }
    }

    /// What `peek` names, read with `read` and held for the minute: asked
    /// for again, it is the read held, waited for if still on its way. One
    /// that failed is read again.
    pub async fn kept<E>(
        &self,
        peek: &Peek,
        read: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let cell = self.cell(peek);
        cell.get_or_try_init(|| read).await.cloned()
    }

    /// Whether a read of `peek` is held, or on its way.
    pub fn holds(&self, peek: &Peek) -> bool {
        self.fresh().iter().any(|(held, ..)| held == peek)
    }

    /// Lets go of the read of `peek`, once what it read changed.
    pub fn forget(&self, peek: &Peek) {
        self.fresh().retain(|(held, ..)| held != peek);
    }

    fn cell(&self, peek: &Peek) -> Cell<T> {
        let mut held = self.fresh();
        if let Some((.., cell)) = held.iter().find(|(held, ..)| held == peek) {
            return cell.clone();
        }
        if held.len() >= HELD {
            held.remove(0);
        }
        let cell = Cell::default();
        held.push((peek.clone(), Instant::now(), cell.clone()));
        cell
    }

    fn opened(&self, peek: &Peek) -> Option<Cell<T>> {
        let mut held = self.fresh();
        let at = held.iter().position(|(held, ..)| held == peek)?;
        Some(match peek {
            Peek::Playlist(_) => held.remove(at).2,
            Peek::Album(_) | Peek::Artist(_) => held[at].2.clone(),
        })
    }

    /// What is held, past reads let go. A read that panicked holding the
    /// lock left the list whole, so the poisoning is passed over.
    fn fresh(&self) -> MutexGuard<'_, Vec<(Peek, Instant, Cell<T>)>> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|(_, began, _)| began.elapsed() < FRESH);
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A read that answers `page` and counts itself in `reads`.
    async fn read(reads: &AtomicUsize, page: &str) -> Result<String, String> {
        reads.fetch_add(1, Ordering::SeqCst);
        Ok(page.to_owned())
    }

    fn album(id: &str) -> Peek {
        Peek::Album(id.to_owned())
    }

    /// How many of `ids` were read, each asked to be read ahead.
    async fn read_ahead(held: &Held<String>, ids: &[&str]) -> usize {
        let reads = AtomicUsize::new(0);
        for id in ids {
            let _ = held.ahead(&album(id), read(&reads, "ahead")).await;
        }
        reads.load(Ordering::SeqCst)
    }

    #[tokio::test]
    async fn an_opening_keeps_an_album_read_ahead_and_lets_go_of_a_playlist() {
        let (held, reads) = (Held::default(), AtomicUsize::new(0));
        assert_eq!(read_ahead(&held, &["a", "a"]).await, 1, "read once");
        for _ in 0..2 {
            let opened = held.open(&album("a"), read(&reads, "opened")).await;
            assert_eq!(opened.as_deref(), Ok("ahead"));
        }
        assert_eq!(read_ahead(&held, &["a"]).await, 0, "kept");
        assert_eq!(reads.load(Ordering::SeqCst), 0);

        let list = Peek::Playlist("p".to_owned());
        held.ahead(&list, read(&reads, "ahead"))
            .await
            .expect("read");
        let opened = held.open(&list, read(&reads, "opened")).await;
        assert_eq!(opened.as_deref(), Ok("ahead"));
        let again = held.open(&list, read(&reads, "again")).await;
        assert_eq!(again.as_deref(), Ok("again"), "let go");
    }

    #[tokio::test]
    async fn an_opening_while_the_page_is_read_ahead_waits_for_that_read() {
        let (held, reads) = (Held::default(), AtomicUsize::new(0));
        let a = album("a");
        let (answer, answered) = tokio::sync::oneshot::channel::<()>();
        let slow = async {
            let _ = answered.await;
            read(&reads, "ahead").await
        };
        let ahead = held.ahead(&a, slow);
        let opening = async {
            tokio::task::yield_now().await;
            let opened = held.open(&a, read(&reads, "opened"));
            let _ = answer.send(());
            opened.await
        };
        let (ahead, opened) = tokio::join!(ahead, opening);
        assert_eq!((ahead, opened.as_deref()), (Ok(()), Ok("ahead")));
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_read_ahead_that_failed_leaves_the_opening_to_read_the_page() {
        let (held, reads) = (Held::default(), AtomicUsize::new(0));
        let a = album("a");
        let failed = held.ahead(&a, async { Err::<String, _>("down") });
        assert_eq!(failed.await, Err("down"));
        let opened = held.open(&a, async { read(&reads, "opened").await.map_err(|_| "") });
        assert_eq!(opened.await.as_deref(), Ok("opened"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_read_a_minute_ago_or_eight_pages_back_is_read_again() {
        let held = Held::default();
        assert_eq!(read_ahead(&held, &["a"]).await, 1);
        tokio::time::advance(FRESH - Duration::from_secs(1)).await;
        assert_eq!(read_ahead(&held, &["a"]).await, 0);
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(read_ahead(&held, &["a"]).await, 1);

        let ids: Vec<String> = (0..=HELD).map(|id| id.to_string()).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        assert_eq!(read_ahead(&held, &ids).await, HELD + 1);
        assert_eq!(read_ahead(&held, &ids[1..]).await, 0);
        assert_eq!(read_ahead(&held, &ids[..1]).await, 1, "the first let go");
    }

    #[tokio::test]
    async fn what_is_kept_is_read_once_and_what_failed_is_read_again() {
        let (held, reads) = (Held::default(), AtomicUsize::new(0));
        for _ in 0..2 {
            let kept = held.kept(&album("a"), read(&reads, "kept")).await;
            assert_eq!(kept.as_deref(), Ok("kept"));
        }
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        let b = album("b");
        let down = held.kept(&b, async { Err("down".to_owned()) }).await;
        assert_eq!(down, Err("down".to_owned()));
        let again = held.kept(&b, read(&reads, "again")).await;
        assert_eq!(again.as_deref(), Ok("again"));
    }

    #[tokio::test]
    async fn a_page_forgotten_is_read_again() {
        let held = Held::default();
        assert_eq!(read_ahead(&held, &["a", "b"]).await, 2);
        held.forget(&album("a"));
        assert_eq!(read_ahead(&held, &["a", "b"]).await, 1);
    }
}
