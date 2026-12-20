#![forbid(unsafe_code)]
//! Safe Rust implementation of Skia's `modules/sksg` scene graph library.
//!
//! Zero external crates.io dependencies; all logic is `#![forbid(unsafe_code)]`
//! and matches Skia's C++ SkSG behavior bit-for-bit.

pub mod effects;
pub mod geometry;
pub mod invalidation;
pub mod math;
pub mod node;
pub mod paint;
pub mod render;
pub mod scene;
pub mod transform;

#[cfg(test)]
mod tests {
    use super::*;
    use effects::*;
    use geometry::*;
    use invalidation::*;
    use math::*;
    use node::*;
    use paint::*;
    use render::*;
    use transform::*;

    // ========================================================================
    // InvalidationController tests
    // ========================================================================

    #[test]
    fn test_invalidation_controller_empty_and_reset() {
        let mut ic = InvalidationController::new();
        assert!(ic.bounds().is_empty());
        assert!(ic.rects().is_empty());

        // Empty rects are ignored.
        ic.inval(Rect::EMPTY, &Matrix3::IDENTITY);
        ic.inval(Rect::from_ltrb(10.0, 10.0, 10.0, 20.0), &Matrix3::IDENTITY);
        assert!(ic.bounds().is_empty());
        assert!(ic.rects().is_empty());

        ic.inval(Rect::from_wh(100.0, 50.0), &Matrix3::IDENTITY);
        assert_eq!(ic.rects().len(), 1);
        assert_eq!(ic.bounds(), Rect::from_wh(100.0, 50.0));

        ic.inval(Rect::from_xywh(200.0, 100.0, 100.0, 100.0), &Matrix3::IDENTITY);
        assert_eq!(ic.rects().len(), 2);
        assert_eq!(ic.bounds(), Rect::from_ltrb(0.0, 0.0, 300.0, 200.0));

        ic.reset();
        assert!(ic.bounds().is_empty());
        assert!(ic.rects().is_empty());
    }

    #[test]
    fn test_invalidation_controller_with_ctm() {
        let mut ic = InvalidationController::new();
        let scale2 = Matrix3::scale(2.0, 2.0);
        ic.inval(Rect::from_ltrb(200.0, 100.0, 300.0, 200.0), &scale2);
        assert_eq!(ic.rects(), &[Rect::from_ltrb(400.0, 200.0, 600.0, 400.0)]);
        assert_eq!(ic.bounds(), Rect::from_ltrb(400.0, 200.0, 600.0, 400.0));

        let trans = Matrix3::translate(10.0, -5.0);
        ic.inval(Rect::from_wh(20.0, 10.0), &trans);
        assert_eq!(ic.rects().len(), 2);
        assert_eq!(ic.rects()[1], Rect::from_ltrb(10.0, -5.0, 30.0, 5.0));
        assert_eq!(ic.bounds(), Rect::from_ltrb(10.0, -5.0, 600.0, 400.0));
    }

    // ========================================================================
    // Node flags & DAG propagation tests (mirroring SGTest.cpp)
    // ========================================================================

    #[test]
    fn test_node_flag_state_machine() {
        // Fresh node starts invalidated without damage flag.
        let mut f = initial_flags();
        assert_eq!(f, flags::INVALIDATED);

        // Already invalidated + damage_bubbling=false -> no-op.
        let s = step_invalidate(f, 0, false);
        assert!(!s.propagate);

        // Already invalidated + damage_bubbling=true on non-bubbling node -> sets DAMAGE & propagates(false).
        let s = step_invalidate(f, 0, true);
        assert!(s.propagate);
        assert!(!s.next_damage_bubbling);
        assert_eq!(s.new_flags, flags::INVALIDATED | flags::DAMAGE);
        f = s.new_flags;

        // Re-invalidating with damage_bubbling=true when DAMAGE already set -> no-op.
        let s2 = step_invalidate(f, 0, true);
        assert!(!s2.propagate);

        // Bubble-damage trait node does NOT set DAMAGE and keeps damage_bubbling=true.
        let sb = step_invalidate(0, traits::BUBBLE_DAMAGE, true);
        assert!(sb.propagate);
        assert!(sb.next_damage_bubbling);
        assert_eq!(sb.new_flags, flags::INVALIDATED);

        // Cycle guard: IN_TRAVERSAL prevents recursion.
        let sc = step_invalidate(flags::IN_TRAVERSAL, 0, true);
        assert!(!sc.propagate);
    }

