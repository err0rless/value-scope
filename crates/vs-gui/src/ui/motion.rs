//! Springs that move things and come to rest.
//!
//! A new target takes over the current speed, so nothing has to wait until a movement
//! is over. Only what is painted moves: buttons can be clicked at the place where they
//! end up from the first frame on.

use std::f32::consts::TAU;
use std::ops::Range;

use eframe::egui::{
    Align2, Color32, Context, Id, LayerId, Order, Pos2, Rect, Shape, Ui, Vec2,
    emath::TSTransform,
    epaint::{ClippedShape, shape_transform::adjust_colors},
    layers::ShapeIdx,
    lerp, pos2, vec2,
};

use super::glass::{self, Look};

/// How something moves.
#[derive(Clone, Copy)]
pub struct Spring {
    /// Seconds until it is about there.
    response: f32,
    /// 1 stops without going too far, less swings.
    damping: f32,
}

impl Spring {
    /// Pages and curves.
    pub const SMOOTH: Self = Self::new(0.28, 1.0);
    /// Selections and rows.
    pub const SNAPPY: Self = Self::new(0.24, 0.82);
    /// Dialogs, messages and knobs that are let go.
    pub const LIVELY: Self = Self::new(0.29, 0.78);
    /// Answers to the pointer.
    pub const QUICK: Self = Self::new(0.13, 1.0);
    /// A curve that turns into another one.
    pub const BEND: Self = Self::new(0.36, 1.0);
    /// Amounts that turn, slow enough to see what comes and goes.
    pub const WHEEL: Self = Self::new(0.42, 1.0);

    const fn new(response: f32, damping: f32) -> Self {
        Self { response, damping }
    }

    /// What becomes of place and speed after that time.
    fn after(self, seconds: f32) -> Step {
        let pace = TAU / self.response;
        let fade = (-self.damping * pace * seconds).exp();
        if self.damping >= 1.0 {
            let way = pace * seconds;
            return Step {
                place: [fade * (1.0 + way), fade * seconds],
                speed: [-fade * pace * way, fade * (1.0 - way)],
            };
        }
        let swing = pace * (1.0 - self.damping * self.damping).sqrt();
        let (sin, cos) = (swing * seconds).sin_cos();
        let drag = self.damping * pace / swing;
        Step {
            place: [fade * (cos + drag * sin), fade * sin / swing],
            speed: [-fade * pace * pace / swing * sin, fade * (cos - drag * sin)],
        }
    }

    /// The movement during this frame.
    pub fn step(self, ctx: &Context) -> Step {
        // Not a jump after a frame that took long.
        self.after(ctx.input(|i| i.stable_dt).clamp(0.001, 0.05))
    }
}

/// The movement of a spring during a frame, the same for everything that hangs on it.
#[derive(Clone, Copy)]
pub struct Step {
    /// Shares of the old place and speed.
    place: [f32; 2],
    speed: [f32; 2],
}

/// Something on a spring that pulls it to zero.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Bob {
    pub place: f32,
    speed: f32,
}

impl Bob {
    pub fn at(place: f32) -> Self {
        Self { place, speed: 0.0 }
    }

