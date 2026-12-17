//! Bit-exact `highp` blend modes matching `src/opts/SkRasterPipeline_opts.h` lines 2530–2713.

use crate::math::{inv_f, mad, max_f, min_f, nmad, sqrt_f, two_f};
use crate::memory::HighpMemory;
use crate::ops::HIGHP_N;

#[inline(always)]
fn apply_all4(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
    f: impl Fn(f32, f32, f32, f32) -> f32,
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        r[i] = f(r[i], dr[i], sa, d_a);
        g[i] = f(g[i], dg[i], sa, d_a);
        b[i] = f(b[i], db[i], sa, d_a);
        a[i] = f(sa, d_a, sa, d_a);
    }
}

#[inline(always)]
fn apply_rgb_srcover_a(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
    f: impl Fn(f32, f32, f32, f32) -> f32,
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        r[i] = f(r[i], dr[i], sa, d_a);
        g[i] = f(g[i], dg[i], sa, d_a);
        b[i] = f(b[i], db[i], sa, d_a);
        a[i] = mad(d_a, inv_f(sa), sa);
    }
}

// ============================================================================
// Separable all-4-channel blend modes
// ============================================================================

#[inline(always)]
pub fn clear(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
) {
    *r = [0.0; HIGHP_N];
    *g = [0.0; HIGHP_N];
    *b = [0.0; HIGHP_N];
    *a = [0.0; HIGHP_N];
}

#[inline(always)]
pub fn srcatop(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        mad(s, d_a, d * inv_f(sa))
    });
}

#[inline(always)]
pub fn dstatop(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        mad(d, sa, s * inv_f(d_a))
    });
}

#[inline(always)]
pub fn srcin(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, _, _, d_a| s * d_a);
}

#[inline(always)]
pub fn dstin(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |_, d, sa, _| d * sa);
}

#[inline(always)]
pub fn srcout(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, _, _, d_a| s * inv_f(d_a));
}

#[inline(always)]
pub fn dstout(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |_, d, sa, _| d * inv_f(sa));
}

#[inline(always)]
pub fn srcover(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, _| {
        mad(d, inv_f(sa), s)
    });
}

#[inline(always)]
pub fn dstover(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, _, d_a| {
        mad(s, inv_f(d_a), d)
    });
}

#[inline(always)]
pub fn modulate(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, _, _| s * d);
}

#[inline(always)]
pub fn multiply(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        mad(s, d, mad(s, inv_f(d_a), d * inv_f(sa)))
    });
}

#[inline(always)]
pub fn plus(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, _, _| min_f(s + d, 1.0));
}

#[inline(always)]
pub fn screen(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, _, _| nmad(s, d, s + d));
}

#[inline(always)]
pub fn xor(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_all4(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        mad(s, inv_f(d_a), d * inv_f(sa))
    });
}

// ============================================================================
// Separable RGB + srcover-alpha blend modes
// ============================================================================

#[inline(always)]
pub fn darken(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        s + d - max_f(s * d_a, d * sa)
    });
}

#[inline(always)]
pub fn lighten(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        s + d - min_f(s * d_a, d * sa)
    });
}

#[inline(always)]
pub fn difference(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        s + d - two_f(min_f(s * d_a, d * sa))
    });
}

#[inline(always)]
pub fn exclusion(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, _, _| {
        s + d - two_f(s * d)
    });
}

#[inline(always)]
pub fn colorburn<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        if d == d_a {
            d + s * inv_f(d_a)
        } else if s == 0.0 {
            d * inv_f(sa)
        } else {
            sa * (d_a - min_f(d_a, (d_a - d) * sa * mem.rcp_fast(s)))
                + s * inv_f(d_a)
                + d * inv_f(sa)
        }
    });
}

#[inline(always)]
pub fn colordodge<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        if d == 0.0 {
            s * inv_f(d_a)
        } else if s == sa {
            s + d * inv_f(sa)
        } else {
            sa * min_f(d_a, (d * sa) * mem.rcp_fast(sa - s)) + s * inv_f(d_a) + d * inv_f(sa)
        }
    });
}

