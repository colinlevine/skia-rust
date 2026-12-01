//! Safe Rust port of `src/gpu/ganesh/GrAuditTrail.cpp`.

use std::collections::HashMap;

use skia_rs_geometry::Rect;

/// Matches `GrAuditTrail::kGrAuditTrailInvalidID`.
pub const GR_AUDIT_TRAIL_INVALID_ID: i32 = -1;

/// Owned audit op entry matching `GrAuditTrail::Op`.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditOp {
    pub name: String,
    pub stack_trace: Vec<String>,
    pub bounds: Rect,
    pub client_id: i32,
    pub ops_task_id: i32,
    pub child_id: i32,
}

/// Owned ops-task node matching `GrAuditTrail::OpNode`.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditOpNode {
    pub bounds: Rect,
    /// Indices into `AuditTrail::op_pool`.
    pub children: Vec<usize>,
    pub proxy_unique_id: u32,
}

/// Output summary matching `GrAuditTrail::OpInfo::Op`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AuditOpInfoEntry {
    pub client_id: i32,
    pub bounds: Rect,
}

/// Output summary matching `GrAuditTrail::OpInfo`.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditOpInfo {
    pub bounds: Rect,
    pub proxy_unique_id: u32,
    pub ops: Vec<AuditOpInfoEntry>,
}

/// Safe Rust implementation of `GrAuditTrail`.
#[derive(Clone, Debug)]
pub struct AuditTrail {
    pub op_pool: Vec<AuditOp>,
    /// Maps `GrOp::uniqueID()` -> index in `ops_task`.
    pub id_lookup: HashMap<u32, usize>,
    /// Maps `client_id` -> indices into `op_pool`.
    pub client_id_lookup: HashMap<i32, Vec<usize>>,
    /// Sentinel `None` entries preserve indices after combining.
    pub ops_task: Vec<Option<AuditOpNode>>,
    pub current_stack_trace: Vec<String>,
    pub client_id: i32,
    pub enabled: bool,
}

impl Default for AuditTrail {
    fn default() -> Self {
        Self::new()
    }
}

impl AuditTrail {
    pub fn new() -> Self {
        Self {
            op_pool: Vec::new(),
            id_lookup: HashMap::new(),
            client_id_lookup: HashMap::new(),
            ops_task: Vec::new(),
            current_stack_trace: Vec::new(),
            client_id: GR_AUDIT_TRAIL_INVALID_ID,
            enabled: false,
        }
    }

    pub fn push_frame(&mut self, frame_name: &str) {
        debug_assert!(self.enabled);
        self.current_stack_trace.push(frame_name.to_owned());
    }

    /// Exact port of `GrAuditTrail::addOp`.
    pub fn add_op(&mut self, op_unique_id: u32, op_name: &str, bounds: Rect, proxy_id: u32) {
        debug_assert!(self.enabled);
        let stack_trace = std::mem::take(&mut self.current_stack_trace);
        let ops_task_id = self.ops_task.len() as i32;
        let op_idx = self.op_pool.len();

        let client_id = if self.client_id != GR_AUDIT_TRAIL_INVALID_ID {
            self.client_id_lookup
                .entry(self.client_id)
                .or_default()
                .push(op_idx);
            self.client_id
        } else {
            GR_AUDIT_TRAIL_INVALID_ID
        };

        self.op_pool.push(AuditOp {
            name: op_name.to_owned(),
            stack_trace,
            bounds,
            client_id,
            ops_task_id,
            child_id: 0,
        });

        self.id_lookup.insert(op_unique_id, ops_task_id as usize);
        self.ops_task.push(Some(AuditOpNode {
            bounds,
            children: vec![op_idx],
            proxy_unique_id: proxy_id,
        }));
    }

    /// Exact port of `GrAuditTrail::opsCombined`.
    /// Returns `true` if both ops were found and combined.
    pub fn ops_combined(
        &mut self,
        consumer_unique_id: u32,
        consumer_bounds: Rect,
        consumed_unique_id: u32,
    ) -> bool {
        let index = match self.id_lookup.get(&consumer_unique_id).copied() {
            Some(i) => i,
            None => return false,
        };
        let consumed_index = match self.id_lookup.get(&consumed_unique_id).copied() {
            Some(i) => i,
            None => return false,
        };
        if index >= self.ops_task.len() || consumed_index >= self.ops_task.len() {
            return false;
        }
        let consumed_node = match self.ops_task[consumed_index].take() {
            Some(n) => n,
            None => return false,
        };
        let consumer_node = match self.ops_task[index].as_mut() {
            Some(n) => n,
            None => {
                // Restore consumed_node if consumer missing
                self.ops_task[consumed_index] = Some(consumed_node);
                return false;
            }
        };

        for child_idx in consumed_node.children {
            let new_child_id = consumer_node.children.len() as i32;
            if let Some(child_op) = self.op_pool.get_mut(child_idx) {
                child_op.ops_task_id = index as i32;
                child_op.child_id = new_child_id;
            }
            consumer_node.children.push(child_idx);
        }
        consumer_node.bounds = consumer_bounds;
        self.id_lookup.remove(&consumed_unique_id);
        true
    }

