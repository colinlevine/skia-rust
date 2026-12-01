//! Safe Rust port of `src/gpu/ganesh/GrShaderVar.cpp`.

/// Matches `GrShaderVar::TypeModifier` in `src/gpu/ganesh/GrShaderVar.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeModifier {
    None = 0,
    Out = 1,
    In = 2,
    InOut = 3,
    Uniform = 4,
}

impl TypeModifier {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Out),
            2 => Some(Self::In),
            3 => Some(Self::InOut),
            4 => Some(Self::Uniform),
            _ => None,
        }
    }

    /// Exact port of `type_modifier_string` in `src/gpu/ganesh/GrShaderVar.cpp`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::In => "in",
            Self::InOut => "inout",
            Self::Out => "out",
            Self::Uniform => "uniform",
        }
    }
}

/// Exact port of `GrShaderVar::appendDecl` in `src/gpu/ganesh/GrShaderVar.cpp`.
pub fn format_shader_var_decl(
    layout_qualifier: &str,
    extra_modifiers: &str,
    type_modifier: TypeModifier,
    type_string: &str,
    name: &str,
    array_count: i32,
) -> String {
    let mut out = String::new();
    if !layout_qualifier.is_empty() {
        out.push_str("layout(");
        out.push_str(layout_qualifier);
        out.push_str(") ");
    }
    if !extra_modifiers.is_empty() {
        out.push_str(extra_modifiers);
        out.push(' ');
    }
    if type_modifier != TypeModifier::None {
        out.push_str(type_modifier.as_str());
        out.push(' ');
    }
    out.push_str(type_string);
    out.push(' ');
    out.push_str(name);
    if array_count != 0 {
        debug_assert!(array_count > 0);
        out.push('[');
        out.push_str(&array_count.to_string());
        out.push(']');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_var_decl_formatting() {
        assert_eq!(
            format_shader_var_decl("", "", TypeModifier::None, "float4", "pos", 0),
            "float4 pos"
        );
        assert_eq!(
            format_shader_var_decl(
                "location = 0",
                "flat",
                TypeModifier::In,
                "half4",
                "vColor",
                0
            ),
            "layout(location = 0) flat in half4 vColor"
        );
        assert_eq!(
            format_shader_var_decl("", "", TypeModifier::Uniform, "float", "uWeights", 4),
            "uniform float uWeights[4]"
        );
    }
}