    /// For something that keeps its place and speed in another unit.
    pub fn moving(place: f32, speed: f32) -> Self {
        Self { place, speed }
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn follow(&mut self, step: Step) {
        let Self { place, speed } = *self;
        self.place = step.place[0] * place + step.place[1] * speed;
        self.speed = step.speed[0] * place + step.speed[1] * speed;
    }

    /// Nobody would see the rest of the way, which has no end. `least` is the smallest
    /// visible distance.
    pub fn is_at_rest(&self, least: f32) -> bool {
        self.place.abs() < least && self.speed.abs() < 12.0 * least
    }

    /// Comes to rest, or asks for another frame.
    fn rest(&mut self, ctx: &Context, least: f32) {
        if is_still(ctx) || self.is_at_rest(least) {
            *self = Self::default();
        } else {
            ctx.request_repaint();
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Still(bool);

/// Whether the user does not want to see any movement.
pub fn set_still(ctx: &Context, is_still: bool) {
    ctx.data_mut(|data| data.insert_temp(Id::NULL, Still(is_still)));
}

pub fn is_still(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<Still>(Id::NULL).unwrap_or_default().0)
}

#[derive(Clone, Copy)]
struct Hanging {
    bob: Bob,
    target: f32,
    frame: u64,
}

/// Follows `target`. Starts there when nobody asked for it in the last frame.
pub fn follow(ctx: &Context, id: Id, target: f32, spring: Spring) -> f32 {
    follow_from(ctx, id, target, target, spring)
}

/// Like [`follow`], but starts somewhere else.
pub fn follow_from(ctx: &Context, id: Id, start: f32, target: f32, spring: Spring) -> f32 {
    pull(ctx, id, (start, target), false, spring)
}

/// Like [`follow`], but stays right at the target while the user holds it.
pub fn glide(ctx: &Context, id: Id, target: f32, is_held: bool, spring: Spring) -> f32 {
    pull(ctx, id, (target, target), is_held, spring)
}

fn pull(ctx: &Context, id: Id, (start, target): (f32, f32), is_held: bool, spring: Spring) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    let known: Option<Hanging> = ctx.data(|data| data.get_temp(id));
    let mut hanging = known.filter(|h| h.frame + 1 >= frame).unwrap_or(Hanging {
        bob: Bob::at(start - target),
        target,
        frame,
    });
    if hanging.target != target {
        if !is_held {
            hanging.bob.place += hanging.target - target;
        }
        hanging.target = target;
    }
    if hanging.frame != frame {
        hanging.frame = frame;
        hanging.bob.follow(spring.step(ctx));
    }
    // A share of one, or points.
    let least = if target.abs().max(start.abs()) > 2.0 {
        0.1
    } else {
        0.003
    };
    hanging.bob.rest(ctx, least);
    ctx.data_mut(|data| data.insert_temp(id, hanging));
    target + hanging.bob.place
}

/// From 0 to 1 for a state that is off or on.
pub fn on(ctx: &Context, id: Id, is_on: bool, spring: Spring) -> f32 {
    follow(ctx, id, is_on as u8 as f32, spring)
}

/// From 0 to 1 when something appears.
pub fn appear(ctx: &Context, id: Id, spring: Spring) -> f32 {
    follow_from(ctx, id, 0.0, 1.0, spring)
}

/// Something that goes around.
#[derive(Clone, Copy, Default)]
struct Wheel {
    /// What it has gone of a turn.
    place: f32,
    /// Turns in a second.
    pace: f32,
    /// How far it still goes, once it may stop.
    left: Option<f32>,
    frame: u64,
}

impl Wheel {
    const PACE: f32 = 1.6;
    /// Seconds until it is that fast.
    const START: f32 = 0.12;
    /// How much of a turn it takes to stop.
    const STOP: f32 = 0.4;

    /// Goes on, and comes to rest only where it has begun.
    fn turn(&mut self, seconds: f32, is_on: bool) {
        self.pace = (self.pace + Self::PACE / Self::START * seconds).min(Self::PACE);
        if is_on {
            self.left = None;
        } else {
            let least = Self::STOP * (self.pace / Self::PACE).powi(2);
            let rest = 1.0 - self.place;
            let left = *self
                .left
                .get_or_insert(rest + f32::from(u8::from(rest < least)));
            self.pace = self.pace.min(Self::PACE * (left / Self::STOP).sqrt());
        }
        let way = self.pace * seconds;
        // The last bit is too small to be seen.
        if self.left.is_some_and(|left| left <= way + 1e-3) {
            *self = Self::default();
            return;
        }
        self.left = self.left.map(|left| left - way);
        self.place = (self.place + way).fract();
    }

    fn is_at_rest(&self) -> bool {
        self.pace == 0.0
    }
}

/// How far something has turned, from 0 to 1, that goes around for as long as it is on. It ends
/// every turn that it has begun.
pub fn spin(ctx: &Context, id: Id, is_on: bool) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    let known: Option<Wheel> = ctx.data(|data| data.get_temp(id));
    let known = known.filter(|wheel| wheel.frame + 1 >= frame && !is_still(ctx));
    let mut wheel = known.unwrap_or_default();
    if is_still(ctx) || (!is_on && wheel.is_at_rest()) {
        return 0.0;
    }
    if wheel.frame != frame {
        wheel.turn(ctx.input(|i| i.stable_dt).clamp(0.001, 0.05), is_on);
        wheel.frame = frame;
    }
    ctx.data_mut(|data| data.insert_temp(id, wheel));
    ctx.request_repaint();
    wheel.place
}

/// How far something is away from the place that it has jumped to.
pub fn lag(ctx: &Context, id: Id, place: f32, spring: Spring) -> f32 {
    follow(ctx, id, place, spring) - place
}

/// The same where the place alone doesn't tell, as everything around it moves as well. `jump` is
/// how far it was from here in the last frame, for no other reason than that it belongs here now.
pub fn arrive(ctx: &Context, id: Id, jump: f32, spring: Spring) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    let known: Option<(Bob, u64)> = ctx.data(|data| data.get_temp(id));
    let known = known.filter(|(_, last)| last + 1 >= frame);
    let (mut bob, last) = known.unwrap_or((Bob::default(), frame));
    bob.place += jump;
    if last != frame {
        bob.follow(spring.step(ctx));
    }
    bob.rest(ctx, 0.1);
    ctx.data_mut(|data| data.insert_temp(id, (bob, frame)));
    bob.place
}

