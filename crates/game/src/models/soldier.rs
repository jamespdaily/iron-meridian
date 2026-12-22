//! How a man on foot moves: feet that stay where they land, hands that stay on
//! the rifle, and knees and elbows worked out to suit.

use super::Skeleton;
use crate::pose::Pose;
use glam::{Affine3A, Quat, Vec3};
use std::f32::consts::{PI, TAU};

/// Metres he covers in two steps at a run.
const STRIDE: f32 = 2.8;
/// The share of a stride each foot spends on the ground. Under a half, so
/// between steps he is in the air.
const GROUNDED: f32 = 0.30;
/// From the wrist to the middle of the fist.
const FIST: f32 = 0.075;

/// Left is +x.
const SIDES: [(&str, f32); 2] = [("l", 1.0), ("r", -1.0)];

fn yaw(a: f32) -> Quat {
    Quat::from_rotation_y(a)
}

/// Positive pitches the front down.
fn pitch(a: f32) -> Quat {
    Quat::from_rotation_x(a)
}

/// Where the joint between two bones `a` and `b` long goes, for them to reach
/// from `from` towards `to`, bending the way `pole` points.
fn joint(from: Vec3, to: Vec3, a: f32, b: f32, pole: Vec3) -> Vec3 {
    let way = to - from;
    let reach = way.length().clamp((a - b).abs() + 1e-3, (a + b) * 0.999);
    let ahead = way.normalize_or(Vec3::NEG_Y);
    let along = (a * a - b * b + reach * reach) / (2.0 * reach);
    let out = (pole - ahead * pole.dot(ahead)).normalize_or(Vec3::Z);
    from + ahead * along + out * (a * a - along * along).max(0.0).sqrt()
}

/// Takes a bone built from `was.0` to `was.1` to one from `from` pointing at `to`.
fn swung(was: (Vec3, Vec3), from: Vec3, to: Vec3) -> Affine3A {
    let turn = Quat::from_rotation_arc((was.1 - was.0).normalize(), (to - from).normalize_or(Vec3::NEG_Y));
    moved(was.0, from, turn)
}

