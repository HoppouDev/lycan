//! Puts characters into the world, with the looks, the bones and the physics values that they have in the game.
//!
//! Nothing here moves them, but whatever turns their bones also moves all that they wear.
//! [`Cast::animations`] says how to turn them.

use std::collections::{BTreeSet, HashMap};
use std::f32::consts::FRAC_PI_2;
use std::{iter, mem};

use bevy::camera::primitives::{Aabb, MeshAabb};
use bevy::camera::visibility::{DynamicSkinnedMeshBounds, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::mesh::morph::{MeshMorphWeights, MorphWeights};
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;
use lycan_map::{
    Animations, Bone, Catch, Grip, Joint, Kind, Physique, Piece, Placed, Skinned, Species, Sprite,
    Swing, Wardrobe,
};
use lycan_recording::METERS;

use super::MAP_LAYER;
use super::forms::{FORMS, Forms};
use super::land::{Coat, FRESH, Stock};
use super::objects::Objects;
use super::ready::{image, packed, unpacked};
use super::repaint::Repaint;
use super::shadows::Casters;
use super::skeleton::Skeleton;
use super::things::{self, Things};

/// Is someone who looks as in the game, and stands on the place of this entity.
///
/// They look to the east when it is not turned, like in the game.
/// They are only there while [`Cast`] has a wardrobe for their species, and then also have a [`Rig`].
/// Those with morphs have `MorphWeights` then, in the order of the wardrobe.
#[derive(Clone, Component, Debug, Default, Eq, PartialEq)]
#[require(Gaze, Transform, Visibility)]
pub struct Character {
    /// Says from which wardrobe they are.
    pub species: Species,
    /// Is what they wear, as recordings describe it.
    pub outfit: String,
    /// Is the name of the face that they make for a while, and empty for their own.
    pub face: String,
}

/// Is how far the eyes of a character look to the side and up, as shares of half a face.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub struct Gaze(pub Vec2);

/// Is the body of a character, whose bones are in its [`Skeleton`] and keep their pose in a new outfit.
///
/// Each bone also has an entity with its [`Name`] and the physics values that belong to it.
#[derive(Component, Debug)]
pub struct Rig {
    /// Has everything of the character below it.
    root: Entity,
    /// Is what they wear now.
    outfit: String,
    /// Is everything that goes away with the outfit.
    pub(super) worn: Vec<Entity>,
    /// Are the parts of it that show a face.
    faces: Vec<Entity>,
    /// Is which form of their meshes is shown, where 0 has everything.
    pub(super) form: usize,
}

/// Says how a character moves as a whole.
#[derive(Clone, Component, Debug)]
pub struct Moves(pub Physique);

/// Says how a bone falls, and what others can touch of it, seen from that bone.
#[derive(Clone, Component, Debug)]
pub struct Falls(pub lycan_map::Body);

/// Is a joint between two bones that fall, which hangs on the first of them.
#[derive(Clone, Component, Debug)]
pub struct Links {
    /// Says how it bends.
    pub joint: Joint,
    /// Are the bones of both limbs, in the order of the joint.
    pub bones: [Entity; 2],
}

/// Marks things that move.
#[derive(Component, Debug, Default)]
pub(super) struct Moving;

/// Is a wardrobe in the form that Bevy needs, which takes too long for a system.
#[derive(Debug)]
pub struct Costumes {
    wardrobe: Wardrobe,
    images: Vec<Image>,
    /// Has the meshes of each piece.
    pieces: Vec<Vec<Skin<Vec<Mat4>, Mesh>>>,
    /// Has the meshes of each thing to hold.
    things: Vec<Vec<(Mesh, Aabb)>>,
}

/// Has the parts of a mesh that bones move.
type Skin<B, M> = Vec<Cut<B, M>>;

/// Is a part of a mesh that has a material of its own.
#[derive(Debug)]
struct Cut<B, M> {
    /// Are the places of its bones among those of the whole mesh, because most parts need only a few.
    bones: Vec<usize>,
    /// Is where it sees them.
    binds: B,
    /// Are the mesh and simpler ones for when it is far away.
    forms: Vec<M>,
    space: Aabb,
}

impl Costumes {
    /// Prepares a wardrobe.
    #[must_use]
    pub fn new(mut wardrobe: Wardrobe) -> Self {
        let images = mem::take(&mut wardrobe.textures);
        let pieces = wardrobe.pieces.iter_mut().map(|piece| {
            let skins = mem::take(&mut piece.meshes);
            // The numbers of the bones have to stay, for their entities.
            piece.meshes = skins
                .iter()
                .map(|skin| lycan_map::Skinned {
                    binds: skin.binds.clone(),
                    parts: Vec::new(),
                })
                .collect();
            let skins = skins.into_iter().map(|skin| {
                let parts = skin.parts.iter();
                parts.map(|part| cut(part, &skin, &piece.bones)).collect()
            });
            skins.collect()
        });
        let pieces = pieces.collect();
        let things = wardrobe.things.iter_mut();
        let things =
            things.map(|thing| mem::take(&mut thing.parts).into_iter().map(part).collect());
        Costumes {
            things: things.collect(),
            pieces,
            images: images.into_iter().map(image).collect(),
            wardrobe,
        }
    }
}

/// Takes a part out of a mesh that these bones move, and makes its simpler forms.
fn cut(from: &lycan_map::Mesh, skin: &Skinned, bones: &[Bone]) -> Cut<Vec<Mat4>, Mesh> {
    let own = own_bones(from);
    let simpler = FORMS.map(|(share, error)| skin.simpler(from, bones, share, error));
    let (mesh, space) = part(renumbered(from.clone(), &own));
    let simpler = simpler.into_iter().flatten();
    let simpler = simpler.map(|mesh| part(renumbered(mesh, &own)).0);
    let places = own.iter().map(|bone| skin.binds[*bone].from_mesh.into());
    Cut {
        binds: places.collect(),
        forms: iter::once(mesh).chain(simpler).collect(),
        bones: own,
        space,
    }
}

/// Returns the numbers of all bones that move a mesh.
fn own_bones(mesh: &lycan_map::Mesh) -> Vec<usize> {
    let corners = mesh.corners();
    let all = corners.bones.iter().zip(&corners.weights);
    let all = all.flat_map(|(bones, weights)| bones.iter().zip(weights));
    let own = all.filter(|(_, weight)| **weight > 0.0);
    let own: BTreeSet<usize> = own.map(|(bone, _)| usize::from(*bone)).collect();
    own.into_iter().collect()
}

/// Lets a mesh count only these bones, which are sorted.
fn renumbered(mesh: lycan_map::Mesh, own: &[usize]) -> lycan_map::Mesh {
    let (mut corners, indices) = mesh.into_parts();
    for bone in corners.bones.iter_mut().flatten() {
        // Bones that don't move a corner at all may be missing, and any other can stand for them.
        *bone = own.binary_search(&usize::from(*bone)).unwrap_or(0) as u16;
    }
    lycan_map::Mesh::new(corners, indices)
}

/// Returns a mesh for Bevy that says how much space each bone needs.
fn part(from: lycan_map::Mesh) -> (Mesh, Aabb) {
    let mut mesh = unpacked(from);
    // Without any bones, the space of the mesh is enough.
    mesh.generate_skinned_mesh_bounds().ok();
    let space = mesh.get_aabb().unwrap_or_default();
    (packed(mesh), space)
}

/// Has everything that characters of each species share.
#[derive(Debug, Default, Resource)]
pub struct Cast {
    /// Are wardrobes that nobody uses yet.
    next: Vec<Costumes>,
    shared: HashMap<Species, Shared>,
    /// Has pictures that replace those of the wardrobe of players.
    repaint: Option<Repaint>,
    /// Is for how many more frames something may be missing, because not everything arrives at once.
    fresh: u32,
    /// Counts up with each new wardrobe of players.
    version: u32,
}

/// Is a wardrobe that Bevy has.
#[derive(Debug)]
struct Shared {
    wardrobe: Wardrobe,
    images: Vec<Handle<Image>>,
    pieces: Vec<Vec<Skin<Handle<SkinnedMeshInverseBindposes>, Handle<Mesh>>>>,
    things: Things,
}

impl Cast {
    /// Dresses all characters of its species from this wardrobe with the next update.
    pub fn show(&mut self, costumes: Costumes) {
        self.next.push(costumes);
    }

    /// Returns what players share.
    fn players(&self) -> Option<&Shared> {
        self.shared.get(&Species::Mouse)
    }

    /// Replaces the textures of the wardrobe of players with the next update.
    pub fn repaint(&mut self, repaint: Repaint) {
        self.repaint = Some(repaint);
    }

    /// Returns new pictures once, with those that they replace.
    pub(super) fn repainted(&mut self) -> Option<(Repaint, &[Handle<Image>])> {
        let shared = self.shared.get(&Species::Mouse)?;
        Some((self.repaint.take()?, &shared.images))
    }

    /// Forgets all wardrobes, so that nobody has a body until there are others.
    pub fn clear(&mut self) {
        self.next.clear();
        self.shared.clear();
        self.repaint = None;
        self.version += 1;
    }

    /// Returns a number that changes with the wardrobe of players.
    pub(super) fn version(&self) -> u32 {
        self.version
    }

    /// Returns everything that characters can hold.
    pub(super) fn things(&self) -> Option<&Things> {
        Some(&self.players()?.things)
    }

    /// Returns how people hold a fish, by its name in recordings.
    pub fn catch(&self, name: &str) -> Option<&Catch> {
        let things = &self.players()?.wardrobe.things;
        let thing = things.iter().find(|thing| thing.name == name);
        thing?.catch.as_ref()
    }

    /// Returns the picture of a small effect.
    pub(super) fn sprite(&self, sprite: Sprite) -> Option<Handle<Image>> {
        let shared = self.players()?;
        let number = *shared.wardrobe.sprites.get(sprite as usize)?;
        Some(shared.images[number?].clone())
    }

    /// Returns where characters have their rods and fish.
    pub fn grip(&self) -> Option<Grip> {
        self.players()?.wardrobe.grip
    }

    /// Returns how the bones of all characters of a species move, whose poses have the order of [`Skeleton::pose`].
    pub fn animations(&self, species: Species) -> Option<&Animations> {
        self.shared.get(&species)?.wardrobe.animations.as_ref()
    }

    /// Returns the body of a species, whose bones have the order of [`Skeleton::pose`].
    pub fn body(&self, species: Species) -> Option<&Piece> {
        self.shared.get(&species)?.wardrobe.pieces.first()
    }

    /// Returns the names of the morphs of a species, in the order of its `MorphWeights`.
    pub fn morphs(&self, species: Species) -> &[String] {
        let shared = self.shared.get(&species);
        shared.map_or(&[], |shared| &shared.wardrobe.morphs)
    }

    /// Returns a named place on the body of a species.
    pub fn attachment(&self, species: Species, name: &str) -> Option<&Bone> {
        let places = &self.shared.get(&species)?.wardrobe.attachments;
        places.iter().find(|place| place.name == name)
    }

    /// Returns whether players have bodies.
    pub fn is_ready(&self) -> bool {
        let pieces = self.players().map(|shared| &shared.wardrobe.pieces);
        pieces.is_some_and(|pieces| !pieces.is_empty())
    }
}

impl Shared {
    fn new(
        costumes: Costumes,
        stock: &mut Stock,
        binds: &mut Assets<SkinnedMeshInverseBindposes>,
    ) -> Self {
        let images = costumes.images.into_iter();
        let images: Vec<_> = images.map(|image| stock.images.add(image)).collect();
        let things = things::prepare(&costumes.wardrobe, costumes.things, stock, &images);
        let pieces = costumes.pieces.into_iter().map(|skins| {
            let mut keep = |cut: Cut<Vec<Mat4>, Mesh>| Cut {
                bones: cut.bones,
                binds: binds.add(cut.binds),
                forms: (cut.forms.into_iter())
                    .map(|mesh| stock.meshes.add(mesh))
                    .collect(),
                space: cut.space,
            };
            let skins = skins.into_iter();
            skins
                .map(|skin| skin.into_iter().map(&mut keep).collect())
                .collect()
        });
        Shared {
            pieces: pieces.collect(),
            images,
            things,
            wardrobe: costumes.wardrobe,
        }
    }

    /// Spawns the bones of a body, with everything that belongs to them.
    fn rig(&self, commands: &mut Commands, character: Entity, body: &Piece) -> (Rig, Skeleton) {
        let turn = Quat::from_rotation_x(-FRAC_PI_2);
        let place = Transform::from_rotation(turn).with_scale(Vec3::splat(METERS))
            * Transform::from_matrix(self.wardrobe.place.into());
        let root = (place, Visibility::default(), ChildOf(character));
        let root = commands.spawn(root).id();
        let mut skeleton = Skeleton::new(place);
        let bones = hang(commands, &mut skeleton, &body.bones, root, |_| None);
        for swing in &body.swings {
            skeleton.let_swing(*swing, &bones);
        }
        for place in &self.wardrobe.attachments {
            let above = place.parent.map(|bone| bones[bone]);
            spawn_joint(commands, &mut skeleton, place, root, above);
        }
        skeleton.keep(bones.len());
        if let Some(physique) = &self.wardrobe.physique {
            commands.entity(character).insert(Moves(physique.clone()));
        }
        let morphs = vec![0.0; self.wardrobe.morphs.len()];
        // Nobody has as many as would be too many.
        if let (false, Ok(morphs)) = (morphs.is_empty(), MorphWeights::new(morphs, None)) {
            commands.entity(character).insert(morphs);
        }
        let limbs = &self.wardrobe.ragdoll.limbs;
        for limb in limbs {
            let fall = Falls(limb.body.clone());
            let bone = skeleton.entity(bones[limb.bone]);
            commands.entity(bone).insert(fall);
        }
        for joint in &self.wardrobe.ragdoll.joints {
            let ends = joint
                .limbs
                .map(|limb| skeleton.entity(bones[limbs[limb].bone]));
            let place = Transform::from_translation(joint.places[0]).with_rotation(joint.turns[0]);
            let link = Links {
                joint: *joint,
                bones: ends,
            };
            commands.spawn((link, place, ChildOf(ends[0])));
        }
        let rig = Rig {
            root,
            outfit: String::new(),
            worn: Vec::new(),
            faces: Vec::new(),
            form: 0,
        };
        (rig, skeleton)
    }

    /// Puts an outfit on, in place of the one before.
    fn dress(
        &self,
        commands: &mut Commands,
        stock: &mut Stock,
        (rig, skeleton): (&mut Rig, &mut Skeleton),
        body: &Piece,
        (entity, character): (Entity, &Character),
    ) {
        skeleton.undress();
        let known = body.bones.iter().enumerate();
        let known: HashMap<_, _> = known.map(|(number, bone)| (&*bone.name, number)).collect();
        let outfit = self.wardrobe.dress(&character.outfit, &character.face);
        for problem in &outfit.problems {
            warn!("A part of an outfit is missing: {problem}");
        }
        let (mut worn, mut faces) = (Vec::new(), Vec::new());
        for one in outfit.worn {
            let piece = &self.wardrobe.pieces[one.piece];
            let bones = hang(commands, skeleton, &piece.bones, rig.root, |name| {
                known.get(name).copied()
            });
            let new = bones.iter().filter(|bone| **bone >= body.bones.len());
            worn.extend(new.map(|bone| skeleton.entity(*bone)));
            if one.piece > 0 {
                // The bones of the body only swing as the body says.
                let is_own = |swing: &&Swing| bones[swing.bone] >= body.bones.len();
                for swing in piece.swings.iter().filter(is_own) {
                    skeleton.let_swing(*swing, &bones);
                }
            }
            let mut materials = one.materials.iter();
            for (skin, from) in self.pieces[one.piece].iter().zip(&piece.meshes) {
                let joints = from.binds.iter().map(|bind| bones[bind.bone]);
                let joints: Vec<_> = joints.map(|bone| skeleton.entity(bone)).collect();
                for (cut, material) in skin.iter().zip(&mut materials) {
                    let forms = Forms(cut.forms.clone());
                    let mut part = commands.spawn((
                        Mesh3d(forms.get(rig.form).clone()),
                        forms,
                        cut.space,
                        RenderLayers::layer(MAP_LAYER),
                        ChildOf(rig.root),
                    ));
                    // A stiff mesh stays where the whole body is.
                    if !cut.bones.is_empty() {
                        let joints = cut.bones.iter().map(|bone| joints[*bone]);
                        part.insert((
                            SkinnedMesh {
                                inverse_bindposes: cut.binds.clone(),
                                joints: joints.collect(),
                            },
                            DynamicSkinnedMeshBounds,
                        ));
                    }
                    if one.piece == 0 && !self.wardrobe.morphs.is_empty() {
                        part.insert(MeshMorphWeights::Reference(entity));
                    }
                    if !(piece.casts_shadow && material.casts_shadow) {
                        part.insert(NotShadowCaster);
                    }
                    let coat = stock.coat(material, &self.images);
                    if matches!(coat, Coat::Face(_)) {
                        faces.push(part.id());
                    }
                    cover(&mut part, coat);
                    worn.push(part.id());
                }
            }
        }
        for old in mem::replace(&mut rig.worn, worn) {
            // Some hang on others, which are gone already.
            commands.entity(old).try_despawn();
        }
        rig.faces = faces;
        rig.outfit.clone_from(&character.outfit);
    }

    /// Shows another face, while everything else stays the same.
    fn make_face(
        &self,
        commands: &mut Commands,
        stock: &mut Stock,
        rig: &Rig,
        character: &Character,
    ) {
        let outfit = self.wardrobe.dress(&character.outfit, &character.face);
        let materials = outfit.worn.iter().flat_map(|one| &one.materials);
        let faces = materials.filter(|material| matches!(material.kind, Kind::Face(_)));
        for (part, face) in rig.faces.iter().zip(faces) {
            if let Coat::Face(face) = stock.coat(face, &self.images) {
                commands.entity(*part).insert(face);
            }
        }
    }
}

/// Gives a part of a character its material.
pub(super) fn cover(part: &mut EntityCommands, coat: Coat) {
    match coat {
        Coat::Surface { material, .. } => part.insert(material),
        Coat::Face(face) => part.insert(face),
        Coat::Wings(wings) => part.insert(wings),
        Coat::Glass(glass) => part.insert(glass),
        Coat::Water(water) => part.insert(water),
    };
}

/// Adds a bone or a named place to a skeleton, with an entity that gets its place in the world.
fn spawn_joint(
    commands: &mut Commands,
    skeleton: &mut Skeleton,
    bone: &Bone,
    root: Entity,
    above: Option<usize>,
) -> usize {
    let on = above.map_or(root, |above| skeleton.entity(above));
    // Without a `Transform`, Bevy leaves the place alone that the skeleton calculates.
    let joint = (
        Name::new(bone.name.clone()),
        GlobalTransform::default(),
        ChildOf(on),
    );
    let place = Placed {
        place: bone.place,
        turn: bone.turn,
    };
    skeleton.hang(commands.spawn(joint).id(), above, place)
}

/// Adds all bones that are not `known` by their names, and returns the numbers of all of them.
fn hang(
    commands: &mut Commands,
    skeleton: &mut Skeleton,
    bones: &[Bone],
    root: Entity,
    known: impl Fn(&str) -> Option<usize>,
) -> Vec<usize> {
    let mut all: Vec<usize> = Vec::with_capacity(bones.len());
    for bone in bones {
        let number = known(&bone.name).unwrap_or_else(|| {
            let above = bone.parent.map(|parent| all[parent]);
            spawn_joint(commands, skeleton, bone, root, above)
        });
        all.push(number);
    }
    all
}

/// Spawns new characters, and gives others a new outfit.
pub(super) fn dress(
    mut commands: Commands,
    mut cast: ResMut<Cast>,
    mut stock: Stock,
    mut binds: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut characters: Query<(Entity, Ref<Character>, Option<(&mut Rig, &mut Skeleton)>)>,
) {
    let next = mem::take(&mut cast.bypass_change_detection().next);
    let mut new = Vec::new();
    for costumes in next {
        let species = costumes.wardrobe.species;
        let shared = Shared::new(costumes, &mut stock, &mut binds);
        cast.shared.insert(species, shared);
        cast.version += u32::from(species == Species::Mouse);
        new.push(species);
    }
    let mut is_dressed = false;
    for (entity, character, rig) in &mut characters {
        let shared = cast.shared.get(&character.species);
        let Some((shared, body)) =
            shared.and_then(|shared| Some((shared, shared.wardrobe.pieces.first()?)))
        else {
            if let Some((rig, _)) = rig {
                commands.entity(rig.root).despawn();
                commands
                    .entity(entity)
                    .remove::<(Rig, Skeleton, Moves, MorphWeights)>();
            }
            continue;
        };
        match rig {
            Some((mut rig, mut skeleton)) if !new.contains(&character.species) => {
                if !character.is_changed() {
                    continue;
                }
                if rig.outfit == character.outfit {
                    shared.make_face(&mut commands, &mut stock, &rig, &character);
                    continue;
                }
                is_dressed = true;
                shared.dress(
                    &mut commands,
                    &mut stock,
                    (&mut rig, &mut skeleton),
                    body,
                    (entity, &character),
                );
            }
            old => {
                is_dressed = true;
                if let Some((old, _)) = old {
                    commands.entity(old.root).despawn();
                }
                let (mut rig, mut skeleton) = shared.rig(&mut commands, entity, body);
                shared.dress(
                    &mut commands,
                    &mut stock,
                    (&mut rig, &mut skeleton),
                    body,
                    (entity, &character),
                );
                commands.entity(entity).insert((rig, skeleton));
            }
        }
    }
    if is_dressed {
        cast.fresh = FRESH;
    }
}

/// Turns eyes to where they look, also those of new faces.
pub(super) fn look(
    mut commands: Commands,
    characters: Query<(&Gaze, &Rig), Or<(Changed<Gaze>, Changed<Rig>)>>,
) {
    for (gaze, rig) in &characters {
        // Another material for each place would be slow.
        let [x, y] = gaze.0.to_array().map(|place| {
            let place = place.clamp(-1.0, 1.0) * f32::from(i16::MAX);
            u32::from((place as i16).cast_unsigned())
        });
        for face in &rig.faces {
            commands.entity(*face).try_insert(MeshTag::new(x | y << 16));
        }
    }
}

/// Lets shadows follow characters that came, moved, dressed or left, and carried objects.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(super) fn notice(
    mut cast: ResMut<Cast>,
    mut casters: ResMut<Casters>,
    objects: Res<Objects>,
    bodies: Query<(&Skeleton, &InheritedVisibility)>,
    things: Query<(&GlobalTransform, &InheritedVisibility), With<Moving>>,
    moved: Query<
        (),
        Or<(
            Changed<Skeleton>,
            (With<Moving>, Changed<GlobalTransform>),
            Changed<MorphWeights>,
        )>,
    >,
    shown: Query<
        (),
        (
            Or<(With<Skeleton>, With<Moving>)>,
            Changed<InheritedVisibility>,
        ),
    >,
    mut left: (RemovedComponents<Skeleton>, RemovedComponents<Moving>),
) {
    let count = left.0.read().count() + left.1.read().count();
    if count > 0 || cast.fresh > 0 || !shown.is_empty() {
        casters.looks += 1;
        cast.fresh = cast.fresh.saturating_sub(1);
    }
    if !moved.is_empty() {
        casters.moves += 1;
    }
    let bodies = bodies.iter().filter(|(_, visibility)| visibility.get());
    let bones = bodies.flat_map(|(skeleton, _)| skeleton.places());
    let things = things.iter().filter(|(_, visibility)| visibility.get());
    let things = things.map(|(place, _)| place.translation());
    let all = bones.chain(things).chain(objects.carried_corners());
    casters.bones = all.collect();
}

