//! Keeps screens from frame to frame: layout, motion, the pointer and tooltips.

use crate::art::Art;
use crate::canvas::{Brush, Canvas, area, offset};
use crate::color::Color;
use crate::sheet::{Align, Fit, Len, Node, Run, Shape, Sheet, Style};
use crate::spring::Spring;
use crate::view::{Scope, Value, View};
use anyhow::{Context, Result};
use glam::{Affine2, Vec2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use taffy::prelude as tf;

/// How long the pointer rests on something before its tooltip opens, seconds.
const TIP_WAIT: f32 = 0.35;
/// How long the pointer may be off a tooltip on its way back to it.
const TIP_REST: f32 = 0.2;
/// Between a tooltip and what it is about, units.
const TIP_GAP: f32 = 28.0;
/// How often sheets are checked for edits, seconds.
const CHECK_EVERY: f32 = 0.5;

/// What the player clicked: the `act` of a node, and the `id` it stood for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub name: String,
    pub id: String,
    /// It was disabled, so nothing should happen but a "no".
    pub refused: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub size: Vec2,
}

/// A node as it stands on the screen now.
#[derive(Clone, Debug)]
struct Item {
    /// The same from one layout to the next.
    key: u64,
    style: Style,
    text: String,
    image: String,
    act: Option<Action>,
    /// As `sheet/tooltip`, with what it can show.
    tip: Option<(String, View)>,
    paint: Option<(String, String)>,
    /// Within its parent.
    rect: Rect,
    children: Vec<usize>,
}

/// A laid-out tree; the first item is its root.
#[derive(Default)]
struct Layer {
    /// `sheet/screen`.
    name: String,
    view: View,
    size: Vec2,
    items: Vec<Item>,
}

struct Tip {
    owner: u64,
    /// `sheet/tooltip`.
    name: String,
    layer: Layer,
}

/// Something that has gone from its layer and is on its way out.
struct Leaving {
    items: Vec<Item>,
    from: Affine2,
    here: Spring,
}

struct Motion {
    /// 0 when it has just appeared, 1 when it has arrived.
    here: Spring,
    hot: Spring,
    press: Spring,
    place: Option<[Spring; 4]>,
    /// Its parent's place when last painted, and its own corners, units.
    parent: Affine2,
    bounds: (Vec2, Vec2),
    seen: bool,
}

/// Something the pointer can land on, as last painted. It stands on its own,
/// because the layout may have changed since.
struct Hit {
    /// From pixels to units from its top left corner.
    into: Affine2,
    outline: Vec<Vec2>,
    size: Vec2,
    clip: [f32; 4],
    /// Screens come first, then open tooltips.
    layer: usize,
    paint: Option<String>,
    /// The nearest things around it that act and that have a tooltip, and which.
    act: Option<(u64, Action)>,
    tip: Option<(u64, String)>,
}

struct Loaded {
    path: PathBuf,
    sheet: Sheet,
    changed: Option<SystemTime>,
}

pub struct Ui {
    pub art: Art,
    sheets: HashMap<String, Loaded>,
    layers: Vec<Layer>,
    tips: Vec<Tip>,
    leaving: Vec<Leaving>,
    motion: HashMap<u64, Motion>,
    hits: Vec<Hit>,
    /// Pixels per unit.
    scale: f32,
    pointer: Option<Vec2>,
    pressed: Option<u64>,
    /// What the pointer is resting on, and for how long.
    resting: Option<(u64, f32)>,
    /// How long it has been off the open tooltips.
    away: f32,
    since_check: f32,
}