    #[test]
    fn test_node_revalidate_damage_and_override() {
        // Non-invalidated node does nothing.
        let b = begin_revalidate(0, 0, true);
        assert!(!b.should_revalidate);

        // Invalidated without DAMAGE or OVERRIDE -> transitive revalidation, no direct damage.
        let b = begin_revalidate(flags::INVALIDATED, 0, true);
        assert!(b.should_revalidate);
        assert!(!b.generate_damage);
        assert!(!b.suppress_child_ic);

        // Invalidated WITH DAMAGE and ic -> generates damage, does not suppress child ic.
        let b = begin_revalidate(flags::INVALIDATED | flags::DAMAGE, 0, true);
        assert!(b.should_revalidate);
        assert!(b.generate_damage);
        assert!(!b.suppress_child_ic);

        // Invalidated WITH OVERRIDE_DAMAGE and ic -> generates damage AND suppresses child ic.
        let b = begin_revalidate(flags::INVALIDATED, traits::OVERRIDE_DAMAGE, true);
        assert!(b.should_revalidate);
        assert!(b.generate_damage);
        assert!(b.suppress_child_ic);

        // Same bounds emits only prev_bounds; changed bounds emits both prev & new.
        let r1 = Rect::from_wh(100.0, 100.0);
        let r2 = Rect::from_wh(50.0, 100.0);
        let f_same = finish_revalidate(flags::INVALIDATED | flags::DAMAGE, true, r1, r1);
        assert_eq!(f_same.new_flags, 0);
        assert!(f_same.emit_prev_bounds);
        assert!(!f_same.emit_new_bounds);

        let f_diff = finish_revalidate(flags::INVALIDATED | flags::DAMAGE, true, r1, r2);
        assert_eq!(f_diff.new_flags, 0);
        assert!(f_diff.emit_prev_bounds);
        assert!(f_diff.emit_new_bounds);
    }