/// Where the mark of the chosen one of several is. It goes over when another one is chosen, and
/// the edge in front runs ahead, so it stretches like a drop. Otherwise it stays with its
/// place, wherever that goes and however wide it gets.
pub fn slide(ctx: &Context, id: Id, chosen: usize, target: Rect) -> Rect {
    const AHEAD: Spring = Spring::new(0.20, 0.86);
    const BEHIND: Spring = Spring::new(0.29, 0.86);
    /// What was chosen last, and which way the mark went to it.
    #[derive(Clone, Copy)]
    struct Last {
        chosen: usize,
        place: Rect,
        way: Vec2,
    }
    let last: Option<Last> = ctx.data(|data| data.get_temp(id));
    let is_same = last.is_none_or(|last| last.chosen == chosen);
    let way = match last {
        Some(last) if is_same => last.way,
        Some(last) => target.center() - last.place.center(),
        None => Vec2::ZERO,
    };
    let now = Last {
        chosen,
        place: target,
        way,
    };
    ctx.data_mut(|data| data.insert_temp(id, now));
    let edge = |name: &str, place: f32, is_ahead: bool| {
        let spring = if is_ahead { AHEAD } else { BEHIND };
        glide(ctx, id.with(name), place, is_same, spring)
    };
    Rect::from_min_max(
        pos2(
            edge("left", target.left(), way.x < 0.0),
            edge("top", target.top(), way.y < 0.0),
        ),
        pos2(
            edge("right", target.right(), way.x > 0.0),
            edge("bottom", target.bottom(), way.y > 0.0),
        ),
    )
}

/// Scales around a point.
pub fn scaling(center: Pos2, scale: f32) -> TSTransform {
    TSTransform::from_translation(center.to_vec2())
        * TSTransform::from_scaling(scale)
        * TSTransform::from_translation(-center.to_vec2())
}

/// Paints the contents somewhere else. The layout does not notice.
pub fn moved<R>(ui: &mut Ui, way: TSTransform, add: impl FnOnce(&mut Ui) -> R) -> R {
    if way == TSTransform::IDENTITY {
        return add(ui);
    }
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let start = ctx.graphics_mut(|graphics| graphics.entry(layer).next_idx());
    let result = add(ui);
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        list.transform_range(start, list.next_idx(), way);
    });
    result
}

/// Paints something that is still that far from its place, and only so much of it there. It is
/// cut off at the same edges as if it were there.
pub fn coming<R>(ui: &mut Ui, way: Vec2, shown: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    if way == Vec2::ZERO && shown >= 1.0 {
        return add(ui);
    }
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let start = painted(&ctx, layer);
    let result = add(ui);
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        for i in start..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |part| {
                part.shape.translate(way);
                thin(&mut part.shape, shown);
            });
        }
    });
    result
}