#[cfg(test)]
mod tests {
    use bevy_hanabi::EffectAsset;

    use bevy::math::Affine3A;

    use super::*;
    use crate::map::materials::{face::Face, glass::Glass, ground::Painted};
    use crate::map::materials::{surface::Surface, water::Water, wings::Wings};
    use crate::map::sprites::clouds::Cover;
    use crate::map::things::Thing;

    /// Returns a program without a window that only dresses characters.
    fn program() -> App {
        let mut app = App::new();
        app.init_resource::<Cast>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .init_resource::<Assets<Surface>>()
            .init_resource::<Assets<Water>>()
            .init_resource::<Assets<Glass>>()
            .init_resource::<Assets<Face>>()
            .init_resource::<Assets<Wings>>()
            .init_resource::<Assets<Painted>>()
            .init_resource::<Assets<Cover>>()
            .init_resource::<Assets<EffectAsset>>()
            .add_systems(Update, dress);
        app
    }

    /// Returns the only thing with this name.
    fn named(app: &mut App, name: &str) -> Option<Entity> {
        let mut names = app.world_mut().query::<(Entity, &Name)>();
        let mut found = names.iter(app.world()).filter(|(_, own)| &***own == name);
        let entity = found.next().map(|(entity, _)| entity);
        assert!(found.next().is_none(), "there are several {name}");
        entity
    }