    #[test]
    fn test_dag_invalidation_propagation_sgtest1() {
        // Mirrors SGTest.cpp inval_test1:
        // root (TransformEffect) -> grp (Group) -> { d1(r1, color), d2(r2, color) }
        let mut g = NodeGraph::new();
        let color = g.add_node(traits::BUBBLE_DAMAGE, Rect::EMPTY);
        let r1 = g.add_node(traits::BUBBLE_DAMAGE, Rect::from_wh(100.0, 100.0));
        let r2 = g.add_node(traits::BUBBLE_DAMAGE, Rect::from_wh(100.0, 100.0));
        let d1 = g.add_node(0, Rect::EMPTY);
        let d2 = g.add_node(0, Rect::EMPTY);
        let grp = g.add_node(0, Rect::EMPTY);
        let mat = g.add_node(traits::BUBBLE_DAMAGE, Rect::EMPTY);
        let root = g.add_node(0, Rect::EMPTY);

        g.observe(d1, r1);
        g.observe(d1, color);
        g.observe(d2, r2);
        g.observe(d2, color);
        g.observe(grp, d1);
        g.observe(grp, d2);
        g.observe(root, mat);
        g.observe(root, grp);
        g.nodes[root].local_matrix = Some(Matrix3::IDENTITY);

        // Initial revalidation.
        let mut ic = InvalidationController::new();
        let bbox = g.revalidate(root, Some(&mut ic), Matrix3::IDENTITY);
        assert_eq!(bbox, Rect::from_wh(100.0, 100.0));
        assert!(!g.nodes[root].has_inval());

        // Move r2 to (200, 100, 300, 200).
        g.nodes[r2].local_bounds = Rect::from_ltrb(200.0, 100.0, 300.0, 200.0);
        g.invalidate(r2, true);
        ic.reset();
        let bbox = g.revalidate(root, Some(&mut ic), Matrix3::IDENTITY);
        assert_eq!(bbox, Rect::from_wh(300.0, 200.0));
        assert_eq!(ic.bounds(), Rect::from_wh(300.0, 200.0));
        assert_eq!(
            ic.rects(),
            &[
                Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
                Rect::from_ltrb(200.0, 100.0, 300.0, 200.0)
            ]
        );

        // Update shared color -> both d1 and d2 emit their single unchanged bounds.
        g.invalidate(color, true);
        ic.reset();
        let bbox = g.revalidate(root, Some(&mut ic), Matrix3::IDENTITY);
        assert_eq!(bbox, Rect::from_wh(300.0, 200.0));
        assert_eq!(
            ic.rects(),
            &[
                Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
                Rect::from_ltrb(200.0, 100.0, 300.0, 200.0)
            ]
        );

        // Update transform to Scale(2, 2) -> root emits old & new transformed bounds.
        g.nodes[root].local_matrix = Some(Matrix3::scale(2.0, 2.0));
        g.invalidate(mat, true);
        ic.reset();
        let bbox = g.revalidate(root, Some(&mut ic), Matrix3::IDENTITY);
        assert_eq!(bbox, Rect::from_wh(600.0, 400.0));
        assert_eq!(
            ic.rects(),
            &[
                Rect::from_ltrb(0.0, 0.0, 300.0, 200.0),
                Rect::from_ltrb(0.0, 0.0, 600.0, 400.0)
            ]
        );

        // Shrink r2 under transform Scale(2, 2) -> damage is mapped through CTM!
        g.nodes[r2].local_bounds = Rect::from_ltrb(200.0, 100.0, 250.0, 200.0);
        g.invalidate(r2, true);
        ic.reset();
        let bbox = g.revalidate(root, Some(&mut ic), Matrix3::IDENTITY);
        assert_eq!(bbox, Rect::from_wh(500.0, 400.0));
        assert_eq!(ic.bounds(), Rect::from_ltrb(400.0, 200.0, 600.0, 400.0));
        assert_eq!(
            ic.rects(),
            &[
                Rect::from_ltrb(400.0, 200.0, 600.0, 400.0),
                Rect::from_ltrb(400.0, 200.0, 500.0, 400.0)
            ]
        );
    }

    #[test]
    fn test_dag_override_damage_suppresses_children() {
        // Mirrors SGTest.cpp inval_test3 (ImageFilterEffect with kOverrideDamage_Trait).
        let mut g = NodeGraph::new();
        let c1 = g.add_node(traits::BUBBLE_DAMAGE, Rect::EMPTY);
        let d1 = g.add_node(0, Rect::from_wh(100.0, 100.0));
        let d2 = g.add_node(0, Rect::from_xywh(200.0, 0.0, 100.0, 100.0));
        let filter_effect = g.add_node(traits::OVERRIDE_DAMAGE, Rect::EMPTY);
        g.observe(d1, c1);
        g.observe(filter_effect, d1);
        g.observe(filter_effect, d2);

        let mut ic = InvalidationController::new();
        let bbox = g.revalidate(filter_effect, Some(&mut ic), Matrix3::IDENTITY);
        assert_eq!(bbox, Rect::from_ltrb(0.0, 0.0, 300.0, 100.0));

        // Change c1 -> filter_effect overrides damage into a single rect for the full bounds.
        g.invalidate(c1, true);
        ic.reset();
        let bbox = g.revalidate(filter_effect, Some(&mut ic), Matrix3::IDENTITY);
        assert_eq!(bbox, Rect::from_ltrb(0.0, 0.0, 300.0, 100.0));
        assert_eq!(ic.rects(), &[Rect::from_ltrb(0.0, 0.0, 300.0, 100.0)]);
    }

    // ========================================================================
    // RenderNode / RenderContext / Group tests
    // ========================================================================

