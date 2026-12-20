//! Conversion graph + route planner.
//!
//! Nodes are format ids, edges come from backends. Routes are found with a
//! Dijkstra search minimising total edge cost, with two constraints:
//! * at most [`MAX_HOPS`] steps,
//! * a `multi_output` edge may only be the last step.

use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::backend::Edge;

pub const MAX_HOPS: usize = 4;
/// Extra cost per hop so equal-cost routes prefer fewer steps.
const HOP_PENALTY: u32 = 2;

#[derive(Debug, Clone, Serialize)]
pub struct RouteStep {
    pub backend: &'static str,
    pub from: &'static str,
    pub to: &'static str,
    pub multi_output: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Route {
    pub steps: Vec<RouteStep>,
    pub cost: u32,
}

impl Route {
    pub fn from(&self) -> &'static str {
        self.steps.first().map_or("", |s| s.from)
    }
    pub fn to(&self) -> &'static str {
        self.steps.last().map_or("", |s| s.to)
    }
    pub fn backends(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.steps.iter().map(|s| s.backend)
    }
    /// e.g. `docx →[libreoffice] pdf →[native-pdf] png`
    pub fn describe(&self) -> String {
        let mut s = self.from().to_string();
        for st in &self.steps {
            s.push_str(&format!(" →[{}] {}", st.backend, st.to));
        }
        s
    }
}

#[derive(Debug, Clone, Copy)]
struct PEdge {
    to: &'static str,
    cost: u32,
    multi: bool,
    backend: usize,
}

/// Immutable planning graph built from all backends' edges.
pub struct Graph {
    adj: HashMap<&'static str, Vec<PEdge>>,
    backend_ids: Vec<&'static str>,
}

impl Graph {
    /// `backends`: (backend id, its edges). Edges whose formats are not in the
    /// registry are dropped with a debug log.
    pub fn new(backends: &[(&'static str, Vec<Edge>)]) -> Self {
        let mut adj: HashMap<&'static str, Vec<PEdge>> = HashMap::new();
        let mut backend_ids = Vec::new();
        for (i, (id, edges)) in backends.iter().enumerate() {
            backend_ids.push(*id);
            for e in edges {
                let (Some(from), Some(to)) = (crate::format::get(e.from), crate::format::get(e.to)) else {
                    tracing::debug!("backend {id}: edge {}→{} uses an unknown format; ignored", e.from, e.to);
                    continue;
                };
                if from.id == to.id {
                    continue;
                }
                adj.entry(from.id).or_default().push(PEdge {
                    to: to.id,
                    cost: e.cost.max(1),
                    multi: e.multi_output,
                    backend: i,
                });
            }
        }
        Self { adj, backend_ids }
    }

    /// Number of distinct directed (from, to) pairs reachable in one hop.
    pub fn direct_pairs(&self) -> usize {
        let mut set = std::collections::HashSet::new();
        for (from, es) in &self.adj {
            for e in es {
                set.insert((*from, e.to));
            }
        }
        set.len()
    }

    /// Every format some backend can write (the others are source-only, like camera RAW).
    pub fn outputs(&self) -> HashSet<&'static str> {
        self.adj.values().flatten().map(|e| e.to).collect()
    }

    /// All formats that appear in at least one edge.
    pub fn nodes(&self) -> Vec<&'static str> {
        let mut set = std::collections::BTreeSet::new();
        for (f, es) in &self.adj {
            set.insert(*f);
            for e in es {
                set.insert(e.to);
            }
        }
        set.into_iter().collect()
    }

    /// Shortest routes from `from` to every reachable format.
    /// `usable(backend_index)` filters which backends may be used.
    pub fn shortest_all(&self, from: &str, usable: &dyn Fn(usize) -> bool) -> HashMap<&'static str, Route> {
        let Some(from) = crate::format::get(from).map(|f| f.id) else {
            return HashMap::new();
        };