    #[test]
    fn physics_values_are_on_their_bones() {
        let mut app = program();
        app.world_mut().spawn(Character {
            outfit: "top=sleeve".to_owned(),
            ..default()
        });
        app.update();
        assert_eq!(named(&mut app, "arm"), None, "there is no wardrobe yet");
        app.world_mut()
            .resource_mut::<Cast>()
            .show(Costumes::sample());
        app.update();

        let mut find = |name| named(&mut app, name).unwrap();
        let [arm, hand, cuff, hold] = ["arm", "hand", "cuff", "hold"].map(&mut find);
        let world = app.world_mut();
        for (number, bone) in [(1, arm), (2, hand)] {
            let fall = world.get::<Falls>(bone).unwrap();
            let solid = fall.0.colliders[0].solid;
            let end = Vec3::X * number as f32;
            assert!(matches!(solid, lycan_map::Solid::Capsule { ends: [_, to], .. } if to == end));
        }
        let mut links = world.query::<(&Links, &ChildOf, &Transform)>();
        let (link, ChildOf(on), place) = links.single(world).unwrap();
        assert_eq!((link.bones, *on), ([arm, hand], arm));
        assert_eq!(place.translation, link.joint.places[0]);
        assert_eq!(world.get::<ChildOf>(hold).unwrap().0, hand);
        // Clothes hang on the bones of the body.
        assert_eq!(world.get::<ChildOf>(cuff).unwrap().0, arm);
        let mut skeletons = world.query::<&Skeleton>();
        assert!(skeletons.single(world).unwrap().has_new_swings());
    }