#[inline(always)]
pub fn hardlight(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        let mid = if two_f(s) <= sa {
            two_f(s * d)
        } else {
            sa * d_a - two_f((d_a - d) * (sa - s))
        };
        s * inv_f(d_a) + d * inv_f(sa) + mid
    });
}

#[inline(always)]
pub fn overlay(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        let mid = if two_f(d) <= d_a {
            two_f(s * d)
        } else {
            sa * d_a - two_f((d_a - d) * (sa - s))
        };
        s * inv_f(d_a) + d * inv_f(sa) + mid
    });
}

#[inline(always)]
pub fn softlight(
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    apply_rgb_srcover_a(r, g, b, a, dr, dg, db, da, |s, d, sa, d_a| {
        let m = if d_a > 0.0 { d / d_a } else { 0.0 };
        let s2 = two_f(s);
        let m4 = two_f(two_f(m));
        let dark_src = d * (sa + (s2 - sa) * (1.0 - m));
        let dark_dst = (m4 * m4 + m4) * (m - 1.0) + 7.0 * m;
        let lite_dst = sqrt_f(m) - m;
        let lite_src =
            d * sa + d_a * (s2 - sa) * if two_f(two_f(d)) <= d_a { dark_dst } else { lite_dst };
        s * inv_f(d_a) + d * inv_f(sa) + if s2 <= sa { dark_src } else { lite_src }
    });
}

// ============================================================================
// Non-separable HSL blend modes (hue, saturation, color, luminosity)
// ============================================================================

#[inline(always)]
fn sat(r: f32, g: f32, b: f32) -> f32 {
    max_f(r, max_f(g, b)) - min_f(r, min_f(g, b))
}

#[inline(always)]
fn lum(r: f32, g: f32, b: f32) -> f32 {
    mad(r, 0.30, mad(g, 0.59, b * 0.11))
}

#[inline(always)]
fn set_sat<M: HighpMemory>(mem: &M, r: &mut f32, g: &mut f32, b: &mut f32, s: f32) {
    let mn = min_f(*r, min_f(*g, *b));
    let mx = max_f(*r, max_f(*g, *b));
    let cur_sat = mx - mn;
    let scale = if cur_sat == 0.0 {
        0.0
    } else {
        s * mem.rcp_fast(cur_sat)
    };
    *r = (*r - mn) * scale;
    *g = (*g - mn) * scale;
    *b = (*b - mn) * scale;
}

#[inline(always)]
fn set_lum(r: &mut f32, g: &mut f32, b: &mut f32, l: f32) {
    let diff = l - lum(*r, *g, *b);
    *r += diff;
    *g += diff;
    *b += diff;
}

#[inline(always)]
fn clip_channel(
    mut c: f32,
    l: f32,
    clip_low: bool,
    clip_high: bool,
    mn_scale: f32,
    mx_scale: f32,
) -> f32 {
    if clip_low {
        c = mad(mn_scale, c - l, l);
    }
    if clip_high {
        c = mad(mx_scale, c - l, l);
    }
    max_f(c, 0.0)
}

#[inline(always)]
fn clip_color<M: HighpMemory>(mem: &M, r: &mut f32, g: &mut f32, b: &mut f32, a: f32) {
    let mn = min_f(*r, min_f(*g, *b));
    let mx = max_f(*r, max_f(*g, *b));
    let l = lum(*r, *g, *b);
    let mn_scale = l * mem.rcp_fast(l - mn);
    let mx_scale = (a - l) * mem.rcp_fast(mx - l);
    let clip_low = mn < 0.0 && l != mn;
    let clip_high = mx > a && l != mx;

    *r = clip_channel(*r, l, clip_low, clip_high, mn_scale, mx_scale);
    *g = clip_channel(*g, l, clip_low, clip_high, mn_scale, mx_scale);
    *b = clip_channel(*b, l, clip_low, clip_high, mn_scale, mx_scale);
}

