use super::side::*;
use super::*;
use std::collections::BTreeSet;

pub(super) const MACHINES: usize = 3;
const NAMES: [&str; MACHINES] = ["m0", "m1", "m2"];
const ROUNDS_TO_SETTLE: usize = 30;

#[derive(Default)]
pub(super) struct Counts {
    pub edits: usize,
    pub answers: usize,
    pub taken: usize,
}

pub(super) struct World {
    pub sides: Vec<Side>,
    pub now: i64,
    pub counts: Counts,
    last: Values,
    log: Vec<String>,
}

fn others(who: usize) -> impl Iterator<Item = usize> {
    (0..MACHINES).filter(move |one| *one != who)
}

pub(super) fn another(who: usize, dice: &mut Dice) -> usize {
    (who + 1 + dice.roll(MACHINES - 1)) % MACHINES
}

impl World {
    pub(super) fn started(seed: u64) -> World {
        let sides = (0..MACHINES).map(|who| {
            let connect: Vec<String> = others(who).map(|one| format!("{:?}", NAMES[one])).collect();
            let text = format!(
                "[sync]\nname = {:?}\nconnect = [{}]\nshare_settings = true\nshare_prices = true\n",
                NAMES[who],
                connect.join(", ")
            );
            Side::started(&format!("{seed}-{who}"), &text, SharedBook::default())
        });
        let mut world = World {
            sides: sides.collect(),
            now: NOON,
            counts: Counts::default(),
            last: Values::new(),
            log: vec![format!("history {seed}")],
        };
        world.deliver_from_all();
        world
    }

    pub(super) fn story(&self) -> String {
        self.log.join("\n")
    }

    pub(super) fn note(&mut self, who: usize, what: &str) {
        self.log
            .push(format!("{}: {} {what}", self.now, NAMES[who]));
    }

    fn refresh_copies(&self) {
        for (who, side) in self.sides.iter().enumerate() {
            let own = side.rig.panel.price_settings();
            let linked = others(who).filter(|one| side.online && self.sides[*one].online);
            let copies = linked.map(|one| {
                let theirs = self.sides[one].rig.panel.price_settings();
                MachineCopy {
                    name: NAMES[one].to_string(),
                    differing_prices: own.count_differences(&theirs),
                    prices: Some(theirs),
                    shared: self.sides[one].news.clone(),
                }
            });
            *side.rig.sync.share.copies.borrow_mut() = copies.collect();
        }
    }

    pub(super) fn deliver(&mut self, mut told: BTreeSet<usize>) {
        for _ in 0..ROUNDS_TO_SETTLE {
            self.refresh_copies();
            self.now += 1;
            let online: Vec<bool> = self.sides.iter().map(|side| side.online).collect();
            let mut tell = BTreeSet::new();
            for (who, side) in self.sides.iter_mut().enumerate() {
                if side.online && told.iter().any(|one| *one != who && online[*one]) {
                    side.rig.sync.share.has_news.set(true);
                }
                if side.second(self.now) {
                    tell.insert(who);
                }
            }
            if tell.is_empty() {
                return self.refresh_copies();
            }
            told = tell;
        }
        panic!("never settles\n{}", self.story());
    }

    pub(super) fn deliver_from_all(&mut self) {
        self.deliver((0..MACHINES).collect());
    }

    pub(super) fn set_online(&mut self, who: usize, online: bool) {
        self.note(who, if online { "is online" } else { "is offline" });
        self.sides[who].online = online;
        self.refresh_copies();
        if online {
            self.deliver_from_all();
        }
    }

    fn remember_edits(&mut self, who: usize, what: &str, before: &Values) {
        let after = self.sides[who].values();
        for key in differing(before, &after) {
            self.note(who, &format!("{what}: {key} = {}", get(&after, &key)));
            let part = Part::of(&key) as usize;
            if !self.sides[who].when_switched_off.contains_key(&part) {
                self.counts.edits += 1;
                self.last.insert(key.clone(), get(&after, &key).to_string());
            }
        }
    }

    pub(super) fn act(&mut self, who: usize, act: impl FnOnce(&Side) -> String) {
        self.sides[who].reopen();
        let before = self.sides[who].values();
        let what = act(&self.sides[who]);
        self.remember_edits(who, &what, &before);
        let has_told = self.sides[who].second(self.now);
        self.deliver(has_told.then_some(who).into_iter().collect());
    }