    #[test]
    fn things_have_parts_while_there_is_a_wardrobe() {
        let mut app = program();
        app.add_systems(Update, things::show.after(dress));
        let known = Thing("upgrades.rod_1".into());
        let thing = app.world_mut().spawn(known.clone()).id();
        let count = |app: &App| {
            let parts = app.world().get::<Children>(thing);
            parts.map_or(0, |parts| parts.len())
        };
        app.update();
        assert_eq!(count(&app), 0);
        for name in [known, Thing("unknown".into())] {
            let is_known = usize::from(&*name.0 != "unknown");
            app.world_mut().entity_mut(thing).insert(name);
            let mut cast = app.world_mut().resource_mut::<Cast>();
            cast.show(Costumes::sample());
            app.update();
            assert_eq!(count(&app), is_known);
            app.world_mut().resource_mut::<Cast>().clear();
            app.update();
            assert_eq!(count(&app), 0);
        }
    }

    #[test]
    fn nobody_has_a_body_without_a_wardrobe() {
        let mut app = program();
        let character = app.world_mut().spawn(Character::default()).id();
        for _ in 0..2 {
            let mut cast = app.world_mut().resource_mut::<Cast>();
            cast.show(Costumes::sample());
            app.update();
            assert!(app.world().resource::<Cast>().is_ready());
            assert!(named(&mut app, "arm").is_some());

            app.world_mut().resource_mut::<Cast>().clear();
            app.update();
            assert!(!app.world().resource::<Cast>().is_ready());
            assert_eq!(named(&mut app, "arm"), None);
            assert!(!app.world().entity(character).contains::<Rig>());
        }
    }

