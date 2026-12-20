#![forbid(unsafe_code)]
//! Pure-Rust SkSL IR Types, Layout, Modifiers, SymbolTable, Variables, Statements, and Program
//! rules (`Phase 3 Module P3.2`).

pub mod layout;
pub mod modifier_flags;
pub mod program_rules;
pub mod stmt_rules;
pub mod symbol_table;
pub mod type_rules;
pub mod var_rules;

/// Fast, deterministic, `#![forbid(unsafe_code)]` FxHash for internal SkSL maps/sets.
#[derive(Default)]
pub struct FxHasher {
    hash: u64,
}

impl FxHasher {
    const K: u64 = 0x517cc1b727220a95;

    #[inline]
    fn add_to_hash(&mut self, i: u64) {
        self.hash = (self.hash.rotate_left(5) ^ i).wrapping_mul(Self::K);
    }
}

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let (chunk, rest) = bytes.split_at(8);
            self.add_to_hash(u64::from_ne_bytes(chunk.try_into().unwrap()));
            bytes = rest;
        }
        if bytes.len() >= 4 {
            let (chunk, rest) = bytes.split_at(4);
            self.add_to_hash(u32::from_ne_bytes(chunk.try_into().unwrap()) as u64);
            bytes = rest;
        }
        if bytes.len() >= 2 {
            let (chunk, rest) = bytes.split_at(2);
            self.add_to_hash(u16::from_ne_bytes(chunk.try_into().unwrap()) as u64);
            bytes = rest;
        }
        if let Some(&b) = bytes.first() {
            self.add_to_hash(b as u64);
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) { self.add_to_hash(i as u64); }
    #[inline]
    fn write_u16(&mut self, i: u16) { self.add_to_hash(i as u64); }
    #[inline]
    fn write_u32(&mut self, i: u32) { self.add_to_hash(i as u64); }
    #[inline]
    fn write_u64(&mut self, i: u64) { self.add_to_hash(i); }
    #[inline]
    fn write_usize(&mut self, i: usize) { self.add_to_hash(i as u64); }
    #[inline]
    fn write_i32(&mut self, i: i32) { self.add_to_hash(i as u32 as u64); }
    #[inline]
    fn write_i64(&mut self, i: i64) { self.add_to_hash(i as u64); }
}

pub type FxBuildHasher = std::hash::BuildHasherDefault<FxHasher>;
pub type FxHashMap<K, V> = std::collections::HashMap<K, V, FxBuildHasher>;
pub type FxHashSet<K> = std::collections::HashSet<K, FxBuildHasher>;

#[cfg(test)]
mod tests {
    use super::*;
    use layout::{Layout, LayoutFlag};
    use modifier_flags::{ModifierFlag, ModifierFlags};
    use program_rules::{
        format_program_description, is_valid_program_function, ProgramInterface, RTFlip,
    };
    use stmt_rules::{
        classify_for_initializer, compute_switch_capture_range, find_duplicate_switch_cases,
        for_make_should_replace_with_nop, format_block_description,
        format_do_statement_description, format_duplicate_switch_case_error,
        format_expression_statement_description, format_for_statement_description,
        format_if_statement_description, format_switch_case_description,
        format_switch_statement_description, match_static_switch_case, plan_block_make,
        plan_compound_statement, plan_expression_statement_make, plan_if_make,
        validate_discard_statement, validate_do_statement, validate_while_statement, BlockKind,
        BlockMakePlan, CompoundStatementPlan, ExpressionStatementPlan, ForInitPlan, IfMakePlan,
        SwitchCaseLabel, SwitchStaticMatch,
    };
    use symbol_table::{
        decide_symbol_add, format_duplicate_symbol_error, format_unknown_identifier_error,
        should_hoist_array_dimension, symbol_instantiate_action, RustSymbolTable,
        SymbolAddDecision, SymbolInstantiateAction, SymbolKind,
    };
    use type_rules::{
        apply_access_qualifiers, apply_precision_qualifiers, can_coerce_compound_shapes,
        check_out_of_range_literal, check_usable_in_array, format_array_name,
        format_field_description, format_struct_definition_description, generic_coercion_cost,
        scalar_coercion_cost, scalar_max_value, scalar_min_value, validate_array_size,
        validate_struct_type, verify_type_reference, AccessQualifierOutcome, ArraySizeError,
        CoercionCost, CoercionTypeDesc, NumberKind, PrecisionQualifierOutcome, ProgramKind,
        StructFieldCheckInput, TypeKind, HALF_MAX_F64, UNSIZED_ARRAY,
    };
    use var_rules::{
        check_var_decl_global_name, check_var_decl_post_coerce,
        check_var_decl_pre_coerce_initializer, format_interface_block_description,
        format_var_declaration_description, lookup_setting, validate_extension,
        validate_interface_block_convert, validate_modifiers_declaration,
        validate_variable_convert, var_declaration_error_check, variable_needs_extended,
        ExtensionAction, InterfaceBlockError, SettingKind, VarDeclErrorCheckInput, VarErrorPos,
        VarMangleAction, VariableStorage,
    };

