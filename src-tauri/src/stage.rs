//! What's playing: recalling scenes and presets, and taking them off again.
//!
//! One scene plays at a time. Presets of hand-set channels stack on top of it as manual
//! values. A scene put on for a while (a pad held or toggled) remembers what was there
//! before, so taking it off goes back to that.

use crate::engine::Key;
use crate::model::{Preset, Show};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// How to go back from a scene that was put on for a while.
#[derive(Debug)]
pub struct Return {
    /// The scene put on.
    scene: String,
    /// The scene that played before it.
    back: Option<String>,
    /// Routes it switched: (id, on before, on now).
    routes: Vec<(String, bool, bool)>,
}

/// Everything recalling a scene touches.
pub struct Stage<'a> {
    pub show: &'a mut Show,
    pub manual: &'a mut HashMap<Key, u8>,
    /// Presets of hand-set channels that are on. (The scene is `scene`.)
    pub presets: &'a mut HashSet<String>,
    pub scene: &'a mut Option<(String, Instant)>,
    pub returns: &'a mut Vec<Return>,
}

/// The routes a scene switches. Routes another scene owns are off unless this one says so.
fn switches(show: &Show, p: &Preset) -> Vec<(String, bool)> {
    show.routes
        .iter()
        .filter_map(|r| {
            let other = !r.scene.is_empty() && r.scene != p.id;
            p.routes.get(&r.id).copied().or((other && p.is_scene()).then_some(false)).map(|on| (r.id.clone(), on))
        })
        .collect()
}

