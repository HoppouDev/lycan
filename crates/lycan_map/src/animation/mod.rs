//! Reads how characters move, which are animations and a graph that says when they play.

mod actor;
mod clip;
mod graph;
mod pose;
#[cfg(feature = "samples")]
mod samples;

use rayon::prelude::*;

pub use self::actor::Actor;
use self::clip::Clip;
pub use self::clip::Event;
pub use self::graph::Value;
use self::graph::{Graph, Mask};
pub use self::pose::{Placed, Pose};
use crate::error::Error;
use crate::folders::Folders;
use crate::kv3::{self, list, real};
use crate::model::bones::Bone;

/// Has all animations of the body, and says when they play.
#[derive(Clone, Debug)]
pub struct Animations {
    graph: Graph,
    /// Are the animations in the order in which the graph counts them, without broken ones.
    clips: Vec<Option<Clip>>,
}

/// Says how the bones in animations belong to those of the body.
struct Skeleton {
    /// Are the numbers of the bones of the body, in the order of animations.
    bones: Vec<Option<usize>>,
    /// Is where the bones were when the body was modeled.
    rest: Vec<Placed>,
    /// Are the named shares by which bones of the body follow.
    masks: Vec<(String, Mask)>,
    /// Are the numbers of the morphs of the body, in the order of animations.
    morphs: Vec<Option<usize>>,
}

impl Animations {
    /// Reads a graph and the animations that it names, for a body with these bones and morphs.
    pub(crate) fn read(
        folders: &Folders,
        graph: &str,
        body: &[Bone],
        morphs: &[String],
        problems: &mut Vec<String>,
    ) -> Result<Self, Error> {
        let file = folders.open(graph, "animation graph")?;
        let data = kv3::read(file.block("DATA")?)?;
        let skeleton = kv3::path(&data, "m_skeleton").ok_or(Error::Missing("skeleton"))?;
        let skeleton = Skeleton::read(folders, skeleton, body, morphs)?;
        let names = list(&data, "m_animationSlots").iter();
        let names: Vec<&str> = names.map(|slot| kv3::name(slot).unwrap_or("")).collect();
        let graph = Graph::read(&data, body, &skeleton, names.len(), problems)?;
        let clips = names.par_iter().map(|name| {
            let clip = folders.open(name, "animation");
            clip.and_then(|clip| Clip::read(&clip, &skeleton))
        });
        let clips: Vec<_> = clips.collect();
        let clips = names.iter().zip(clips).map(|(name, clip)| {
            let clip = clip.map_err(|e| problems.push(format!("{name}: {e}")));
            clip.ok()
        });
        Ok(Animations {
            graph,
            clips: clips.collect(),
        })
    }
}

impl Skeleton {
    fn read(
        folders: &Folders,
        name: &str,
        body: &[Bone],
        morphs: &[String],
    ) -> Result<Self, Error> {
        let file = folders.open(name, "skeleton")?;
        let data = kv3::read(file.block("DATA")?)?;
        let names: Vec<_> = list(&data, "m_boneIDs")
            .iter()
            .map(|name| name.as_str().unwrap_or_default())
            .collect();
        let bones = names
            .iter()
            .map(|name| body.iter().position(|bone| bone.name == *name));
        let masks = list(&data, "m_maskDefinitions").iter().filter_map(|mask| {
            let weights = mask.get("m_primaryWeightList")?;
            let bones = list(weights, "m_boneIDs").iter();
            let named = bones.zip(list(weights, "m_weights"));
            let named: Vec<_> = named
                .filter_map(|(bone, weight)| Some((bone.as_str()?, real(weight)?)))
                .collect();
            let mut shares: Vec<f32> = Vec::with_capacity(body.len());
            for bone in body {
                let own = named.iter().find(|(name, _)| *name == bone.name);
                // A bone without a share of its own follows like the one that it hangs on.
                let share = own.map(|(_, share)| *share);
                let share = share.or_else(|| Some(shares[bone.parent?]));
                shares.push(share.unwrap_or(0.0));
            }
            Some((mask.get("m_ID")?.as_str()?.to_owned(), shares.into()))
        });
        let sets = list(&data, "m_floatChannelSets").iter();
        let mut sets =
            sets.filter(|set| set.get("m_ID").and_then(|name| name.as_str()) == Some(clip::MORPHS));
        let names = sets.next().map_or(&[][..], |set| list(set, "m_channelIDs"));
        let morphs = names.iter().map(|name| {
            let name = name.as_str()?;
            morphs.iter().position(|morph| morph == name)
        });
        Ok(Skeleton {
            morphs: morphs.collect(),
            bones: bones.collect(),
            rest: body
                .iter()
                .map(|bone| Placed {
                    place: bone.place,
                    turn: bone.turn,
                })
                .collect(),
            masks: masks.collect(),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::kv3::tests::write;
    use crate::resource::tests::{Packing, file};

    /// Returns the names and bytes of small files with one animation of an arm.
    pub(crate) fn files() -> Vec<(&'static str, Vec<u8>)> {
        let wrap = |data: &Json| file(&[("DATA", &write(data, Packing::Packed))], b"");
        let graph = json!({
            "m_skeleton": { "Path": "body.skel" }, "m_animationSlots": [{ "Path": "wave.anim" }],
            "m_graphDefinition": { "m_rootNodeIdx": 0, "m_controlParameterIDs": [], "m_nodeDefinitions": [
                { "_class": "CClipNode", "m_dataSlotIdx": 0, "m_speedMultiplier": 1.0 },
            ] },
        });
        let skeleton = json!({ "m_boneIDs": ["arm", "root"], "m_maskDefinitions": [] });
        let frames = [(clip::tests::NONE, 0), (clip::tests::QUARTER, u16::MAX)];
        vec![
            (crate::character::GRAPH, wrap(&graph)),
            ("body.skel", wrap(&skeleton)),
            ("wave.anim", clip::tests::compile(&frames, false)),
        ]
    }

    #[test]
    fn bones_without_a_share_follow_like_the_one_they_hang_on() {
        let folder = std::env::temp_dir().join(format!("lycan_map-mask-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let morphs = json!([{ "m_ID": "MorphChannel", "m_channelIDs": ["Hide", "Move"] }]);
        let data = json!({ "m_floatChannelSets": morphs, "m_boneIDs": ["hand", "root", "tail"], "m_maskDefinitions": [
            { "m_ID": "arms", "m_primaryWeightList": { "m_boneIDs": ["arm"], "m_weights": [0.5] } },
        ] });
        let bytes = file(&[("DATA", &write(&data, Packing::Packed))], b"");
        std::fs::write(folder.join("body.skel_c"), bytes).unwrap();
        let body = [("root", None), ("arm", Some(0)), ("hand", Some(1))];
        let body = body.map(|(name, parent)| Bone {
            name: name.to_owned(),
            parent,
            place: glam::Vec3::ZERO,
            turn: glam::Quat::IDENTITY,
        });
        let skeleton = Skeleton::read(
            &Folders::only(folder.clone()),
            "body.skel",
            &body,
            &["Move".to_owned()],
        );
        std::fs::remove_dir_all(folder).unwrap();
        let skeleton = skeleton.unwrap();
        assert_eq!(skeleton.bones, [Some(2), Some(0), None]);
        assert_eq!(skeleton.morphs, [None, Some(0)]);
        assert_eq!(
            skeleton.masks,
            [("arms".to_owned(), [0.0, 0.5, 0.5].into())]
        );
    }
}
