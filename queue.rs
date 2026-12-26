//! File de lecture : une liste source, éventuellement mélangée, et les
//! morceaux ajoutés à la main qui passent toujours avant la suite.

use crate::model::{Repeat, TrackRef};
use rand::seq::SliceRandom;
use std::collections::VecDeque;

#[derive(Default)]
pub struct Queue {
    tracks: Vec<TrackRef>,
    order: Vec<usize>,
    pos: usize,
    user: VecDeque<TrackRef>,
    current: Option<TrackRef>,
    shuffle: bool,
    pub repeat: Repeat,
}

impl Queue {
    pub fn set(&mut self, tracks: Vec<TrackRef>, index: Option<usize>) -> Option<TrackRef> {
        self.tracks = tracks;
        self.pos = 0;
        self.current = None;
        if self.tracks.is_empty() {
            self.order.clear();
            return None;
        }
        let start = match index {
            Some(i) => i.min(self.tracks.len() - 1),
            None if self.shuffle => rand::random_range(0..self.tracks.len()),
            None => 0,
        };
        self.reorder(start);
        self.current = Some(self.tracks[start].clone());
        self.current.clone()
    }

    fn reorder(&mut self, start: usize) {
        if self.shuffle {
            let mut rest: Vec<usize> = (0..self.tracks.len()).filter(|&i| i != start).collect();
            rest.shuffle(&mut rand::rng());
            self.order = std::iter::once(start).chain(rest).collect();
            self.pos = 0;
        } else {
            self.order = (0..self.tracks.len()).collect();
            self.pos = start;
        }
    }

    pub fn current(&self) -> Option<&TrackRef> {
        self.current.as_ref()
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        if let Some(&here) = self.order.get(self.pos) {
            self.reorder(here);
        }
    }

    /// Morceau qui suivra tout seul à la fin de celui-ci.
    pub fn peek(&self) -> Option<TrackRef> {
        if self.repeat == Repeat::One {
            return self.current.clone();
        }
        if let Some(t) = self.user.front() {
            return Some(t.clone());
        }
        let i = match self.order.get(self.pos + 1) {
            Some(&i) => i,
            None if self.repeat == Repeat::All => *self.order.first()?,
            None => return None,
        };
        Some(self.tracks[i].clone())
    }

    /// `auto` : fin naturelle du morceau. Un clic sur « suivant » sort de la
    /// répétition d'un seul titre.
    pub fn next(&mut self, auto: bool) -> Option<TrackRef> {
        if auto && self.repeat == Repeat::One {
            return self.current.clone();
        }
        if let Some(t) = self.user.pop_front() {
            self.current = Some(t.clone());
            return Some(t);
        }
        if self.pos + 1 < self.order.len() {
            self.pos += 1;
        } else if self.repeat != Repeat::Off && !self.order.is_empty() {
            self.pos = 0;
        } else {
            return None;
        }
        self.current = Some(self.tracks[self.order[self.pos]].clone());
        self.current.clone()
    }

    pub fn prev(&mut self) -> Option<TrackRef> {
        // Après un morceau ajouté à la main, « précédent » revient à la liste.
        let on_list = self
            .order
            .get(self.pos)
            .is_some_and(|&i| self.current.as_ref().is_some_and(|c| c.uri == self.tracks[i].uri));
        if on_list {
            if self.pos > 0 {
                self.pos -= 1;
            } else if self.repeat == Repeat::All && !self.order.is_empty() {
                self.pos = self.order.len() - 1;
            }
        }
        let i = *self.order.get(self.pos)?;
        self.current = Some(self.tracks[i].clone());
        self.current.clone()
    }

    pub fn enqueue(&mut self, t: TrackRef) {
        self.user.push_back(t);
    }

    pub fn remove_queued(&mut self, i: usize) {
        self.user.remove(i);
    }

    pub fn play_queued(&mut self, i: usize) -> Option<TrackRef> {
        self.current = Some(self.user.remove(i)?);
        self.current.clone()
    }

