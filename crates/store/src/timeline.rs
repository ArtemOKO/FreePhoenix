use std::{collections::VecDeque, ops::Range};

use freephoenix_model::{Message, MessageId, MessageKind, Reply, Upload, UserId};

/// The messages of one channel without gaps, oldest first, followed by the
/// ones that are still being sent.
///
/// Methods that change the rows say how, so that the view can update its list
/// without measuring everything again.
#[derive(Debug, Default)]
pub struct Timeline {
    messages: VecDeque<Message>,
    pending: Vec<Pending>,
    next_pending: u64,
    /// The newest messages are known and new ones are added as they arrive.
    live: bool,
    has_older: bool,
    loading_newest: bool,
    loading_older: bool,
    /// Messages that arrived while the newest page was on its way.
    early: Vec<Message>,
}

/// `range` of the old rows was replaced with `count` new ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub range: Range<usize>,
    pub count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingId(u64);

impl PendingId {
    pub fn get(self) -> u64 {
        self.0
    }
}

/// A message that Discord has not confirmed yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub id: PendingId,
    pub content: String,
    pub reply_to: Option<Reply>,
    pub files: Vec<Upload>,
    /// Why sending failed. `None` while it is on its way.
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub enum Row<'a> {
    Message(&'a Message),
    Pending(&'a Pending),
}

impl Timeline {
    pub fn len(&self) -> usize {
        self.messages.len() + self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn row(&self, index: usize) -> Option<Row<'_>> {
        match self.messages.get(index) {
            Some(message) => Some(Row::Message(message)),
            None => self
                .pending
                .get(index - self.messages.len())
                .map(Row::Pending),
        }
    }

    pub fn is_live(&self) -> bool {
        self.live
    }

    pub fn is_loading_older(&self) -> bool {
        self.loading_older
    }

    /// Whether the first message of the channel is here.
    pub fn is_complete(&self) -> bool {
        self.live && !self.has_older
    }

    fn all(&self, old_len: usize) -> Splice {
        Splice {
            range: 0..old_len,
            count: self.len(),
        }
    }

    /// Says whether the newest page has to be requested now.
    pub fn start_loading_newest(&mut self) -> bool {
        let start = !self.live && !self.loading_newest;
        self.loading_newest |= start;
        start
    }

    /// Returns the message before which the next page ends, if there is
    /// something to load and no request is running.
    pub fn start_loading_older(&mut self) -> Option<MessageId> {
        if !self.live || !self.has_older || self.loading_older {
            return None;
        }
        let before = self.messages.front()?.id;
        self.loading_older = true;
        Some(before)
    }

    /// Shows old messages until the newest page arrives.
    pub fn fill_from_cache(&mut self, messages: Vec<Message>) -> Option<Splice> {
        if self.live || !self.messages.is_empty() || messages.is_empty() {
            return None;
        }
        let old_len = self.len();
        self.messages = messages.into();
        Some(self.all(old_len))
    }

    /// `has_older` says that the page is not the beginning of the channel.
    pub fn newest_loaded(&mut self, page: Vec<Message>, has_older: bool) -> Option<Splice> {
        let old_len = self.len();
        let last = page.last().map(|message| message.id);
        let mut messages = VecDeque::from(page);
        messages.extend(
            std::mem::take(&mut self.early)
                .into_iter()
                .filter(|message| Some(message.id) > last),
        );
        self.loading_newest = false;
        self.loading_older = false;
        self.live = true;
        self.has_older = has_older;
        if messages == self.messages {
            return None;
        }
        self.messages = messages;
        Some(self.all(old_len))
    }

    pub fn newest_failed(&mut self) {
        self.loading_newest = false;
        self.early.clear();
    }

    pub fn older_loaded(&mut self, mut page: Vec<Message>, has_older: bool) -> Option<Splice> {
        // A new session may have replaced the messages in the meantime.
        if !std::mem::take(&mut self.loading_older) {
            return None;
        }
        self.has_older = has_older;
        if let Some(first) = self.messages.front() {
            page.retain(|message| message.id < first.id);
        }
        let count = page.len();
        for message in page.into_iter().rev() {
            self.messages.push_front(message);
        }
        (count > 0).then_some(Splice { range: 0..0, count })
    }

    pub fn older_failed(&mut self) {
        self.loading_older = false;
    }

    /// Events may have been missed: what is here stays visible until the
    /// newest page is loaded again.
    pub fn mark_stale(&mut self) {
        self.live = false;
        self.loading_newest = false;
        self.loading_older = false;
        self.early.clear();
    }

    /// Keeps only the newest messages.
    pub fn trim(&mut self, keep: usize) -> Option<Splice> {
        let extra = self.messages.len().checked_sub(keep).filter(|it| *it > 0)?;
        self.messages.drain(..extra);
        self.has_older = true;
        // The page that is on its way would leave a gap.
        self.loading_older = false;
        Some(Splice {
            range: 0..extra,
            count: 0,
        })
    }

    /// The message and its row, if it is loaded.
    pub fn find(&self, id: MessageId) -> Option<(usize, &Message)> {
        let index = self.position(id).ok()?;
        Some((index, self.messages.get(index)?))
    }

    /// The newest message of a person.
    pub fn last_by(&self, author: UserId) -> Option<&Message> {
        self.messages
            .iter()
            .rfind(|message| message.author.id == author && message.kind == MessageKind::Regular)
    }

    fn position(&self, id: MessageId) -> Result<usize, usize> {
        self.messages.binary_search_by_key(&id, |it| it.id)
    }

    pub fn insert(&mut self, message: Message, me: Option<UserId>) -> Option<Splice> {
        if !self.live {
            if self.loading_newest {
                self.early.push(message);
            }
            return None;
        }
        let Err(index) = self.position(message.id) else {
            return None;
        };
        // Our own message can arrive before the answer to the request that
        // sent it. Then it takes the place of the first unconfirmed copy.
        let copy = (Some(message.author.id) == me)
            .then(|| {
                self.pending.iter().position(|it| {
                    it.error.is_none()
                        && it.content == message.content
                        && it.files.len() == message.attachments.len()
                })
            })
            .flatten();
        let old_len = self.len();
        self.messages.insert(index, message);
        Some(match copy {
            Some(copy) => {
                self.pending.remove(copy);
                Splice {
                    range: index..old_len,
                    count: self.len() - index,
                }
            }
            None => Splice {
                range: index..index,
                count: 1,
            },
        })
    }

    pub fn replace(&mut self, mut message: Message) -> Option<Splice> {
        let index = self.position(message.id).ok()?;
        let old = self.messages.get_mut(index)?;
        if message.nick.is_none() {
            message.nick = old.nick.take();
        }
        // Reactions have events of their own.
        if message.reactions.is_empty() {
            message.reactions = std::mem::take(&mut old.reactions);
        }
        *old = message;
        Some(Splice {
            range: index..index + 1,
            count: 1,
        })
    }

    pub fn change(&mut self, id: MessageId, change: impl FnOnce(&mut Message)) -> Option<Splice> {
        // One that arrived too early is changed too, but has no row yet.
        if let Some(message) = self.early.iter_mut().find(|message| message.id == id) {
            change(message);
            return None;
        }
        let index = self.position(id).ok()?;
        change(self.messages.get_mut(index)?);
        Some(Splice {
            range: index..index + 1,
            count: 1,
        })
    }

    pub fn remove(&mut self, id: MessageId) -> Option<Splice> {
        self.early.retain(|message| message.id != id);
        let index = self.position(id).ok()?;
        self.messages.remove(index);
        Some(Splice {
            range: index..index + 1,
            count: 0,
        })
    }

    pub fn add_pending(
        &mut self,
        content: String,
        reply_to: Option<Reply>,
        files: Vec<Upload>,
    ) -> (PendingId, Splice) {
        let id = PendingId(self.next_pending);
        self.next_pending += 1;
        let index = self.len();
        self.pending.push(Pending {
            id,
            content,
            reply_to,
            files,
            error: None,
        });
        let splice = Splice {
            range: index..index,
            count: 1,
        };
        (id, splice)
    }

    fn pending_row(&self, id: PendingId) -> Option<usize> {
        self.pending.iter().position(|it| it.id == id)
    }

    /// Discord stored the message.
    pub fn confirm_pending(&mut self, id: PendingId, message: Message) -> Option<Splice> {
        let old_len = self.len();
        let start = self.messages.len();
        if let Some(index) = self.pending_row(id) {
            self.pending.remove(index);
        }
        match (self.live, self.position(message.id)) {
            (true, Err(index)) => {
                self.messages.insert(index, message);
                Some(Splice {
                    range: index..old_len,
                    count: self.len() - index,
                })
            }
            _ if self.len() == old_len => None,
            _ => Some(Splice {
                range: start..old_len,
                count: self.len() - start,
            }),
        }
    }

    pub fn fail_pending(&mut self, id: PendingId, error: String) -> Option<Splice> {
        self.update_pending(id, Some(error))
            .map(|(_, splice)| splice)
    }

    /// Returns what to send again.
    pub fn retry_pending(&mut self, id: PendingId) -> Option<(Pending, Splice)> {
        self.update_pending(id, None)
    }

    fn update_pending(
        &mut self,
        id: PendingId,
        error: Option<String>,
    ) -> Option<(Pending, Splice)> {
        let index = self.pending_row(id)?;
        let pending = self.pending.get_mut(index)?;
        pending.error = error;
        let pending = pending.clone();
        let row = self.messages.len() + index;
        let splice = Splice {
            range: row..row + 1,
            count: 1,
        };
        Some((pending, splice))
    }

    pub fn discard_pending(&mut self, id: PendingId) -> Option<Splice> {
        let index = self.pending_row(id)?;
        self.pending.remove(index);
        let row = self.messages.len() + index;
        Some(Splice {
            range: row..row + 1,
            count: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{ME, message, user, user_id};

    fn texts(timeline: &Timeline) -> Vec<String> {
        (0..timeline.len())
            .map(|index| match timeline.row(index).unwrap() {
                Row::Message(message) => message.content.clone(),
                Row::Pending(pending) => format!("~{}", pending.content),
            })
            .collect()
    }

    fn page(ids: Range<u64>) -> Vec<Message> {
        ids.map(|id| message(1, id, &id.to_string())).collect()
    }

    fn live(ids: Range<u64>) -> Timeline {
        let mut timeline = Timeline::default();
        assert!(timeline.start_loading_newest());
        timeline.newest_loaded(page(ids), true);
        timeline
    }

    fn mine(id: u64, text: &str) -> Message {
        Message {
            author: user(ME),
            ..message(1, id, text)
        }
    }

    /// Applies splices to a plain list, as the view does.
    fn check(rows: &mut Vec<String>, timeline: &Timeline, splice: Option<Splice>) {
        let expected = texts(timeline);
        if let Some(Splice { range, count }) = splice {
            let start = range.start;
            rows.splice(range, expected[start..start + count].to_vec());
        }
        assert_eq!(*rows, expected);
    }

    #[test]
    fn splices_describe_every_change() {
        let mut timeline = live(10..13);
        let mut rows = texts(&timeline);
        let me = Some(user_id(ME));

        let splice = timeline.insert(message(1, 13, "13"), me);
        check(&mut rows, &timeline, splice);
        assert_eq!(timeline.start_loading_older().map(|it| it.get()), Some(10));
        assert_eq!(timeline.start_loading_older(), None, "already running");
        let splice = timeline.older_loaded(page(5..10), false);
        check(&mut rows, &timeline, splice);
        assert!(timeline.is_complete());
        let splice = timeline.remove(MessageId::new(7).unwrap());
        check(&mut rows, &timeline, splice);
        let splice = timeline.replace(message(1, 8, "edited"));
        check(&mut rows, &timeline, splice);
        let (first, splice) = timeline.add_pending("a".into(), None, Vec::new());
        check(&mut rows, &timeline, Some(splice));
        let (second, splice) = timeline.add_pending("b".into(), None, Vec::new());
        check(&mut rows, &timeline, Some(splice));
        let splice = timeline.insert(message(1, 14, "between"), me);
        check(&mut rows, &timeline, splice);
        let splice = timeline.confirm_pending(second, mine(15, "b"));
        check(&mut rows, &timeline, splice);
        assert_eq!(rows.last().unwrap(), "~a");
        let splice = timeline.discard_pending(first);
        check(&mut rows, &timeline, splice);
        let splice = timeline.trim(2);
        check(&mut rows, &timeline, splice);
        assert_eq!(rows, ["between", "b"]);
        assert!(!timeline.is_complete());
    }

    #[test]
    fn own_message_is_never_shown_twice() {
        let me = Some(user_id(ME));
        // The event comes before the answer to the request.
        let mut timeline = live(1..1);
        let (id, _) = timeline.add_pending("hi".into(), None, Vec::new());
        timeline.insert(mine(5, "hi"), me);
        assert_eq!(texts(&timeline), ["hi"]);
        assert_eq!(timeline.confirm_pending(id, mine(5, "hi")), None);
        assert_eq!(texts(&timeline), ["hi"]);

        // And the other way round.
        let (id, _) = timeline.add_pending("again".into(), None, Vec::new());
        timeline.confirm_pending(id, mine(6, "again"));
        assert_eq!(timeline.insert(mine(6, "again"), me), None);
        assert_eq!(texts(&timeline), ["hi", "again"]);
    }

    #[test]
    fn failed_message_can_be_sent_again() {
        let mut timeline = live(1..1);
        let (id, _) = timeline.add_pending("hi".into(), None, Vec::new());
        timeline.fail_pending(id, "offline".into());
        // The same text written elsewhere is a different message.
        timeline.insert(mine(5, "hi"), Some(user_id(ME)));
        assert_eq!(texts(&timeline), ["hi", "~hi"]);
        let (pending, _) = timeline.retry_pending(id).unwrap();
        assert_eq!(pending.content, "hi");
    }

    #[test]
    fn messages_that_arrive_during_loading_are_kept() {
        let mut timeline = Timeline::default();
        timeline.insert(message(1, 3, "too early"), None);
        assert!(timeline.start_loading_newest());
        timeline.insert(message(1, 4, "4"), None);
        timeline.insert(message(1, 5, "5"), None);
        timeline.newest_loaded(page(1..5), false);
        assert_eq!(texts(&timeline), ["1", "2", "3", "4", "5"]);
    }

    #[test]
    fn cached_messages_give_way_to_fresh_ones() {
        let mut timeline = Timeline::default();
        timeline.fill_from_cache(page(1..4));
        assert_eq!(timeline.len(), 3);
        assert_eq!(timeline.start_loading_older(), None, "not live yet");
        timeline.newest_loaded(page(100..102), true);
        assert_eq!(texts(&timeline), ["100", "101"]);
        assert_eq!(timeline.fill_from_cache(page(1..4)), None);

        timeline.mark_stale();
        assert_eq!(timeline.len(), 2, "stays visible");
        assert!(timeline.start_loading_newest());
        assert_eq!(timeline.newest_loaded(page(100..102), true), None);
    }

    #[test]
    fn page_for_an_older_state_is_dropped() {
        let mut timeline = live(10..20);
        assert!(timeline.start_loading_older().is_some());
        timeline.trim(5);
        assert_eq!(timeline.older_loaded(page(5..10), true), None);
        assert_eq!(timeline.len(), 5);
    }
}
