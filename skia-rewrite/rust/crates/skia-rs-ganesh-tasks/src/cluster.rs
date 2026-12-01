//! Safe Rust port of `GrRenderTaskCluster.cpp` (`GrClusterRenderTasks`).
//!
//! Uses a safe index-based doubly-linked list arena (zero `unsafe`) and exact
//! Skia heuristics to cluster consecutive tasks targeting the same `GrSurfaceProxy`
//! without violating formal dependencies or target read/write hazards.

use std::collections::{HashMap, HashSet};

/// Minimal metadata about a task in a clustering span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClusterTaskInfo {
    /// Number of targets (`task->numTargets()`).
    pub num_targets: usize,
    /// First target identifier (`task->target(0)` as a u64, 0 if `num_targets == 0`).
    pub first_target_id: u64,
}

/// Output of `cluster_render_tasks`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClusterResult {
    /// `true` if any reordering occurred.
    pub did_reorder: bool,
    /// Output order of task indices into the input slice (length == input.len()).
    pub order: Vec<usize>,
}

/// Safe index-based doubly-linked list matching `SkTInternalLList<GrRenderTask>`.
struct IndexLList {
    prev: Vec<Option<usize>>,
    next: Vec<Option<usize>>,
    head: Option<usize>,
    tail: Option<usize>,
}

impl IndexLList {
    fn new(capacity: usize) -> Self {
        Self {
            prev: vec![None; capacity],
            next: vec![None; capacity],
            head: None,
            tail: None,
        }
    }

    fn add_to_tail(&mut self, node: usize) {
        self.prev[node] = self.tail;
        self.next[node] = None;
        if let Some(t) = self.tail {
            self.next[t] = Some(node);
        } else {
            self.head = Some(node);
        }
        self.tail = Some(node);
    }

    fn remove(&mut self, node: usize) {
        let p = self.prev[node];
        let n = self.next[node];
        if let Some(prev_node) = p {
            self.next[prev_node] = n;
        } else {
            self.head = n;
        }
        if let Some(next_node) = n {
            self.prev[next_node] = p;
        } else {
            self.tail = p;
        }
        self.prev[node] = None;
        self.next[node] = None;
    }

    fn add_before(&mut self, node: usize, before: usize) {
        let p = self.prev[before];
        self.prev[node] = p;
        self.next[node] = Some(before);
        self.prev[before] = Some(node);
        if let Some(prev_node) = p {
            self.next[prev_node] = Some(node);
        } else {
            self.head = Some(node);
        }
    }

    fn to_vec(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.prev.len());
        let mut cur = self.head;
        while let Some(idx) = cur {
            out.push(idx);
            cur = self.next[idx];
        }
        out
    }
}

/// Exact safe Rust port of `GrClusterRenderTasks`.
///
/// `depends_on_fn(depender_idx, dependee_idx)` must return `true` if:
/// - `dependee` uses any target of `depender` (`dependee->isUsed(depender->target(i))`), OR
/// - `depender` formally depends on `dependee` (`depender->dependsOn(dependee)`).
pub fn cluster_render_tasks<F>(tasks: &[ClusterTaskInfo], mut depends_on_fn: F) -> ClusterResult
where
    F: FnMut(usize, usize) -> bool,
{
    let n = tasks.len();
    if n < 3 {
        return ClusterResult {
            did_reorder: false,
            order: (0..n).collect(),
        };
    }

    let mut llist = IndexLList::new(n);
    let mut last_task_map: HashMap<u64, usize> = HashMap::new();
    let mut did_reorder = false;

    for task_idx in 0..n {
        let info = tasks[task_idx];
        let reordered = if info.num_targets != 1 {
            // Tasks with 0 or multiple targets act as barriers.
            // Matches upstream Skia's GrRenderTaskCluster.cpp lines 105-109 verbatim
            // (removes target(0) when num_targets > 0).
            if info.num_targets > 0 {
                last_task_map.remove(&info.first_target_id);
            }
            false
        } else {
            let target = info.first_target_id;
            let cluster_tail = last_task_map.insert(target, task_idx);
            match cluster_tail {
                None => false,
                Some(tail_idx) => {
                    if Some(tail_idx) == llist.tail {
                        false
                    } else {
                        let moved_head = llist.next[tail_idx];

                        // Walk backward to find the start of the contiguous cluster targeting `target`.
                        let mut cluster_head = tail_idx;
                        while let Some(prev_idx) = llist.prev[cluster_head] {
                            let prev_info = tasks[prev_idx];
                            if prev_info.num_targets == 1 && prev_info.first_target_id == target {
                                cluster_head = prev_idx;
                            } else {
                                break;
                            }
                        }

                        // Check if any moved task depends on any task in the cluster.
                        let mut blocked = false;
                        let mut moved_cur = moved_head;
                        'outer: while let Some(moved) = moved_cur {
                            let mut passed_cur = Some(cluster_head);
                            while passed_cur != moved_head {
                                if let Some(passed) = passed_cur {
                                    if depends_on_fn(moved, passed) {
                                        blocked = true;
                                        break 'outer;
                                    }
                                    passed_cur = llist.next[passed];
                                } else {
                                    break;
                                }
                            }
                            moved_cur = llist.next[moved];
                        }

                        if blocked {
                            false
                        } else {
                            // Pull all moved tasks before cluster_head, preserving their relative order.
                            let mut cur = moved_head;
                            while let Some(moved) = cur {
                                let next_moved = llist.next[moved];
                                llist.remove(moved);
                                llist.add_before(moved, cluster_head);
                                cur = next_moved;
                            }
                            true
                        }
                    }
                }
            }
        };

        did_reorder |= reordered;
        llist.add_to_tail(task_idx);
    }

    ClusterResult {
        did_reorder,
        order: llist.to_vec(),
    }
}