    #[test]
    fn test_layout_descriptions_and_order() {
        let empty = Layout::default();
        assert_eq!(empty.padded_description(), "");
        assert_eq!(empty.description(), "");

        let mut l = Layout::default();
        l.flags = LayoutFlag::VULKAN
            | LayoutFlag::RGBA8
            | LayoutFlag::ORIGIN_UPPER_LEFT
            | LayoutFlag::PUSH_CONSTANT
            | LayoutFlag::COLOR;
        l.location = 2;
        l.binding = 3;
        l.set = 1;
        l.local_size_x = 16;
        l.local_size_y = 8;
        l.local_size_z = 1;

        assert_eq!(
            l.padded_description(),
            "layout (vulkan, rgba8, location = 2, binding = 3, set = 1, origin_upper_left, push_constant, color, local_size_x = 16, local_size_y = 8, local_size_z = 1) "
        );
        assert_eq!(
            l.description(),
            "layout (vulkan, rgba8, location = 2, binding = 3, set = 1, origin_upper_left, push_constant, color, local_size_x = 16, local_size_y = 8, local_size_z = 1)"
        );
    }

    #[test]
    fn test_layout_validation_rules() {
        // Multiple backends + multiple pixel formats + binding with texture
        let mut l = Layout::default();
        l.flags = LayoutFlag::VULKAN
            | LayoutFlag::METAL
            | LayoutFlag::RGBA8
            | LayoutFlag::R32F
            | LayoutFlag::BINDING
            | LayoutFlag::TEXTURE
            | LayoutFlag::SET;
        let (ok, errs) = l.check_permitted_layout(LayoutFlag::ALL);
        assert!(!ok);
        assert_eq!(errs[0], "only one backend qualifier can be used");
        assert_eq!(errs[1], "only one pixel format qualifier can be used");
        assert_eq!(
            errs[2],
            "'binding' modifier cannot coexist with 'texture'/'sampler'"
        );
        assert_eq!(errs[3], "layout qualifier 'set' is not permitted here");
        assert_eq!(errs.len(), 4);

        // push_constant without vulkan/webgpu
        let mut l2 = Layout::default();
        l2.flags = LayoutFlag::PUSH_CONSTANT;
        let (ok2, errs2) = l2.check_permitted_layout(LayoutFlag::ALL);
        assert!(!ok2);
        assert_eq!(
            errs2,
            vec!["layout qualifier 'push_constant' is not permitted here"]
        );

        // push_constant with vulkan succeeds
        l2.flags = LayoutFlag::VULKAN | LayoutFlag::PUSH_CONSTANT;
        let (ok3, errs3) = l2.check_permitted_layout(LayoutFlag::ALL);
        assert!(ok3);
        assert!(errs3.is_empty());
    }