    #[test]
    fn test_render_context_isolation_and_opacity() {
        assert!(!requires_isolation(1.0, false, false, false));
        // 255 * 0.999 = 254.745 -> rounds to 255 -> no isolation!
        assert!(!requires_isolation(0.999, false, false, false));
        // 255 * 0.5 = 127.5 -> rounds to 128 != 255 -> requires isolation.
        assert!(requires_isolation(0.5, false, false, false));
        assert!(requires_isolation(1.0, true, false, false));
        assert!(requires_isolation(1.0, false, true, false));
        assert!(requires_isolation(1.0, false, false, true));

        assert_eq!(scale_alpha(255, 0.5), 128);
        assert_eq!(scale_alpha(200, 0.5), 100);
        assert_eq!(scale_paint_alpha(255, -0.5), 0);
        assert_eq!(scale_paint_alpha(255, 2.5), 255);
        assert_eq!(scale_paint_alpha(255, f32::NAN), 0);
    }

    #[test]
    fn test_render_context_local_shader_and_mask_matrices() {
        let base = Matrix3::translate(10.0, 20.0);
        let ctm = Matrix3::concat(base, Matrix3::scale(2.0, 4.0));
        // Inv(ctm) * base == Inv(scale(2, 4)) == scale(0.5, 0.25)
        let lm = local_shader_matrix(base, ctm);
        assert!((lm.m[0] - 0.5).abs() < 1e-6);
        assert!((lm.m[4] - 0.25).abs() < 1e-6);
        assert!(lm.m[2].abs() < 1e-6);
        assert!(lm.m[5].abs() < 1e-6);

        // Same base and ctm -> identity.
        assert_eq!(local_shader_matrix(base, base), Matrix3::IDENTITY);

        // Relative mask matrix: Inv(mask_ctm) * ctm == scale(2, 4)
        let rel = mask_shader_relative_matrix(base, ctm).unwrap();
        assert!((rel.m[0] - 2.0).abs() < 1e-6);
        assert!((rel.m[4] - 4.0).abs() < 1e-6);
        assert!(rel.m[2].abs() < 1e-6);
        assert!(rel.m[5].abs() < 1e-6);

        // Layer paint suppresses inline mask shader blend; regular paint enables it.
        let regular = plan_paint_modulation(255, 0.5, true, base, true, base, ctm, false);
        assert_eq!(regular.new_alpha, 128);
        assert!(regular.apply_shader);
        assert!(regular.apply_mask_shader_blend);

        let layer = plan_paint_modulation(255, 0.5, true, base, true, base, ctm, true);
        assert_eq!(layer.new_alpha, 128);
        assert!(layer.apply_shader);
        assert!(!layer.apply_mask_shader_blend);
    }

    #[test]
    fn test_group_overlap_isolation() {
        // Disjoint children -> no isolation required.
        let (bounds, iso) = revalidate_group_bounds(&[
            Rect::from_wh(10.0, 10.0),
            Rect::from_xywh(10.0, 0.0, 10.0, 10.0),
            Rect::from_xywh(0.0, 20.0, 5.0, 5.0),
        ]);
        assert_eq!(bounds, Rect::from_ltrb(0.0, 0.0, 20.0, 25.0));
        assert!(!iso);

        // Overlapping children -> requires isolation.
        let (bounds, iso) = revalidate_group_bounds(&[
            Rect::from_wh(10.0, 10.0),
            Rect::from_xywh(5.0, 5.0, 10.0, 10.0),
        ]);
        assert_eq!(bounds, Rect::from_ltrb(0.0, 0.0, 15.0, 15.0));
        assert!(iso);
    }

    #[test]
    fn test_visibility_flags() {
        let mut nf = 0_u8;
        assert!(is_visible(nf));
        let (nf2, changed) = set_visible_flags(nf, true);
        assert!(!changed);
        assert_eq!(nf2, 0);

        let (nf3, changed) = set_visible_flags(nf, false);
        assert!(changed);
        assert!(!is_visible(nf3));
        assert!(!should_render(nf3, Rect::from_wh(10.0, 10.0)));
        nf = nf3;

        let (nf4, changed) = set_visible_flags(nf, true);
        assert!(changed);
        assert!(is_visible(nf4));
        assert!(should_render(nf4, Rect::from_wh(10.0, 10.0)));
        assert!(!should_render(nf4, Rect::EMPTY));
    }

