//! What the battle screen has to show, as names and values. How it looks is in `data/ui`.

use crate::selection::{GROUPS, Selection};
use im_sim::{BuildingKind, BuildingView, PlayerId, QUEUE_LIMIT, Refusal, Snapshot, TICK_RATE, UnitKind};
use im_ui::View;

/// Something the player can order from a building.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Make(UnitKind),
    Place(BuildingKind),
}

/// What `kind` offers, in the order of its cards.
pub fn choices(kind: BuildingKind) -> Vec<Choice> {
    let units = kind.produces().iter().map(|k| Choice::Make(*k));
    let buildings: &[BuildingKind] =
        if kind == BuildingKind::Hq { &[BuildingKind::Refinery, BuildingKind::Factory] } else { &[] };
    units.chain(buildings.iter().map(|k| Choice::Place(*k))).collect()
}

impl Choice {
    /// The key for it. Only unique within a building: the HQ and the factory share T.
    pub fn key(self) -> &'static str {
        match self {
            Choice::Make(UnitKind::Rifleman) => "R",
            Choice::Make(UnitKind::Tank | UnitKind::Truck) => "T",
            Choice::Place(BuildingKind::Factory) => "V",
            Choice::Place(_) => "B",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Choice::Make(kind) => kind.name(),
            Choice::Place(kind) => kind.name(),
        }
    }

    /// Fuel and Command Points.
    fn cost(self) -> (i32, i32) {
        match self {
            Choice::Make(kind) => (kind.stats().cost, kind.stats().command),
            Choice::Place(kind) => (kind.cost().unwrap_or(0), 0),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Choice::Make(UnitKind::Rifleman) => {
                "Cheap and quick to train. Holds ground, but can't stand up to tanks alone."
            }
            Choice::Make(UnitKind::Tank) => "A heavy gun on tracks. Twice the damage against buildings.",
            Choice::Make(UnitKind::Truck) => "Hauls crude from the deposits by itself. Unarmed.",
            Choice::Place(BuildingKind::Refinery) => {
                "Turns crude into fuel twice as fast as the headquarters. Put it near a deposit."
            }
            Choice::Place(BuildingKind::Factory) => "A second line, for twice the riflemen and tanks.",
            Choice::Place(BuildingKind::Hq) => "",
        }
    }

    /// Why `player` can't have it from `b` right now, if they can't.
    pub fn refusal(self, cur: &Snapshot, player: PlayerId, b: &BuildingView) -> Option<String> {
        let (fuel, command) = self.cost();
        let player = player as usize;
        if b.built < 1.0 {
            Some("Still being built".into())
        } else if cur.fuel[player] < fuel {
            Some(format!("{} fuel short", fuel - cur.fuel[player]))
        } else if cur.command[player] < command {
            Some(format!("{} command short", command - cur.command[player]))
        } else if matches!(self, Choice::Make(_)) && b.queue.len() >= QUEUE_LIMIT {
            Some("The line is full".into())
        } else {
            None
        }
    }

    fn view(self, refusal: Option<String>) -> View {
        let (fuel, command) = self.cost();
        let (ticks, supply) = match self {
            Choice::Make(kind) => (kind.stats().build_ticks, kind.stats().supply),
            Choice::Place(kind) => (kind.build_ticks(), 0),
        };
        View::default()
            .text("id", self.key())
            .text("name", self.name())
            .text("art", art(self.name()))
            .text("key", self.key())
            .text("cost", fuel)
            .text("card_command", if command > 0 { command.to_string() } else { String::new() })
            .text("card_supply", if supply > 0 { supply.to_string() } else { String::new() })
            .text("seconds", ticks / TICK_RATE)
            .text("about", self.about())
            .text("state", if refusal.is_some() { "card-off" } else { "" })
            .text("refusal", refusal.unwrap_or_default())
    }
}

/// The picture of something called `name`.
fn art(name: &str) -> String {
    name.to_lowercase()
}