/// Paints the contents a little larger or smaller.
pub fn scaled<R>(ui: &mut Ui, center: Pos2, scale: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let way = if (scale - 1.0).abs() < 1e-4 {
        TSTransform::IDENTITY
    } else {
        scaling(center, scale)
    };
    moved(ui, way, add)
}

/// How much of something can be seen that comes to the place of something else. That goes first.
pub fn clear(t: f32) -> f32 {
    ((t - 0.12) / 0.7).clamp(0.0, 1.0)
}

/// What one of several choices is about. The contents of another one come in from the side where
/// its word is, while the old ones fade. `now` is whose contents these are, and `next` what has
/// been chosen by the end of this frame, which shows its own from the next one on.
pub fn swap<R>(ui: &mut Ui, id: Id, [now, next]: [usize; 2], add: impl FnOnce(&mut Ui) -> R) -> R {
    const WAY: f32 = 20.0;
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let left = left_of_way(&ctx, id, now);
    let start = painted(&ctx, layer);
    let way = TSTransform::from_translation(vec2(WAY * left, 0.0));
    let result = moved(ui, way, add);
    let end = painted(&ctx, layer);
    if left != 0.0 {
        let shown = clear(1.0 - left.abs());
        ctx.graphics_mut(|graphics| {
            let list = graphics.entry(layer);
            for i in start..end {
                list.mutate_shape(ShapeIdx(i), |part| thin(&mut part.shape, shown));
            }
        });
    }
    if next != now {
        leave(&ctx, Picture::of(&ctx, layer, start..end), Pos2::ZERO, 1.0);
    }
    result
}

/// How many shapes there are on a layer so far.
pub fn painted(ctx: &Context, layer: LayerId) -> usize {
    ctx.graphics(|graphics| graphics.get(layer).map_or(0, |list| list.next_idx().0))
}

/// Of the way from one choice to another one, from 1 or -1 to 0. What is there from the
/// beginning has none.
fn left_of_way(ctx: &Context, id: Id, chosen: usize) -> f32 {
    #[derive(Clone, Copy)]
    struct Way {
        chosen: usize,
        left: Bob,
        frame: u64,
    }
    let frame = ctx.cumulative_frame_nr();
    let known: Option<Way> = ctx.data(|data| data.get_temp(id));
    let mut way = known.filter(|way| way.frame + 1 >= frame).unwrap_or(Way {
        chosen,
        left: Bob::default(),
        frame,
    });
    if way.chosen != chosen {
        way.left = Bob::at(if chosen > way.chosen { 1.0 } else { -1.0 });
        way.chosen = chosen;
    }
    if way.frame != frame {
        way.frame = frame;
        way.left.follow(Spring::SMOOTH.step(ctx));
    }
    way.left.rest(ctx, 0.003);
    ctx.data_mut(|data| data.insert_temp(id, way));
    way.left.place
}

/// Something that grows out of another place, or shrinks back into it.
#[derive(Clone, Copy)]
struct Morph {
    from: Rect,
    to: Rect,
    /// 0 to 1, or a little more.
    t: f32,
}

impl Morph {
    fn rect(&self) -> Rect {
        let at = |from: Pos2, to: Pos2| from + (to - from) * self.t;
        Rect::from_min_max(
            at(self.from.min, self.to.min),
            at(self.from.max, self.to.max),
        )
    }

    /// A list unfolds at its button. Anything else gets larger as a whole, so no letter is
    /// cut in two.
    fn content(&self) -> TSTransform {
        let rect = self.rect();
        let share = rect.size() / self.to.size();
        let (scale, hinge) = if is_near(self.to.top() - self.from.bottom()) {
            (share.x, Align2::CENTER_TOP)
        } else if is_near(self.from.top() - self.to.bottom()) {
            (share.x, Align2::CENTER_BOTTOM)
        } else {
            (share.min_elem(), Align2::CENTER_CENTER)
        };
        let end = hinge.pos_in_rect(&self.to);
        let way = hinge.pos_in_rect(&rect) - end;
        // It is never smaller than this once it can be seen.
        TSTransform::from_translation(way) * scaling(end, scale.clamp(EMPTY, 1.0))
    }