    pub(super) fn edit(&mut self, who: usize, dice: &mut Dice) {
        let mut own = dice.split();
        self.act(who, |side| side.edit(&mut own));
    }

    pub(super) fn lose_the_file_for_a_second(&mut self, who: usize, dice: &mut Dice) {
        let (text, path) = (self.sides[who].file(), self.sides[who].rig.path.clone());
        if dice.roll(2) == 0 {
            self.note(who, "cannot write its file");
            std::fs::write(&path, "half = ").unwrap();
        } else {
            self.note(who, "has no file");
            std::fs::remove_file(&path).unwrap();
        }
        let other = another(who, dice);
        self.sides[other].reopen();
        let before = self.sides[other].values();
        let what = self.sides[other].edit(&mut dice.split());
        self.remember_edits(other, &what, &before);
        let has_told = self.sides[other].second(self.now);
        self.refresh_copies();
        let both_online = self.sides[who].online && self.sides[other].online;
        self.sides[who]
            .rig
            .sync
            .share
            .has_news
            .set(has_told && both_online);
        self.sides[who].second(self.now);
        std::fs::write(&path, text).unwrap();
        self.deliver(has_told.then_some(other).into_iter().collect());
    }

    pub(super) fn type_while_another_edits(&mut self, who: usize, dice: &mut Dice) {
        self.sides[who].reopen();
        let is_shared = self.sides[who].online && self.sides[who].is_on(Part::Prices);
        if !is_shared || self.sides[who].row("a").is_none() {
            return;
        }
        let text = format!("{}.75", dice.roll(90));
        self.note(who, &format!("is typing {text} for a"));
        self.sides[who].types("a", 0, &text);
        self.now += 1;
        let other = another(who, dice);
        self.edit(other, dice);
        self.now += 1;
        advance_time(SECOND);
        self.deliver(BTreeSet::new());
        if !self.sides[who].has_an_error("a") {
            let after = self.sides[who].values();
            let typed = get(&after, "prices/a").to_string();
            assert!(typed.contains(&text), "{typed}\n{}", self.story());
            self.last.insert("prices/a".to_string(), typed);
        }
    }

    pub(super) fn switch_off(&mut self, who: usize, part: Part) {
        self.note(who, &format!("switches part {} off", part as usize));
        self.sides[who].reopen();
        self.sides[who].toggle(part, false);
        self.sides[who].second(self.now);
        let values = self.sides[who].values();
        self.sides[who]
            .when_switched_off
            .insert(part as usize, values);
        self.deliver(BTreeSet::from([who]));
    }

    pub(super) fn switch_on(&mut self, who: usize, part: Part, dice: &mut Dice) {
        self.note(who, &format!("switches part {} on", part as usize));
        self.sides[who].reopen();
        self.refresh_copies();
        self.sides[who].rig.sync.share.now.set(self.now);
        self.sides[who].toggle(part, true);
        if self.sides[who].rig.asks() {
            self.answer(who, part, dice);
        } else {
            self.switched_on_silently(who, part);
        }
    }

    fn switched_on_silently(&mut self, who: usize, part: Part) {
        assert!(self.sides[who].is_on(part));
        let off = &mut self.sides[who].when_switched_off;
        let before = off.remove(&(part as usize)).unwrap();
        let after = self.sides[who].values();
        let untouched = values(&Settings::default());
        for key in differing(&before, &after) {
            if Part::of(&key) != part {
                continue;
            }
            if get(&after, &key) == get(&untouched, &key) {
                self.last.remove(&key);
            } else {
                self.last.insert(key.clone(), get(&after, &key).to_string());
            }
        }
        self.sides[who].second(self.now);
        self.deliver_from_all();
    }

    fn answer(&mut self, who: usize, part: Part, dice: &mut Dice) {
        if dice.roll(2) == 0 {
            self.now += 10;
            let other = another(who, dice);
            self.edit(other, dice);
        }
        if dice.roll(6) == 0 {
            self.note(who, "cancels");
            return self.sides[who].rig.state().invoke_share_cancelled();
        }
        self.now += 10;
        let options = self.sides[who].rig.question().2;
        let chosen = dice.roll(options.len());
        self.note(who, &format!("chooses {}", options[chosen]));
        let pattern = self.pattern(who, part, chosen, &options[chosen]);
        self.sides[who].rig.sync.share.now.set(self.now);
        self.sides[who]
            .rig
            .state()
            .invoke_share_answered(chosen as i32);
        self.counts.answers += 1;
        assert!(self.sides[who].is_on(part));
        self.sides[who].when_switched_off.remove(&(part as usize));
        self.sides[who].second(self.now);
        if let Some(pattern) = pattern {
            self.assert_same_part(who, part, &pattern);
        }
        self.remember_choice(who, part, self.now);
        self.deliver(BTreeSet::from([who]));
    }