impl Stage<'_> {
    fn preset(&self, id: &str) -> Option<Preset> {
        self.show.presets.iter().find(|p| p.id == id).cloned()
    }

    fn playing(&self) -> Option<String> {
        self.scene.as_ref().map(|(id, _)| id.clone())
    }

    fn set_values(&mut self, p: &Preset) {
        for v in &p.values {
            self.manual.insert((v.fixture.clone(), v.channel.clone()), v.value);
        }
    }

    fn clear_values(&mut self, p: &Preset) {
        for v in &p.values {
            self.manual.remove(&(v.fixture.clone(), v.channel.clone()));
        }
    }

    /// The scene steps aside: give back the channels it set by hand, unless you've moved them.
    fn leave(&mut self, id: &str) {
        let Some(p) = self.preset(id) else { return };
        for v in &p.values {
            let key = (v.fixture.clone(), v.channel.clone());
            if self.manual.get(&key) == Some(&v.value) {
                self.manual.remove(&key);
            }
        }
    }

    /// Put a scene or preset on. `for_now` = until it's released (a held or toggled pad).
    pub fn recall(&mut self, id: &str, for_now: bool) {
        let Some(p) = self.preset(id) else { return };
        if p.exclusive {
            self.manual.clear();
            self.presets.clear();
        }
        if !p.is_scene() {
            self.set_values(&p);
            self.presets.insert(p.id);
            return;
        }
        let before = self.playing();
        if let Some(b) = before.as_deref().filter(|b| *b != id) {
            self.leave(b);
        }
        let switched = switches(self.show, &p);
        if !for_now {
            self.returns.clear();
        } else if before.as_deref() != Some(id) || self.returns.last().map_or(true, |r| r.scene != id) {
            let was = |rid: &str| self.show.routes.iter().any(|r| r.id == rid && r.enabled);
            let routes = switched.iter().map(|(rid, on)| (rid.clone(), was(rid), *on)).collect();
            self.returns.push(Return { scene: p.id.clone(), back: before, routes });
        }
        for (rid, on) in switched {
            self.set_route(&rid, on);
        }
        self.set_values(&p);
        *self.scene = Some((p.id, Instant::now()));
    }

    fn set_route(&mut self, id: &str, on: bool) {
        if let Some(r) = self.show.routes.iter_mut().find(|r| r.id == id) {
            r.enabled = on;
        }
    }

    /// Undo a switch, unless something else has changed the route since.
    fn put_back(&mut self, (id, was, now): &(String, bool, bool)) {
        if self.show.routes.iter().any(|r| &r.id == id && r.enabled == *now) {
            self.set_route(id, *was);
        }
    }

    /// Take a scene or preset off again. Returns whether the scene playing changed.
    pub fn release(&mut self, id: &str) -> bool {
        self.presets.remove(id);
        let Some(p) = self.preset(id) else { return false };
        let playing = self.playing().as_deref() == Some(id);
        if !p.is_scene() {
            self.clear_values(&p);
            return false;
        }
        let at = self.returns.iter().rposition(|r| r.scene == id);
        if !playing {
            // Another scene is on top: when that one is released, skip this one.
            if let Some(i) = at {
                let gone = self.returns.remove(i);
                let Some(next) = self.returns.get_mut(i) else { return false };
                next.back = gone.back;
                let mut rest = vec![];
                for r in gone.routes {
                    match next.routes.iter_mut().find(|n| n.0 == r.0) {
                        Some(n) if n.1 == r.2 => n.1 = r.1,
                        Some(_) => {}
                        None => rest.push(r),
                    }
                }
                rest.iter().for_each(|r| self.put_back(r));
            }
            return false;
        }
        self.clear_values(&p);
        match at.map(|i| self.returns.remove(i)) {
            Some(r) => {
                r.routes.iter().for_each(|x| self.put_back(x));
                let back = r.back.and_then(|b| self.preset(&b));
                if let Some(b) = &back {
                    self.set_values(b);
                }
                *self.scene = back.map(|b| (b.id, Instant::now()));
            }
            // Picked to stay, so there's nothing to go back to: just stop its routes.
            None => {
                for (rid, on) in &p.routes {
                    if *on {
                        self.set_route(rid, false);
                    }
                }
                *self.scene = None;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PresetValue, Route};

    struct World {
        show: Show,
        manual: HashMap<Key, u8>,
        presets: HashSet<String>,
        scene: Option<(String, Instant)>,
        returns: Vec<Return>,
    }

    impl World {
        /// Scenes A, B and C with a route each (listing only A's and B's), a hand-made route,
        /// and a preset of values V. A also sets a channel by hand.
        fn new() -> Self {
            let mut show = Show::default();
            let route = |id: &str, scene: &str| Route { id: id.into(), scene: scene.into(), enabled: false, ..Default::default() };
            show.routes = vec![route("a", "A"), route("b", "B"), route("c", "C"), Route { enabled: true, ..route("hand", "") }];
            let value = |v| vec![PresetValue { fixture: "f".into(), channel: "dim".into(), value: v }];
            let scene = |id: &str, on: &str| Preset { id: id.into(), routes: [(on.to_string(), true)].into(), ..Default::default() };
            show.presets = vec![
                Preset { values: value(77), ..scene("A", "a") },
                scene("B", "b"),
                scene("C", "c"),
                Preset { id: "V".into(), values: value(9), ..Default::default() },
            ];
            Self { show, manual: HashMap::new(), presets: HashSet::new(), scene: None, returns: vec![] }
        }
        fn stage(&mut self) -> Stage<'_> {
            Stage { show: &mut self.show, manual: &mut self.manual, presets: &mut self.presets, scene: &mut self.scene, returns: &mut self.returns }
        }
        /// (scene, routes on, hand-set values)
        fn now(&self) -> (&str, String, Vec<u8>) {
            let on: Vec<&str> = self.show.routes.iter().filter(|r| r.enabled).map(|r| r.id.as_str()).collect();
            (self.scene.as_ref().map_or("", |(id, _)| id), on.join(" "), self.manual.values().copied().collect())
        }
    }

    #[test]
    fn a_scene_replaces_the_one_before() {
        let mut w = World::new();
        w.stage().recall("A", false);
        assert_eq!(w.now(), ("A", "a hand".into(), vec![77]));
        // B doesn't mention A's route, but it's A's own, so it goes; so do A's hand-set values.
        w.stage().recall("B", false);
        assert_eq!(w.now(), ("B", "b hand".into(), vec![]));
        // values you've moved since are yours
        w.stage().recall("A", false);
        w.manual.insert(("f".into(), "dim".into()), 50);
        w.stage().recall("B", false);
        assert_eq!(w.now().2, vec![50]);
    }

    #[test]
    fn letting_go_of_a_scene_goes_back() {
        let mut w = World::new();
        w.stage().recall("A", false);
        w.stage().recall("B", true);
        assert_eq!(w.now(), ("B", "b hand".into(), vec![]));
        w.stage().recall("B", true); // (a repeated press changes nothing)
        assert!(w.stage().release("B"));
        assert_eq!(w.now(), ("A", "a hand".into(), vec![77]));
        // with nothing before it, the lights go back to how they were
        let mut w = World::new();
        w.stage().recall("B", true);
        w.stage().release("B");
        assert_eq!(w.now(), ("", "hand".into(), vec![]));
        // holding the scene that's already playing keeps it
        w.stage().recall("A", false);
        w.stage().recall("A", true);
        w.stage().release("A");
        assert_eq!(w.now(), ("A", "a hand".into(), vec![77]));
        // a route you switched meanwhile stays as you left it
        w.stage().recall("B", true);
        w.show.routes[0].enabled = true;
        w.stage().release("B");
        assert_eq!(w.now().1, "a hand");
    }

    #[test]
    fn held_scenes_can_be_let_go_in_any_order() {
        let mut w = World::new();
        w.stage().recall("A", false);
        w.stage().recall("B", true);
        w.stage().recall("C", true);
        assert!(!w.stage().release("B"), "C is still held");
        assert_eq!(w.now(), ("C", "c hand".into(), vec![]));
        w.stage().release("C");
        assert_eq!(w.now(), ("A", "a hand".into(), vec![77]));
        assert!(w.returns.is_empty());
        w.stage().recall("B", true);
        w.stage().recall("C", true);
        w.stage().release("C");
        assert_eq!(w.now().0, "B");
        w.stage().release("B");
        assert_eq!(w.now(), ("A", "a hand".into(), vec![77]));
        // a scene picked to stay while B is held: letting go of B leaves it alone
        w.stage().recall("B", true);
        w.stage().recall("C", false);
        assert!(!w.stage().release("B"));
        assert_eq!(w.now(), ("C", "c hand".into(), vec![]));
    }

    #[test]
    fn stopping_a_scene_and_hand_set_presets() {
        let mut w = World::new();
        w.stage().recall("A", false);
        w.stage().recall("V", false);
        assert_eq!((w.now().0, w.now().2), ("A", vec![9]), "a preset leaves the scene playing");
        w.stage().release("V");
        assert_eq!((w.now().0, w.presets.len()), ("A", 0));
        w.stage().release("A");
        assert_eq!(w.now(), ("", "hand".into(), vec![]));
    }
}