/// `1 tank`, `3 tanks`, `4 riflemen`.
fn count(kind: UnitKind, n: usize) -> String {
    let name = match (kind, n) {
        (UnitKind::Rifleman, 1) => "rifleman",
        (UnitKind::Rifleman, _) => "riflemen",
        (UnitKind::Tank, 1) => "tank",
        (UnitKind::Tank, _) => "tanks",
        (UnitKind::Truck, 1) => "truck",
        (UnitKind::Truck, _) => "trucks",
    };
    format!("{n} {name}")
}

/// Everything the battle screen depends on.
pub struct Status<'a> {
    pub cur: &'a Snapshot,
    pub player: PlayerId,
    pub selection: &'a Selection,
    /// The building being placed, and what is wrong with where it would go.
    pub placing: Option<(BuildingKind, Option<Refusal>)>,
    /// The next click attack-moves.
    pub attack_armed: bool,
    pub warning: Option<&'a str>,
}

impl Status<'_> {
    /// The first selected building.
    pub fn building(&self) -> Option<&BuildingView> {
        self.cur.buildings.iter().find(|b| self.selection.contains(b.entity))
    }

    pub fn view(&self) -> View {
        let (cur, me) = (self.cur, self.player as usize);
        let own = cur.buildings.iter().filter(|b| b.owner == self.player);
        let full = cur.supply[me] >= cur.supply_cap[me];
        let hint = match self.placing {
            Some((_, Some(refusal))) => (refusal.reason().to_string(), "Right-click to give up"),
            Some((kind, None)) => (format!("Place the {}", kind.name().to_lowercase()), "Hold Shift to place more"),
            None if self.attack_armed => {
                ("Attack-move".to_string(), "Click where to go. They fight whatever they meet")
            }
            None => (String::new(), ""),
        };
        let view = View::default()
            .text("fuel", cur.fuel[me])
            .text("crude", own.map(|b| b.crude).sum::<i32>())
            .text("command", cur.command[me])
            .text("supply", cur.supply[me])
            .text("cap", cur.supply_cap[me])
            .text("supply_state", if full { "sulphur" } else { "" })
            .text("alert", self.warning.unwrap_or(""))
            .text("hint", hint.0)
            .text("hint_more", hint.1)
            .list("groups", (1..=GROUPS).filter_map(|g| self.group(g % GROUPS)));
        match self.building() {
            Some(b) => view.with(self.works(b)),
            None => view.with(self.squad()),
        }
    }

    fn kinds(&self, units: &[im_ecs::Entity]) -> Vec<(UnitKind, usize)> {
        let mut out: Vec<(UnitKind, usize)> = Vec::new();
        for u in self.cur.units.iter().filter(|u| units.binary_search(&u.entity).is_ok()) {
            match out.iter_mut().find(|(k, _)| *k == u.kind) {
                Some((_, n)) => *n += 1,
                None => out.push((u.kind, 1)),
            }
        }
        out.sort_by_key(|(k, _)| UnitKind::ALL.iter().position(|a| a == k));
        out
    }

    fn group(&self, g: usize) -> Option<View> {
        let kinds = self.kinds(self.selection.group(g));
        let label = match kinds[..] {
            // A group can also be a building.
            [] if self.selection.group(g).is_empty() => return None,
            [] => "building".to_string(),
            [(kind, n)] => count(kind, n),
            _ => format!("{} units", kinds.iter().map(|(_, n)| n).sum::<usize>()),
        };
        Some(View::default().text("id", g).text("label", label))
    }

    /// The panel for a building: what it makes and what is on its line.
    fn works(&self, b: &BuildingView) -> View {
        let health = b.kind.health();
        // A site is only as strong as what is standing.
        let standing = b.kind.health_when((b.built * b.kind.build_ticks() as f32) as u32);
        let left = (b.health * standing as f32).ceil() as i32;
        let subtitle = if b.built < 1.0 {
            format!("Going up: {}%", (b.built * 100.0) as i32)
        } else {
            format!("{left} of {health}")
        };
        let choices = choices(b.kind);
        let mut view = View::default()
            .flag("panel", true)
            .text("title", b.kind.name())
            .text("title_size", title_size(b.kind.name()))
            .text("subtitle", subtitle)
            .text("tally", tally(left as f32 / health as f32))
            .text("cards_size", if choices.len() > 2 { "narrow" } else { "" });
        if b.built < 1.0 {
            return view;
        }
        view = view.list("cards", choices.iter().map(|c| c.view(c.refusal(self.cur, self.player, b))));
        if b.kind.refine_ticks().is_some() {
            view = view.text("refining", b.crude).flag("refinery", choices.is_empty());
        }
        if b.kind.produces().is_empty() {
            return view;
        }
        let next = b.queue.first().map(|q| {
            let left = q.kind.stats().build_ticks as f32 * (1.0 - b.progress);
            // Finished, but with no supply to come out into.
            if b.progress >= 1.0 { "Supply full".into() } else { format!("{} s", (left / TICK_RATE as f32).ceil()) }
        });
        view.flag("line", true).text("next", next.unwrap_or_default()).list(
            "queue",
            b.queue.iter().enumerate().map(|(i, q)| {
                View::default()
                    .text("id", q.number)
                    .text("name", q.kind.name())
                    .text("art", art(q.kind.name()))
                    .text("place", if i == 0 { "crate-first" } else { "" })
            }),
        )
    }

    /// The panel for units: how many of each, and what they can be told.
    fn squad(&self) -> View {
        let kinds = self.kinds(self.selection.units());
        let total: usize = kinds.iter().map(|(_, n)| n).sum();
        let (Some(&(kind, _)), true) = (kinds.first(), total > 0) else { return View::default() };
        let chosen = self.cur.units.iter().filter(|u| self.selection.contains(u.entity));
        let health = chosen.map(|u| u.health).sum::<f32>() / total as f32;
        let subtitle = if total == 1 {
            let full = kind.stats().health;
            format!("{} of {full}", (health * full as f32).ceil() as i32)
        } else {
            format!("{}% fit", (health * 100.0).ceil() as i32)
        };
        let title = match kinds[..] {
            [(kind, 1)] => kind.name().to_string(),
            _ => format!("{total} units"),
        };
        View::default()
            .flag("panel", true)
            .flag("squad", true)
            .flag("unarmed", !kinds.iter().any(|(k, _)| k.armed()))
            .text("title_size", title_size(&title))
            .text("title", title)
            .text("subtitle", subtitle)
            .text("tally", tally(health))
            .list(
                "troops",
                kinds.iter().map(|(kind, n)| {
                    let name = count(*kind, *n);
                    let name = name.split_once(' ').map_or("", |(_, name)| name);
                    View::default()
                        .text("id", kind.name())
                        .text("name", name[..1].to_uppercase() + &name[1..])
                        .text("count", n)
                        .text("art", art(kind.name()))
                }),
            )
    }
}

