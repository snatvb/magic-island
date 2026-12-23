use super::*;

mod side;
mod world;

use side::{MODELS, Part};
use world::{Counts, MACHINES, World};

const HISTORIES: u64 = 8;
const WORKERS: u64 = 8;
const EVENTS: usize = 45;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % sides as u64) as usize
    }

    fn split(&mut self) -> Dice {
        self.roll(2);
        Dice(self.0 ^ 0x9e37_79b9_7f4a_7c15)
    }
}

fn play(seed: u64) -> Counts {
    let mut dice = Dice(seed * 7_919 + 1);
    let mut world = World::started(seed);
    for event in 0..EVENTS {
        world.now += 1_000;
        let who = dice.roll(MACHINES);
        let model = MODELS[dice.roll(MODELS.len())];
        match dice.roll(22) {
            0..=8 => world.edit(who, &mut dice),
            9 | 10 => {
                let online = world.sides[who].online;
                world.set_online(who, !online);
            }
            11 => {
                world.note(who, "restarts");
                let name = format!("{seed}-{who}-{event}");
                world.sides[who] = world.sides[who].restarted(&name);
                world.deliver_from_all();
            }
            12 => world.lose_the_file_for_a_second(who, &mut dice),
            13 => world.act(who, |side| {
                side.adds_a_model_without_a_price(model);
                format!("adds {model} without a price")
            }),
            14 => {
                world.note(who, "closes the window");
                world.sides[who].close();
            }
            15 => world.act(who, |side| {
                side.types(model, 0, "12x");
                advance_time(SECOND);
                format!("types a wrong price of {model}")
            }),
            16 | 17 => {
                let part = Part::ALL[dice.roll(2)];
                if world.sides[who].is_on(part) {
                    world.switch_off(who, part);
                } else {
                    world.switch_on(who, part, &mut dice);
                }
            }
            18 => world.type_while_another_edits(who, &mut dice),
            19 | 20 => world.take_prices(who, &mut dice),
            _ => world.remove_or_add_the_machines(who),
        }
    }
    world.finish(&mut dice);
    world.assert_the_last_edits_won_everywhere();
    world.counts
}

#[test]
fn the_last_edit_wins_on_three_machines_after_any_order_of_events() {
    let counts: Vec<Counts> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS)
            .map(|worker| {
                let seeds = (worker..HISTORIES).step_by(WORKERS as usize);
                scope.spawn(move || seeds.map(play).collect::<Vec<Counts>>())
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    let total = |count: fn(&Counts) -> usize| counts.iter().map(count).sum::<usize>();
    let histories = HISTORIES as usize;
    assert!(total(|counts| counts.edits) > histories * 5);
    assert!(total(|counts| counts.answers) > histories / 2);
    assert!(total(|counts| counts.taken) > histories / 2);
}