    /// Shows a part of the contents the way it is now.
    fn apply(&self, part: &mut ClippedShape) {
        part.transform(self.content());
        part.clip_rect = part.clip_rect.intersect(self.rect());
        thin(&mut part.shape, clarity(self.t));
    }
}

/// Whether a panel belongs to a button that is this far away.
fn is_near(gap: f32) -> bool {
    (0.0..8.0).contains(&gap)
}

/// How far a panel is before its contents can be seen.
const EMPTY: f32 = 0.3;

/// Of the contents on their way.
fn clarity(t: f32) -> f32 {
    ((t - EMPTY) / 0.5).clamp(0.0, 1.0)
}

/// Of the panel, which is there before its contents.
fn cover(t: f32) -> f32 {
    (t * 3.0).clamp(0.0, 1.0)
}

/// Where something starts that comes from nowhere.
fn beginning(to: Rect) -> Rect {
    Rect::from_center_size(to.center(), to.size() * 0.9)
}

/// Makes something more transparent that is painted already.
pub fn thin(shape: &mut Shape, opacity: f32) {
    if opacity < 1.0 {
        adjust_colors(shape, move |color| {
            // It stands for the colour of the text, which is there as well.
            if *color != Color32::PLACEHOLDER {
                *color = color.gamma_multiply(opacity);
            }
        });
    }
}

/// A panel of glass around its contents. It grows out of `from`, and flows into another
/// size when the contents change. Once it is no longer shown it shrinks back, however
/// far it has come.
pub fn emerge<R>(
    ui: &mut Ui,
    id: Id,
    from: Option<Rect>,
    look: Look,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    if ui.is_sizing_pass() {
        return ui.scope(add).inner;
    }
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let frame = ctx.cumulative_frame_nr();
    // It may still be on its way back.
    let last = Ghosts::take(&ctx, id).filter(|ghost| ghost.frame + 1 >= frame);
    let mut left = last.map_or(Bob::default(), |ghost| ghost.left);
    left.place -= 1.0;
    left.follow(Spring::LIVELY.step(&ctx));
    left.rest(&ctx, 0.003);
    left.place += 1.0;
    let t = left.place;

    glass::capture(ui.painter());
    let slot = ui.painter().add(Shape::Noop);
    let inner = ui.scope(add);
    let to = inner.response.rect;
    let size = vec2(
        follow(&ctx, id.with("width"), to.width(), Spring::SNAPPY),
        follow(&ctx, id.with("height"), to.height(), Spring::SNAPPY),
    );
    let from = from.unwrap_or_else(|| beginning(to));
    // The edge next to its button stays there. Otherwise it grows downwards.
    let hinge = if is_near(from.top() - to.bottom()) {
        Align2::CENTER_BOTTOM
    } else {
        Align2::CENTER_TOP
    };
    let to = hinge.anchor_size(hinge.pos_in_rect(&to), size);
    let morph = Morph { from, to, t };
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(cover(t));
    glass::fill(&painter, slot, morph.rect(), look);
    let ghost = Ghost {
        panel: Some((id, morph)),
        swell: (Pos2::ZERO, 1.0),
        picture: Picture::of(&ctx, layer, slot.0..usize::MAX),
        left,
        frame,
    };
    Ghosts::add(&ctx, ghost);
    if t != 1.0 || size != inner.response.rect.size() {
        ctx.graphics_mut(|graphics| {
            let list = graphics.entry(layer);
            for i in slot.0 + 1..list.next_idx().0 {
                list.mutate_shape(ShapeIdx(i), |shape| morph.apply(shape));
            }
        });
    }
    inner.inner
}

/// What a part of the UI looks like, without anything that can be clicked.
#[derive(Clone)]
pub struct Picture {
    parts: Vec<Part>,
    layer: LayerId,
}

#[derive(Clone)]
enum Part {
    Shape(ClippedShape),
    Glass(Rect, Look),
}