    #[test]
    fn a_new_wardrobe_leaves_other_species_alone() {
        let mut app = program();
        let player = app.world_mut().spawn(Character::default()).id();
        let duck = Character {
            species: Species::Duck,
            ..default()
        };
        let duck = app.world_mut().spawn(duck).id();
        let root = |app: &App, who| app.world().get::<Rig>(who).map(|rig| rig.root);
        let show = |app: &mut App, species| {
            let mut costumes = Costumes::sample();
            costumes.wardrobe.species = species;
            costumes.wardrobe.place = Affine3A::from_scale(Vec3::splat(2.0));
            app.world_mut().resource_mut::<Cast>().show(costumes);
            app.update();
        };
        show(&mut app, Species::Mouse);
        assert_eq!(root(&app, duck), None);
        let (own, version) = (root(&app, player), app.world().resource::<Cast>().version());
        assert!(own.is_some());
        show(&mut app, Species::Duck);
        assert_eq!(root(&app, player), own);
        let cast = app.world().resource::<Cast>();
        assert_eq!(cast.version(), version);
        assert!(cast.animations(Species::Duck).is_some());
        assert!(cast.animations(Species::Bee).is_none());
        let place = app.world().get::<Transform>(root(&app, duck).unwrap());
        assert!((place.unwrap().scale.x - 2.0 * METERS).abs() < 1e-6);
    }

