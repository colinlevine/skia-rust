//! Safe Rust implementation of `sksg::Node` invalidation/revalidation flags,
//! traits, cycle detection, and DAG propagation semantics.

use crate::invalidation::InvalidationController;
use crate::math::{Matrix3, Rect};

/// `sksg::Node::InvalTraits` bitflags.
pub mod traits {
    /// Nodes with this trait never generate direct damage — instead, damage
    /// bubbles up to ancestors (`kBubbleDamage_Trait`).
    pub const BUBBLE_DAMAGE: u32 = 1 << 0;

    /// Nodes with this trait obscure descendants' damage and always override it
    /// (`kOverrideDamage_Trait`).
    pub const OVERRIDE_DAMAGE: u32 = 1 << 1;
}

/// `sksg::Node::Flags` bitflags (exact bit positions matching `SkSGNode.h`).
pub mod flags {
    /// The node or its descendants require revalidation (`kInvalidated_Flag`).
    pub const INVALIDATED: u32 = 1 << 0;

    /// The node contributes damage during revalidation (`kDamage_Flag`).
    pub const DAMAGE: u32 = 1 << 1;

    /// The node has more than one inval observer (`kObserverArray_Flag`).
    pub const OBSERVER_ARRAY: u32 = 1 << 2;

    /// The node is currently part of a traversal (cycle detection, `kInTraversal_Flag`).
    pub const IN_TRAVERSAL: u32 = 1 << 3;
}

/// Initial state of a freshly constructed `sksg::Node`.
#[inline]
pub const fn initial_flags() -> u32 {
    flags::INVALIDATED
}

/// Initial bounds of a freshly constructed `sksg::Node` (`SkRectPriv::MakeLargeS32()`).
#[inline]
pub const fn initial_bounds() -> Rect {
    Rect::LARGE_S32
}

/// Decision returned by [`begin_invalidate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidateStep {
    /// Whether the caller should propagate `invalidate(next_damage_bubbling)` to observers.
    pub propagate: bool,
    /// The `damageBubbling` value to pass to observers when `propagate == true`.
    pub next_damage_bubbling: bool,
    /// Updated `fFlags` value (excluding `IN_TRAVERSAL`, which is managed by scoped guard).
    pub new_flags: u32,
}

/// Executes the core `Node::invalidate(bool damageBubbling)` flag state machine.
///
/// Assumes the caller has already entered the `IN_TRAVERSAL` guard (or checks it via
/// `already_in_traversal`). Matches `SkSGNode.cpp` lines 113–132 bit-for-bit.
pub fn step_invalidate(
    cur_flags: u32,
    inval_traits: u32,
    mut damage_bubbling: bool,
) -> InvalidateStep {
    if (cur_flags & flags::IN_TRAVERSAL) != 0 {
        return InvalidateStep {
            propagate: false,
            next_damage_bubbling: damage_bubbling,
            new_flags: cur_flags,
        };
    }

    let has_inval = (cur_flags & flags::INVALIDATED) != 0;
    if has_inval && (!damage_bubbling || (cur_flags & flags::DAMAGE) != 0) {
        return InvalidateStep {
            propagate: false,
            next_damage_bubbling: damage_bubbling,
            new_flags: cur_flags,
        };
    }

    let mut next_flags = cur_flags;
    if damage_bubbling && (inval_traits & traits::BUBBLE_DAMAGE) == 0 {
        // Found a damage observer.
        next_flags |= flags::DAMAGE;
        damage_bubbling = false;
    }
    next_flags |= flags::INVALIDATED;

    InvalidateStep {
        propagate: true,
        next_damage_bubbling: damage_bubbling,
        new_flags: next_flags,
    }
}

/// Decision returned by [`begin_revalidate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevalidateBegin {
    /// Whether `onRevalidate` must be called.
    pub should_revalidate: bool,
    /// Whether this node emits damage (old bounds & new bounds) after `onRevalidate`.
    pub generate_damage: bool,
    /// Whether `onRevalidate` should receive `nullptr` instead of `ic` (`kOverrideDamage_Trait`).
    pub suppress_child_ic: bool,
}

/// Computes the pre-`onRevalidate` decision matching `Node::revalidate` lines 134–152.
pub fn begin_revalidate(
    cur_flags: u32,
    inval_traits: u32,
    has_ic: bool,
) -> RevalidateBegin {
    if (cur_flags & flags::IN_TRAVERSAL) != 0 || (cur_flags & flags::INVALIDATED) == 0 {
        return RevalidateBegin {
            should_revalidate: false,
            generate_damage: false,
            suppress_child_ic: false,
        };
    }

    let override_damage = (inval_traits & traits::OVERRIDE_DAMAGE) != 0;
    let generate_damage = has_ic && (((cur_flags & flags::DAMAGE) != 0) || override_damage);
    RevalidateBegin {
        should_revalidate: true,
        generate_damage,
        suppress_child_ic: generate_damage && override_damage,
    }
}

/// Decision returned by [`finish_revalidate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevalidateFinish {
    /// Updated flags (`~(INVALIDATED | DAMAGE)`).
    pub new_flags: u32,
    /// Whether to emit `ic->inval(prev_bounds, ctm)`.
    pub emit_prev_bounds: bool,
    /// Whether to emit `ic->inval(new_bounds, ctm)`.
    pub emit_new_bounds: bool,
}