    fn remember_choice(&mut self, who: usize, part: Part, chosen_at: i64) {
        let after = self.sides[who].values();
        let book = self.sides[who].rig.sync.share.book.borrow().entries(BOTH);
        for (key, entry) in book {
            let is_followed = self.last.contains_key(&key) || after.contains_key(&key);
            if entry.at >= chosen_at && is_followed && Part::of(&key) == part {
                let value = get(&after, &key).to_string();
                self.last.insert(key, value);
            }
        }
    }

    fn pattern(&self, who: usize, part: Part, chosen: usize, name: &str) -> Option<Values> {
        if chosen == 0 {
            return Some(self.sides[who].values());
        }
        let index = NAMES.iter().position(|one| *one == name).unwrap();
        let is_known =
            self.sides[index].online && (part == Part::Prices || self.sides[index].is_on(part));
        is_known.then(|| self.sides[index].values())
    }

    fn assert_same_part(&self, who: usize, part: Part, pattern: &Values) {
        let after = self.sides[who].values();
        for key in differing(pattern, &after) {
            assert!(
                Part::of(&key) != part,
                "{key} is {} instead of {}\n{}",
                get(&after, &key),
                get(pattern, &key),
                self.story()
            );
        }
    }

    pub(super) fn take_prices(&mut self, who: usize, dice: &mut Dice) {
        let other = another(who, dice);
        self.sides[who].reopen();
        self.refresh_copies();
        let state = self.sides[who].rig.state();
        state.invoke_prices_wanted(NAMES[other].into());
        if !self.sides[who].rig.asks() {
            return;
        }
        if dice.roll(2) == 0 {
            self.now += 10;
            self.edit(other, dice);
        }
        self.now += 10;
        let theirs = self.sides[other].values();
        self.sides[who].rig.sync.share.now.set(self.now);
        self.counts.taken += 1;
        let taken_at = self.now;
        self.act(who, |side| {
            side.rig.state().invoke_share_answered(0);
            format!("takes the prices of {}", NAMES[other])
        });
        self.assert_same_part(who, Part::Prices, &theirs);
        self.remember_choice(who, Part::Prices, taken_at);
    }

    pub(super) fn remove_or_add_the_machines(&mut self, who: usize) {
        self.sides[who].reopen();
        let hosts = self.sides[who].rig.panel.settings.borrow().sync.machines();
        let state = self.sides[who].rig.state();
        if hosts.is_empty() {
            for one in others(who) {
                state.invoke_add_machine(NAMES[one].into());
            }
            self.set_online(who, true);
        } else {
            for host in hosts {
                state.invoke_machine_removed(host.as_str().into());
            }
            self.set_online(who, false);
            self.deliver(BTreeSet::new());
        }
    }

    pub(super) fn finish(&mut self, dice: &mut Dice) {
        for who in 0..MACHINES {
            self.sides[who].close();
            self.now += 1_000;
            self.set_online(who, true);
        }
        for who in 0..MACHINES {
            for part in Part::ALL {
                while !self.sides[who].is_on(part) {
                    self.now += 1_000;
                    self.switch_on(who, part, dice);
                }
            }
        }
    }

    pub(super) fn assert_the_last_edits_won_everywhere(&mut self) {
        let story = self.story();
        let all: Vec<Values> = self.sides.iter().map(Side::values).collect();
        for other in &all[1..] {
            assert_eq!(&all[0], other, "the machines differ\n{story}");
        }
        for (key, expected) in &self.last {
            assert_eq!(get(&all[0], key), expected, "{key} is lost\n{story}");
        }
        let told = self.sides[0].news.entries.clone();
        self.now += 5_000;
        self.deliver_from_all();
        assert_eq!(told, self.sides[0].news.entries, "still changing\n{story}");
    }
}