impl Ui {
    /// Loads every sheet, picture and font under `dir`.
    pub fn load(dir: &Path) -> Result<Ui> {
        let mut sheets = HashMap::new();
        for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "ron")
                && let Some(name) = path.file_stem().and_then(|n| n.to_str())
            {
                let name = name.to_owned();
                sheets.insert(name, read(&path)?);
            }
        }
        Ok(Ui::with(Art::load(dir)?, sheets))
    }

    fn with(art: Art, sheets: HashMap<String, Loaded>) -> Ui {
        Ui {
            art,
            sheets,
            layers: Vec::new(),
            tips: Vec::new(),
            leaving: Vec::new(),
            motion: HashMap::new(),
            hits: Vec::new(),
            scale: 1.0,
            pointer: None,
            pressed: None,
            resting: None,
            away: 0.0,
            since_check: 0.0,
        }
    }

    /// Shows `screens` (each `sheet/screen` with what is on it, the topmost
    /// last) in a window of `size` pixels, `dt` seconds after the last frame.
    pub fn frame(&mut self, screens: &[(&str, View)], size: Vec2, dt: f32) {
        self.reload(dt);
        self.scale = (size.x / 1920.0).min(size.y / 1080.0).max(0.1);
        let room = size / self.scale;

        let mut old: Vec<Layer> = std::mem::take(&mut self.layers);
        for (name, view) in screens {
            let before = old.iter().position(|l| l.name == *name).map(|i| old.remove(i));
            let layer = match before {
                Some(l) if l.view == *view && l.size == room => l,
                before => {
                    let key = mix(1, name);
                    let new = self.lay_out(name, |s| &s.screens, view, room, key, true);
                    if let Some(before) = before {
                        self.see_off(&before, &new);
                    }
                    new
                }
            };
            self.layers.push(layer);
        }
        for gone in &old {
            self.see_off(gone, &Layer::default());
        }
        self.update_tips(dt);
        self.move_on(dt);
    }

    /// Paints what [`Ui::frame`] set up. `paint` draws the nodes that ask for
    /// it: their `paint` and `arg`, their size, and a canvas whose origin is
    /// their top left corner, in units.
    pub fn paint(&mut self, canvas: &mut Canvas, mut paint: impl FnMut(&str, &str, Vec2, &mut Canvas, &Art)) {
        self.hits.clear();
        let base = canvas.transform;
        let units = base * Affine2::from_scale(Vec2::splat(self.scale));
        let mut brush = Painter {
            art: &self.art,
            motion: &mut self.motion,
            hits: &mut self.hits,
            canvas,
            paint: &mut paint,
            units,
        };
        let screens = self.layers.iter().enumerate();
        for (i, layer) in screens {
            brush.item(&layer.items, 0, Affine2::IDENTITY, &Around { layer: Some(i), ..Around::default() });
        }
        for gone in &self.leaving {
            let around = Around { here: Some(gone.here.at), ..Around::default() };
            brush.item(&gone.items, 0, gone.from, &around);
        }
        for (i, tip) in self.tips.iter().enumerate() {
            let around = Around { layer: Some(self.layers.len() + i), ..Around::default() };
            brush.item(&tip.layer.items, 0, Affine2::IDENTITY, &around);
        }
        canvas.transform = base;
    }

    /// Where the pointer is, in pixels, if it is in the window.
    pub fn point(&mut self, at: Option<Vec2>) {
        self.pointer = at;
    }

    fn under(&self, at: Vec2) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| {
            let [l, t, r, b] = h.clip;
            at.x >= l && at.x < r && at.y >= t && at.y < b && inside(&h.outline, h.into.transform_point2(at))
        })
    }

    /// Whether the UI is in front of the map at this pixel.
    pub fn covers(&self, at: Vec2) -> bool {
        self.under(at).is_some()
    }

    /// The button went down at this pixel. Whether that is the UI's business.
    pub fn press(&mut self, at: Vec2) -> bool {
        self.pressed = self.under(at).and_then(|h| Some(h.act.as_ref()?.0));
        self.covers(at)
    }

    /// It came up again: a click, if it is still on what it went down on.
    pub fn release(&mut self, at: Vec2) -> Option<Action> {
        let pressed = self.pressed.take()?;
        let (key, action) = self.under(at)?.act.as_ref()?;
        (*key == pressed).then(|| action.clone())
    }

    /// Where this pixel falls on the node with this `paint`, as shares of its
    /// width and height, and whether nothing is in front of it there.
    pub fn on(&self, paint: &str, at: Vec2) -> Option<(Vec2, bool)> {
        let hit = self.hits.iter().rev().find(|h| h.paint.as_deref() == Some(paint))?;
        let front = self.under(at).is_some_and(|h| std::ptr::eq(h, hit));
        Some((hit.into.transform_point2(at) / hit.size, front))
    }

    /// Reads again any sheet that was edited. A broken one is reported and the old one kept.
    fn reload(&mut self, dt: f32) {
        self.since_check += dt;
        if self.since_check < CHECK_EVERY {
            return;
        }
        self.since_check = 0.0;
        for (name, loaded) in &mut self.sheets {
            let changed = std::fs::metadata(&loaded.path).and_then(|m| m.modified()).ok();
            if changed.is_none() || changed == loaded.changed {
                continue;
            }
            loaded.changed = changed;
            match read(&loaded.path) {
                Ok(new) => {
                    log::info!("reloaded the {name} UI");
                    *loaded = new;
                    // No view equals this size, so everything is laid out again.
                    self.layers.iter_mut().for_each(|l| l.size = Vec2::ZERO);
                    self.tips.clear();
                }
                Err(e) => log::error!("{e:#}"),
            }
        }
    }

    fn lay_out(
        &self,
        name: &str,
        which: impl Fn(&Sheet) -> &HashMap<String, Node>,
        view: &View,
        room: Vec2,
        key: u64,
        whole: bool,
    ) -> Layer {
        let mut layer = Layer { name: name.to_owned(), view: view.clone(), size: room, items: Vec::new() };
        let (file, part) = name.split_once('/').unwrap_or((name, ""));
        let found = self.sheets.get(file).and_then(|l| Some((&l.sheet, which(&l.sheet).get(part)?)));
        let Some((sheet, root)) = found else {
            log::error!("there is no UI called {name}");
            return layer;
        };
        let scope = Scope { view, around: None };
        grow(&mut layer.items, (file, sheet), root, &scope, key, &Style::default());
        if whole && let Some(root) = layer.items.first_mut() {
            root.style.width = Some(Len::Units(room.x));
            root.style.height = Some(Len::Units(room.y));
        }
        arrange(&mut layer.items, &self.art, room);
        layer
    }

    /// Sends off what is in `old` but no longer in `new`.
    fn see_off(&mut self, old: &Layer, new: &Layer) {
        let still: std::collections::HashSet<u64> = new.items.iter().map(|i| i.key).collect();
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            let Some(item) = old.items.get(i) else { continue };
            if still.contains(&item.key) {
                stack.extend(&item.children);
            } else if let Some(m) = self.motion.get(&item.key) {
                let mut items = Vec::new();
                take(&old.items, i, &mut items);
                // Leave from where it was drawn, wherever it was sliding to.
                if let Some(place) = &m.place {
                    items[0].rect = settled(place);
                }
                self.leaving.push(Leaving { items, from: m.parent, here: m.here });
            }
        }
    }

    fn update_tips(&mut self, dt: f32) {
        let screens = self.layers.len();
        let hit = self.pointer.and_then(|p| self.under(p));
        // How many of the open tooltips the pointer keeps open.
        let mut keep = hit.map_or(0, |h| (h.layer + 1).saturating_sub(screens));
        let about = hit.and_then(|h| h.tip.clone());
        let mut open = None;
        if let Some((key, name)) = about {
            if self.tips.get(keep).is_some_and(|t| t.owner == key) {
                keep += 1;
                self.resting = None;
            } else {
                let rested = match self.resting {
                    Some((before, t)) if before == key => t + dt,
                    _ => 0.0,
                };
                self.resting = Some((key, rested));
                // Someone reading tooltips is not kept waiting for the next one.
                let wait = if self.tips.is_empty() { TIP_WAIT } else { TIP_WAIT / 3.0 };
                if rested >= wait {
                    open = Some((key, name));
                }
            }
        } else {
            self.resting = None;
        }
        self.away = if self.tips.len() > keep { self.away + dt } else { 0.0 };
        if open.is_some() || self.away > TIP_REST {
            self.close_tips(keep);
        }
        if let Some((owner, name)) = open {
            self.tips.push(Tip { owner, name, layer: Layer::default() });
            self.resting = None;
        }

        // Each follows what it is about, and goes when that does.
        for i in 0..self.tips.len() {
            let Tip { owner, name, .. } = &self.tips[i];
            let (owner, name) = (*owner, name.clone());
            let below = self.layers.iter().chain(self.tips[..i].iter().map(|t| &t.layer));
            let about = below.flat_map(|l| &l.items).find(|item| item.key == owner);
            let view = about.and_then(|a| a.tip.as_ref()).map(|(_, view)| view.clone());
            let (Some(view), Some(m)) = (view, self.motion.get(&owner)) else {
                self.close_tips(i);
                break;
            };
            let (min, max) = m.bounds;
            let room = self.layers.first().map_or(Vec2::ZERO, |l| l.size);
            let old = &self.tips[i].layer;
            if old.view != view || old.size != room {
                let new = self.lay_out(&name, |s| &s.tips, &view, room, mix(owner, &name), false);
                self.tips[i].layer = new;
            }
            let beside = i.checked_sub(1).and_then(|p| self.tips[p].layer.items.first()).map(|r| r.rect);
            let Some(root) = self.tips[i].layer.items.first_mut() else { continue };
            root.rect.min = tip_place(root.rect.size, (min, max), beside, room);
        }
    }

    fn close_tips(&mut self, keep: usize) {
        for tip in self.tips.split_off(keep.min(self.tips.len())) {
            self.see_off(&tip.layer, &Layer::default());
        }
        self.away = 0.0;
    }

    /// Moves everything on by `dt` seconds.
    fn move_on(&mut self, dt: f32) {
        let act = self.pointer.and_then(|p| self.under(p)).and_then(|h| h.act.as_ref());
        let hot = act.filter(|(_, a)| !a.refused).map(|(key, _)| *key);
        let pressed = self.pressed.filter(|_| hot == self.pressed);
        self.motion.values_mut().for_each(|m| m.seen = false);
        let all = self.layers.iter().chain(self.tips.iter().map(|t| &t.layer)).flat_map(|l| &l.items);
        for item in all {
            let Rect { min, size } = item.rect;
            let place = [min.x, min.y, size.x, size.y];
            let m = self.motion.entry(item.key).or_insert_with(|| Motion {
                here: Spring::new(0.0),
                hot: Spring::new(0.0),
                press: Spring::new(0.0),
                place: None,
                parent: Affine2::IDENTITY,
                bounds: (min, min + size),
                seen: true,
            });
            m.seen = true;
            m.here.follow(1.0, dt);
            m.hot.follow(f32::from(hot == Some(item.key)), dt);
            m.press.follow(f32::from(pressed == Some(item.key)), dt);
            m.place = item.style.glide.unwrap_or(false).then(|| {
                let mut springs = m.place.unwrap_or(place.map(Spring::new));
                springs.iter_mut().zip(place).for_each(|(s, to)| s.follow(to, dt));
                springs
            });
        }
        self.motion.retain(|_, m| m.seen);
        self.leaving.iter_mut().for_each(|l| l.here.follow(0.0, dt));
        self.leaving.retain(|l| l.here.at > 0.02);
    }

    /// Names in the sheets that nothing answers to: styles, fonts, pictures
    /// and tooltips. Names with `{braces}` can't be known and are left out.
    pub fn problems(&self) -> Vec<String> {
        fn walk(node: &Node, f: &mut impl FnMut(&Node)) {
            f(node);
            node.children.iter().for_each(|c| walk(c, f));
        }
        let mut out = Vec::new();
        for (name, Loaded { sheet, .. }) in &self.sheets {
            let mut check = |what: &str, value: &str, known: bool| {
                if !value.is_empty() && !value.contains('{') && !known {
                    out.push(format!("{name}: no {what} called {value}"));
                }
            };
            let mut font = |s: &Style| {
                if let Some(f) = &s.font {
                    check("font", f, self.art.font(f).is_some());
                }
            };
            sheet.styles.values().for_each(&mut font);
            for root in sheet.screens.values().chain(sheet.tips.values()) {
                walk(root, &mut |n| font(&n.style));
            }
            for root in sheet.screens.values().chain(sheet.tips.values()) {
                walk(root, &mut |n| {
                    for class in n.class.split_whitespace() {
                        check("style", class, sheet.styles.contains_key(class));
                    }
                    check("picture", &n.image, self.art.picture(&n.image).is_some());
                    let tip = n.tip.as_deref().unwrap_or("");
                    check("tooltip", tip, sheet.tips.contains_key(tip));
                });
            }
        }
        out.sort();
        out
    }
}