    #[test]
    fn test_modifier_flags_description_order() {
        let empty = ModifierFlags::new(ModifierFlag::NONE);
        assert_eq!(empty.padded_description(), "");
        assert_eq!(empty.description(), "");

        // inout combines IN | OUT
        let inout = ModifierFlags::new(ModifierFlag::IN | ModifierFlag::OUT);
        assert_eq!(inout.padded_description(), "inout ");
        assert_eq!(inout.description(), "inout");

        // All flags in exact GLSL/SkSL order
        let all = ModifierFlags::new(
            ModifierFlag::EXPORT
                | ModifierFlag::ES3
                | ModifierFlag::PURE
                | ModifierFlag::INLINE
                | ModifierFlag::NO_INLINE
                | ModifierFlag::FLAT
                | ModifierFlag::NO_PERSPECTIVE
                | ModifierFlag::CONST
                | ModifierFlag::UNIFORM
                | ModifierFlag::IN
                | ModifierFlag::OUT
                | ModifierFlag::HIGHP
                | ModifierFlag::MEDIUMP
                | ModifierFlag::LOWP
                | ModifierFlag::READ_ONLY
                | ModifierFlag::WRITE_ONLY
                | ModifierFlag::BUFFER
                | ModifierFlag::PIXEL_LOCAL
                | ModifierFlag::WORKGROUP,
        );
        assert_eq!(
            all.description(),
            "$export $es3 $pure inline noinline flat noperspective const uniform inout highp mediump lowp readonly writeonly buffer pixel_local workgroup"
        );
    }

    #[test]
    fn test_modifier_flags_check_permitted_order() {
        let flags = ModifierFlags::new(
            ModifierFlag::WORKGROUP | ModifierFlag::CONST | ModifierFlag::UNIFORM | ModifierFlag::PURE,
        );
        let (ok, errs) = flags.check_permitted_flags(ModifierFlags::new(ModifierFlag::CONST));
        assert!(!ok);
        assert_eq!(
            errs,
            vec![
                "'uniform' is not permitted here",
                "'$pure' is not permitted here",
                "'workgroup' is not permitted here",
            ]
        );
    }

    #[test]
    fn test_coercion_cost_math_and_ordering() {
        assert!(CoercionCost::free() < CoercionCost::normal(1));
        assert!(CoercionCost::normal(100) < CoercionCost::narrowing(1));
        assert!(CoercionCost::narrowing(100) < CoercionCost::impossible());

        assert!(CoercionCost::free().is_possible(false));
        assert!(CoercionCost::normal(2).is_possible(false));
        assert!(!CoercionCost::narrowing(1).is_possible(false));
        assert!(CoercionCost::narrowing(1).is_possible(true));
        assert!(!CoercionCost::impossible().is_possible(true));

        assert_eq!(
            CoercionCost::normal(2).saturating_add(CoercionCost::narrowing(3)),
            CoercionCost {
                normal_cost: 2,
                narrowing_cost: 3,
                impossible: false
            }
        );
        assert_eq!(
            CoercionCost::normal(2).saturating_add(CoercionCost::impossible()),
            CoercionCost::impossible()
        );

        // Literal int -> float is free; literal float -> int is impossible
        assert_eq!(
            scalar_coercion_cost(true, NumberKind::Signed, 5, NumberKind::Float, 10),
            CoercionCost::free()
        );
        assert_eq!(
            scalar_coercion_cost(true, NumberKind::Float, 8, NumberKind::Signed, 6),
            CoercionCost::impossible()
        );
        // half (9) -> float (10) is Normal(1); float (10) -> half (9) is Narrowing(1)
        assert_eq!(
            scalar_coercion_cost(false, NumberKind::Float, 9, NumberKind::Float, 10),
            CoercionCost::normal(1)
        );
        assert_eq!(
            scalar_coercion_cost(false, NumberKind::Float, 10, NumberKind::Float, 9),
            CoercionCost::narrowing(1)
        );

        assert_eq!(generic_coercion_cost(Some(0)), CoercionCost::normal(1));
        assert_eq!(generic_coercion_cost(None), CoercionCost::impossible());

        let m23 = CoercionTypeDesc {
            type_kind: TypeKind::Matrix,
            is_vector: false,
            is_matrix: true,
            is_array: false,
            is_literal: false,
            number_kind: NumberKind::Nonnumeric,
            priority: -1,
            columns: 2,
            rows: 3,
        };
        let m24 = CoercionTypeDesc { rows: 4, ..m23 };
        assert!(can_coerce_compound_shapes(m23, m23));
        assert!(!can_coerce_compound_shapes(m23, m24));
    }

