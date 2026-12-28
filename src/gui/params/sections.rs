//! The sections of a device: the parameters that show side by side.

use sounder_dsp::ParamInfo;

use crate::gui::layouts::Layout as HandLayout;

/// The last words of the four envelope stage names, in stage order.
const STAGES: [&str; 4] = ["attack", "decay", "sustain", "release"];

/// One section of a device: a name for people and the indices of its parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The name, or empty for a section without a header.
    pub name: &'static str,
    /// The parameter indices, in the order of the knobs.
    pub params: Vec<usize>,
}

/// Give the parameters that a collapsed box shows: the favorites, else the
/// parameters of `names` that exist, else the first parameters. At most
/// [`crate::gui::layouts::MAIN_PARAMS`].
pub fn main_indices(infos: &[ParamInfo], names: &[&str], favorites: &[usize]) -> Vec<usize> {
    let max = crate::gui::layouts::MAIN_PARAMS;
    let mut list: Vec<usize> = favorites
        .iter()
        .copied()
        .filter(|i| *i < infos.len())
        .collect();
    if list.is_empty() {
        list = names
            .iter()
            .filter_map(|name| infos.iter().position(|info| info.name == *name))
            .collect();
    }
    if list.is_empty() {
        list = (0..infos.len()).collect();
    }
    list.truncate(max);
    list
}

/// Give the sections of a device: the hand-made layout, or the runs of the
/// same parameter group. A parameter that the layout does not name goes to
/// a last section "More".
pub fn sections(infos: &[ParamInfo], layout: Option<HandLayout>) -> Vec<Section> {
    let Some(layout) = layout else {
        let mut list: Vec<Section> = Vec::new();
        for (index, info) in infos.iter().enumerate() {
            match list.last_mut() {
                Some(section) if section.name == info.group => section.params.push(index),
                _ => list.push(Section {
                    name: info.group,
                    params: vec![index],
                }),
            }
        }
        return list;
    };
    let mut used = vec![false; infos.len()];
    let mut list: Vec<Section> = layout
        .iter()
        .map(|(name, params)| Section {
            name,
            params: params
                .iter()
                .filter_map(|param| infos.iter().position(|info| info.name == *param))
                .inspect(|index| used[*index] = true)
                .collect(),
        })
        .filter(|section| !section.params.is_empty())
        .collect();
    let rest: Vec<usize> = (0..infos.len()).filter(|index| !used[*index]).collect();
    if !rest.is_empty() {
        list.push(Section {
            name: "More",
            params: rest,
        });
    }
    list
}

/// Find the envelopes in the parameters `params`: the indices of the attack,
/// decay, sustain and release parameters with the same name before the stage
/// word (for example `Amp attack`, ..., `Amp release`, or `Attack`, ..., `Release`).
pub(super) fn envelopes(infos: &[ParamInfo], params: &[usize]) -> Vec<[usize; 4]> {
    let stage_of = |index: usize| {
        let name = infos.get(index)?.name.to_ascii_lowercase();
        let (prefix, last) = name.rsplit_once(' ').unwrap_or(("", name.as_str()));
        let stage = STAGES.iter().position(|s| *s == last)?;
        Some((prefix.to_owned(), stage))
    };
    let mut found: Vec<(String, [Option<usize>; 4])> = Vec::new();
    for &index in params {
        let Some((prefix, stage)) = stage_of(index) else {
            continue;
        };
        match found.iter_mut().find(|(p, _)| *p == prefix) {
            Some((_, stages)) => stages[stage] = Some(index),
            None => {
                let mut stages = [None; 4];
                stages[stage] = Some(index);
                found.push((prefix, stages));
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(_, [a, d, s, r])| Some([a?, d?, s?, r?]))
        .collect()
}

/// Give the knob label of a parameter in a section: the name without the
/// section name in front, for example `Freq` for `Mid 1 freq` in `Mid 1`.
pub(super) fn short_name<'a>(name: &'a str, section: &str) -> std::borrow::Cow<'a, str> {
    let rest = name
        .get(..section.len())
        .filter(|start| !section.is_empty() && start.eq_ignore_ascii_case(section))
        .and_then(|_| name[section.len()..].strip_prefix(' '))
        .filter(|rest| !rest.is_empty());
    match rest {
        Some(rest) => {
            let mut chars = rest.chars();
            let first = chars.next().map(|c| c.to_uppercase().to_string());
            std::borrow::Cow::Owned(first.unwrap_or_default() + chars.as_str())
        }
        None => std::borrow::Cow::Borrowed(name),
    }
}