    #[test]
    fn a_face_changes_without_new_clothes() {
        let mut app = program();
        let mut costumes = Costumes::faced();
        costumes.images.push(Image::default());
        let mut cast = app.world_mut().resource_mut::<Cast>();
        cast.show(costumes);
        let outfit = "top=sleeve".to_owned();
        let character = Character {
            outfit,
            ..default()
        };
        let character = app.world_mut().spawn(character).id();
        app.update();
        let worn = |app: &App| app.world().get::<Rig>(character).unwrap().worn.clone();
        let shown = |app: &App| {
            let faces = &app.world().get::<Rig>(character).unwrap().faces;
            assert_eq!(faces.len(), 1);
            let face = app.world().get::<MeshMaterial3d<Face>>(faces[0]);
            face.unwrap().0.clone()
        };
        let (clothes, own) = (worn(&app), shown(&app));
        for face in ["smug", ""] {
            let mut character = app.world_mut().get_mut::<Character>(character).unwrap();
            face.clone_into(&mut character.face);
            app.update();
            assert_eq!(worn(&app), clothes);
            assert_ne!(shown(&app), own);
        }
    }

    #[test]
    fn clothes_never_let_bones_of_the_body_swing() {
        let mut app = program();
        let mut costumes = Costumes::sample();
        let sleeve = &mut costumes.wardrobe.pieces[1];
        let arm = Swing {
            bone: 0,
            ..sleeve.swings[0]
        };
        sleeve.swings.push(arm);
        app.world_mut().resource_mut::<Cast>().show(costumes);
        let character = app.world_mut().spawn(Character::default()).id();
        for outfit in ["top=sleeve", ""] {
            let mut dressed = app.world_mut().get_mut::<Character>(character).unwrap();
            outfit.clone_into(&mut dressed.outfit);
            app.update();
            let mut skeleton = app.world_mut().get_mut::<Skeleton>(character).unwrap();
            let arm = skeleton.place(1);
            skeleton.swing(&Transform::default(), None);
            assert_eq!(skeleton.place(1), arm);
        }
    }