    #[test]
    fn test_scalar_ranges_and_out_of_range_literal() {
        assert_eq!(scalar_min_value(NumberKind::Signed, 32), i32::MIN as f64);
        assert_eq!(scalar_max_value(NumberKind::Signed, 32), i32::MAX as f64);
        assert_eq!(scalar_min_value(NumberKind::Signed, 16), i16::MIN as f64);
        assert_eq!(scalar_max_value(NumberKind::Signed, 16), i16::MAX as f64);
        assert_eq!(scalar_min_value(NumberKind::Unsigned, 16), 0.0);
        assert_eq!(scalar_max_value(NumberKind::Unsigned, 16), u16::MAX as f64);
        assert_eq!(scalar_min_value(NumberKind::Float, 16), -HALF_MAX_F64);
        assert_eq!(scalar_max_value(NumberKind::Float, 16), HALF_MAX_F64);

        assert!(check_out_of_range_literal(NumberKind::Signed, 16, 32767.0, "short").is_none());
        assert_eq!(
            check_out_of_range_literal(NumberKind::Signed, 16, 32768.0, "short"),
            Some("value is out of range for type 'short': 32768".to_string())
        );
        assert_eq!(
            check_out_of_range_literal(NumberKind::Unsigned, 32, -1.0, "uint"),
            Some("value is out of range for type 'uint': -1".to_string())
        );
    }