    // ========================================================================
    // Effects tests (Clip, Mask, Opacity, ColorFilter)
    // ========================================================================

    #[test]
    fn test_clip_effect_noop_and_bounds() {
        let clip = Rect::from_wh(100.0, 100.0);
        let child = Rect::from_xywh(10.0, 10.0, 50.0, 50.0);
        let r = revalidate_clip(clip, child, false, true);
        assert!(r.noop);
        assert_eq!(r.bounds, child);

        // force_clip disables noop elision.
        let r_forced = revalidate_clip(clip, child, true, true);
        assert!(!r_forced.noop);
        assert_eq!(r_forced.bounds, child);

        // Disjoint -> empty bounds.
        let disjoint = Rect::from_xywh(200.0, 200.0, 10.0, 10.0);
        let r_disjoint = revalidate_clip(clip, disjoint, false, false);
        assert!(!r_disjoint.noop);
        assert_eq!(r_disjoint.bounds, Rect::EMPTY);
    }

    #[test]
    fn test_mask_effect_modes_and_bounds() {
        assert!(!MaskMode::AlphaNormal.is_inverted());
        assert!(!MaskMode::AlphaNormal.is_luma());
        assert!(MaskMode::AlphaInvert.is_inverted());
        assert!(!MaskMode::AlphaInvert.is_luma());
        assert!(!MaskMode::LumaNormal.is_inverted());
        assert!(MaskMode::LumaNormal.is_luma());
        assert!(MaskMode::LumaInvert.is_inverted());
        assert!(MaskMode::LumaInvert.is_luma());

        assert!(mask_hit_test_passes(MaskMode::AlphaNormal, true));
        assert!(!mask_hit_test_passes(MaskMode::AlphaNormal, false));
        assert!(!mask_hit_test_passes(MaskMode::AlphaInvert, true));
        assert!(mask_hit_test_passes(MaskMode::AlphaInvert, false));

        let mask = Rect::from_wh(50.0, 50.0);
        let child = Rect::from_wh(100.0, 100.0);
        assert_eq!(
            revalidate_mask_bounds(MaskMode::AlphaNormal, mask, child),
            Rect::from_wh(50.0, 50.0)
        );
        // Inverted mask preserves full child bounds!
        assert_eq!(
            revalidate_mask_bounds(MaskMode::AlphaInvert, mask, child),
            child
        );
        // Disjoint normal mask -> empty.
        assert_eq!(
            revalidate_mask_bounds(
                MaskMode::LumaNormal,
                Rect::from_xywh(200.0, 200.0, 10.0, 10.0),
                child
            ),
            Rect::EMPTY
        );
    }

    #[test]
    fn test_opacity_effect_actions() {
        assert_eq!(opacity_render_action(-0.1), OpacityRenderAction::Skip);
        assert_eq!(opacity_render_action(0.0), OpacityRenderAction::Skip);
        assert_eq!(opacity_render_action(0.5), OpacityRenderAction::Modulate);
        assert_eq!(opacity_render_action(1.0), OpacityRenderAction::Passthrough);
        assert_eq!(opacity_render_action(1.5), OpacityRenderAction::Passthrough);
        assert!(!opacity_is_active(0.0));
        assert!(opacity_is_active(0.01));
    }