fn read(path: &Path) -> Result<Loaded> {
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let sheet = Sheet::parse(&text).with_context(|| path.display().to_string())?;
    Ok(Loaded { path: path.to_owned(), sheet, changed })
}

/// A key for something called `name` within `key`.
fn mix(key: u64, name: &str) -> u64 {
    name.bytes()
        .fold(key ^ 0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
        .rotate_left(23)
}

/// Copies item `i` and all in it to the end of `out`.
fn take(items: &[Item], i: usize, out: &mut Vec<Item>) -> usize {
    let at = out.len();
    out.push(items[i].clone());
    let children = items[i].children.iter().map(|&c| take(items, c, out)).collect();
    out[at].children = children;
    at
}

/// Turns `node` into items at the end of `items`, with what `scope` says.
fn grow(items: &mut Vec<Item>, file: (&str, &Sheet), node: &Node, scope: &Scope, key: u64, around: &Style) -> usize {
    let (name, sheet) = file;
    // Text looks like the text around it unless told otherwise.
    let mut style = Style {
        font: around.font.clone(),
        size: around.size,
        line: around.line,
        color: around.color,
        hot_color: around.hot_color,
        text_align: around.text_align,
        ..Style::default()
    };
    for class in scope.fill(&node.class).split_whitespace() {
        if let Some(s) = sheet.styles.get(class) {
            style.lay(s);
        }
    }
    style.lay(&node.style);
    let id = || match scope.get("id") {
        Some(Value::Text(id)) => id.clone(),
        _ => String::new(),
    };
    let refused = node.off.as_ref().is_some_and(|off| scope.is(off));
    let at = items.len();
    items.push(Item {
        key,
        text: scope.fill(&node.text),
        image: scope.fill(&node.image),
        act: node.act.as_ref().map(|name| Action { name: scope.fill(name), id: id(), refused }),
        tip: node
            .tip
            .as_ref()
            .map(|tip| (scope.fill(tip), scope))
            .filter(|(tip, _)| !tip.is_empty())
            .map(|(tip, s)| (format!("{name}/{tip}"), s.all())),
        paint: node.paint.as_ref().map(|p| (p.clone(), scope.fill(&node.arg))),
        rect: Rect::default(),
        children: Vec::new(),
        style: style.clone(),
    });
    let mut children = Vec::new();
    for (i, child) in node.children.iter().enumerate() {
        let key = mix(key, &i.to_string());
        let mut add = |scope: &Scope, key| {
            if child.when.as_ref().is_none_or(|w| scope.is(w)) {
                children.push(grow(items, file, child, scope, key, &style));
            }
        };
        match &child.each {
            None => add(scope, key),
            Some(list) => {
                let Some(Value::List(list)) = scope.get(list) else { continue };
                for (n, view) in list.iter().enumerate() {
                    let inner = Scope { view, around: Some(scope) };
                    let own = Scope { view, around: None };
                    let name = own.fill("{id}");
                    add(&inner, mix(key, if name.is_empty() { n.to_string() } else { name }.as_str()));
                }
            }
        }
    }
    items[at].children = children;
    at
}

/// Works out where every item goes in a space of `room`.
fn arrange(items: &mut [Item], art: &Art, room: Vec2) {
    let mut tree: tf::TaffyTree<usize> = tf::TaffyTree::new();
    // Their places are drawn between pixels, and scaled.
    tree.disable_rounding();
    // Children come after their parents, so going backwards they are ready first.
    let mut nodes = vec![None; items.len()];
    for i in (0..items.len()).rev() {
        let children: Vec<tf::NodeId> = items[i].children.iter().filter_map(|&c| nodes[c]).collect();
        let style = to_taffy(&items[i].style);
        let node = if items[i].text.is_empty() {
            tree.new_with_children(style, &children)
        } else {
            tree.new_leaf_with_context(style, i)
        };
        nodes[i] = node.ok();
    }
    let Some(Some(root)) = nodes.first().copied() else { return };
    let measure = |known: tf::Size<Option<f32>>, space: tf::Size<tf::AvailableSpace>, item: Option<&mut usize>| {
        let Some(item) = item.map(|i| &items[*i]) else { return tf::Size::ZERO };
        let limit = known.width.unwrap_or(match space.width {
            tf::AvailableSpace::Definite(w) => w,
            tf::AvailableSpace::MinContent => 0.0,
            tf::AvailableSpace::MaxContent => f32::INFINITY,
        });
        let (width, height) = text_size(item, art, limit);
        tf::Size { width: known.width.unwrap_or(width), height: known.height.unwrap_or(height) }
    };
    let space = tf::Size { width: tf::AvailableSpace::Definite(room.x), height: tf::AvailableSpace::Definite(room.y) };
    let done = tree.compute_layout_with_measure(root, space, |input, _, item, style| {
        taffy::compute_leaf_layout(input, style, |_, _| 0.0, |known, space| measure(known, space, item))
    });
    if let Err(e) = done {
        log::error!("laying out the UI: {e}");
        return;
    }
    for (item, node) in items.iter_mut().zip(nodes) {
        if let Some(l) = node.and_then(|n| tree.layout(n).ok()) {
            item.rect = Rect { min: vec2(l.location.x, l.location.y), size: vec2(l.size.width, l.size.height) };
        }
    }
}

struct TextLook<'a> {
    font: &'a str,
    size: f32,
    line: f32,
}