        // State = (node, terminal). Terminal nodes were reached via a
        // multi_output edge and cannot be expanded further.
        type State = (&'static str, bool);
        let mut dist: HashMap<State, u32> = HashMap::new();
        let mut prev: HashMap<State, (State, PEdge)> = HashMap::new();
        let mut hops: HashMap<State, usize> = HashMap::new();
        let mut heap = BinaryHeap::new();

        let start: State = (from, false);
        dist.insert(start, 0);
        hops.insert(start, 0);
        heap.push(Reverse((0u32, from, false)));

        while let Some(Reverse((d, node, terminal))) = heap.pop() {
            let st = (node, terminal);
            if dist.get(&st).is_some_and(|&best| d > best) {
                continue;
            }
            if terminal {
                continue;
            }
            let h = hops[&st];
            if h >= MAX_HOPS {
                continue;
            }
            for e in self.adj.get(node).map_or(&[][..], Vec::as_slice) {
                if !usable(e.backend) || e.to == from {
                    continue;
                }
                let next: State = (e.to, e.multi);
                let nd = d + e.cost + HOP_PENALTY;
                if dist.get(&next).is_none_or(|&cur| nd < cur) {
                    dist.insert(next, nd);
                    prev.insert(next, (st, *e));
                    hops.insert(next, h + 1);
                    heap.push(Reverse((nd, e.to, e.multi)));
                }
            }
        }

        // For each node keep the cheaper of its terminal / non-terminal states.
        let mut best: HashMap<&'static str, (u32, State)> = HashMap::new();
        for (st, d) in &dist {
            if st.0 == from {
                continue;
            }
            match best.get(st.0) {
                Some((bd, _)) if *bd <= *d => {}
                _ => {
                    best.insert(st.0, (*d, *st));
                }
            }
        }

        best.into_iter()
            .map(|(node, (cost, mut st))| {
                let mut steps = Vec::new();
                while let Some((p, e)) = prev.get(&st) {
                    steps.push(RouteStep {
                        backend: self.backend_ids[e.backend],
                        from: p.0,
                        to: st.0,
                        multi_output: e.multi,
                    });
                    st = *p;
                }
                steps.reverse();
                (node, Route { steps, cost })
            })
            .collect()
    }

    pub fn shortest(&self, from: &str, to: &str, usable: &dyn Fn(usize) -> bool) -> Option<Route> {
        let to = crate::format::get(to)?.id;
        self.shortest_all(from, usable).remove(to)
    }

    /// Cheapest route whose *last* edge is provided by backend `last`.
    pub fn shortest_via_last(
        &self,
        from: &str,
        to: &str,
        last: usize,
        usable: &dyn Fn(usize) -> bool,
    ) -> Option<Route> {
        let from = crate::format::get(from)?.id;
        let to = crate::format::get(to)?.id;
        let prefix = self.shortest_all(from, usable);
        let mut best: Option<Route> = None;
        for (mid, edges) in &self.adj {
            for e in edges.iter().filter(|e| e.backend == last && e.to == to) {
                let base = if *mid == from {
                    Some(Route { steps: vec![], cost: 0 })
                } else {
                    prefix
                        .get(mid)
                        .filter(|r| r.steps.len() < MAX_HOPS && !r.steps.iter().any(|s| s.multi_output))
                        .cloned()
                };
                let Some(mut r) = base else { continue };
                r.steps.push(RouteStep { backend: self.backend_ids[last], from: mid, to, multi_output: e.multi });
                r.cost += e.cost + HOP_PENALTY;
                if best.as_ref().is_none_or(|b| r.cost < b.cost) {
                    best = Some(r);
                }
            }
        }
        best
    }

    pub fn backend_index(&self, id: &str) -> Option<usize> {
        self.backend_ids.iter().position(|b| *b == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g() -> Graph {
        Graph::new(&[
            ("a", vec![Edge::new("docx", "pdf", 60), Edge::new("png", "jpg", 10)]),
            ("b", vec![Edge::new("pdf", "png", 10).multi(), Edge::new("pdf", "txt", 10)]),
            ("c", vec![Edge::new("docx", "txt", 200)]),
        ])
    }

    #[test]
    fn via_last() {
        let g = g();
        let c = g.backend_index("c").unwrap();
        let r = g.shortest_via_last("docx", "txt", c, &|_| true).unwrap();
        assert_eq!(r.describe(), "docx →[c] txt");
        assert!(g.shortest_via_last("png", "txt", c, &|_| true).is_none());
    }

    #[test]
    fn outputs_leave_out_source_only_formats() {
        let out = g().outputs();
        assert!(out.contains("pdf") && out.contains("png"));
        assert!(!out.contains("docx"));
    }

    #[test]
    fn multi_hop() {
        let g = g();
        let r = g.shortest("docx", "png", &|_| true).unwrap();
        assert_eq!(r.describe(), "docx →[a] pdf →[b] png");
    }

    #[test]
    fn multi_output_is_terminal() {
        // png reached via multi edge, so png → jpg must not be chained after it.
        let g = g();
        assert!(g.shortest("docx", "jpg", &|_| true).is_none());
    }

    #[test]
    fn prefers_cheaper_and_respects_usable() {
        let g = g();
        let r = g.shortest("docx", "txt", &|_| true).unwrap();
        assert_eq!(r.steps.len(), 2);
        let only_c = g.backend_index("c").unwrap();
        let r = g.shortest("docx", "txt", &|i| i == only_c).unwrap();
        assert_eq!(r.steps[0].backend, "c");
    }
}