    #[test]
    fn test_gradient_color_filter_2_and_n_colors() {
        assert_eq!(gradient_color_filter_kind(2, 0.0), GradientColorFilterKind::None);
        assert_eq!(gradient_color_filter_kind(2, -1.0), GradientColorFilterKind::None);
        assert_eq!(
            gradient_color_filter_kind(2, 0.5),
            GradientColorFilterKind::TwoColorMatrix
        );
        assert_eq!(
            gradient_color_filter_kind(3, 1.0),
            GradientColorFilterKind::NColorTable
        );

        // Black (0xFF000000) to White (0xFFFFFFFF) -> tint matrix equals luminance matrix.
        let m = make_2_color_gradient_matrix(0xFF000000, 0xFFFFFFFF);
        for (a, b) in m.iter().zip(LUMINANCE_MATRIX.iter()) {
            assert!((a - b).abs() < 1e-6);
        }

        // 3 colors: Black -> Red -> White
        let tables = make_n_color_gradient_tables(&[0xFF000000, 0xFFFF0000, 0xFFFFFFFF]);
        assert_eq!(tables.r[0], 0);
        assert_eq!(tables.g[0], 0);
        assert_eq!(tables.b[0], 0);
        assert_eq!(tables.r[128], 255);
        assert_eq!(tables.g[128], 0);
        assert_eq!(tables.b[128], 0);
        assert_eq!(tables.r[255], 255);
        assert_eq!(tables.g[255], 255);
        assert_eq!(tables.b[255], 255);
    }

    // ========================================================================
    // Paint & Gradient tests
    // ========================================================================

    #[test]
    fn test_gradient_stop_normalization() {
        assert!(normalize_gradient_stops(&[]).is_none());

        let c0 = Color4f::from_argb(0xFFFF0000);
        let c1 = Color4f::from_argb(0xFF00FF00);
        let c2 = Color4f::from_argb(0xFF0000FF);
        let c3 = Color4f::from_argb(0xFFFFFFFF);

        let stops = [
            ColorStop { position: -0.5, color: c0 }, // pinned to [0.0, 1.0] -> 0.0
            ColorStop { position: 0.6, color: c1 },  // 0.6
            ColorStop { position: 0.3, color: c2 },  // pinned to [0.6, 1.0] -> 0.6
            ColorStop { position: 1.5, color: c3 },  // pinned to [0.6, 1.0] -> 1.0
        ];
        let norm = normalize_gradient_stops(&stops).unwrap();
        assert_eq!(norm.colors, vec![c0, c1, c2, c3]);
        assert_eq!(norm.positions, vec![0.0, 0.6, 0.6, 1.0]);

        // Radial vs two-point conical decision.
        assert!(radial_gradient_use_simple_radial(
            Point::new(5.0, 5.0),
            Point::new(5.0, 5.0),
            0.0
        ));
        assert!(!radial_gradient_use_simple_radial(
            Point::new(5.0, 5.0),
            Point::new(5.0, 5.0),
            1.0
        ));
        assert!(!radial_gradient_use_simple_radial(
            Point::new(0.0, 0.0),
            Point::new(5.0, 5.0),
            0.0
        ));
    }

    // ========================================================================
    // Geometry / Merge / Dash / Offset / Text / Transform tests
    // ========================================================================

    #[test]
    fn test_merge_mode_mapping_and_planner() {
        assert_eq!(merge_mode_to_path_op(MergeMode::Union), PathOp::Union);
        assert_eq!(merge_mode_to_path_op(MergeMode::Intersect), PathOp::Intersect);
        assert_eq!(merge_mode_to_path_op(MergeMode::Difference), PathOp::Difference);
        assert_eq!(
            merge_mode_to_path_op(MergeMode::ReverseDifference),
            PathOp::ReverseDifference
        );
        assert_eq!(merge_mode_to_path_op(MergeMode::Xor), PathOp::Xor);
        assert_eq!(merge_mode_to_path_op(MergeMode::Merge), PathOp::Union);

        // Pure merge sequence -> never enters builder.
        let steps = plan_merge_steps(&[MergeMode::Merge, MergeMode::Merge]);
        assert_eq!(
            steps,
            vec![
                MergeAction::AppendToMerger { rec_index: 0 },
                MergeAction::AppendToMerger { rec_index: 1 },
                MergeAction::FinishFromMerger,
            ]
        );

        // Mixed sequence: Merge -> Union -> Difference -> Merge -> Xor
        let mixed = plan_merge_steps(&[
            MergeMode::Merge,
            MergeMode::Union,
            MergeMode::Difference,
            MergeMode::Merge,
            MergeMode::Xor,
        ]);
        assert_eq!(
            mixed,
            vec![
                MergeAction::AppendToMerger { rec_index: 0 },
                MergeAction::FlushMergerIntoBuilder,
                MergeAction::AddToBuilder {
                    rec_index: 1,
                    op: PathOp::Union
                },
                MergeAction::AddToBuilder {
                    rec_index: 2,
                    op: PathOp::Difference
                },
                MergeAction::ResolveBuilderIntoMerger,
                MergeAction::AppendToMerger { rec_index: 3 },
                MergeAction::FlushMergerIntoBuilder,
                MergeAction::AddToBuilder {
                    rec_index: 4,
                    op: PathOp::Xor
                },
                MergeAction::FinishFromBuilder,
            ]
        );
    }