impl Picture {
    /// Of these shapes, which the current frame has painted on a layer.
    pub fn of(ctx: &Context, layer: LayerId, shapes: Range<usize>) -> Self {
        let panels = glass::painted(ctx, layer);
        let parts = ctx.graphics(|graphics| {
            let all = graphics.get(layer)?.all_entries().enumerate();
            let parts = all.take(shapes.end).skip(shapes.start);
            let parts = parts.filter_map(|(i, clipped)| {
                if let Some(panel) = panels.iter().find(|p| p.index.0 == i) {
                    return Some(Part::Glass(panel.rect, panel.look));
                }
                let is_empty = matches!(clipped.shape, Shape::Noop | Shape::Callback(_));
                (!is_empty).then(|| Part::Shape(clipped.clone()))
            });
            Some(parts.collect())
        });
        Self {
            parts: parts.unwrap_or_default(),
            layer: match layer.order {
                Order::Background => layer,
                order => LayerId::new(order, Id::new("ghosts")),
            },
        }
    }
}

/// Something that fades, or a panel that will do so once it is no longer shown.
#[derive(Clone)]
struct Ghost {
    /// Where a panel shrinks to. Anything else fades where it is.
    panel: Option<(Id, Morph)>,
    /// How large the rest gets around a point until it is gone.
    swell: (Pos2, f32),
    picture: Picture,
    /// 1 while it is all there.
    left: Bob,
    /// The last one in which it was painted.
    frame: u64,
}

#[derive(Clone, Default)]
struct Ghosts(Vec<Ghost>);

impl Ghosts {
    fn with<R>(ctx: &Context, act: impl FnOnce(&mut Vec<Ghost>) -> R) -> R {
        ctx.data_mut(|data| act(&mut data.get_temp_mut_or_default::<Self>(Id::NULL).0))
    }

    fn add(ctx: &Context, ghost: Ghost) {
        Self::with(ctx, |ghosts| ghosts.push(ghost));
    }

    fn take(ctx: &Context, id: Id) -> Option<Ghost> {
        let is_it = |ghost: &Ghost| ghost.panel.is_some_and(|(panel, _)| panel == id);
        Self::with(ctx, |ghosts| {
            let index = ghosts.iter().position(is_it)?;
            Some(ghosts.remove(index))
        })
    }
}

/// How many panels are there, or on their way back.
#[cfg(test)]
pub fn ghosts(ctx: &Context) -> usize {
    Ghosts::with(ctx, |all| all.len())
}

/// Lets something fade away. Around that point it gets that much larger or smaller meanwhile, as
/// if it came nearer or went farther away.
pub fn leave(ctx: &Context, picture: Picture, center: Pos2, scale: f32) {
    let ghost = Ghost {
        panel: None,
        swell: (center, scale),
        picture,
        left: Bob::at(1.0),
        frame: ctx.cumulative_frame_nr(),
    };
    Ghosts::add(ctx, ghost);
    ctx.request_repaint();
}

/// Paints everything that is fading on this level. Returns whether there was something.
pub fn fade(ctx: &Context, order: Order) -> bool {
    let frame = ctx.cumulative_frame_nr();
    let step = Spring::QUICK.step(ctx);
    let is_still = is_still(ctx);
    let mut is_fading = false;
    let mut ghosts = Ghosts::with(ctx, std::mem::take);
    ghosts.retain_mut(|ghost| {
        // It has just been painted.
        if ghost.picture.layer.order != order || ghost.frame == frame {
            return true;
        }
        let is_late = ghost.frame + 1 < frame;
        ghost.frame = frame;
        ghost.left.follow(step);
        if is_still || is_late || ghost.left.is_at_rest(0.02) {
            return false;
        }
        ghost.paint(ctx);
        is_fading = true;
        true
    });
    Ghosts::with(ctx, |all| all.append(&mut ghosts));
    if is_fading {
        ctx.request_repaint();
    }
    is_fading
}