    /// Saute au n-ième morceau à venir de la liste source.
    pub fn skip_to(&mut self, n: usize) -> Option<TrackRef> {
        let p = self.pos + 1 + n;
        let i = *self.order.get(p)?;
        self.pos = p;
        self.current = Some(self.tracks[i].clone());
        self.current.clone()
    }

    /// Complète la liste quand la suite d'une grande playlist arrive.
    pub fn extend(&mut self, more: &[TrackRef]) {
        let from = self.tracks.len();
        self.tracks.extend_from_slice(more);
        let mut added: Vec<usize> = (from..self.tracks.len()).collect();
        if self.shuffle {
            self.order.append(&mut added);
            let after = (self.pos + 1).min(self.order.len());
            self.order[after..].shuffle(&mut rand::rng());
        } else {
            self.order.append(&mut added);
        }
    }

    pub fn user(&self) -> Vec<TrackRef> {
        self.user.iter().cloned().collect()
    }

    pub fn upcoming(&self, n: usize) -> Vec<TrackRef> {
        self.order.iter().skip(self.pos + 1).take(n).map(|&i| self.tracks[i].clone()).collect()
    }

    pub fn clear(&mut self) {
        *self = Queue { shuffle: self.shuffle, repeat: self.repeat, ..Default::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;
    use std::sync::Arc;

    fn tracks(n: usize) -> Vec<TrackRef> {
        (0..n).map(|i| Arc::new(Track { uri: format!("t{i}"), ..Default::default() })).collect()
    }
    fn uri(t: Option<TrackRef>) -> String {
        t.map(|t| t.uri.clone()).unwrap_or_default()
    }

    #[test]
    fn plays_in_order_then_stops() {
        let mut q = Queue::default();
        assert_eq!(uri(q.set(tracks(3), Some(1))), "t1");
        assert_eq!(uri(q.next(true)), "t2");
        assert!(q.next(true).is_none());
    }

    #[test]
    fn repeat_modes() {
        let mut q = Queue { repeat: Repeat::One, ..Default::default() };
        q.set(tracks(2), Some(0));
        assert_eq!(uri(q.next(true)), "t0");
        assert_eq!(uri(q.next(false)), "t1");
        q.repeat = Repeat::All;
        assert_eq!(uri(q.peek()), "t0");
        assert_eq!(uri(q.next(true)), "t0");
    }

    #[test]
    fn manual_queue_goes_first_and_list_resumes() {
        let mut q = Queue::default();
        q.set(tracks(3), Some(0));
        q.enqueue(Arc::new(Track { uri: "x".into(), ..Default::default() }));
        assert_eq!(uri(q.peek()), "x");
        assert_eq!(uri(q.next(true)), "x");
        assert_eq!(uri(q.prev()), "t0");
        assert_eq!(uri(q.next(true)), "t1");
    }

    #[test]
    fn shuffle_plays_everything_once() {
        let mut q = Queue::default();
        q.set(tracks(50), Some(7));
        q.set_shuffle(true);
        assert_eq!(q.current().unwrap().uri, "t7");
        let mut seen = vec!["t7".to_string()];
        while let Some(t) = q.next(true) {
            seen.push(t.uri.clone());
        }
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 50);
    }

    #[test]
    fn unshuffle_continues_from_current() {
        let mut q = Queue::default();
        q.set(tracks(10), Some(0));
        q.set_shuffle(true);
        q.next(false);
        let here: usize = q.current().unwrap().uri[1..].parse().unwrap();
        q.set_shuffle(false);
        assert_eq!(uri(q.peek()), if here == 9 { String::new() } else { format!("t{}", here + 1) });
    }

    #[test]
    fn extend_and_skip() {
        let mut q = Queue::default();
        q.set(tracks(2), Some(0));
        q.extend(&[Arc::new(Track { uri: "z".into(), ..Default::default() })]);
        assert_eq!(uri(q.skip_to(1)), "z");
        assert!(q.skip_to(0).is_none());
    }
}