fn text_look(style: &Style) -> TextLook<'_> {
    let size = style.size.unwrap_or(24.0);
    TextLook { font: style.font.as_deref().unwrap_or(""), size, line: style.line.unwrap_or(size * 1.25) }
}

fn text_size(item: &Item, art: &Art, limit: f32) -> (f32, f32) {
    let look = text_look(&item.style);
    let Some(font) = art.font(look.font) else { return (0.0, 0.0) };
    // A hair of slack, or a line measured to fit exactly might not.
    let lines = font.wrap(&item.text, look.size, limit + 0.01);
    let width = lines.iter().map(|l| font.width(&item.text[l.clone()], look.size)).fold(0.0, f32::max);
    (width, lines.len() as f32 * look.line)
}

fn to_taffy(s: &Style) -> tf::Style {
    let size = |l: Option<Len>| match l {
        None => tf::Dimension::auto(),
        Some(Len::Units(v)) => tf::Dimension::length(v),
        Some(Len::Share(v)) => tf::Dimension::percent(v),
    };
    let inset = |l: Option<Len>| match l {
        None => tf::LengthPercentageAuto::auto(),
        Some(Len::Units(v)) => tf::LengthPercentageAuto::length(v),
        Some(Len::Share(v)) => tf::LengthPercentageAuto::percent(v),
    };
    let align = |a: Align| match a {
        Align::Start => tf::AlignItems::FLEX_START,
        Align::Center | Align::Between => tf::AlignItems::CENTER,
        Align::End => tf::AlignItems::FLEX_END,
        Align::Stretch => tf::AlignItems::STRETCH,
    };
    let justify = match s.justify.unwrap_or(Align::Start) {
        Align::Start | Align::Stretch => tf::JustifyContent::FLEX_START,
        Align::Center => tf::JustifyContent::CENTER,
        Align::End => tf::JustifyContent::FLEX_END,
        Align::Between => tf::JustifyContent::SPACE_BETWEEN,
    };
    let (pt, pr, pb, pl) = s.pad.unwrap_or_default();
    let (mt, mr, mb, ml) = s.margin.unwrap_or_default();
    let free = s.left.is_some() || s.top.is_some() || s.right.is_some() || s.bottom.is_some();
    let gap = tf::LengthPercentage::length(s.gap.unwrap_or(0.0));
    tf::Style {
        display: tf::Display::Flex,
        position: if free { tf::Position::Absolute } else { tf::Position::Relative },
        inset: tf::Rect { left: inset(s.left), right: inset(s.right), top: inset(s.top), bottom: inset(s.bottom) },
        size: tf::Size { width: size(s.width), height: size(s.height) },
        max_size: tf::Size { width: inset(s.max_width), height: tf::LengthPercentageAuto::auto() },
        padding: tf::Rect {
            left: tf::LengthPercentage::length(pl),
            right: tf::LengthPercentage::length(pr),
            top: tf::LengthPercentage::length(pt),
            bottom: tf::LengthPercentage::length(pb),
        },
        margin: tf::Rect {
            left: tf::LengthPercentageAuto::length(ml),
            right: tf::LengthPercentageAuto::length(mr),
            top: tf::LengthPercentageAuto::length(mt),
            bottom: tf::LengthPercentageAuto::length(mb),
        },
        gap: tf::Size { width: gap, height: gap },
        flex_direction: match s.run.unwrap_or(Run::Down) {
            Run::Down => tf::FlexDirection::Column,
            Run::Across => tf::FlexDirection::Row,
            Run::Back => tf::FlexDirection::RowReverse,
        },
        justify_content: justify,
        align_items: align(s.align.unwrap_or(Align::Stretch)),
        align_self: s.place.map(align),
        flex_grow: s.grow.unwrap_or(0.0),
        flex_shrink: 0.0,
        ..tf::Style::default()
    }
}

