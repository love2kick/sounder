//! The voice route of Synth v2 as the project and the presets keep it.
//!
//! A route is a list of links between the blocks of a voice ([`Node`]):
//! the oscillators, the sub oscillator, the noise, the ring modulation, the
//! two filters, the insert effects and the output. Each link has a level.
//! A link into an oscillator modulates its phase. A link that closes a loop
//! reads the signal of the frame before (feedback).
//!
//! An empty list is the fixed flow of the older synth: all sources into
//! filter 1, then filter 2 in series or in parallel (the "Filter routing"
//! parameter). `sounder_dsp::synth2::route` compiles a patch into the flat
//! schedule of the voices.

use serde::{Deserialize, Serialize};

/// The number of insert effects of a voice.
pub const INSERTS: usize = 4;

/// The number of filters of a voice.
pub const FILTERS: usize = 2;

/// The number of oscillators of a voice.
pub const OSCILLATORS: usize = 3;

/// The largest number of links of a route.
pub const MAX_LINKS: usize = 32;

/// The largest number of points of a drawn filter response.
pub const MAX_RESPONSE_POINTS: usize = 32;

/// The lowest and the highest level of a link.
pub const LEVEL_RANGE: (f32, f32) = (-2.0, 2.0);

/// A block of a voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Node {
    /// Oscillator 1 to 3 (0 to 2). An input modulates its phase.
    Osc(u8),
    /// The sub oscillator.
    Sub,
    /// The noise oscillator.
    Noise,
    /// The ring modulation of oscillators 1 and 2.
    Ring,
    /// Filter 1 or 2 (0 or 1).
    Filter(u8),
    /// Insert effect 1 to 4 (0 to 3).
    Insert(u8),
    /// The output of the voice: the amplifier.
    Out,
}

/// The number of nodes (see [`Node::index`]).
pub const NODES: usize = 13;

impl Node {
    /// All nodes in the order of [`Node::index`].
    pub const ALL: [Node; NODES] = [
        Node::Osc(0),
        Node::Osc(1),
        Node::Osc(2),
        Node::Sub,
        Node::Noise,
        Node::Ring,
        Node::Filter(0),
        Node::Filter(1),
        Node::Insert(0),
        Node::Insert(1),
        Node::Insert(2),
        Node::Insert(3),
        Node::Out,
    ];

    /// Give the dense index of the node, from 0 to [`NODES`] - 1.
    pub fn index(self) -> usize {
        match self {
            Node::Osc(n) => usize::from(n),
            Node::Sub => 3,
            Node::Noise => 4,
            Node::Ring => 5,
            Node::Filter(n) => 6 + usize::from(n),
            Node::Insert(n) => 8 + usize::from(n),
            Node::Out => 12,
        }
    }

    /// Tell if the node exists: the numbers of oscillators, filters and inserts are in range.
    pub fn is_valid(self) -> bool {
        match self {
            Node::Osc(n) => usize::from(n) < OSCILLATORS,
            Node::Filter(n) => usize::from(n) < FILTERS,
            Node::Insert(n) => usize::from(n) < INSERTS,
            _ => true,
        }
    }

    /// Tell if a link can go into the node. The sub oscillator, the noise
    /// and the ring modulation have no input.
    pub fn takes_input(self) -> bool {
        !matches!(self, Node::Sub | Node::Noise | Node::Ring)
    }

    /// Tell if a link can come from the node: all nodes but the output.
    pub fn gives_output(self) -> bool {
        self != Node::Out
    }

    /// Tell if the node makes a signal from no input.
    pub fn is_source(self) -> bool {
        matches!(self, Node::Osc(_) | Node::Sub | Node::Noise | Node::Ring)
    }

    /// Give the name for people, for example "Osc 1" or "FX 2".
    pub fn name(self) -> &'static str {
        const NAMES: [&str; NODES] = [
            "Osc 1", "Osc 2", "Osc 3", "Sub", "Noise", "Ring", "Filter 1", "Filter 2", "FX 1",
            "FX 2", "FX 3", "FX 4", "Out",
        ];
        NAMES[self.index()]
    }

    /// Read a node from a word: `osc1`, `sub`, `noise`, `ring`, `filter1`,
    /// `fx1` (or `insert1`) and `out`, without case, with or without a space
    /// before the number.
    pub fn parse(word: &str) -> Option<Node> {
        let word: String = word
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        let numbered = |prefix: &str| -> Option<u8> {
            let n: u8 = word.strip_prefix(prefix)?.parse().ok()?;
            n.checked_sub(1)
        };
        let node = match word.as_str() {
            "sub" => Node::Sub,
            "noise" => Node::Noise,
            "ring" => Node::Ring,
            "out" => Node::Out,
            _ => numbered("osc")
                .map(Node::Osc)
                .or_else(|| numbered("filter").map(Node::Filter))
                .or_else(|| {
                    numbered("fx")
                        .or_else(|| numbered("insert"))
                        .map(Node::Insert)
                })?,
        };
        node.is_valid().then_some(node)
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// A link from the output of one node to the input of another node.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// The node that gives the signal.
    pub from: Node,
    /// The node that gets the signal.
    pub to: Node,
    /// The gain of the link (see [`LEVEL_RANGE`]). For a link into an
    /// oscillator: the depth of the phase modulation.
    pub level: f32,
}