    #[test]
    fn test_array_and_struct_validation() {
        assert_eq!(format_array_name("float", UNSIZED_ARRAY), "float[]");
        assert_eq!(format_array_name("float", 4), "float[4]");

        assert_eq!(
            check_usable_in_array(true, false, false, false, "int[2]"),
            Some("multi-dimensional arrays are not supported".to_string())
        );
        assert_eq!(
            check_usable_in_array(false, true, false, false, "void"),
            Some("type 'void' may not be used in an array".to_string())
        );
        assert_eq!(
            check_usable_in_array(false, false, true, false, "sampler2D"),
            Some("opaque type 'sampler2D' may not be used in an array".to_string())
        );
        assert!(check_usable_in_array(false, false, true, true, "atomicUint").is_none());

        assert_eq!(
            validate_array_size(false, false, false, false, "float", 0, false, 1),
            Err(ArraySizeError::AtSizePos(
                "array size must be positive".to_string()
            ))
        );
        assert_eq!(
            validate_array_size(false, false, false, false, "float", 100_001, false, 1),
            Err(ArraySizeError::AtSizePos(
                "array size is too large".to_string()
            ))
        );
        assert_eq!(
            validate_array_size(false, false, false, false, "float", 100_000, false, 1),
            Ok(100_000)
        );

        // Empty struct
        let (depth, errs) = validate_struct_type("Empty", false, &[]);
        assert_eq!(depth, 1);
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].field_index, None);
        assert_eq!(errs[0].message, "struct 'Empty' must contain at least one field");

        // Duplicate field + bool in interface block + nesting depth
        let fields = [
            StructFieldCheckInput {
                name: "a",
                modifier_flags: ModifierFlags::new(ModifierFlag::NONE),
                layout_flags: LayoutFlag::NONE,
                is_void: false,
                is_opaque: false,
                is_atomic: false,
                is_or_contains_bool: true,
                is_or_contains_unsized_array: false,
                slot_count: 1,
                nesting_depth: 8,
                type_display_name: "bool",
            },
            StructFieldCheckInput {
                name: "a",
                modifier_flags: ModifierFlags::new(ModifierFlag::CONST),
                layout_flags: LayoutFlag::BINDING,
                is_void: false,
                is_opaque: false,
                is_atomic: false,
                is_or_contains_bool: false,
                is_or_contains_unsized_array: false,
                slot_count: 1,
                nesting_depth: 0,
                type_display_name: "int",
            },
        ];
        let (depth2, errs2) = validate_struct_type("IB", true, &fields);
        assert_eq!(depth2, 9);
        assert_eq!(errs2[0].message, "type 'bool' is not permitted in an interface block");
        assert_eq!(
            errs2[1].message,
            "field 'a' was already defined in the same interface block ('IB')"
        );
        assert_eq!(
            errs2[2].message,
            "modifier 'const' is not permitted on an interface block field"
        );
        assert_eq!(
            errs2[3].message,
            "layout qualifier 'binding' is not permitted on an interface block field"
        );
        assert_eq!(
            errs2[4].message,
            "interface block 'IB' is too deeply nested"
        );
    }

    #[test]
    fn test_precision_access_and_type_reference_rules() {
        let (flags, out) = apply_precision_qualifiers(
            ProgramKind::RuntimeShader,
            ModifierFlags::new(ModifierFlag::MEDIUMP | ModifierFlag::UNIFORM),
            true,
            NumberKind::Float,
            "float4",
        );
        assert_eq!(flags, ModifierFlags::new(ModifierFlag::UNIFORM));
        assert_eq!(out, PrecisionQualifierOutcome::ToHalf);

        let (_, out_err) = apply_precision_qualifiers(
            ProgramKind::Fragment,
            ModifierFlags::new(ModifierFlag::HIGHP),
            true,
            NumberKind::Float,
            "float",
        );
        assert_eq!(
            out_err,
            PrecisionQualifierOutcome::ErrorPoison(
                "precision qualifiers are not allowed".to_string()
            )
        );

        let (af, aout) = apply_access_qualifiers(
            true,
            ModifierFlags::new(ModifierFlag::READ_ONLY),
            "texture2D",
        );
        assert_eq!(af, ModifierFlags::new(ModifierFlag::NONE));
        assert_eq!(aout, AccessQualifierOutcome::ReadOnlyTexture2D);

        let (_, aout2) = apply_access_qualifiers(true, ModifierFlags::new(ModifierFlag::NONE), "texture2D");
        assert_eq!(
            aout2,
            AccessQualifierOutcome::KeepSelfWithError(
                "'texture2D' requires a 'readonly' or 'writeonly' access qualifier".to_string()
            )
        );

        assert_eq!(
            verify_type_reference(false, true, true, true, "$genType"),
            Some("type '$genType' is generic".to_string())
        );
        assert_eq!(
            verify_type_reference(false, true, false, false, "uint"),
            Some("type 'uint' is not supported".to_string())
        );
        assert!(verify_type_reference(true, true, true, false, "$genType").is_none());
    }

    #[test]
    fn test_symbol_table_rules() {
        assert_eq!(
            symbol_instantiate_action(SymbolKind::Variable),
            SymbolInstantiateAction::VariableReference
        );
        assert_eq!(
            symbol_instantiate_action(SymbolKind::Field),
            SymbolInstantiateAction::FieldAccess
        );
        assert_eq!(
            format_duplicate_symbol_error("foo"),
            "symbol 'foo' was already defined"
        );
        assert_eq!(
            format_unknown_identifier_error("bar"),
            "unknown identifier 'bar'"
        );
        assert_eq!(
            decide_symbol_add(true, false, false, false, false),
            SymbolAddDecision::IgnoreNameless
        );
        assert_eq!(
            decide_symbol_add(false, true, true, true, true),
            SymbolAddDecision::ChainFunctionOverload
        );
        assert_eq!(
            decide_symbol_add(false, false, false, true, true),
            SymbolAddDecision::RejectModuleBoundaryDuplicate
        );
        assert!(should_hoist_array_dimension(true, false, false, true));
        assert!(!should_hoist_array_dimension(true, true, false, true));

        let mut root = RustSymbolTable::new(true);
        assert!(root.add_symbol(1, SymbolKind::Type, "float").is_ok());
        assert!(root.is_builtin_type("float"));

        let mut child = RustSymbolTable::with_parent(Box::new(root), false);
        child.mark_module_boundary();
        assert!(child.is_builtin_type("float"));
        assert!(child.add_symbol(2, SymbolKind::Variable, "float").is_err());
        assert!(child.add_symbol(3, SymbolKind::Variable, "x").is_ok());
        assert!(child.rename_symbol("x", "y").is_ok());
        assert!(child.find("x").is_some());
        assert!(child.find("y").is_some());
        assert_eq!(child.get_all_symbols().len(), 2);
    }

    #[test]
    fn test_var_and_decl_rules() {
        let mut l = Layout::default();
        l.location = 0;
        l.index = 0;
        let res = validate_variable_convert(
            ProgramKind::Fragment,
            &l,
            ModifierFlags::new(ModifierFlag::OUT),
            false,
            "myOut",
            false,
            VariableStorage::Global,
        );
        assert_eq!(res.errors.len(), 1);
        assert_eq!(res.errors[0].pos_kind, VarErrorPos::ModifiersPos);
        assert_eq!(
            res.errors[0].message,
            "out location=0, index=0 is reserved for sk_FragColor"
        );

        // Parameter strips implicit `in`
        let res_param = validate_variable_convert(
            ProgramKind::Fragment,
            &Layout::default(),
            ModifierFlags::new(ModifierFlag::IN),
            false,
            "$secret",
            false,
            VariableStorage::Parameter,
        );
        assert_eq!(res_param.normalized_flags, ModifierFlags::new(ModifierFlag::NONE));
        assert_eq!(
            res_param.mangle_action,
            VarMangleAction::Direct("sk_Privsecret".to_string())
        );

        assert!(!variable_needs_extended(false, false, &Layout::default()));
        assert!(variable_needs_extended(true, false, &Layout::default()));

        // VarDeclaration::ErrorCheck for layout(color) on invalid type in non-runtime-effect
        let mut color_layout = Layout::default();
        color_layout.flags = LayoutFlag::COLOR;
        let errs = var_declaration_error_check(&VarDeclErrorCheckInput {
            program_kind: ProgramKind::Fragment,
            is_builtin_code: false,
            layout: color_layout,
            modifier_flags: ModifierFlags::new(ModifierFlag::NONE),
            storage: VariableStorage::Local,
            type_is_unsized_array: false,
            base_type_kind: TypeKind::Scalar,
            base_display_name: "float",
            base_is_scalar: true,
            base_is_vector: false,
            base_is_matrix: false,
            base_is_struct: false,
            base_is_interface_block: false,
            base_is_opaque: false,
            base_is_atomic: false,
            base_is_or_contains_atomic: false,
            base_is_effect_child: false,
            base_is_storage_texture: false,
            base_is_read_only_texture: false,
            base_columns: 1,
            base_rows: 1,
            base_component_is_opaque: false,
            base_component_is_atomic: false,
            base_component_number_kind: NumberKind::Float,
            base_component_bit_width: 32,
            base_allowed_in_uniform: true,
            base_uniform_error_pos_valid: false,
            ib_field_is_unsized_array: &[],
        });
        assert!(errs
            .iter()
            .any(|e| e.message == "'layout(color)' is only permitted in runtime effects"));
        assert!(errs
            .iter()
            .any(|e| e.message == "'layout(color)' is only permitted on 'uniform' variables"));
        assert!(errs
            .iter()
            .any(|e| e.message == "'layout(color)' is not permitted on variables of type 'float'"));

        assert!(check_var_decl_pre_coerce_initializer(
            true,
            false,
            false,
            true,
            "float[2]",
            ModifierFlags::new(ModifierFlag::NONE),
            VariableStorage::Local,
            true,
        )
        .is_some());

        assert_eq!(
            check_var_decl_post_coerce(
                false,
                false,
                false,
                "int",
                ModifierFlags::new(ModifierFlag::CONST),
                VariableStorage::Local,
            )
            .unwrap()
            .message,
            "'const' variables must be initialized"
        );

        assert_eq!(
            check_var_decl_global_name(VariableStorage::Global, false, "sk_RTAdjust", false),
            Some("sk_RTAdjust must have type 'float4'".to_string())
        );

        assert_eq!(
            format_var_declaration_description(
                &Layout::default(),
                ModifierFlags::new(ModifierFlag::CONST),
                "int",
                "arr",
                3,
                Some("int[3](1, 2, 3)")
            ),
            "const int arr[3] = int[3](1, 2, 3);"
        );
    }

    #[test]
    fn test_extension_modifiers_decl_setting_interface_block() {
        assert_eq!(
            validate_extension(ProgramKind::RuntimeShader, "enable"),
            ExtensionAction::Error("unsupported directive '#extension'")
        );
        assert_eq!(
            validate_extension(ProgramKind::Fragment, "disable"),
            ExtensionAction::NoOp
        );
        assert_eq!(
            validate_extension(ProgramKind::Fragment, "enable"),
            ExtensionAction::Make
        );
        assert_eq!(
            validate_extension(ProgramKind::Fragment, "bogus"),
            ExtensionAction::Error("expected 'require', 'enable', 'warn', or 'disable'")
        );

        let mut compute_layout = Layout::default();
        compute_layout.local_size_x = 0;
        assert_eq!(
            validate_modifiers_declaration(
                ProgramKind::Compute,
                &compute_layout,
                ModifierFlags::new(ModifierFlag::IN)
            ),
            Err("local size qualifiers cannot be zero")
        );
        compute_layout.local_size_x = 16;
        assert!(validate_modifiers_declaration(
            ProgramKind::Compute,
            &compute_layout,
            ModifierFlags::new(ModifierFlag::IN)
        )
        .is_ok());

        assert_eq!(
            lookup_setting(ProgramKind::Fragment, "integerSupport"),
            Ok(SettingKind::IntegerSupport)
        );
        assert_eq!(SettingKind::IntegerSupport.name(), "integerSupport");
        assert_eq!(
            lookup_setting(ProgramKind::RuntimeShader, "integerSupport"),
            Err("name 'sk_Caps' is reserved".to_string())
        );
        assert_eq!(
            lookup_setting(ProgramKind::Fragment, "noSuchCap"),
            Err("unknown capability flag 'noSuchCap'".to_string())
        );

        assert_eq!(
            validate_interface_block_convert(ProgramKind::RuntimeShader, false, false),
            Err(InterfaceBlockError::NotAllowedInProgram(
                "interface blocks are not allowed in this kind of program"
            ))
        );
        assert_eq!(
            validate_interface_block_convert(ProgramKind::Vertex, true, false),
            Err(InterfaceBlockError::BadRTAdjustType(
                "sk_RTAdjust must have type 'float4'"
            ))
        );

        let fdesc = format_field_description(
            &Layout::default(),
            ModifierFlags::new(ModifierFlag::NONE),
            "float4",
            "sk_Position",
        );
        assert_eq!(fdesc, "float4 sk_Position;");
        let ibdesc = format_interface_block_description(
            &Layout::default(),
            ModifierFlags::new(ModifierFlag::OUT),
            "sk_PerVertex",
            &[&fdesc],
            "v",
            2,
        );
        assert_eq!(ibdesc, "out sk_PerVertex {\nfloat4 sk_Position;\n} v[2];");

        let sdesc = format_struct_definition_description(
            "S",
            &[(
                Layout::default(),
                ModifierFlags::new(ModifierFlag::NONE),
                "float",
                "x",
            )],
        );
        assert_eq!(sdesc, "struct S {  float x; };");
    }

    #[test]
    fn test_statement_rules() {
        // Block
        assert_eq!(
            plan_block_make(BlockKind::UnbracedBlock, false, &[]),
            BlockMakePlan::SynthesizeNop
        );
        assert_eq!(
            plan_block_make(BlockKind::UnbracedBlock, false, &[true, false, true]),
            BlockMakePlan::UnwrapChild(1)
        );
        assert_eq!(
            plan_block_make(BlockKind::UnbracedBlock, false, &[false, false]),
            BlockMakePlan::KeepBlockNoSymbols
        );
        assert_eq!(
            plan_block_make(BlockKind::BracedScope, false, &[]),
            BlockMakePlan::KeepBlockWithSymbols
        );
        assert_eq!(
            plan_compound_statement(true, false, true, true, false),
            CompoundStatementPlan::AppendToExistingCompound
        );
        assert_eq!(format_block_description(false, true, &[]), "{\n}\n");
        assert_eq!(
            format_block_description(true, false, &["x = 1;"]),
            "{\nx = 1;\n}\n"
        );

        // Do / While / For
        assert_eq!(
            validate_do_statement(true),
            Err("do-while loops are not supported")
        );
        assert_eq!(
            validate_while_statement(true),
            Err("while loops are not supported")
        );
        assert_eq!(
            format_do_statement_description("{ x++; }", "x < 5"),
            "do { x++; } while (x < 5);"
        );
        assert_eq!(classify_for_initializer(false, true), ForInitPlan::HoistVardeclBlock);
        assert!(for_make_should_replace_with_nop(true, 0, false));
        assert!(for_make_should_replace_with_nop(true, 5, true));
        assert!(!for_make_should_replace_with_nop(false, 0, true));
        assert_eq!(
            format_for_statement_description(None, Some("i < 4"), Some("++i"), "{}"),
            "for (; i < 4; ++i) {}"
        );

        // If
        assert_eq!(
            plan_if_make(true, true, false, false, false, false, None),
            IfMakePlan::ReduceToTestExpression
        );
        assert_eq!(
            plan_if_make(true, false, false, false, false, false, Some(false)),
            IfMakePlan::FoldFalseBranch {
                replace_with_nop: true
            }
        );
        assert_eq!(
            format_if_statement_description("a", "b();", Some("c();")),
            "if (a) b(); else c();"
        );

        // Switch
        assert_eq!(
            format_switch_case_description(true, -1, "break;"),
            "default: \nbreak;"
        );
        assert_eq!(
            format_switch_case_description(false, 42, "break;"),
            "case 42: \nbreak;"
        );
        assert_eq!(
            format_switch_statement_description("x", "{\n}\n"),
            "switch (x) {\n}\n"
        );

        let cases = [
            SwitchCaseLabel {
                is_default: false,
                value: 1,
            },
            SwitchCaseLabel {
                is_default: true,
                value: -1,
            },
            SwitchCaseLabel {
                is_default: false,
                value: 1,
            },
            SwitchCaseLabel {
                is_default: true,
                value: -1,
            },
        ];
        assert_eq!(find_duplicate_switch_cases(&cases), vec![2, 3]);
        assert_eq!(
            format_duplicate_switch_case_error(true, -1),
            "duplicate default case"
        );
        assert_eq!(
            format_duplicate_switch_case_error(false, 7),
            "duplicate case value '7'"
        );

        let unique_cases = [
            SwitchCaseLabel {
                is_default: false,
                value: 1,
            },
            SwitchCaseLabel {
                is_default: false,
                value: 2,
            },
            SwitchCaseLabel {
                is_default: true,
                value: -1,
            },
        ];
        assert_eq!(
            match_static_switch_case(&unique_cases, 2),
            SwitchStaticMatch::MatchedCase(1)
        );
        assert_eq!(
            match_static_switch_case(&unique_cases, 99),
            SwitchStaticMatch::MatchedCase(2)
        );
        assert_eq!(
            compute_switch_capture_range(0, &[false, false, false], &[false, true, false]),
            Some((2, true))
        );
        assert_eq!(
            compute_switch_capture_range(0, &[false, true, false], &[false, false, false]),
            None
        );

        // Discard & ExpressionStatement
        assert_eq!(
            validate_discard_statement(ProgramKind::Vertex),
            Err("discard statement is only permitted in fragment shaders")
        );
        assert!(validate_discard_statement(ProgramKind::Fragment).is_ok());
        assert_eq!(
            plan_expression_statement_make(true, false, false),
            ExpressionStatementPlan::ReturnNop
        );
        assert_eq!(
            plan_expression_statement_make(true, true, true),
            ExpressionStatementPlan::DemoteAssignReadWriteToWrite
        );
        assert_eq!(format_expression_statement_description("x = 1"), "x = 1;");

        // Program
        let pi = ProgramInterface {
            rt_flip_uniform: RTFlip::FRAG_COORD | RTFlip::DERIVATIVE,
            use_last_frag_color: true,
            output_secondary_color: false,
            use_subgroups: false,
        };
        assert_eq!(pi.rt_flip_uniform, 0b101);
        assert_eq!(
            format_program_description("#version 100\n", &["int x;", "void main() {}"]),
            "#version 100\nint x;void main() {}"
        );
        assert!(is_valid_program_function(true, true, true));
        assert!(!is_valid_program_function(true, true, false));
    }
}