/// The letters that fit a title on its plate.
fn title_size(title: &str) -> &'static str {
    if title.len() > 8 { "title-long" } else { "title" }
}

/// Blocks out of fifteen, for the "tally" painter. Anything alive has at least one.
fn tally(share: f32) -> u32 {
    (share.clamp(0.0, 1.0) * 15.0).ceil() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_ecs::Entity;
    use im_sim::{Queued, UnitView};
    use im_ui::Value;

    fn unit(i: u32, kind: UnitKind) -> UnitView {
        let entity = Entity::from_parts(i, 0);
        UnitView { entity, position: [0.0; 3], kind, size: 1.0, owner: 0, health: 0.5, cargo: 0 }
    }

    fn factory() -> BuildingView {
        BuildingView {
            entity: Entity::from_parts(90, 0),
            kind: BuildingKind::Factory,
            owner: 0,
            centre: [0.0; 3],
            size: 8.0,
            queue: Vec::new(),
            progress: 0.0,
            built: 1.0,
            rally: [0.0; 3],
            faces_east: true,
            crude: 0,
            health: 1.0,
        }
    }

    fn show(cur: &Snapshot, chosen: &[u32], group: Option<usize>) -> View {
        let mut selection = Selection::default();
        selection.select(chosen.iter().map(|i| Entity::from_parts(*i, 0)), false);
        if let Some(g) = group {
            selection.assign_group(g);
        }
        Status { cur, player: 0, selection: &selection, placing: None, attack_armed: false, warning: None }.view()
    }

    fn text(view: &View, name: &str) -> String {
        match view.get(name) {
            Some(Value::Text(t)) => t.clone(),
            other => panic!("{name} is {other:?}"),
        }
    }

    fn list(view: &View, name: &str) -> Vec<View> {
        match view.get(name) {
            Some(Value::List(l)) => l.clone(),
            other => panic!("{name} is {other:?}"),
        }
    }

    #[test]
    fn a_factory_shows_what_it_can_make_and_why_not() {
        let mut b = factory();
        b.queue = vec![Queued { number: 4, kind: UnitKind::Tank }, Queued { number: 6, kind: UnitKind::Rifleman }];
        b.progress = 0.5;
        let cur = Snapshot { buildings: vec![b], fuel: [160, 0], command: [15, 0], ..Snapshot::default() };
        let view = show(&cur, &[90], None);
        let refusals: Vec<String> = list(&view, "cards").iter().map(|c| text(c, "refusal")).collect();
        assert_eq!(refusals, ["", "5 command short"]);
        assert_eq!(text(&view, "next"), "6 s");
        let numbers: Vec<String> = list(&view, "queue").iter().map(|c| text(c, "id")).collect();
        assert_eq!(numbers, ["4", "6"], "a crate cancels by its own number, not its place");
        assert_eq!(text(&view, "subtitle"), "1500 of 1500");
    }

    #[test]
    fn a_building_site_offers_nothing_yet() {
        let b = BuildingView { built: 0.5, health: 1.0, ..factory() };
        let view = show(&Snapshot { buildings: vec![b], ..Snapshot::default() }, &[90], None);
        assert!(view.get("cards").is_none() && view.get("line").is_none());
        assert_eq!(text(&view, "subtitle"), "Going up: 50%");
        assert_eq!(text(&view, "tally"), "9", "a tenth to start with, and half of the rest");
    }

    #[test]
    fn units_are_counted_by_kind_in_the_panel_and_in_groups() {
        use UnitKind::{Rifleman, Tank};
        let units = vec![unit(1, Tank), unit(2, Rifleman), unit(3, Tank)];
        let cur = Snapshot { units, ..Snapshot::default() };
        let view = show(&cur, &[1, 2, 3], Some(1));
        assert_eq!((text(&view, "title"), text(&view, "subtitle")), ("3 units".into(), "50% fit".into()));
        let troops: Vec<String> =
            list(&view, "troops").iter().map(|t| text(t, "count") + " " + &text(t, "name")).collect();
        assert_eq!(troops, ["1 Rifleman", "2 Tanks"]);
        assert_eq!(text(&list(&view, "groups")[0], "label"), "3 units");
        assert_eq!(text(&show(&cur, &[1], None), "subtitle"), "200 of 400");
        assert!(show(&cur, &[], None).get("panel").is_none());
    }

    #[test]
    fn keys_are_unique_within_each_building() {
        for kind in [BuildingKind::Hq, BuildingKind::Refinery, BuildingKind::Factory] {
            let mut keys: Vec<_> = choices(kind).iter().map(|c| c.key()).collect();
            let all = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), all, "{kind:?}");
        }
    }
}