#[inline(always)]
pub fn hue<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        let mut cr = r[i] * sa;
        let mut cg = g[i] * sa;
        let mut cb = b[i] * sa;

        set_sat(mem, &mut cr, &mut cg, &mut cb, sat(dr[i], dg[i], db[i]) * sa);
        set_lum(&mut cr, &mut cg, &mut cb, lum(dr[i], dg[i], db[i]) * sa);
        clip_color(mem, &mut cr, &mut cg, &mut cb, sa * d_a);

        r[i] = mad(r[i], inv_f(d_a), mad(dr[i], inv_f(sa), cr));
        g[i] = mad(g[i], inv_f(d_a), mad(dg[i], inv_f(sa), cg));
        b[i] = mad(b[i], inv_f(d_a), mad(db[i], inv_f(sa), cb));
        a[i] = sa + nmad(sa, d_a, d_a);
    }
}

#[inline(always)]
pub fn saturation<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        let mut cr = dr[i] * sa;
        let mut cg = dg[i] * sa;
        let mut cb = db[i] * sa;

        set_sat(mem, &mut cr, &mut cg, &mut cb, sat(r[i], g[i], b[i]) * d_a);
        set_lum(&mut cr, &mut cg, &mut cb, lum(dr[i], dg[i], db[i]) * sa);
        clip_color(mem, &mut cr, &mut cg, &mut cb, sa * d_a);

        r[i] = mad(r[i], inv_f(d_a), mad(dr[i], inv_f(sa), cr));
        g[i] = mad(g[i], inv_f(d_a), mad(dg[i], inv_f(sa), cg));
        b[i] = mad(b[i], inv_f(d_a), mad(db[i], inv_f(sa), cb));
        a[i] = sa + nmad(sa, d_a, d_a);
    }
}

#[inline(always)]
pub fn color<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        let mut cr = r[i] * d_a;
        let mut cg = g[i] * d_a;
        let mut cb = b[i] * d_a;

        set_lum(&mut cr, &mut cg, &mut cb, lum(dr[i], dg[i], db[i]) * sa);
        clip_color(mem, &mut cr, &mut cg, &mut cb, sa * d_a);

        r[i] = mad(r[i], inv_f(d_a), mad(dr[i], inv_f(sa), cr));
        g[i] = mad(g[i], inv_f(d_a), mad(dg[i], inv_f(sa), cg));
        b[i] = mad(b[i], inv_f(d_a), mad(db[i], inv_f(sa), cb));
        a[i] = sa + nmad(sa, d_a, d_a);
    }
}

#[inline(always)]
pub fn luminosity<M: HighpMemory>(
    mem: &M,
    r: &mut [f32; HIGHP_N],
    g: &mut [f32; HIGHP_N],
    b: &mut [f32; HIGHP_N],
    a: &mut [f32; HIGHP_N],
    dr: &[f32; HIGHP_N],
    dg: &[f32; HIGHP_N],
    db: &[f32; HIGHP_N],
    da: &[f32; HIGHP_N],
) {
    for i in 0..HIGHP_N {
        let sa = a[i];
        let d_a = da[i];
        let mut cr = dr[i] * sa;
        let mut cg = dg[i] * sa;
        let mut cb = db[i] * sa;

        set_lum(&mut cr, &mut cg, &mut cb, lum(r[i], g[i], b[i]) * d_a);
        clip_color(mem, &mut cr, &mut cg, &mut cb, sa * d_a);

        r[i] = mad(r[i], inv_f(d_a), mad(dr[i], inv_f(sa), cr));
        g[i] = mad(g[i], inv_f(d_a), mad(dg[i], inv_f(sa), cg));
        b[i] = mad(b[i], inv_f(d_a), mad(db[i], inv_f(sa), cb));
        a[i] = sa + nmad(sa, d_a, d_a);
    }
}