    #[test]
    fn a_new_outfit_keeps_the_pose() {
        let mut app = program();
        let mut cast = app.world_mut().resource_mut::<Cast>();
        cast.show(Costumes::sample());
        let character = app.world_mut().spawn(Character::default()).id();
        app.update();
        assert_eq!(named(&mut app, "cuff"), None);
        let count = app.world().entities().count_spawned();

        let arm = named(&mut app, "arm").unwrap();
        let mut skeleton = app.world_mut().get_mut::<Skeleton>(character).unwrap();
        let mut pose = [0, 1].map(|bone| skeleton.place(bone).unwrap());
        pose[1].turn = Quat::from_rotation_z(1.0);
        skeleton.pose(&pose);
        for (outfit, has_cuff) in [("top=sleeve", true), ("", false)] {
            outfit.clone_into(
                &mut app
                    .world_mut()
                    .get_mut::<Character>(character)
                    .unwrap()
                    .outfit,
            );
            app.update();
            assert_eq!(named(&mut app, "arm"), Some(arm));
            let skeleton = app.world().get::<Skeleton>(character).unwrap();
            assert_eq!(
                (skeleton.entity(1), skeleton.place(1)),
                (arm, Some(pose[1]))
            );
            assert_eq!(named(&mut app, "cuff").is_some(), has_cuff);
        }
        assert_eq!(app.world().entities().count_spawned(), count);
        app.world_mut().despawn(character);
        assert_eq!(named(&mut app, "arm"), None);
    }
}
