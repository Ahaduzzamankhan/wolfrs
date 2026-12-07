//! `petgraph` dependency DAG construction and traversal.

use petgraph::graph::DiGraph;
use petgraph::visit::EdgeRef;

use crate::model::Resolution;

/// A dependency graph backed by `petgraph`.
#[derive(Clone, Debug, Default)]
pub struct DependencyGraph {
    graph: DiGraph<String, String>,
}

impl DependencyGraph {
    /// Builds a directed graph of selected packages; edges point to dependencies.
    #[must_use]
    pub fn from_resolution(resolution: &Resolution) -> Self {
        let mut graph = DiGraph::new();
        let mut indices = std::collections::BTreeMap::new();

        for (id, package) in &resolution.packages {
            let index = graph.add_node(package.name.clone());
            indices.insert(id.clone(), index);
        }
        for (id, package) in &resolution.packages {
            let from = indices[id];
            for dependency in &package.dependencies {
                if let Some(to) = indices.get(dependency) {
                    graph.add_edge(from, *to, String::new());
                }
            }
        }

        Self { graph }
    }

    /// Returns number of nodes.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.graph.node_count()
    }

    /// Returns number of edges.
    #[must_use]
    pub fn edge_count(&self) -> usize {
        self.graph.edge_count()
    }

    /// Whether the graph has a cycle.
    #[must_use]
    pub fn is_cyclic(&self) -> bool {
        petgraph::algo::is_cyclic_directed(&self.graph)
    }

    /// Returns a topological ordering if acyclic.
    #[must_use]
    pub fn topological_order(&self) -> Option<Vec<String>> {
        petgraph::algo::toposort(&self.graph, None)
            .ok()
            .map(|nodes| {
                nodes
                    .into_iter()
                    .map(|node| self.graph[node].clone())
                    .collect()
            })
    }

    /// Renders a Cargo-style `wolfrs tree` for `root`.
    #[must_use]
    pub fn render_tree(&self, _resolution: &Resolution, root: &str) -> String {
        let mut output = String::new();
        if let Some(index) = self
            .graph
            .node_indices()
            .find(|index| self.graph[*index] == root)
        {
            output.push_str(&self.graph[index]);
            output.push('\n');
            self.print_children(index, "", &mut output, &mut Vec::new());
        }
        output
    }

    fn print_children(
        &self,
        index: petgraph::graph::NodeIndex,
        prefix: &str,
        output: &mut String,
        stack: &mut Vec<String>,
    ) {
        let name = self.graph[index].clone();
        if stack.contains(&name) {
            output.push_str(prefix);
            output.push_str("(*)\n");
            return;
        }
        let mut neighbors: Vec<String> = self
            .graph
            .edges(index)
            .map(|edge| self.graph[edge.target()].clone())
            .collect();
        neighbors.sort();
        let count = neighbors.len();
        stack.push(name);
        for (position, neighbor) in neighbors.iter().enumerate() {
            let last = position + 1 == count;
            let branch = if last { "└── " } else { "├── " };
            output.push_str(&format!("{prefix}{branch}{neighbor}\n"));
            if let Some(child) = self
                .graph
                .node_indices()
                .find(|index| &self.graph[*index] == neighbor)
            {
                let child_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
                self.print_children(child, &child_prefix, output, stack);
            }
        }
        stack.pop();
    }
}