    #[test]
    fn test_dash_offset_text_and_path_helpers() {
        assert!(normalize_dash_intervals(&[]).is_none());
        assert_eq!(
            normalize_dash_intervals(&[4.0, 2.0]),
            Some(vec![4.0, 2.0])
        );
        assert_eq!(
            normalize_dash_intervals(&[5.0, 3.0, 1.0]),
            Some(vec![5.0, 3.0, 1.0, 5.0, 3.0, 1.0])
        );

        // OffsetEffect clamping & op selection.
        let zero = plan_offset_effect(0.0, 1.0);
        assert!(!zero.apply);
        let pos = plan_offset_effect(10.0, 2.0);
        assert!(pos.apply);
        assert_eq!(pos.stroke_width, 20.0);
        assert_eq!(pos.op, PathOp::Union);
        let neg_clamped = plan_offset_effect(-1_000_000.0, 2.0);
        assert!(neg_clamped.apply);
        assert_eq!(neg_clamped.stroke_width, 100_000.0); // (100000 / 2) * 2
        assert_eq!(neg_clamped.op, PathOp::Difference);

        // Text alignment & bounds.
        let blob = Rect::from_ltrb(0.0, -10.0, 40.0, 2.0);
        assert_eq!(
            text_revalidate_bounds(Point::new(100.0, 50.0), blob, TextAlign::Left),
            Rect::from_ltrb(100.0, 40.0, 140.0, 52.0)
        );
        assert_eq!(
            text_revalidate_bounds(Point::new(100.0, 50.0), blob, TextAlign::Center),
            Rect::from_ltrb(80.0, 40.0, 120.0, 52.0)
        );
        assert_eq!(
            text_revalidate_bounds(Point::new(100.0, 50.0), blob, TextAlign::Right),
            Rect::from_ltrb(60.0, 40.0, 100.0, 52.0)
        );

        // Path finite vs inverse bounds.
        let tight = Rect::from_wh(10.0, 20.0);
        assert_eq!(revalidate_path_bounds(PathFillType::Winding, tight), tight);
        assert_eq!(revalidate_path_bounds(PathFillType::EvenOdd, tight), tight);
        assert_eq!(
            revalidate_path_bounds(PathFillType::InverseWinding, tight),
            Rect::LARGE_S32
        );
        assert_eq!(
            revalidate_path_bounds(PathFillType::InverseEvenOdd, tight),
            Rect::LARGE_S32
        );
    }

    #[test]
    fn test_transform_concat_invert_and_hittest() {
        assert_eq!(concat_dim(false, false), TransformDim::M33);
        assert_eq!(concat_dim(true, false), TransformDim::M44);
        assert_eq!(concat_dim(false, true), TransformDim::M44);
        assert_eq!(inverse_dim(false), TransformDim::M33);
        assert_eq!(inverse_dim(true), TransformDim::M44);

        let t = Matrix3::translate(100.0, 50.0);
        let s = Matrix3::scale(2.0, 4.0);
        let ts = concat_m33(t, s);
        let inv = invert_m33_or_identity(ts);
        let prod = concat_m33(ts, inv);
        for (a, b) in prod.m.iter().zip(Matrix3::IDENTITY.m.iter()) {
            assert!((a - b).abs() < 1e-5);
        }

        // Singular matrix falls back to identity.
        let singular = Matrix3::scale(0.0, 0.0);
        assert_eq!(invert_m33_or_identity(singular), Matrix3::IDENTITY);
        assert_eq!(
            invert_m44_or_identity(Matrix44::from_matrix3(singular)),
            Matrix44::IDENTITY
        );

        // TransformEffect::onNodeAt uses SkM44::map(x, y, 0, 0).
        let m44 = Matrix44::from_matrix3(Matrix3::scale(2.0, 2.0));
        assert_eq!(
            transform_effect_map_hit_point(m44, Point::new(24.0, 49.0)),
            Point::new(48.0, 98.0)
        );
    }

