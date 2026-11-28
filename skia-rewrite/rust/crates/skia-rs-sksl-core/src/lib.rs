//! Safe Rust implementation of Skia's SkSL core layer (Phase 3, Module P3.1).
//!
//! Replaces 17 C++ files (`SkSLLexer`, `SkSLOperator`, `SkSLBuiltinTypes`, `SkSLModule`,
//! `SkSLModuleDataDefault`, `SkSLModuleLoader`, `SkSLPosition`, `SkSLString`, `SkSLUtil`,
//! `SkSLOutputStream`, `SkSLPool`, `SkSLErrorReporter`, `SkSLContext`, `SkSLMangler`,
//! `SkSLSampleUsage`, `SkSLIntrinsicList`, `SkSLTypeShared`).

#![forbid(unsafe_code)]

pub mod builtin_types;
pub mod context;
pub mod error_reporter;
pub mod intrinsic_list;
pub mod lexer;
pub mod mangler;
pub mod module;
pub mod operator;
pub mod output_stream;
pub mod pool;
pub mod position;
pub mod sample_usage;
pub mod string;
pub mod type_shared;
pub mod util;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin_types::{
        BuiltinTypeId, BuiltinTypeRecipe, BUILTIN_TYPE_COUNT, BUILTIN_TYPE_SPECS, PRIVATE_TYPES,
        PUBLIC_TYPE_ALIASES, ROOT_TYPES,
    };
    use crate::error_reporter::{should_report_error, StringErrorReporter, POISON_TAG};
    use crate::intrinsic_list::{
        find_intrinsic_kind, is_subgroup_intrinsic, IntrinsicKind, ALL_INTRINSICS,
    };
    use crate::lexer::{Lexer, RawToken, TokenKind, RAW_NON_ACCEPTING_KIND};
    use crate::mangler::Mangler;
    use crate::module::{
        classify_module_element_for_shrink, module_parent, module_program_kind,
        static_module_data_index, ModuleElementAction, ModuleType, ProgramKind,
    };
    use crate::operator::{
        BinaryTypeChoiceKind, BinaryTypeInputs, CoercionCost, OperandTypeInfo, Operator,
        OperatorKind, OperatorPrecedence,
    };
    use crate::output_stream::{write_stringstream, OutputStream, StringStream};
    use crate::position::{position_line, Position};
    use crate::sample_usage::{SampleUsage, SampleUsageKind};
    use crate::string::{stod, stoi, to_string_f32, to_string_f64};
    use crate::type_shared::{SkSLType, SKSL_TYPE_COUNT};
    use crate::util::{AdvBlendEqInteraction, GlslGeneration, ShaderCaps, SkSLVersion};
    use std::collections::HashSet;

    fn lex_all(src: &[u8]) -> Vec<RawToken> {
        let mut lex = Lexer::new(src);
        let mut out = Vec::new();
        for _ in 0..10000 {
            let tok = lex.next_token();
            out.push(tok);
            if tok.kind == TokenKind::EndOfFile as u8 {
                break;
            }
        }
        out
    }

    #[test]
    fn lexer_keywords_and_identifiers() {
        let toks = lex_all(
            b"true false if else for while do switch case default break continue discard return \
              in out inout uniform const flat noperspective inline noinline $pure readonly \
              writeonly buffer struct layout highp mediump lowp $es3 $export workgroup \
              pixel_local $priv $ foo _bar123 #version #1 #",
        );
        let non_ws: Vec<u8> = toks
            .iter()
            .filter(|t| t.kind != TokenKind::Whitespace as u8)
            .map(|t| t.kind)
            .collect();
        assert_eq!(
            non_ws,
            vec![
                TokenKind::TrueLiteral as u8,
                TokenKind::FalseLiteral as u8,
                TokenKind::If as u8,
                TokenKind::Else as u8,
                TokenKind::For as u8,
                TokenKind::While as u8,
                TokenKind::Do as u8,
                TokenKind::Switch as u8,
                TokenKind::Case as u8,
                TokenKind::Default as u8,
                TokenKind::Break as u8,
                TokenKind::Continue as u8,
                TokenKind::Discard as u8,
                TokenKind::Return as u8,
                TokenKind::In as u8,
                TokenKind::Out as u8,
                TokenKind::InOut as u8,
                TokenKind::Uniform as u8,
                TokenKind::Const as u8,
                TokenKind::Flat as u8,
                TokenKind::NoPerspective as u8,
                TokenKind::Inline as u8,
                TokenKind::NoInline as u8,
                TokenKind::Pure as u8,
                TokenKind::ReadOnly as u8,
                TokenKind::WriteOnly as u8,
                TokenKind::Buffer as u8,
                TokenKind::Struct as u8,
                TokenKind::Layout as u8,
                TokenKind::HighP as u8,
                TokenKind::MediumP as u8,
                TokenKind::LowP as u8,
                TokenKind::Es3 as u8,
                TokenKind::Export as u8,
                TokenKind::Workgroup as u8,
                TokenKind::PixelLocal as u8,
                TokenKind::PrivateIdentifier as u8,
                TokenKind::PrivateIdentifier as u8,
                TokenKind::Identifier as u8,
                TokenKind::Identifier as u8,
                TokenKind::Directive as u8,
                TokenKind::Invalid as u8,
                TokenKind::IntLiteral as u8,
                TokenKind::Invalid as u8,
                TokenKind::EndOfFile as u8,
            ]
        );
    }

    #[test]
    fn lexer_reserved_words() {
        let reserved = [
            "atomic",
            "attribute",
            "varying",
            "precision",
            "invariant",
            "asm",
            "class",
            "union",
            "enum",
            "typedef",
            "template",
            "this",
            "packed",
            "goto",
            "volatile",
            "public",
            "static",
            "extern",
            "external",
            "interface",
            "long",
            "double",
            "fixed",
            "unsigned",
            "superp",
            "input",
            "output",
            "hvec2",
            "hvec3",
            "hvec4",
            "dvec2",
            "dvec3",
            "dvec4",
            "fvec2",
            "fvec3",
            "fvec4",
            "dmat2",
            "dmat3",
            "dmat4",
            "dmat2x2",
            "dmat3x4",
            "dmat4x4",
            "image2D",
            "iimageCubeArray",
            "usamplerBuffer",
            "utexture2DRect",
            "sampler1D",
            "sampler3D",
            "samplerCube",
            "texture1D",
            "textureCubeArray",
            "sampler2DShadow",
            "samplerShadow",
            "sampler3DRect",
            "isubpassInput",
            "isubpassInputMS",
            "usubpassInput",
            "usubpassInputMS",
            "sizeof",
            "cast",
            "namespace",
            "using",
            "gl_",
            "gl_FragCoord",
        ];
        for w in reserved {
            let toks = lex_all(w.as_bytes());
            assert_eq!(toks.len(), 2, "word={w}");
            assert_eq!(toks[0].kind, TokenKind::Reserved as u8, "word={w}");
            assert_eq!(toks[0].length, w.len() as i32, "word={w}");
        }

        // Valid SkSL types that MUST NOT be reserved
        for ok in [
            "sampler2D",
            "sampler2DRect",
            "texture2D",
            "texture2DRect",
            "subpassInput",
            "subpassInputMS",
            "float4",
            "half4",
            "gl",
        ] {
            let toks = lex_all(ok.as_bytes());
            assert_eq!(toks[0].kind, TokenKind::Identifier as u8, "ok={ok}");
        }
    }

    #[test]
    fn lexer_numbers_and_edge_cases() {
        assert_eq!(lex_all(b"0")[0], RawToken::new(TokenKind::IntLiteral, 0, 1));
        assert_eq!(
            lex_all(b"0u")[0],
            RawToken::new(TokenKind::IntLiteral, 0, 2)
        );
        assert_eq!(
            lex_all(b"077")[0],
            RawToken::new(TokenKind::IntLiteral, 0, 3)
        );
        assert_eq!(
            lex_all(b"08")[0],
            RawToken::new(TokenKind::BadOctal, 0, 2)
        );
        assert_eq!(
            lex_all(b"08u")[0],
            RawToken::new(TokenKind::BadOctal, 0, 3)
        );
        assert_eq!(
            lex_all(b"078")[0],
            RawToken::new(TokenKind::BadOctal, 0, 3)
        );
        assert_eq!(
            lex_all(b"08.5")[0],
            RawToken::new(TokenKind::FloatLiteral, 0, 4)
        );
        assert_eq!(
            lex_all(b"08e2")[0],
            RawToken::new(TokenKind::FloatLiteral, 0, 4)
        );
        assert_eq!(
            lex_all(b"0x1Au")[0],
            RawToken::new(TokenKind::IntLiteral, 0, 5)
        );
        assert_eq!(
            lex_all(b"0x")[0],
            RawToken::new(TokenKind::EndOfFile, 0, 0)
        );
        assert_eq!(
            lex_all(b"0xG"),
            vec![
                RawToken::raw(RAW_NON_ACCEPTING_KIND, 0, 2),
                RawToken::new(TokenKind::Identifier, 2, 1),
                RawToken::new(TokenKind::EndOfFile, 3, 0),
            ]
        );
        assert_eq!(
            lex_all(b"1e+x"),
            vec![
                RawToken::raw(RAW_NON_ACCEPTING_KIND, 0, 3),
                RawToken::new(TokenKind::Identifier, 3, 1),
                RawToken::new(TokenKind::EndOfFile, 4, 0),
            ]
        );
        assert_eq!(
            lex_all(b"1e"),
            vec![RawToken::new(TokenKind::EndOfFile, 0, 0)]
        );
        assert_eq!(
            lex_all(b"2..xx"),
            vec![
                RawToken::new(TokenKind::FloatLiteral, 0, 2),
                RawToken::new(TokenKind::Dot, 2, 1),
                RawToken::new(TokenKind::Identifier, 3, 2),
                RawToken::new(TokenKind::EndOfFile, 5, 0),
            ]
        );
        assert_eq!(
            lex_all(b".5e-10")[0],
            RawToken::new(TokenKind::FloatLiteral, 0, 6)
        );
    }

    #[test]
    fn lexer_comments_and_operators() {
        // Exact sksl.lex DFA block comment rules
        assert_eq!(
            lex_all(b"/* abc"),
            vec![RawToken::new(TokenKind::EndOfFile, 0, 0)]
        );
        assert_eq!(
            lex_all(b"/***/"),
            vec![RawToken::new(TokenKind::EndOfFile, 0, 0)]
        );
        assert_eq!(
            lex_all(b"/****/"),
            vec![
                RawToken::new(TokenKind::BlockComment, 0, 6),
                RawToken::new(TokenKind::EndOfFile, 6, 0),
            ]
        );
        assert_eq!(
            lex_all(b"/*a**/"),
            vec![RawToken::new(TokenKind::EndOfFile, 0, 0)]
        );
        assert_eq!(
            lex_all(b"/*a**b*/"),
            vec![
                RawToken::new(TokenKind::BlockComment, 0, 8),
                RawToken::new(TokenKind::EndOfFile, 8, 0),
            ]
        );
        assert_eq!(
            lex_all(b"//abc\r\nx"),
            vec![
                RawToken::new(TokenKind::LineComment, 0, 6),
                RawToken::new(TokenKind::Whitespace, 6, 1),
                RawToken::new(TokenKind::Identifier, 7, 1),
                RawToken::new(TokenKind::EndOfFile, 8, 0),
            ]
        );
        // Non-ASCII & control chars
        assert_eq!(
            lex_all(b"\x00\x0b\x0c\x80"),
            vec![
                RawToken::new(TokenKind::Invalid, 0, 1),
                RawToken::new(TokenKind::Invalid, 1, 1),
                RawToken::new(TokenKind::Invalid, 2, 1),
                RawToken::new(TokenKind::Invalid, 3, 1),
                RawToken::new(TokenKind::EndOfFile, 4, 0),
            ]
        );

        // All operators
        let ops = lex_all(
            b"( ) { } [ ] . , ++ -- + - * / % << >> | ^ & ~ || ^^ && ! ? : = == != > < >= <= += -= *= /= %= <<= >>= |= ^= &= ;",
        );
        let kinds: Vec<u8> = ops
            .iter()
            .filter(|t| t.kind != TokenKind::Whitespace as u8 && t.kind != TokenKind::EndOfFile as u8)
            .map(|t| t.kind)
            .collect();
        let expected: Vec<u8> = (TokenKind::LParen as u8..=TokenKind::Semicolon as u8).collect();
        assert_eq!(kinds, expected);
    }

    #[test]
    fn operator_properties_and_binary_type() {
        assert_eq!(
            Operator(OperatorKind::Star).get_binary_precedence(),
            Some(OperatorPrecedence::Multiplicative)
        );
        assert_eq!(
            Operator(OperatorKind::Plus).get_binary_precedence(),
            Some(OperatorPrecedence::Additive)
        );
        assert_eq!(
            Operator(OperatorKind::Eq).get_binary_precedence(),
            Some(OperatorPrecedence::Assignment)
        );
        assert_eq!(
            Operator(OperatorKind::LogicalNot).get_binary_precedence(),
            None
        );

        assert_eq!(Operator(OperatorKind::Plus).operator_name(), " + ");
        assert_eq!(Operator(OperatorKind::Plus).tight_operator_name(), "+");
        assert_eq!(Operator(OperatorKind::Comma).operator_name(), ", ");
        assert_eq!(Operator(OperatorKind::Comma).tight_operator_name(), ",");
        assert_eq!(Operator(OperatorKind::PlusPlus).tight_operator_name(), "++");

        assert!(Operator(OperatorKind::Eq).is_assignment());
        assert!(!Operator(OperatorKind::Eq).is_compound_assignment());
        assert!(Operator(OperatorKind::PlusEq).is_assignment());
        assert!(Operator(OperatorKind::PlusEq).is_compound_assignment());
        assert_eq!(
            Operator(OperatorKind::ShlEq).remove_assignment(),
            Operator(OperatorKind::Shl)
        );
        assert!(Operator(OperatorKind::Shl).is_only_valid_for_integral_types());
        assert!(!Operator(OperatorKind::Shl).is_allowed_in_strict_es2_mode());
        assert!(Operator(OperatorKind::Plus).is_allowed_in_strict_es2_mode());
        assert!(Operator(OperatorKind::LtEq).is_relational());
        assert!(Operator(OperatorKind::Neq).is_equality());

        // Matrix * Vector: mat3x2 * vec3 -> vec2
        let mat3x2 = OperandTypeInfo {
            is_void: false,
            is_opaque: false,
            is_scalar: false,
            is_vector: false,
            is_matrix: true,
            component_is_boolean: false,
            component_is_integer: false,
            columns: 3,
            rows: 2,
        };
        let vec3 = OperandTypeInfo {
            is_void: false,
            is_opaque: false,
            is_scalar: false,
            is_vector: true,
            is_matrix: false,
            component_is_boolean: false,
            component_is_integer: false,
            columns: 3,
            rows: 1,
        };
        let inputs = BinaryTypeInputs {
            allow_narrowing: false,
            left: mat3x2,
            right: vec3,
            right_to_left: CoercionCost::impossible(),
            left_to_right: CoercionCost::impossible(),
            left_to_bool: CoercionCost::impossible(),
            right_to_bool: CoercionCost::impossible(),
            right_comp_to_left_comp: CoercionCost::free(),
            left_comp_to_right_comp: CoercionCost::free(),
        };
        let res = Operator(OperatorKind::Star)
            .determine_binary_type(&inputs)
            .expect("mat3x2 * vec3 is valid");
        assert_eq!(res.result.kind, BinaryTypeChoiceKind::RightCompCompound);
        assert_eq!(res.result.columns, 2);
        assert_eq!(res.result.rows, 1);

        // mat3x2 *= vec3 is invalid (result dim 2x1 != left dim 3x2)
        assert!(Operator(OperatorKind::StarEq)
            .determine_binary_type(&inputs)
            .is_none());
    }

    #[test]
    fn string_float_and_double_formatting() {
        assert_eq!(to_string_f32(0.0), "0.0");
        assert_eq!(to_string_f32(-0.0), "-0.0");
        assert_eq!(to_string_f32(1.0), "1.0");
        assert_eq!(to_string_f32(-1.0), "-1.0");
        assert_eq!(to_string_f32(0.5), "0.5");
        assert_eq!(to_string_f32(0.1), "0.1");
        assert_eq!(to_string_f32(0.3), "0.3");
        assert_eq!(to_string_f32(1.0f32 / 3.0f32), "0.333333343");
        assert_eq!(to_string_f32(1e-4), "0.0001");
        assert_eq!(to_string_f32(1e-5), "1e-05");
        assert_eq!(to_string_f32(1e6), "1000000.0");
        assert_eq!(to_string_f32(1e7), "1e+07");
        assert_eq!(to_string_f32(12345678.0), "12345678.0");
        assert_eq!(to_string_f32(1.0f32 / 255.0f32), "0.003921569");
        assert_eq!(to_string_f32(f32::MIN_POSITIVE), "1.17549435e-38");
        assert_eq!(to_string_f32(f32::MAX), "3.40282347e+38");
        assert_eq!(to_string_f32(f32::from_bits(1)), "1.401298e-45");
        assert_eq!(to_string_f32(f32::INFINITY), "inf.0");
        assert_eq!(to_string_f32(f32::NEG_INFINITY), "-inf.0");
        assert_eq!(to_string_f32(f32::NAN), "nan.0");

        assert_eq!(to_string_f64(0.0), "0.0");
        assert_eq!(to_string_f64(-0.0), "-0.0");
        assert_eq!(to_string_f64(0.1), "0.1");
        assert_eq!(to_string_f64(1.0 / 3.0), "0.33333333333333331");
        assert_eq!(to_string_f64(1e100), "1e+100");
        assert_eq!(to_string_f64(1e-100), "1e-100");
        assert_eq!(to_string_f64(1234567890123456.0), "1234567890123456.0");
    }

    #[test]
    fn string_stod_and_stoi() {
        assert_eq!(stod("0"), Some(0.0));
        assert_eq!(stod("1.5"), Some(1.5));
        assert_eq!(stod("-2.5"), Some(-2.5));
        assert_eq!(stod(" 1.5"), Some(1.5));
        assert_eq!(stod("1.5abc"), Some(1.5));
        assert_eq!(stod("0x10"), Some(0.0));
        assert_eq!(stod(".5"), Some(0.5));
        assert_eq!(stod("5."), Some(5.0));
        assert_eq!(stod("1e-100"), Some(0.0));
        assert_eq!(stod("1e40"), None);
        assert_eq!(stod("inf"), None);
        assert_eq!(stod("nan"), None);
        assert_eq!(stod(""), None);
        assert_eq!(stod("1.5e"), None);

        assert_eq!(stoi("0"), Some(0));
        assert_eq!(stoi("42"), Some(42));
        assert_eq!(stoi("42u"), Some(42));
        assert_eq!(stoi("0x10u"), Some(16));
        assert_eq!(stoi("0XffU"), Some(255));
        assert_eq!(stoi("0xFFFFFFFF"), Some(0xFFFF_FFFF));
        assert_eq!(stoi("0x100000000"), None);
        assert_eq!(stoi("077"), Some(63));
        assert_eq!(stoi("08"), None);
        assert_eq!(stoi("-1"), None);
        assert_eq!(stoi(""), None);
        assert_eq!(stoi("u"), Some(0));
        assert_eq!(stoi("0x"), None);
        assert_eq!(stoi("1a"), None);
    }

    #[test]
    fn mangler_unique_names() {
        let mut mangler = Mangler::new();
        let mut taken = HashSet::new();
        taken.insert(String::from("_0_foo"));

        assert_eq!(mangler.unique_name("foo", |s| taken.contains(s)), "_1_foo");
        assert_eq!(mangler.unique_name("$bar", |_| false), "_2_bar");
        assert_eq!(mangler.unique_name("_99_baz", |_| false), "_3_baz");
        assert_eq!(mangler.unique_name("_abc", |_| false), "_4_abc");
        assert_eq!(mangler.unique_name("_123_", |_| false), "_5_123_");

        mangler.reset();
        assert_eq!(mangler.counter(), 0);
        let long = "a".repeat(300);
        let mangled = mangler.unique_name(&long, |_| false);
        assert_eq!(mangled.len(), 256);
        assert!(mangled.starts_with("_0_aaa"));
    }

    #[test]
    fn sample_usage_merge_and_predicates() {
        let mut s = SampleUsage::default();
        assert!(!s.is_sampled());
        s.merge(SampleUsage::pass_through());
        assert!(s.is_pass_through());
        s.merge(SampleUsage::frag_coord());
        assert!(s.is_frag_coord());
        s.merge(SampleUsage::explicit());
        assert!(s.is_explicit());
        s.merge(SampleUsage::pass_through());
        assert!(s.is_explicit());

        let m = SampleUsage::uniform_matrix(true);
        assert!(m.is_uniform_matrix());
        assert!(m.has_perspective);
        assert_eq!(SampleUsageKind::Explicit as i32, 4);
    }

    #[test]
    fn intrinsic_lookup_all_117() {
        assert_eq!(ALL_INTRINSICS.len(), 117);
        for &(name, kind) in ALL_INTRINSICS {
            assert_eq!(find_intrinsic_kind(name), kind);
            let dollar = format!("${name}");
            assert_eq!(find_intrinsic_kind(&dollar), kind);
        }
        assert_eq!(find_intrinsic_kind("notAnIntrinsic"), IntrinsicKind::NotIntrinsic);
        assert!(is_subgroup_intrinsic(IntrinsicKind::SubgroupAdd));
        assert!(is_subgroup_intrinsic(IntrinsicKind::SubgroupShuffle));
        assert!(!is_subgroup_intrinsic(IntrinsicKind::Sin));
    }

    #[test]
    fn position_line_counting() {
        let src = b"line1\nline2\nline3";
        assert_eq!(Position::range(0, 5).line(Some(src)), 1);
        assert_eq!(Position::range(5, 6).line(Some(src)), 1);
        assert_eq!(Position::range(6, 11).line(Some(src)), 2);
        assert_eq!(Position::range(12, 17).line(Some(src)), 3);
        assert_eq!(Position::range(17, 17).line(Some(src)), 3); // EOF
        assert_eq!(Position::invalid().line(Some(src)), -1);
        assert_eq!(position_line(0, None), -1);

        let a = Position::range(2, 5);
        let b = Position::range(10, 15);
        assert_eq!(a.range_through(b), Position::range(2, 15));
        assert_eq!(a.after(), Position::range(5, 6));
    }

    #[test]
    fn type_shared_queries() {
        assert_eq!(SKSL_TYPE_COUNT, 41);
        for i in 0..SKSL_TYPE_COUNT {
            let t = SkSLType::from_i8(i as i8).unwrap();
            assert!(!t.type_string().is_empty());
        }
        assert_eq!(SkSLType::Float4.type_string(), "float4");
        assert_eq!(SkSLType::Texture2DSampler.type_string(), "sampler2D");
        assert_eq!(SkSLType::Input.type_string(), "subpassInput");
        assert!(SkSLType::Float3x3.is_float_type());
        assert_eq!(SkSLType::Float3x3.matrix_size(), 3);
        assert_eq!(SkSLType::Float3x3.vec_length(), -1);
        assert_eq!(SkSLType::Half4.vec_length(), 4);
        assert!(!SkSLType::Half4.is_full_precision_numeric_type());
        assert!(SkSLType::Float4.is_full_precision_numeric_type());
        assert!(SkSLType::Int2.is_integral_type());
        assert!(SkSLType::Int2.can_be_uniform_value());
        assert!(!SkSLType::Short2.can_be_uniform_value());
        assert!(SkSLType::TextureExternalSampler.is_combined_sampler_type());
        assert!(!SkSLType::Texture2D.is_combined_sampler_type());
    }

    #[test]
    fn util_shader_caps_and_builtins() {
        let caps = ShaderCaps::make_shader_caps(true);
        assert!(caps.shader_derivative_support);
        assert!(caps.external_texture_support);
        assert_eq!(caps.supported_sksl_version(), SkSLVersion::V100);

        let mut caps300 = caps.clone();
        caps300.nonsquare_matrix_support = true;
        caps300.integer_support = true;
        caps300.glsl_generation = GlslGeneration::V330;
        assert_eq!(caps300.supported_sksl_version(), SkSLVersion::V300);
        assert!(caps300.must_declare_fragment_shader_output());
        assert!(!caps300.must_enable_adv_blend_eqs());
        caps300.adv_blend_eq_interaction = AdvBlendEqInteraction::GeneralEnable;
        assert!(caps300.must_enable_adv_blend_eqs());

        assert_eq!(BUILTIN_TYPE_SPECS.len(), BUILTIN_TYPE_COUNT);
        for (idx, &(id, _)) in BUILTIN_TYPE_SPECS.iter().enumerate() {
            assert_eq!(id as usize, idx);
        }
        assert!(matches!(
            BUILTIN_TYPE_SPECS[BuiltinTypeId::Float as usize].1,
            BuiltinTypeRecipe::Scalar { priority: 10, bit_width: 32, .. }
        ));
        assert_eq!(ROOT_TYPES.len(), 68);
        assert_eq!(PRIVATE_TYPES.len(), 15);
        assert_eq!(PUBLIC_TYPE_ALIASES.len(), 24);
    }

    #[test]
    fn module_error_stream_pool_context() {
        assert_eq!(ModuleType::SkslShared.to_str(), "sksl_shared");
        assert_eq!(ModuleType::Unknown.to_str(), "unknown");
        assert_eq!(ModuleType::Program.to_str(), "unknown");
        assert_eq!(
            module_program_kind(ModuleType::SkslCompute),
            Some(ProgramKind::Compute)
        );
        assert_eq!(
            module_parent(ModuleType::SkslGraphiteFrag),
            Some(ModuleType::SkslFrag)
        );
        assert_eq!(static_module_data_index(ModuleType::SkslVert), Some(6));
        assert_eq!(
            classify_module_element_for_shrink(2),
            ModuleElementAction::Remove
        );
        assert_eq!(
            classify_module_element_for_shrink(1),
            ModuleElementAction::Keep
        );

        let mut rep = StringErrorReporter::new();
        rep.error(Position::range(0, 1), &format!("bad {POISON_TAG}"));
        assert_eq!(rep.error_count(), 0);
        assert!(should_report_error("syntax error"));
        rep.error(Position::range(0, 1), "syntax error");
        assert_eq!(rep.error_count(), 1);

        let mut ss = StringStream::new();
        ss.write16(0x1234);
        ss.write32(0xDEAD_BEEF);
        let mut out = StringStream::new();
        write_stringstream(&ss, &mut out);
        assert_eq!(out.as_bytes(), &[0x34, 0x12, 0xEF, 0xBE, 0xAD, 0xDE]);

        assert!(context::validate_context_lifecycle());
        assert!(pool::attach_to_thread(0x1000));
        assert!(pool::is_attached());
        assert!(!context::validate_context_lifecycle());
        assert!(pool::detach_from_thread(0x1000));
        assert!(!pool::is_attached());
    }
}