impl Link {
    /// Make a link with the level 1.
    pub fn new(from: Node, to: Node) -> Self {
        Self {
            from,
            to,
            level: 1.0,
        }
    }

    /// Tell if the link can exist: both nodes exist, the output of `from`
    /// and the input of `to` exist, and the level is a number.
    pub fn is_valid(&self) -> bool {
        self.from.is_valid()
            && self.to.is_valid()
            && self.from.gives_output()
            && self.to.takes_input()
            && self.level.is_finite()
    }
}

/// The voice route of a synth and the drawn responses of its filters.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoutePatch {
    /// The links. Empty: the fixed flow of the older synth.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    /// The response of the "Drawn" type of each filter: points `[x, y]` from
    /// 0 to 1 with a straight line between them, `x` in order. `x` goes
    /// from 4 octaves below the cutoff to 4 octaves above it, `y` from -24
    /// dB to +24 dB (0.5 is 0 dB). Empty: the default response
    /// ([`DEFAULT_RESPONSE`]).
    pub responses: [Vec<[f32; 2]>; FILTERS],
}

/// The response of a "Drawn" filter without points: a low pass with a peak at the cutoff.
pub const DEFAULT_RESPONSE: [[f32; 2]; 5] =
    [[0.0, 0.5], [0.4, 0.55], [0.5, 0.75], [0.6, 0.3], [1.0, 0.0]];

impl RoutePatch {
    /// Tell if the patch has no link and no drawn response.
    pub fn is_empty(&self) -> bool {
        self.links.is_empty() && self.responses.iter().all(Vec::is_empty)
    }

    /// Give the patch with only valid links (see [`Link::is_valid`]), one
    /// link for each pair of nodes, the levels in [`LEVEL_RANGE`], at most
    /// [`MAX_LINKS`] links, and the response points in their range, in
    /// order of `x` and at most [`MAX_RESPONSE_POINTS`] for each filter.
    pub fn normalized(mut self) -> Self {
        let mut links: Vec<Link> = Vec::with_capacity(self.links.len());
        for link in self.links.into_iter().filter(Link::is_valid) {
            if !links.iter().any(|l| l.from == link.from && l.to == link.to) {
                links.push(Link {
                    level: link.level.clamp(LEVEL_RANGE.0, LEVEL_RANGE.1),
                    ..link
                });
            }
        }
        links.truncate(MAX_LINKS);
        self.links = links;
        for points in &mut self.responses {
            points.retain(|p| p[0].is_finite() && p[1].is_finite());
            for point in points.iter_mut() {
                *point = [point[0].clamp(0.0, 1.0), point[1].clamp(0.0, 1.0)];
            }
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            points.truncate(MAX_RESPONSE_POINTS);
        }
        self
    }

    /// Give the links of the fixed flow: the sources into filter 1, then
    /// filter 2 after filter 1 (`parallel` false) or next to it.
    pub fn classic_links(parallel: bool) -> Vec<Link> {
        let sources = [
            Node::Osc(0),
            Node::Osc(1),
            Node::Osc(2),
            Node::Sub,
            Node::Noise,
            Node::Ring,
        ];
        let mut links: Vec<Link> = sources
            .iter()
            .map(|s| Link::new(*s, Node::Filter(0)))
            .collect();
        if parallel {
            links.extend(sources.iter().map(|s| Link::new(*s, Node::Filter(1))));
            links.push(Link::new(Node::Filter(0), Node::Out));
        } else {
            links.push(Link::new(Node::Filter(0), Node::Filter(1)));
        }
        links.push(Link::new(Node::Filter(1), Node::Out));
        links
    }

