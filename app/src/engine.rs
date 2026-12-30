//! Glue between the rules (`murmur::Node`) and any transport: decides what to
//! pass on, and keeps a copy of live messages for people who turn up later.
use murmur::*;
use std::collections::{HashMap, HashSet};

/// Most messages carried for others.
const CARRY_CAP: usize = 5000;
/// Room kept for messages from contacts once strangers have filled the rest.
const CONTACT_ROOM: usize = 1000;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Newly confirmed. The only event worth a buzz, along with `SpotOpen`.
    Confirmed(Id),
    SpotOpen(Id),
    /// Something new to look at, quietly.
    New(Id),
}

pub struct Engine {
    pub node: Node,
    carry: HashMap<Id, (Msg, u64)>,
    open: HashSet<Id>,
}

impl Engine {
    pub fn new(node: Node) -> Self { Engine { node, carry: HashMap::new(), open: HashSet::new() } }

    /// Take in one message. Returns what to pass on and what to tell the user.
    pub fn take(&mut self, m: Msg, now: u64) -> (Vec<Msg>, Vec<Event>) {
        let (mut send, mut events, mut todo) = (vec![], vec![], vec![m]);
        while let Some(m) = todo.pop() {
            let id = m.id();
            let Ok(got) = self.node.receive(&m, now) else { continue };
            let room = if self.node.trusts(&m.author) { CARRY_CAP } else { CARRY_CAP - CONTACT_ROOM };
            if self.carry.len() < room {
                if let Some(e) = self.node.expires(&id) { self.carry.insert(id, (m.clone(), e)); }
                send.push(m);
            }
            if let Some(c) = got.confirmed { events.push(Event::Confirmed(c)); }
            else if self.node.item(&id).is_some() { events.push(Event::New(id)); }
            todo.extend(got.echo);
        }
        for p in self.node.plans() {
            if self.node.spot(&p).is_some() && self.open.insert(p) { events.push(Event::SpotOpen(p)); }
        }
        (send, events)
    }

    pub fn say(&mut self, body: Body, now: u64) -> (Id, Vec<Msg>, Vec<Event>) {
        let m = self.node.sign(body);
        let id = m.id();
        let (send, events) = self.take(m, now);
        (id, send, events)
    }

    /// Call every few seconds: releases due key pieces and forgets expired messages.
    pub fn tick(&mut self, now: u64) -> (Vec<Msg>, Vec<Event>) {
        self.carry.retain(|_, (_, e)| *e > now);
        let (mut send, mut events) = (vec![], vec![]);
        for m in self.node.due(now) {
            let (s, e) = self.take(m, now);
            send.extend(s);
            events.extend(e);
        }
        let node = &self.node;
        self.open.retain(|p| node.item(p).is_some());
        (send, events)
    }

    pub fn have(&self) -> Vec<Id> { self.carry.keys().copied().collect() }
    /// Live messages missing from `theirs`, plans first since other messages refer to them.
    pub fn missing_from(&self, theirs: &HashSet<Id>, now: u64) -> Vec<Msg> {
        let mut out: Vec<Msg> = self.carry.iter().filter(|(id, (_, e))| *e > now && !theirs.contains(*id)).map(|(_, (m, _))| m.clone()).collect();
        out.sort_by_key(|m| match m.body { Body::Proposal { .. } => 0, Body::Warning { .. } | Body::Direction { .. } => 1, _ => 2 });
        out
    }
}