/// Turns something about its joint and puts the joint at `to`.
fn moved(joint: Vec3, to: Vec3, turn: Quat) -> Affine3A {
    Affine3A::from_rotation_translation(turn, to) * Affine3A::from_translation(-joint)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Where a foot is, and how far its toes point down, `t` (0 to 1) of the way
/// through a stride: on the ground first, then swinging forward.
fn footfall(t: f32) -> (Vec3, f32) {
    let (t, reach) = (t.rem_euclid(1.0), GROUNDED * STRIDE / 2.0);
    if t < GROUNDED {
        // It goes back as fast as he goes forward.
        return (Vec3::Z * reach * (1.0 - 2.0 * t / GROUNDED), 0.0);
    }
    let swing = (t - GROUNDED) / (1.0 - GROUNDED);
    let lift = (swing * PI).sin();
    // The heel kicks up behind, then the toes come up to land.
    let toes = lift * mix(1.3, -0.5, swing);
    (Vec3::new(0.0, 0.32 * lift * mix(1.2, 0.6, swing), -reach * (swing * PI).cos()), toes)
}

/// What a rifleman's bones do in `pose`, standing at the origin and facing +z.
/// `seed` (0 to 1) sets him apart from the next man. `limp` is 0 for the living
/// and 1 for a man who has let go of everything.
pub fn bones(rig: &Skeleton, pose: &Pose, seed: f32, limp: f32) -> Vec<Affine3A> {
    let mut out = rig.at_rest();
    let was = |name: &str| rig.joint(name);
    let run = pose.stride;
    let ready = pose.ready * (1.0 - limp);
    // A third of them drop to a knee to shoot.
    let kneel = if seed > 0.62 { ready * (1.0 - run) } else { 0.0 };
    let stride = pose.travel / STRIDE + seed;
    let phase = stride * TAU;
    let clock = pose.age + seed * 40.0;
    let breath = (clock * 1.7).sin();
    let still = (1.0 - run) * (1.0 - limp);

    // Hips.
    // Highest halfway between one foot leaving and the other landing.
    let aloft = (2.0 * (phase - (GROUNDED + 0.5) / 2.0 * TAU)).cos();
    let bob = run * (0.03 * aloft - 0.10);
    let height = mix(was("pelvis").y - 0.03, 0.55, kneel) + bob;
    let hips_turn = yaw(0.16 * run * phase.cos()) * pitch(0.10 * run);
    let sway = Vec3::new(0.012 * still * (clock * 0.45).sin(), height, -0.02 * kneel);
    let hips = moved(was("pelvis"), sway, hips_turn);
    out[rig.bone("pelvis")] = hips;

    // Legs.
    for (side, s) in SIDES {
        let name = |part: &str| format!("{part}.{side}");
        let (hip, knee, ankle) = (was(&name("thigh")), was(&name("shin")), was(&name("foot")));
        let (step, toes) = footfall(stride + if s > 0.0 { 0.0 } else { 0.5 });
        let stand = Vec3::new(s * 0.15, 0.0, s * 0.11 - 0.02);
        let knelt = Vec3::new(s * 0.13, if s > 0.0 { 0.0 } else { 0.03 }, if s > 0.0 { 0.32 } else { -0.40 });
        let planted = stand.lerp(knelt, kneel).lerp(Vec3::new(s * 0.09, 0.0, 0.0) + step, run);
        let toes = mix(if s > 0.0 { 0.0 } else { 0.9 * kneel }, toes, run);
        let to = planted + Vec3::Y * (ankle.y + 0.08 * toes.max(0.0));
        let from = hips.transform_point3(hip);
        let pole = Vec3::new(s * 0.22, 0.1, 1.0);
        let bend = joint(from, to, hip.distance(knee), knee.distance(ankle), pole);
        out[rig.bone(&name("thigh"))] = swung((hip, knee), from, bend);
        out[rig.bone(&name("shin"))] = swung((knee, ankle), bend, to);
        out[rig.bone(&name("foot"))] = moved(ankle, to, yaw(s * 0.22 * (1.0 - run)) * pitch(toes));

        // His coat: a leg going forward lifts the front tail and one going
        // back lifts the back, and they stream out behind him at a run.
        let leg = hips.inverse().transform_vector3(bend - from);
        let ahead = leg.z.atan2(-leg.y);
        let flap = run * 0.07 * (2.0 * phase - 0.8 + s).sin();
        for (tail, swing) in [("front", ahead.max(0.03 * breath * still)), ("back", ahead.min(0.0) - 0.16 * run + flap)]
        {
            let hinge = was(&name(tail));
            out[rig.bone(&name(tail))] = moved(hinge, hips.transform_point3(hinge), hips_turn * pitch(-swing));
        }
    }

    // Back and head. He turns from the waist to aim, and leans into a run.
    let aside = turn_to(pose.aim - pose.heading).clamp(-1.3, 1.3);
    let waist = hips.transform_point3(was("chest"));
    let lean = 0.30 * run + 0.10 * ready * (1.0 - run) + 0.014 * breath * still - 0.05 * pose.recoil;
    let twist = mix(-0.20 * run * phase.cos(), aside, ready) - 0.30 * ready;
    let chest = moved(was("chest"), waist, yaw(twist) * pitch(lean));
    out[rig.bone("chest")] = chest;
    let look = (clock * 0.31).sin() * (clock * 0.17 + 1.0).sin() * 0.7 * still * (1.0 - ready);
    let face = yaw(mix(twist * 0.3 + look, aside, ready)) * pitch(0.10 * run + 0.05 * ready + 0.5 * limp);
    // Cheek down on the stock.
    let tilt = Quat::from_rotation_z(-0.16 * ready);
    out[rig.bone("head")] = moved(was("head"), chest.transform_point3(was("head")), face * tilt);

    // The rifle: across the chest, or up to the shoulder, or dropped.
    let grip = rig.spot_as_built("grip");
    let carried = Affine3A::from_rotation_translation(
        yaw(1.05) * pitch(-0.62 + 0.10 * run * (2.0 * phase).sin()),
        Vec3::new(-0.115, 1.03 + 0.012 * breath * still, 0.265),
    );
    let carried = chest * carried;
    let shoulder = chest.transform_point3(was("arm.r"));
    let aimed = Affine3A::from_rotation_translation(
        yaw(aside) * pitch(-0.05 * pose.recoil),
        shoulder + yaw(aside) * Vec3::new(0.075, 0.035, 0.29 - 0.06 * pose.recoil),
    );
    let dropped = Affine3A::from_rotation_translation(yaw(0.5) * pitch(1.4), Vec3::new(-0.55, 1.25, 0.12));
    let held = between(between(carried, aimed, smooth(ready)), dropped, limp);
    let gun = held * Affine3A::from_translation(-grip);
    out[rig.bone("gun")] = gun;

    // Arms.
    for (side, s) in SIDES {
        let name = |part: &str| format!("{part}.{side}");
        let (top, elbow, wrist) = (was(&name("arm")), was(&name("fore")), was(&name("hand")));
        let hold = gun.transform_point3(rig.spot_as_built(if s > 0.0 { "fore" } else { "grip" }));
        let from = chest.transform_point3(top);
        let flung = from + Vec3::new(s * 0.42, 0.12, 0.10);
        let to = hold.lerp(flung, limp);
        let pole = Vec3::new(s * mix(0.8, 0.55, ready), -1.0, if s > 0.0 { 0.15 } else { -0.35 });
        let bend = joint(from, to, top.distance(elbow), elbow.distance(wrist) + FIST, pole);
        out[rig.bone(&name("arm"))] = swung((top, elbow), from, bend);
        let fore = swung((elbow, wrist), bend, to);
        out[rig.bone(&name("fore"))] = fore;
        out[rig.bone(&name("hand"))] = fore;
    }
    out
}

/// The same angle, between half a turn either way.
fn turn_to(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn between(a: Affine3A, b: Affine3A, t: f32) -> Affine3A {
    let ((_, turn_a, at_a), (_, turn_b, at_b)) = (a.to_scale_rotation_translation(), b.to_scale_rotation_translation());
    Affine3A::from_rotation_translation(turn_a.slerp(turn_b, t), at_a.lerp(at_b, t))
}

#[cfg(test)]
mod tests {
    use super::super::Figure;
    use super::*;

    fn rig() -> &'static Skeleton {
        Figure::Rifleman.skeleton()
    }

    fn poses() -> Vec<Pose> {
        let mut all = Vec::new();
        for stride in [0.0, 0.5, 1.0] {
            for ready in [0.0, 1.0] {
                for i in 0..12 {
                    let travel = i as f32 * STRIDE / 12.0;
                    all.push(Pose { stride, ready, travel, age: i as f32, recoil: ready, ..Pose::default() });
                }
            }
        }
        all
    }

    /// Where a joint ends up, as the bone it belongs to and its parent both see it.
    fn seen(out: &[Affine3A], bone: &str, parent: &str) -> (Vec3, Vec3) {
        let at = rig().joint(bone);
        (out[rig().bone(bone)].transform_point3(at), out[rig().bone(parent)].transform_point3(at))
    }

    #[test]
    fn he_stays_in_one_piece() {
        let joints = [
            ("chest", "pelvis"),
            ("head", "chest"),
            ("arm.l", "chest"),
            ("arm.r", "chest"),
            ("fore.l", "arm.l"),
            ("fore.r", "arm.r"),
            ("thigh.l", "pelvis"),
            ("thigh.r", "pelvis"),
            ("front.l", "pelvis"),
            ("back.r", "pelvis"),
            ("shin.l", "thigh.l"),
            ("shin.r", "thigh.r"),
        ];
        for pose in poses() {
            for (seed, limp) in [(0.1, 0.0), (0.9, 0.0), (0.4, 1.0)] {
                let out = bones(rig(), &pose, seed, limp);
                for (bone, parent) in joints {
                    let (a, b) = seen(&out, bone, parent);
                    assert!(a.distance(b) < 0.02, "{bone} is {} m off its {parent} in {pose:?}", a.distance(b));
                }
            }
        }
    }

    #[test]
    fn his_boots_reach_where_they_are_put_and_never_sink() {
        for pose in poses() {
            for seed in [0.1, 0.9] {
                let out = bones(rig(), &pose, seed, 0.0);
                for side in ["l", "r"] {
                    let (foot, shin) = seen(&out, &format!("foot.{side}"), &format!("shin.{side}"));
                    assert!(foot.distance(shin) < 0.06, "his leg is {} m short in {pose:?}", foot.distance(shin));
                    assert!(foot.y > rig().joint("foot.l").y - 1e-3, "his boot is in the ground in {pose:?}");
                }
            }
        }
    }

    #[test]
    fn his_coat_tails_make_way_for_his_legs() {
        for pose in poses() {
            for seed in [0.1, 0.9] {
                let out = bones(rig(), &pose, seed, 0.0);
                let back = out[rig().bone("pelvis")].inverse();
                // How far forward something that hung straight down now points.
                let ahead = |bone: String| {
                    let way = (back * out[rig().bone(&bone)]).transform_vector3(Vec3::NEG_Y);
                    way.z.atan2(-way.y)
                };
                for side in ["l", "r"] {
                    let leg = ahead(format!("thigh.{side}"));
                    assert!(ahead(format!("front.{side}")) > leg - 0.1, "in front, {pose:?}");
                    assert!(ahead(format!("back.{side}")) < leg + 0.1, "behind, {pose:?}");
                }
            }
        }
    }

    #[test]
    fn a_boot_on_the_ground_stays_put_as_he_runs_over_it() {
        // Seen from the ground rather than from him.
        let at = |travel: f32| {
            let pose = Pose { stride: 1.0, travel, ..Pose::default() };
            let out = bones(rig(), &pose, 0.0, 0.0);
            seen(&out, "foot.l", "foot.l").0 + Vec3::Z * travel
        };
        assert!(at(0.1).distance(at(0.7)) < 0.01, "{} then {}", at(0.1), at(0.7));
        assert!(at(1.4).y > at(0.5).y + 0.15, "then it lifts");
    }

    #[test]
    fn both_hands_stay_on_the_rifle() {
        for pose in poses() {
            for seed in [0.1, 0.9] {
                let out = bones(rig(), &pose, seed, 0.0);
                let gun = out[rig().bone("gun")];
                for (side, spot) in [("r", "grip"), ("l", "fore")] {
                    let wrist = rig().joint(&format!("hand.{side}"));
                    let wrist = out[rig().bone(&format!("hand.{side}"))].transform_point3(wrist);
                    let hold = gun.transform_point3(rig().spot_as_built(spot));
                    assert!(wrist.distance(hold) < 0.13, "{spot} is {} m away in {pose:?}", wrist.distance(hold));
                }
            }
        }
    }

    #[test]
    fn he_points_his_rifle_where_he_aims() {
        for aim in [-0.9, 0.0, 0.9] {
            let pose = Pose { aim, ready: 1.0, ..Pose::default() };
            let gun = bones(rig(), &pose, 0.2, 0.0)[rig().bone("gun")];
            let way = gun.transform_vector3(Vec3::Z);
            assert!(way.dot(yaw(aim) * Vec3::Z) > 0.999, "{way} for {aim}");
        }
    }
}