/// Computes post-`onRevalidate` damage emission & flag clearing matching `Node::revalidate` lines 153–160.
pub fn finish_revalidate(
    cur_flags: u32,
    generate_damage: bool,
    prev_bounds: Rect,
    new_bounds: Rect,
) -> RevalidateFinish {
    let new_flags = cur_flags & !(flags::INVALIDATED | flags::DAMAGE);
    if !generate_damage {
        RevalidateFinish {
            new_flags,
            emit_prev_bounds: false,
            emit_new_bounds: false,
        }
    } else {
        RevalidateFinish {
            new_flags,
            emit_prev_bounds: true,
            emit_new_bounds: new_bounds != prev_bounds,
        }
    }
}

/// Safe Rust DAG model of `sksg::Node` for standalone verification of complex
/// invalidation / revalidation / cycle-detection / observer-propagation scenarios.
#[derive(Debug, Clone)]
pub struct DagNode {
    pub observers: Vec<usize>,
    pub children: Vec<usize>,
    pub bounds: Rect,
    pub local_bounds: Rect,
    pub inval_traits: u32,
    pub flags: u32,
    pub local_matrix: Option<Matrix3>,
}

impl DagNode {
    pub fn new(inval_traits: u32, local_bounds: Rect) -> Self {
        Self {
            observers: Vec::new(),
            children: Vec::new(),
            bounds: initial_bounds(),
            local_bounds,
            inval_traits,
            flags: initial_flags(),
            local_matrix: None,
        }
    }

    #[inline]
    pub fn has_inval(&self) -> bool {
        (self.flags & flags::INVALIDATED) != 0
    }
}

/// Safe Rust DAG container exercising `step_invalidate`, `begin_revalidate`,
/// and `finish_revalidate` end-to-end.
#[derive(Debug, Default)]
pub struct NodeGraph {
    pub nodes: Vec<DagNode>,
}

impl NodeGraph {
    pub fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    pub fn add_node(&mut self, inval_traits: u32, local_bounds: Rect) -> usize {
        let id = self.nodes.len();
        self.nodes.push(DagNode::new(inval_traits, local_bounds));
        id
    }

    pub fn observe(&mut self, parent: usize, child: usize) {
        debug_assert!(!self.nodes[child].observers.contains(&parent));
        self.nodes[child].observers.push(parent);
        self.nodes[parent].children.push(child);
    }

    pub fn unobserve(&mut self, parent: usize, child: usize) {
        self.nodes[child].observers.retain(|&obs| obs != parent);
        self.nodes[parent].children.retain(|&c| c != child);
    }

    pub fn invalidate(&mut self, id: usize, damage_bubbling: bool) {
        let step = step_invalidate(
            self.nodes[id].flags,
            self.nodes[id].inval_traits,
            damage_bubbling,
        );
        if !step.propagate {
            return;
        }
        self.nodes[id].flags = step.new_flags | flags::IN_TRAVERSAL;
        let obs_len = self.nodes[id].observers.len();
        for i in 0..obs_len {
            let obs = self.nodes[id].observers[i];
            self.invalidate(obs, step.next_damage_bubbling);
        }
        self.nodes[id].flags &= !flags::IN_TRAVERSAL;
    }

    pub fn revalidate(
        &mut self,
        id: usize,
        mut ic: Option<&mut InvalidationController>,
        ctm: Matrix3,
    ) -> Rect {
        let begin = begin_revalidate(
            self.nodes[id].flags,
            self.nodes[id].inval_traits,
            ic.is_some(),
        );
        if !begin.should_revalidate {
            return self.nodes[id].bounds;
        }

        self.nodes[id].flags |= flags::IN_TRAVERSAL;
        let prev_bounds = self.nodes[id].bounds;
        let child_count = self.nodes[id].children.len();
        let local_mat = self.nodes[id].local_matrix;

        let child_ctm = match local_mat {
            Some(m) => Matrix3::concat(ctm, m),
            None => ctm,
        };

        let mut new_bounds = if child_count == 0 {
            self.nodes[id].local_bounds
        } else {
            let mut acc = Rect::EMPTY;
            for i in 0..child_count {
                let child = self.nodes[id].children[i];
                let child_ic = if begin.suppress_child_ic {
                    None
                } else {
                    ic.as_deref_mut()
                };
                let cb = self.revalidate(child, child_ic, child_ctm);
                acc.join(cb);
            }
            if let Some(m) = local_mat {
                m.map_rect(acc)
            } else {
                acc
            }
        };

        if !self.nodes[id].local_bounds.is_empty() && !self.nodes[id].children.is_empty() {
            new_bounds.join(self.nodes[id].local_bounds);
        }

        self.nodes[id].bounds = new_bounds;
        let finish = finish_revalidate(
            self.nodes[id].flags,
            begin.generate_damage,
            prev_bounds,
            new_bounds,
        );
        if let Some(controller) = ic {
            if finish.emit_prev_bounds {
                controller.inval(prev_bounds, &ctm);
            }
            if finish.emit_new_bounds {
                controller.inval(new_bounds, &ctm);
            }
        }
        self.nodes[id].flags = finish.new_flags & !flags::IN_TRAVERSAL;
        new_bounds
    }
}