impl Ghost {
    fn paint(&self, ctx: &Context) {
        let t = self.left.place.clamp(0.0, 1.0);
        let painter = ctx.layer_painter(self.picture.layer);
        let morph = self.panel.map(|(_, morph)| Morph { t, ..morph });
        let (center, scale) = self.swell;
        let way = scaling(center, lerp(scale..=1.0, t));
        let mut has_glass = false;
        for part in &self.picture.parts {
            match part {
                Part::Glass(rect, look) => {
                    let is_first = !std::mem::replace(&mut has_glass, true);
                    if is_first {
                        glass::capture(&painter);
                    }
                    let mut painter = painter.clone();
                    painter.set_opacity(morph.map_or(t, |_| cover(t)));
                    let rect = match morph {
                        Some(morph) if is_first => morph.rect(),
                        Some(morph) => morph.content().mul_rect(*rect),
                        None => way.mul_rect(*rect),
                    };
                    glass::panel(&painter, rect, *look);
                }
                Part::Shape(shape) => {
                    let mut shape = shape.clone();
                    match morph {
                        Some(morph) => morph.apply(&mut shape),
                        None => {
                            if scale != 1.0 {
                                shape.transform(way);
                            }
                            thin(&mut shape.shape, t);
                        }
                    }
                    painter.with_clip_rect(shape.clip_rect).add(shape.shape);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Spring; 5] = [
        Spring::SMOOTH,
        Spring::SNAPPY,
        Spring::LIVELY,
        Spring::QUICK,
        Spring::WHEEL,
    ];

    /// Seconds until a spring is at rest, and how far it went beyond the target.
    fn travel(spring: Spring, frame: f32) -> (f32, f32) {
        let mut bob = Bob::at(1.0);
        let mut beyond = 0.0f32;
        for i in 0..10_000 {
            if bob.is_at_rest(0.003) {
                return (i as f32 * frame, beyond);
            }
            bob.follow(spring.after(frame));
            beyond = beyond.max(-bob.place);
        }
        panic!("it never comes to rest");
    }

    #[test]
    fn every_spring_comes_to_rest_soon() {
        for spring in ALL {
            let (seconds, beyond) = travel(spring, 1.0 / 60.0);
            assert!(seconds < 0.7, "{seconds}");
            assert!(beyond < 0.05, "{beyond}");
        }
    }

    /// How many turns it makes, and how long that takes, if it may stop after so many seconds.
    fn turns(seconds: f32, frame: f32) -> (f32, f32) {
        let mut wheel = Wheel::default();
        let (mut turns, mut frames) = (0.0, 0);
        loop {
            let before = wheel.place;
            wheel.turn(frame, frames as f32 * frame < seconds);
            frames += 1;
            let way = (wheel.place - before).rem_euclid(1.0);
            assert!(way < 0.1, "it jumps by {way}");
            turns += way;
            if wheel.is_at_rest() {
                return (turns, frames as f32 * frame);
            }
            assert!(frames < 10_000, "it never comes to rest");
        }
    }

    #[test]
    fn a_wheel_ends_every_turn_that_it_has_begun() {
        for frame in [1.0 / 30.0, 1.0 / 60.0, 1.0 / 144.0] {
            for i in 1..200 {
                let wanted = i as f32 * 0.02;
                let (turns, seconds) = turns(wanted, frame);
                assert!(turns > 0.99, "{turns}");
                assert!((turns - turns.round()).abs() < 1e-2, "{turns}");
                // It may have to go around once more.
                assert!(seconds - wanted < 1.4, "{wanted} {seconds}");
            }
        }
        let (turns, seconds) = turns(0.01, 1.0 / 60.0);
        assert!(turns < 1.01 && seconds < 1.0, "{turns} {seconds}");
    }

    #[test]
    fn the_way_does_not_depend_on_the_frame_rate() {
        for spring in ALL {
            let at = |frames: usize| {
                let mut bob = Bob {
                    place: 1.0,
                    speed: 3.0,
                };
                for _ in 0..frames {
                    bob.follow(spring.after(0.1 / frames as f32));
                }
                bob.place
            };
            assert!((at(3) - at(48)).abs() < 1e-3);
        }
    }
}
