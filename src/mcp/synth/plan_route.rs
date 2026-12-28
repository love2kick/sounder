//! The plan of the voice route.

use serde_json::Value;
use sounder_core::route::{FILTERS, Link, MAX_LINKS, Node, RoutePatch};

use super::plan::Errors;
use super::plan_mods::points;

/// Read `route`: `{"links": [{"from": "Osc 1", "to": "Filter 1", "level": 1}],
/// "responses": [[...], [...]]}`. Empty links give the fixed flow.
pub(super) fn plan_route(
    route: &RoutePatch,
    value: &Value,
    errors: &mut Errors,
) -> Option<RoutePatch> {
    let Value::Object(map) = value else {
        errors.add("route", "give an object with `links` and `responses`.");
        return None;
    };
    let count = errors.0.len();
    let mut new = route.clone();
    if let Some(links) = map.get("links") {
        match links.as_array() {
            Some(list) if list.len() <= MAX_LINKS => {
                new.links = list
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| plan_link(&format!("route.links[{i}]"), item, errors))
                    .collect();
            }
            Some(_) => errors.add(
                "route.links",
                format!("a route has at most {MAX_LINKS} links."),
            ),
            None => errors.add(
                "route.links",
                "give a list of {\"from\", \"to\", \"level\"}.",
            ),
        }
    }
    if let Some(responses) = map.get("responses") {
        match responses.as_array() {
            Some(list) if list.len() <= FILTERS => {
                for (filter, curve) in list.iter().enumerate() {
                    if let Some(points) = points(
                        &format!("route.responses[{filter}]"),
                        curve,
                        sounder_core::route::MAX_RESPONSE_POINTS,
                        errors,
                    ) {
                        new.responses[filter] = points;
                    }
                }
            }
            _ => errors.add(
                "route.responses",
                format!("give {FILTERS} lists of points."),
            ),
        }
    }
    (errors.0.len() == count).then(|| new.normalized())
}

/// Read one link of a route.
fn plan_link(path: &str, item: &Value, errors: &mut Errors) -> Option<Link> {
    let node = |key: &str, errors: &mut Errors| {
        let word = item.get(key).and_then(Value::as_str).unwrap_or_default();
        let node = Node::parse(word);
        if node.is_none() {
            errors.add(
                &format!("{path}.{key}"),
                format!("`{word}` is not a node. Use Osc 1 to 3, Sub, Noise, Ring, Filter 1 or 2, FX 1 to 4 or Out."),
            );
        }
        node
    };
    let (from, to) = (node("from", errors), node("to", errors));
    let Some(level) = item.get("level").map_or(Some(1.0), Value::as_f64) else {
        errors.add(&format!("{path}.level"), "give a number from -2 to 2.");
        return None;
    };
    let link = Link {
        from: from?,
        to: to?,
        level: level as f32,
    };
    if !link.is_valid() {
        errors.add(path, format!("no link from {} to {}: the sub, the noise and the ring take no input, the output gives none.", link.from, link.to));
        return None;
    }
    Some(link)
}