    /// Exact port of `GrAuditTrail::copyOutFromOpsTask` / `getBoundsByOpsTaskID`.
    pub fn get_bounds_by_ops_task_id(&self, ops_task_id: i32) -> Option<AuditOpInfo> {
        if ops_task_id < 0 {
            return None;
        }
        let node = self.ops_task.get(ops_task_id as usize)?.as_ref()?;
        let mut ops = Vec::with_capacity(node.children.len());
        for &child_idx in &node.children {
            let op = &self.op_pool[child_idx];
            ops.push(AuditOpInfoEntry {
                client_id: op.client_id,
                bounds: op.bounds,
            });
        }
        Some(AuditOpInfo {
            bounds: node.bounds,
            proxy_unique_id: node.proxy_unique_id,
            ops,
        })
    }

    /// Exact port of `GrAuditTrail::getBoundsByClientID`.
    /// Note: preserves Skia's exact loop semantics where `currentOpsTaskID` stays invalid.
    pub fn get_bounds_by_client_id(&self, client_id: i32) -> Vec<AuditOpInfo> {
        let mut out = Vec::new();
        let Some(indices) = self.client_id_lookup.get(&client_id) else {
            return out;
        };
        let current_ops_task_id = GR_AUDIT_TRAIL_INVALID_ID;
        for &op_idx in indices {
            let op = &self.op_pool[op_idx];
            if current_ops_task_id == GR_AUDIT_TRAIL_INVALID_ID
                || op.ops_task_id != current_ops_task_id
            {
                if let Some(info) = self.get_bounds_by_ops_task_id(op.ops_task_id) {
                    out.push(info);
                }
            }
        }
        out
    }

    /// Exact port of `GrAuditTrail::fullReset`.
    pub fn full_reset(&mut self) {
        debug_assert!(self.enabled);
        self.ops_task.clear();
        self.id_lookup.clear();
        self.client_id_lookup.clear();
        self.op_pool.clear();
    }
}

/// Pure helper computing updated child `(ops_task_id, child_id)` assignments when combining
/// `consumed_child_count` children onto a consumer currently having `consumer_existing_count`
/// children at `consumer_ops_task_id`.
pub fn compute_combined_child_ids(
    consumer_ops_task_id: i32,
    consumer_existing_count: usize,
    consumed_child_count: usize,
) -> Vec<(i32, i32)> {
    (0..consumed_child_count)
        .map(|i| (consumer_ops_task_id, (consumer_existing_count + i) as i32))
        .collect()
}

/// Pure helper selecting the opsTask IDs to copy out for `getBoundsByClientID`,
/// matching Skia's exact traversal behavior.
pub fn select_ops_task_ids_for_client(op_task_ids: &[i32]) -> Vec<i32> {
    let mut out = Vec::with_capacity(op_task_ids.len());
    let current = GR_AUDIT_TRAIL_INVALID_ID;
    for &id in op_task_ids {
        if current == GR_AUDIT_TRAIL_INVALID_ID || id != current {
            out.push(id);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_trail_add_combine_query_reset() {
        let mut trail = AuditTrail::new();
        trail.enabled = true;
        trail.client_id = 7;
        trail.push_frame("Canvas::drawRect");
        trail.add_op(100, "FillRectOp", Rect::from_ltrb(0.0, 0.0, 10.0, 10.0), 42);
        assert_eq!(trail.op_pool.len(), 1);
        assert_eq!(trail.op_pool[0].stack_trace, vec!["Canvas::drawRect"]);
        assert!(trail.current_stack_trace.is_empty());

        trail.add_op(101, "FillRectOp", Rect::from_ltrb(10.0, 0.0, 20.0, 10.0), 42);
        assert!(trail.ops_combined(100, Rect::from_ltrb(0.0, 0.0, 20.0, 10.0), 101));
        assert!(trail.ops_task[1].is_none());
        assert_eq!(trail.op_pool[1].ops_task_id, 0);
        assert_eq!(trail.op_pool[1].child_id, 1);

        let info = trail.get_bounds_by_ops_task_id(0).unwrap();
        assert_eq!(info.proxy_unique_id, 42);
        assert_eq!(info.bounds, Rect::from_ltrb(0.0, 0.0, 20.0, 10.0));
        assert_eq!(info.ops.len(), 2);

        let by_client = trail.get_bounds_by_client_id(7);
        assert_eq!(by_client.len(), 2);

        trail.full_reset();
        assert!(trail.ops_task.is_empty());
        assert!(trail.op_pool.is_empty());
        assert!(trail.id_lookup.is_empty());
        assert!(trail.client_id_lookup.is_empty());
    }
}