/// Where a tooltip of `size` goes: over what it is about, or beside the
/// tooltip that is in, and always on the screen.
fn tip_place(size: Vec2, about: (Vec2, Vec2), beside: Option<Rect>, room: Vec2) -> Vec2 {
    let (min, max) = about;
    let at = match beside {
        Some(tip) => {
            let right = tip.min.x + tip.size.x + TIP_GAP;
            let left = tip.min.x - TIP_GAP - size.x;
            vec2(if right + size.x < room.x { right } else { left }, min.y - size.y / 2.0)
        }
        None => {
            let above = min.y - TIP_GAP - size.y;
            let y = if above > TIP_GAP { above } else { max.y + TIP_GAP };
            vec2((min.x + max.x - size.x) / 2.0, y)
        }
    };
    at.clamp(Vec2::splat(TIP_GAP), (room - size - TIP_GAP).max(Vec2::splat(TIP_GAP)))
}

fn settled(place: &[Spring; 4]) -> Rect {
    let [x, y, w, h] = place.map(|s| s.at);
    Rect { min: vec2(x, y), size: vec2(w.max(0.0), h.max(0.0)) }
}

fn inside(outline: &[Vec2], p: Vec2) -> bool {
    let mut odd = false;
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

/// What an item takes from those it is in.
#[derive(Clone, Copy, Default)]
struct Around {
    /// None if it is leaving and can't be clicked.
    layer: Option<usize>,
    /// How much of the item itself is here, if that is not up to its own motion.
    here: Option<f32>,
    actor: Option<usize>,
    tipper: Option<usize>,
    /// How hot the button it is in is.
    hot: f32,
}

struct Painter<'a> {
    art: &'a Art,
    motion: &'a mut HashMap<u64, Motion>,
    hits: &'a mut Vec<Hit>,
    canvas: &'a mut Canvas,
    paint: &'a mut dyn FnMut(&str, &str, Vec2, &mut Canvas, &Art),
    /// From units to pixels.
    units: Affine2,
}

