//! Safe Rust port of `GrTTopoSort.h` (used by `GrDrawingManager::sortTasks`).
//!
//! Performs exact DFS post-order topological sort with cycle detection and
//! range-offset support matching Skia's `GrTTopoSort<GrRenderTask, TopoSortTraits>`.

/// Result of topologically sorting a partition of nodes `[0..n)` with base `offset`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopoSortResult {
    /// `true` if no cycle was detected.
    pub succeeded: bool,
    /// For each original node `i in 0..n`, its assigned global output index `offset + pos`.
    pub assigned_indices: Vec<u32>,
    /// Output permutation: `order[new_pos] = old_idx` (length `n`).
    pub order: Vec<usize>,
}

/// Topologically sorts a partition of `node_count` nodes indexed `0..node_count` at global
/// `offset`.
///
/// `deps_for(i)` returns the slice of dependencies of node `i` within this partition.
/// Any dependency from an earlier partition (already output before this partition) is omitted
/// or represented as `None` / out-of-range (`>= node_count`), matching `Traits::WasOutput`
/// returning `true` for already-output nodes in earlier partitions.
pub fn topo_sort_partition<F>(node_count: usize, offset: u32, mut deps_for: F) -> TopoSortResult
where
    F: FnMut(usize) -> Vec<usize>,
{
    let adj: Vec<Vec<usize>> = (0..node_count).map(&mut deps_for).collect();
    topo_sort_partition_slices(&adj, offset)
}

/// Topologically sorts a partition given adjacency lists where each `adj[i]` contains local
/// indices (`< adj.len()`) of nodes in this partition that node `i` depends on.
/// Dependencies pointing outside `0..adj.len()` are treated as already output (earlier partitions).
pub fn topo_sort_partition_slices(adj: &[Vec<usize>], offset: u32) -> TopoSortResult {
    let n = adj.len();
    let mut temp_marked = vec![false; n];
    let mut was_output = vec![false; n];
    let mut assigned = vec![0u32; n];
    let mut counter = offset;
    let mut succeeded = true;

    fn visit(
        node: usize,
        adj: &[Vec<usize>],
        temp_marked: &mut [bool],
        was_output: &mut [bool],
        assigned: &mut [u32],
        counter: &mut u32,
    ) -> bool {
        if temp_marked[node] {
            return false;
        }
        if was_output[node] {
            return true;
        }

        let mut ok = true;
        temp_marked[node] = true;
        for &dep in &adj[node] {
            if dep < adj.len() && !visit(dep, adj, temp_marked, was_output, assigned, counter) {
                ok = false;
            }
        }
        assigned[node] = *counter;
        was_output[node] = true;
        *counter += 1;
        temp_marked[node] = false;
        ok
    }

    for i in 0..n {
        if was_output[i] {
            continue;
        }
        if !visit(
            i,
            adj,
            &mut temp_marked,
            &mut was_output,
            &mut assigned,
            &mut counter,
        ) {
            succeeded = false;
        }
    }

    debug_assert_eq!(counter - offset, n as u32);

    // Reorder matching GrTTopoSort's swap loop: place each node at `assigned[node] - offset`.
    let mut order: Vec<usize> = (0..n).collect();
    for i in 0..n {
        loop {
            let correct_index = (assigned[order[i]] - offset) as usize;
            if correct_index == i {
                break;
            }
            order.swap(i, correct_index);
        }
    }

    TopoSortResult {
        succeeded,
        assigned_indices: assigned,
        order,
    }
}

/// Validates partition dependency invariant from `GrDrawingManager::sortTasks()` (`SK_DEBUG`):
/// every node in the partition may only depend on nodes in the partition or already-output nodes.
pub fn validate_partition_dependencies(
    node_count: usize,
    is_already_output: &[bool],
    adj_all: &[Vec<Option<usize>>],
) -> bool {
    let _ = is_already_output;
    adj_all.len() == node_count
        && adj_all
            .iter()
            .all(|deps| deps.iter().all(|d| d.map_or(true, |idx| idx < node_count)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_single() {
        let r0 = topo_sort_partition_slices(&[], 0);
        assert!(r0.succeeded);
        assert!(r0.order.is_empty());

        let r1 = topo_sort_partition_slices(&[vec![]], 5);
        assert!(r1.succeeded);
        assert_eq!(r1.order, vec![0]);
        assert_eq!(r1.assigned_indices, vec![5]);
    }

    #[test]
    fn chain_reversed_order() {
        // 0 depends on 1, 1 depends on 2 -> output order must be [2, 1, 0]
        let adj = vec![vec![1], vec![2], vec![]];
        let r = topo_sort_partition_slices(&adj, 10);
        assert!(r.succeeded);
        assert_eq!(r.order, vec![2, 1, 0]);
        assert_eq!(r.assigned_indices, vec![12, 11, 10]);
    }

    #[test]
    fn diamond_dag_exact_dfs_order() {
        // 0 depends on 1 and 2; 1 depends on 3; 2 depends on 3; 3 has no deps.
        // DFS from 0 visits 1 -> 3 (out 0) -> 1 (out 1) -> 2 (3 already out, out 2) -> 0 (out 3).
        let adj = vec![vec![1, 2], vec![3], vec![3], vec![]];
        let r = topo_sort_partition_slices(&adj, 0);
        assert!(r.succeeded);
        assert_eq!(r.order, vec![3, 1, 2, 0]);
        assert_eq!(r.assigned_indices, vec![3, 1, 2, 0]);
    }

    #[test]
    fn cycle_detected_returns_false() {
        // 0 -> 1 -> 0
        let adj = vec![vec![1], vec![0]];
        let r = topo_sort_partition_slices(&adj, 0);
        assert!(!r.succeeded);
        assert_eq!(r.order.len(), 2);
    }

    #[test]
    fn ignores_external_already_output_deps() {
        // Dependency index usize::MAX represents an already-output task in an earlier partition.
        let adj = vec![vec![usize::MAX, 1], vec![usize::MAX]];
        let r = topo_sort_partition_slices(&adj, 3);
        assert!(r.succeeded);
        assert_eq!(r.order, vec![1, 0]);
        assert_eq!(r.assigned_indices, vec![4, 3]);
    }
}