    /// Give the links of the preset "Filter into FX": the sources into
    /// filter 1, filter 2, FX 1, FX 2, then the output.
    pub fn filter_into_fx_links() -> Vec<Link> {
        let mut links = Self::classic_links(false);
        links.pop();
        links.extend([
            Link::new(Node::Filter(1), Node::Insert(0)),
            Link::new(Node::Insert(0), Node::Insert(1)),
            Link::new(Node::Insert(1), Node::Out),
        ]);
        links
    }

    /// Give the level of the link from `from` to `to`, or `None` without one.
    pub fn level(&self, from: Node, to: Node) -> Option<f32> {
        self.links
            .iter()
            .find(|l| l.from == from && l.to == to)
            .map(|l| l.level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_indices_are_dense_and_names_read_back() {
        for (index, node) in Node::ALL.iter().enumerate() {
            assert_eq!(node.index(), index);
            assert_eq!(Node::parse(node.name()), Some(*node), "{node}");
        }
        assert_eq!(Node::parse("fx2"), Some(Node::Insert(1)));
        assert_eq!(Node::parse("Insert 4"), Some(Node::Insert(3)));
        assert_eq!(Node::parse("OSC3"), Some(Node::Osc(2)));
        assert_eq!(Node::parse("osc4"), None);
        assert_eq!(Node::parse("filter0"), None);
        assert_eq!(Node::parse("amp"), None);
    }

    #[test]
    fn normalized_drops_bad_and_double_links() {
        let patch = RoutePatch {
            links: vec![
                Link::new(Node::Osc(0), Node::Filter(0)),
                Link {
                    level: 0.3,
                    ..Link::new(Node::Osc(0), Node::Filter(0))
                },
                Link::new(Node::Out, Node::Filter(0)),
                Link::new(Node::Osc(0), Node::Noise),
                Link::new(Node::Osc(5), Node::Out),
                Link {
                    level: 9.0,
                    ..Link::new(Node::Filter(0), Node::Out)
                },
                Link {
                    level: f32::NAN,
                    ..Link::new(Node::Osc(1), Node::Out)
                },
            ],
            responses: [vec![[0.9, 2.0], [-1.0, 0.5]], Vec::new()],
        }
        .normalized();
        assert_eq!(
            patch.links,
            vec![
                Link::new(Node::Osc(0), Node::Filter(0)),
                Link {
                    level: 2.0,
                    ..Link::new(Node::Filter(0), Node::Out)
                },
            ]
        );
        assert_eq!(patch.responses[0], vec![[0.0, 0.5], [0.9, 1.0]]);
        let many = RoutePatch {
            links: (0..40)
                .map(|n| Link {
                    level: n as f32 / 40.0,
                    ..Link::new(Node::ALL[n % 12], Node::Out)
                })
                .chain((0..12).map(|n| Link::new(Node::ALL[n], Node::Insert(0))))
                .chain((0..12).map(|n| Link::new(Node::ALL[n], Node::Insert(1))))
                .collect(),
            ..RoutePatch::default()
        }
        .normalized();
        assert_eq!(many.links.len(), MAX_LINKS);
    }

    #[test]
    fn presets_link_the_sources_to_the_output() {
        let serial = RoutePatch::classic_links(false);
        assert_eq!(serial.len(), 8);
        assert!(serial.contains(&Link::new(Node::Filter(0), Node::Filter(1))));
        let parallel = RoutePatch::classic_links(true);
        assert_eq!(parallel.len(), 14);
        assert!(parallel.contains(&Link::new(Node::Noise, Node::Filter(1))));
        let fx = RoutePatch::filter_into_fx_links();
        assert!(fx.contains(&Link::new(Node::Insert(1), Node::Out)));
        assert!(!fx.contains(&Link::new(Node::Filter(1), Node::Out)));
        assert!(fx.iter().all(Link::is_valid));
    }

    #[test]
    fn a_patch_reads_back_from_ron_and_an_empty_patch_stays_small() {
        let patch = RoutePatch {
            links: RoutePatch::filter_into_fx_links(),
            responses: [Vec::new(), vec![[0.0, 0.2], [1.0, 0.8]]],
        };
        let text = ron::to_string(&patch).unwrap();
        assert_eq!(ron::from_str::<RoutePatch>(&text).unwrap(), patch);
        assert_eq!(
            ron::from_str::<RoutePatch>("()").unwrap(),
            RoutePatch::default()
        );
        assert!(RoutePatch::default().is_empty());
        assert_eq!(patch.level(Node::Insert(0), Node::Insert(1)), Some(1.0));
        assert_eq!(patch.level(Node::Out, Node::Insert(1)), None);
    }
}