impl Painter<'_> {
    fn item(&mut self, items: &[Item], i: usize, parent: Affine2, around: &Around) {
        let Some(item) = items.get(i) else { return };
        let s = &item.style;
        let mut around = *around;
        let (mut here, mut press, mut rect) = (around.here.take().unwrap_or(1.0), 0.0, item.rect);
        if around.layer.is_some() {
            if let Some(m) = self.motion.get_mut(&item.key) {
                (here, press) = (m.here.at, m.press.at);
                if item.act.is_some() {
                    around.hot = m.hot.at;
                }
                if let Some(place) = &m.place {
                    rect = settled(place);
                }
                m.parent = parent;
            }
            if item.act.is_some() {
                around.actor = Some(i);
            }
            if item.tip.is_some() {
                around.tipper = Some(i);
            }
        }
        let far = if around.layer.is_none() { s.leave.or(s.enter) } else { s.enter };
        let enter = Vec2::from(far.unwrap_or_default()) * (1.0 - here);
        let lift = Vec2::from(s.lift.unwrap_or_default()) * around.hot;
        let middle = rect.size / 2.0;
        let still = parent * Affine2::from_translation(rect.min + middle + enter);
        let turn = Affine2::from_angle(s.turn.unwrap_or(0.0).to_radians());
        let from_corner = Affine2::from_translation(-middle);
        let shrink = Affine2::from_scale(Vec2::splat(1.0 - 0.05 * press));
        let place = still * Affine2::from_translation(lift) * turn * shrink * from_corner;

        let opacity = self.canvas.opacity;
        // Only what moves in or out fades; the rest comes with what it is in.
        self.canvas.opacity *= s.opacity.unwrap_or(1.0)
            * if s.enter.is_some() || around.layer.is_none() { here.clamp(0.0, 1.0) } else { 1.0 };
        self.canvas.transform = self.units * place;
        let outline = s.outline(rect.size);
        let picture = self.art.picture(&item.image);
        let filled = s.fill.is_some() || picture.is_some();

        if let Some(layer) = around.layer {
            let corners = [Vec2::ZERO, vec2(rect.size.x, 0.0), rect.size, vec2(0.0, rect.size.y)];
            let corners = corners.map(|p| place.transform_point2(p));
            if let Some(m) = self.motion.get_mut(&item.key) {
                let min = corners.into_iter().fold(Vec2::INFINITY, Vec2::min);
                m.bounds = (min, corners.into_iter().fold(Vec2::NEG_INFINITY, Vec2::max));
            }
            let solid = filled && !s.ghost.unwrap_or(false);
            if solid || item.act.is_some() || item.tip.is_some() || item.paint.is_some() {
                // Where it rests, not where it lifts to: or it could dodge the pointer and come back for ever.
                let rest = self.units * still * turn * from_corner;
                self.hits.push(Hit {
                    into: rest.inverse(),
                    outline: outline.clone(),
                    size: rect.size,
                    clip: self.canvas.clipped_to(),
                    layer,
                    paint: item.paint.as_ref().map(|(name, _)| name.clone()),
                    act: around.actor.and_then(|i| Some((items[i].key, items[i].act.clone()?))),
                    tip: around.tipper.and_then(|i| Some((items[i].key, items[i].tip.as_ref()?.0.clone()))),
                });
            }
        }

        if let Some((drop, blur, color)) = s.shadow {
            let fallen: Vec<Vec2> = outline.iter().map(|p| *p + vec2(0.0, drop)).collect();
            self.canvas.fill_soft(&fallen, color, blur * self.units.matrix2.x_axis.length());
        }
        if let Some((width, color)) = s.edge {
            // Under the fill by a little, so no light gets through between them.
            self.canvas.stroke(&offset(&outline, width / 2.0 - 0.5), true, width + 1.0, color);
        }
        if let Some(fill) = s.fill {
            let top = s.hot_fill.map_or(fill, |hot| fill.mix(hot, around.hot.clamp(0.0, 1.0)));
            match s.fade {
                Some(bottom) => self.canvas.fill(&outline, Brush::Fade(top, bottom)),
                None => self.canvas.fill(&outline, top),
            }
        }
        let clip = s.clip.unwrap_or(false);
        if clip {
            self.canvas.clip(Vec2::ZERO, rect.size);
        }
        if let Some(slot) = picture {
            self.picture(&outline, slot, s, rect.size);
        }
        if let Some((name, arg)) = &item.paint {
            (self.paint)(name, arg, rect.size, self.canvas, self.art);
            self.canvas.transform = self.units * place;
        }
        if !item.text.is_empty() {
            self.text(item, rect.size, around.hot);
        }
        for &c in &item.children {
            self.item(items, c, place, &around);
            self.canvas.transform = self.units * place;
        }
        if clip {
            self.canvas.unclip();
        }
        self.canvas.opacity = opacity;
    }

    fn picture(&mut self, outline: &[Vec2], slot: crate::Slot, s: &Style, size: Vec2) {
        let scale = size / slot.size;
        let fit = match s.fit.unwrap_or(Fit::Stretch) {
            Fit::Stretch => size,
            Fit::Whole => slot.size * scale.min_element(),
            Fit::Cover | Fit::CoverLeft => slot.size * scale.max_element(),
        };
        let min = match s.fit {
            Some(Fit::Whole) => vec2((size.x - fit.x) / 2.0, size.y - fit.y),
            Some(Fit::Cover) => (size - fit) / 2.0,
            Some(Fit::CoverLeft) => vec2(0.0, (size.y - fit.y) / 2.0),
            _ => Vec2::ZERO,
        };
        let max = min + fit;
        if s.fit == Some(Fit::Whole) || s.shape.is_none() || s.shape == Some(Shape::Box) {
            let (l, t) = (min.max(Vec2::ZERO), max.min(size));
            let corners = [l, vec2(t.x, l.y), t, vec2(l.x, t.y)];
            self.canvas.fill(&corners, Brush::Picture(slot, min, max));
        } else if area(outline) != 0.0 {
            self.canvas.fill(outline, Brush::Picture(slot, min, max));
        }
    }

    fn text(&mut self, item: &Item, size: Vec2, hot: f32) {
        let s = &item.style;
        let look = text_look(s);
        let Some(font) = self.art.font(look.font) else { return };
        let (top, right, _, left) = s.pad.unwrap_or_default();
        let width = size.x - left - right;
        let color = s.color.unwrap_or(Color::hex(0xffffff));
        let color = s.hot_color.map_or(color, |h| color.mix(h, hot.clamp(0.0, 1.0)));
        for (n, line) in font.wrap(&item.text, look.size, width + 0.5).into_iter().enumerate() {
            let line = &item.text[line];
            let spare = width - font.width(line, look.size);
            let x = left
                + match s.text_align.unwrap_or(Align::Start) {
                    Align::Center => spare / 2.0,
                    Align::End => spare,
                    _ => 0.0,
                };
            let at = vec2(x, top + n as f32 * look.line);
            self.canvas.text(self.art, look.font, look.size, look.line, at, line, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = vec2(1920.0, 1080.0);

    /// A row of 100-unit crates along the top, each with a tooltip that has
    /// another in it, and a button in the corner.
    const TEXT: &str = r##"(
        styles: {
            "crate": (width: 100, height: 100, fill: "#ffffff", glide: true, enter: (0, -50)),
            "tip": (width: 200, height: 50, fill: "#000000"),
        },
        screens: {
            "main": (style: (run: Across), children: [
                (class: "crate", each: "queue", act: "cancel", off: "busy", tip: "about"),
                (when: "paused", paint: "map", act: "go {where}",
                    style: (right: 0, bottom: 0, width: "10%", height: 108, shape: Cut(30))),
            ]),
        },
        tips: {
            "about": (class: "tip", children: [(tip: "more", style: (width: 50, height: 50, fill: "#ff0000"))]),
            "more": (class: "tip"),
        },
    )"##;

    fn ui() -> Ui {
        let art = Art::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/ui").as_ref()).unwrap();
        let loaded = Loaded { path: PathBuf::new(), sheet: Sheet::parse(TEXT).unwrap(), changed: None };
        Ui::with(art, HashMap::from([("t".to_owned(), loaded)]))
    }

    fn queue(ids: &[u32]) -> View {
        View::default().list("queue", ids.iter().map(|i| View::default().text("id", i)))
    }

    /// Shows `view` for `seconds`, a frame at a time, and paints the last.
    fn show(ui: &mut Ui, view: &View, seconds: f32) -> Canvas {
        let mut canvas = Canvas::default();
        for _ in 0..(seconds * 60.0).round().max(1.0) as u32 {
            ui.frame(&[("t/main", view.clone())], SIZE, 1.0 / 60.0);
            canvas.begin(SIZE);
            ui.paint(&mut canvas, |_, _, _, _, _| {});
        }
        canvas
    }

    fn click(ui: &mut Ui, at: Vec2) -> Option<Action> {
        ui.press(at);
        ui.release(at)
    }

    #[test]
    fn a_click_says_what_was_clicked_and_which() {
        let mut ui = ui();
        show(&mut ui, &queue(&[7, 8]), 1.0);
        let cancel = |id: &str, refused| Some(Action { name: "cancel".into(), id: id.into(), refused });
        assert_eq!(click(&mut ui, vec2(150.0, 50.0)), cancel("8", false));
        assert_eq!(click(&mut ui, vec2(250.0, 50.0)), None);
        assert!(!ui.press(vec2(250.0, 50.0)), "the map gets what is not on the UI");
        assert!(ui.press(vec2(50.0, 50.0)));
        assert_eq!(ui.release(vec2(150.0, 50.0)), None, "let go on another one");
        show(&mut ui, &queue(&[7, 8]).flag("busy", true), 1.0);
        assert_eq!(click(&mut ui, vec2(50.0, 50.0)), cancel("7", true));
    }

    #[test]
    fn a_smaller_window_shows_the_same_screen_smaller() {
        let mut ui = ui();
        let view = View::default().flag("paused", true).text("where", "home");
        ui.frame(&[("t/main", view)], SIZE / 2.0, 1.0);
        let mut canvas = Canvas::default();
        canvas.begin(SIZE / 2.0);
        let mut painted = Vec::new();
        ui.paint(&mut canvas, |name, _, size, _, _| painted.push((name.to_owned(), size)));
        assert_eq!(painted, [("map".to_owned(), vec2(192.0, 108.0))]);
        let middle = SIZE / 2.0 - vec2(48.0, 27.0);
        assert_eq!(click(&mut ui, middle).unwrap().name, "go home");
        let (share, front) = ui.on("map", middle).unwrap();
        assert!(share.distance(Vec2::splat(0.5)) < 1e-3 && front);
        assert!(!ui.covers(SIZE / 2.0 - 1.0), "its corners are cut off");
    }

    #[test]
    fn crates_slide_up_when_the_first_goes_and_it_leaves_by_the_top() {
        let mut ui = ui();
        show(&mut ui, &queue(&[1, 2]), 1.0);
        let second = |ui: &Ui| ui.hits.iter().find(|h| h.act.as_ref().unwrap().1.id == "2").unwrap().into;
        let left = |ui: &Ui| second(ui).inverse().transform_point2(Vec2::ZERO).x;
        assert!((left(&ui) - 100.0).abs() < 0.1);
        show(&mut ui, &queue(&[2]), 0.05);
        assert!((10.0..95.0).contains(&left(&ui)), "on its way, at {}", left(&ui));
        assert_eq!(ui.leaving.len(), 1);
        assert_eq!(click(&mut ui, vec2(5.0, 50.0)), None, "what is leaving can't be clicked");
        show(&mut ui, &queue(&[2]), 1.0);
        assert!(left(&ui).abs() < 0.1 && ui.leaving.is_empty());
    }

    #[test]
    fn tooltips_open_after_a_rest_and_the_pointer_can_go_into_them() {
        let mut ui = ui();
        let view = queue(&[1]);
        show(&mut ui, &view, 1.0);
        ui.point(Some(vec2(50.0, 50.0)));
        show(&mut ui, &view, 0.1);
        assert!(ui.tips.is_empty(), "too soon");
        show(&mut ui, &view, 0.6);
        assert_eq!(ui.tips.len(), 1);
        // Under the crate, there being no room over it, and pushed in from the edge.
        assert_eq!(ui.tips[0].layer.items[0].rect.min, vec2(TIP_GAP, 100.0 + TIP_GAP));
        // Over the gap between them, quickly, and onto the part with its own tooltip.
        ui.point(Some(vec2(50.0, 108.0)));
        show(&mut ui, &view, 0.1);
        ui.point(Some(vec2(50.0, 130.0)));
        show(&mut ui, &view, 0.6);
        assert_eq!(ui.tips.len(), 2);
        assert_eq!(ui.tips[1].layer.items[0].rect.min.x, TIP_GAP + 200.0 + TIP_GAP, "beside the first");
        ui.point(Some(vec2(900.0, 900.0)));
        show(&mut ui, &view, 0.6);
        assert!(ui.tips.is_empty());
    }

    #[test]
    fn a_tooltip_goes_with_what_it_is_about() {
        let mut ui = ui();
        show(&mut ui, &queue(&[1]), 1.0);
        ui.point(Some(vec2(50.0, 50.0)));
        show(&mut ui, &queue(&[1]), 0.6);
        assert_eq!(ui.tips.len(), 1);
        show(&mut ui, &queue(&[]), 0.05);
        assert!(ui.tips.is_empty());
    }
}