    #[test]
    fn test_zero_alloc_gradient_stops_and_dash_intervals() {
        let stops = [
            ColorStop { position: -0.2, color: Color4f { r: 1.0, g: 0.0, b: 0.0, a: 1.0 } },
            ColorStop { position: 0.6, color: Color4f { r: 0.0, g: 1.0, b: 0.0, a: 0.5 } },
            ColorStop { position: 0.3, color: Color4f { r: 0.0, g: 0.0, b: 1.0, a: 0.25 } },
            ColorStop { position: 1.5, color: Color4f { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } },
        ];
        let expected = normalize_gradient_stops(&stops).unwrap();
        let flat: Vec<[f32; 5]> = stops
            .iter()
            .map(|s| [s.position, s.color.r, s.color.g, s.color.b, s.color.a])
            .collect();
        let mut out_cols = vec![0.0_f32; stops.len() * 4];
        let mut out_pos = vec![0.0_f32; stops.len()];
        let n = normalize_gradient_stops_into(&flat, Some(&mut out_cols), Some(&mut out_pos));
        assert_eq!(n, expected.positions.len());
        assert_eq!(out_pos, expected.positions);
        for (i, c) in expected.colors.iter().enumerate() {
            assert_eq!(&out_cols[i * 4..i * 4 + 4], &[c.r, c.g, c.b, c.a]);
        }

        // Dash intervals: odd & even
        let mut dash_out = [0.0_f32; 6];
        assert_eq!(normalize_dash_intervals_into(&[], Some(&mut dash_out)), 0);
        assert_eq!(normalize_dash_intervals_into(&[4.0, 2.0, 1.0], Some(&mut dash_out)), 6);
        assert_eq!(dash_out, [4.0, 2.0, 1.0, 4.0, 2.0, 1.0]);
        assert_eq!(normalize_dash_intervals_into(&[5.0, 3.0], Some(&mut dash_out)), 2);
        assert_eq!(&dash_out[..2], &[5.0, 3.0]);
    }

    #[test]
    fn test_render_context_and_revalidation_fast_paths() {
        // Default context requires no isolation and preserves paint alpha.
        assert!(!requires_isolation(1.0, false, false, false));
        assert!(requires_isolation(0.5, false, false, false));
        assert!(requires_isolation(1.0, true, false, false));
        assert!(requires_isolation(1.0, false, true, false));
        assert!(requires_isolation(1.0, false, false, true));
        assert_eq!(compute_paint_alpha(200, 1.0), 200);
        assert_eq!(compute_paint_alpha(200, 1.5), 200);
        assert_eq!(compute_paint_alpha(200, 0.5), 100);
        assert_eq!(compute_paint_alpha(200, f32::NAN), 0);

        // Group revalidation isolation detection.
        let (b, iso) = revalidate_group_bounds(&[
            Rect::from_ltrb(0.0, 0.0, 10.0, 10.0),
            Rect::from_ltrb(20.0, 0.0, 30.0, 10.0),
        ]);
        assert_eq!(b, Rect::from_ltrb(0.0, 0.0, 30.0, 10.0));
        assert!(!iso);

        let (b2, iso2) = revalidate_group_bounds(&[
            Rect::from_ltrb(0.0, 0.0, 15.0, 10.0),
            Rect::from_ltrb(10.0, 0.0, 30.0, 10.0),
        ]);
        assert_eq!(b2, Rect::from_ltrb(0.0, 0.0, 30.0, 10.0));
        assert!(iso2);
    }
}