/// Validates a clustered output order against formal dependencies (mirrors `SK_DEBUG` `validate`).
pub fn validate_clustered_order<F>(n: usize, order: &[usize], mut deps_for: F) -> bool
where
    F: FnMut(usize) -> Vec<usize>,
{
    if order.len() != n {
        return false;
    }
    let mut seen: HashSet<usize> = HashSet::with_capacity(n);
    for &t in order {
        if t >= n || !seen.insert(t) {
            return false;
        }
        for dep in deps_for(t) {
            if dep < n && !seen.contains(&dep) {
                return false;
            }
        }
    }
    seen.len() == n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(target: u64) -> ClusterTaskInfo {
        ClusterTaskInfo {
            num_targets: 1,
            first_target_id: target,
        }
    }

    #[test]
    fn fewer_than_three_tasks_never_reorders() {
        let tasks = [t(1), t(2)];
        let res = cluster_render_tasks(&tasks, |_, _| false);
        assert!(!res.did_reorder);
        assert_eq!(res.order, vec![0, 1]);
    }

    #[test]
    fn clusters_aba_into_baa() {
        // Targets: [A, B, A] with no dependencies -> B moves before A -> [B, A, A]
        let tasks = [t(1), t(2), t(1)];
        let res = cluster_render_tasks(&tasks, |_, _| false);
        assert!(res.did_reorder);
        assert_eq!(res.order, vec![1, 0, 2]);
        assert!(validate_clustered_order(3, &res.order, |_| vec![]));
    }

    #[test]
    fn respects_dependency_blocking_reorder() {
        // Targets: [A(0), B(1), A(2)], but B depends on A(0) -> cannot move B before A(0).
        let tasks = [t(1), t(2), t(1)];
        let res = cluster_render_tasks(&tasks, |depender, dependee| depender == 1 && dependee == 0);
        assert!(!res.did_reorder);
        assert_eq!(res.order, vec![0, 1, 2]);
    }

    #[test]
    fn clusters_existing_multi_task_cluster() {
        // [A(0), A(1), B(2), C(3), A(4)] -> B and C move before clusterHead A(0) -> [B, C, A, A, A]
        let tasks = [t(10), t(10), t(20), t(30), t(10)];
        let res = cluster_render_tasks(&tasks, |_, _| false);
        assert!(res.did_reorder);
        assert_eq!(res.order, vec![2, 3, 0, 1, 4]);
    }

    #[test]
    fn multi_target_barrier_prevents_clustering_across_it() {
        // [A(0), multi(A, B)(1), B(2), A(3)]: multi-target barrier clears target A from map.
        let tasks = [
            t(1),
            ClusterTaskInfo {
                num_targets: 2,
                first_target_id: 1,
            },
            t(2),
            t(1),
        ];
        let res = cluster_render_tasks(&tasks, |_, _| false);
        assert!(!res.did_reorder);
        assert_eq!(res.order, vec![0, 1, 2, 3]);
    }
}
