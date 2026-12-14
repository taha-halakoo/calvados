//! Ported from Darner (tyr0nsur/Darner, crates/darner-game/src/prompts/font.rs, GPL-3.0-or-later).

//! Glyph outlines from the host's fonts, for the key caps' labels. On Windows
//! it reads outlines through GDI; on macOS through CoreText + CoreGraphics.

#[cfg(windows)]
mod imp {
use std::ptr;

use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateFontW, DEFAULT_CHARSET, DeleteDC, DeleteObject, FIXED, FW_BOLD,
    GGI_MARK_NONEXISTING_GLYPHS, GGO_NATIVE, GGO_UNHINTED, GLYPHMETRICS, GetGlyphIndicesW,
    GetGlyphOutlineW, GetTextFaceW, HDC, HFONT, MAT2, SelectObject, TT_PRIM_LINE, TT_PRIM_QSPLINE,
};

use larp_formats::gfx::{Contour, Edge};

use super::super::{EmPoint, Glyph};

/// A face of the host the labels are drawn with; both ship with Windows.
#[derive(Clone, Copy, Debug)]
enum Face {
    /// Segoe UI in bold, for letters and arrows: heavy, like the letters of
    /// the title's own button pictures.
    Letters,
    /// Segoe UI Symbol, for the signs of Enter and Backspace, which the
    /// first face lacks.
    Signs,
}

impl Face {
    /// The faces to ask for, in order. Wine has neither Segoe face; it has
    /// Tahoma, and the Linux fonts it can see often include DejaVu Sans, which
    /// has both signs. MS Gothic, which Proton ships, has the sign of Enter.
    fn names(self) -> &'static [&'static str] {
        match self {
            Self::Letters => &["Segoe UI", "Tahoma"],
            Self::Signs => &["Segoe UI Symbol", "DejaVu Sans", "MS Gothic"],
        }
    }
}

/// The faces labels are drawn with, each opened when the host has it.
pub(super) struct Fonts {
    letters: Option<Font>,
    signs: Option<Font>,
}

impl Fonts {
    pub(super) fn open() -> Self {
        Self {
            letters: Font::open(Face::Letters),
            signs: Font::open(Face::Signs),
        }
    }

    /// The character's outline from the first face that has it.
    pub(super) fn glyph(&self, character: char) -> Option<Glyph> {
        let from = |font: &Option<Font>| font.as_ref()?.glyph(character);
        from(&self.letters).or_else(|| from(&self.signs))
    }
}
/// The size outlines are taken at.
const EM_PIXELS: i32 = 1024;
/// The largest outline taken.
const LARGEST_OUTLINE_BYTES: u32 = 1 << 20;
/// The glyph index GDI gives a character the font lacks.
const MISSING_GLYPH: u16 = 0xFFFF;
/// What `GetGlyphOutlineW` returns on failure (`GDI_ERROR`).
const OUTLINE_FAILED: u32 = u32::MAX;

/// A host face, selected into a memory device context.
struct Font {
    dc: HDC,
    font: HFONT,
}

impl Font {
    /// The first of the face's names the host has, or the first name, which
    /// GDI then draws with a face of its own choosing.
    fn open(face: Face) -> Option<Self> {
        let names = face.names();
        names
            .iter()
            .find_map(|name| Self::open_named(name).filter(|font| font.is_named(name)))
            .or_else(|| Self::open_named(names[0]))
    }

    /// Whether GDI gave this font the face `name` asked for.
    fn is_named(&self, name: &str) -> bool {
        let mut got = [0u16; 64];
        // SAFETY: the buffer has room for the count given.
        let len = unsafe { GetTextFaceW(self.dc, got.len() as i32, got.as_mut_ptr()) };
        let len = usize::try_from(len).unwrap_or(0).min(got.len());
        String::from_utf16_lossy(&got[..len])
            .trim_end_matches('\0')
            .eq_ignore_ascii_case(name)
    }

    fn open_named(name: &str) -> Option<Self> {
        let face: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: plain GDI calls; `face` is NUL-terminated and outlives the
        // call that reads it.
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let font = CreateFontW(
                -EM_PIXELS,
                0,
                0,
                0,
                FW_BOLD.cast_signed(),
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                0,
                0,
                0,
                0,
                face.as_ptr(),
            );
            if font.is_null() {
                DeleteDC(dc);
                return None;
            }
            SelectObject(dc, font);
            Some(Self { dc, font })
        }
    }

    /// The character's outline; `None` when the font has no glyph for it.
    fn glyph(&self, character: char) -> Option<Glyph> {
        let mut units = [0u16; 2];
        let [unit] = *character.encode_utf16(&mut units) else {
            return None;
        };
        let one = FIXED { fract: 0, value: 1 };
        let zero = FIXED { fract: 0, value: 0 };
        let identity = MAT2 {
            eM11: one,
            eM12: zero,
            eM21: zero,
            eM22: one,
        };
        let format = GGO_NATIVE | GGO_UNHINTED;
        let mut index = MISSING_GLYPH;
        let mut metrics = GLYPHMETRICS::default();
        // SAFETY: one UTF-16 unit in and one index out; the outline call
        // with no buffer only measures.
        let size = unsafe {
            GetGlyphIndicesW(
                self.dc,
                &raw const unit,
                1,
                &raw mut index,
                GGI_MARK_NONEXISTING_GLYPHS,
            );
            if index == MISSING_GLYPH {
                return None;
            }
            GetGlyphOutlineW(
                self.dc,
                u32::from(unit),
                format,
                &raw mut metrics,
                0,
                ptr::null_mut(),
                &raw const identity,
            )
        };
        if size == OUTLINE_FAILED || size > LARGEST_OUTLINE_BYTES {
            return None;
        }
        let mut bytes = vec![0u8; usize::try_from(size).ok()?];
        // SAFETY: the buffer is `size` bytes, the size the call just asked
        // for.
        let written = unsafe {
            GetGlyphOutlineW(
                self.dc,
                u32::from(unit),
                format,
                &raw mut metrics,
                size,
                bytes.as_mut_ptr().cast(),
                &raw const identity,
            )
        };
        if written != size {
            return None;
        }
        Some(Glyph {
            contours: contours(&bytes)?,
            advance_ems: f64::from(metrics.gmCellIncX) / f64::from(EM_PIXELS),
        })
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: both handles are ours and not used after this.
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.font);
        }
    }
}

/// The contours of a native glyph outline: polygon records (a size, a type
/// and a start point) of curve records (a kind, a count and that many
/// points), every point a pair of 16.16 fixed-point pixels.
fn contours(bytes: &[u8]) -> Option<Vec<Contour<EmPoint>>> {
    let word = |at: usize| Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let long = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let point = |at: usize| -> Option<EmPoint> {
        let fixed =
            |at: usize| Some(f64::from(long(at)?.cast_signed()) / 65536.0 / f64::from(EM_PIXELS));
        Some([fixed(at)?, fixed(at.checked_add(4)?)?])
    };
    let mut found = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        let size = usize::try_from(long(at)?).ok()?;
        let end = at
            .checked_add(size)
            .filter(|&end| size >= 16 && end <= bytes.len())?;
        let start = point(at + 8)?;
        let mut edges = Vec::new();
        let mut from = start;
        let mut record = at + 16;
        while record < end {
            let (kind, count) = (u32::from(word(record)?), usize::from(word(record + 2)?));
            let next = record + 4 + count * 8;
            if next > end {
                return None;
            }
            let points = (0..count)
                .map(|i| point(record + 4 + i * 8))
                .collect::<Option<Vec<_>>>()?;
            match kind {
                TT_PRIM_LINE => edges.extend(points.iter().map(|&to| Edge::Line(to))),
                // A spline's points are controls, each curve ending midway
                // to the next control, and the last point is the last end.
                TT_PRIM_QSPLINE => edges.extend(points.windows(2).enumerate().map(|(i, pair)| {
                    let (control, next) = (pair[0], pair[1]);
                    let to = if i + 2 == points.len() {
                        next
                    } else {
                        [(control[0] + next[0]) / 2.0, (control[1] + next[1]) / 2.0]
                    };
                    Edge::Curve { control, to }
                })),
                _ => return None,
            }
            from = edges
                .last()
                .map_or(from, |edge: &Edge<EmPoint>| edge.points()[1]);
            record = next;
        }
        if from != start {
            edges.push(Edge::Line(start));
        }
        found.push(Contour { start, edges });
        at = end;
    }
    Some(found)
}
} // mod imp (windows)

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::c_void;
    use std::ptr;

    use larp_formats::gfx::{Contour, Edge};

    use super::super::{EmPoint, Glyph};

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CTFontRef = *const c_void;
    type CGPathRef = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    struct CGPathElement {
        kind: i32,
        points: *const CGPoint,
    }

    #[repr(C)]
    struct CFRange {
        location: isize,
        length: isize,
    }

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CT_FONT_ORIENTATION_HORIZONTAL: u32 = 1;
    const K_CG_PATH_ELEMENT_MOVE_TO_POINT: i32 = 0;
    const K_CG_PATH_ELEMENT_ADD_LINE_TO_POINT: i32 = 1;
    const K_CG_PATH_ELEMENT_ADD_QUAD_CURVE_TO_POINT: i32 = 2;
    const K_CG_PATH_ELEMENT_ADD_CURVE_TO_POINT: i32 = 3;
    const K_CG_PATH_ELEMENT_CLOSE_SUBPATH: i32 = 4;

    #[link(name = "CoreFoundation", kind = "framework")]
    #[link(name = "CoreGraphics", kind = "framework")]
    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithBytes(
            alloc: CFTypeRef,
            bytes: *const u8,
            num_bytes: isize,
            encoding: u32,
            is_external: u8,
        ) -> CFStringRef;
        fn CFRelease(cf: CFTypeRef);
        fn CTFontCreateWithName(name: CFStringRef, size: f64, matrix: *const c_void) -> CTFontRef;
        fn CTFontCreateForString(current_font: CTFontRef, string: CFStringRef, range: CFRange) -> CTFontRef;
        fn CTFontGetGlyphsForCharacters(font: CTFontRef, characters: *const u16, glyphs: *mut u16, count: isize) -> u8;
        fn CTFontGetAdvancesForGlyphs(
            font: CTFontRef,
            orientation: u32,
            glyphs: *const u16,
            advances: *mut CGSize,
            count: isize,
        ) -> f64;
        fn CTFontCreatePathForGlyph(font: CTFontRef, glyph: u16, matrix: *const c_void) -> CGPathRef;
        fn CGPathApply(path: CGPathRef, info: *mut c_void, function: unsafe extern "C" fn(*mut c_void, *const CGPathElement));
        fn CGPathRelease(path: CGPathRef);
    }

    const EM_SIZE: f64 = 1024.0;

    struct Font(CTFontRef);

    impl Font {
        fn open(name: &str) -> Option<Self> {
            // SAFETY: CoreFoundation + CoreText C API with valid UTF-8 slice.
            unsafe {
                let s = CFStringCreateWithBytes(
                    ptr::null(),
                    name.as_ptr(),
                    name.len() as isize,
                    K_CF_STRING_ENCODING_UTF8,
                    0,
                );
                if s.is_null() {
                    return None;
                }
                let f = CTFontCreateWithName(s, EM_SIZE, ptr::null());
                CFRelease(s);
                (!f.is_null()).then_some(Self(f))
            }
        }

        fn glyph(&self, character: char) -> Option<Glyph> {
            let mut units = [0u16; 2];
            let encoded = character.encode_utf16(&mut units);
            if encoded.len() != 1 {
                return None;
            }
            let unit = encoded[0];
            // SAFETY: CoreText lookup for a single UTF-16 code unit.
            unsafe {
                let mut gid = 0u16;
                if CTFontGetGlyphsForCharacters(self.0, &unit, &mut gid, 1) == 0 || gid == 0 {
                    return None;
                }
                Self::outline_for(self.0, gid)
            }
        }

        fn glyph_with_fallback(&self, character: char) -> Option<Glyph> {
            if let Some(g) = self.glyph(character) {
                return Some(g);
            }
            let mut buf = [0u8; 4];
            let s_str = character.encode_utf8(&mut buf);
            let mut units = [0u16; 2];
            let encoded = character.encode_utf16(&mut units);
            if encoded.len() != 1 {
                return None;
            }
            let unit = encoded[0];
            // SAFETY: asks CoreText for the macOS system fallback font covering `character`.
            unsafe {
                let cf_s = CFStringCreateWithBytes(
                    ptr::null(),
                    s_str.as_ptr(),
                    s_str.len() as isize,
                    K_CF_STRING_ENCODING_UTF8,
                    0,
                );
                if cf_s.is_null() {
                    return None;
                }
                let fb = CTFontCreateForString(self.0, cf_s, CFRange { location: 0, length: 1 });
                CFRelease(cf_s);
                if fb.is_null() {
                    return None;
                }
                let mut gid = 0u16;
                let out = if CTFontGetGlyphsForCharacters(fb, &unit, &mut gid, 1) != 0 && gid != 0 {
                    Self::outline_for(fb, gid)
                } else {
                    None
                };
                CFRelease(fb);
                out
            }
        }

        unsafe fn outline_for(font: CTFontRef, gid: u16) -> Option<Glyph> {
            let mut adv = CGSize::default();
            let _ = unsafe { CTFontGetAdvancesForGlyphs(font, K_CT_FONT_ORIENTATION_HORIZONTAL, &gid, &mut adv, 1) };
            let path = unsafe { CTFontCreatePathForGlyph(font, gid, ptr::null()) };
            if path.is_null() {
                return None;
            }
            let mut state = PathBuilder::default();
            unsafe {
                CGPathApply(path, (&raw mut state).cast(), path_callback);
                CGPathRelease(path);
            }
            state.finish();
            if state.contours.is_empty() {
                return None;
            }
            Some(Glyph {
                contours: state.contours,
                advance_ems: adv.width / EM_SIZE,
            })
        }
    }

    impl Drop for Font {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) };
        }
    }

    #[derive(Default)]
    struct PathBuilder {
        contours: Vec<Contour<EmPoint>>,
        cur_start: Option<EmPoint>,
        cur_pt: EmPoint,
        cur_edges: Vec<Edge<EmPoint>>,
    }

    impl PathBuilder {
        fn finish(&mut self) {
            if let Some(start) = self.cur_start.take() {
                if !self.cur_edges.is_empty() {
                    if self.cur_pt != start {
                        self.cur_edges.push(Edge::Line(start));
                    }
                    self.contours.push(Contour {
                        start,
                        edges: std::mem::take(&mut self.cur_edges),
                    });
                }
            }
        }
    }

    unsafe extern "C" fn path_callback(info: *mut c_void, elem: *const CGPathElement) {
        let b = unsafe { &mut *info.cast::<PathBuilder>() };
        let e = unsafe { &*elem };
        let pt = |i: usize| -> EmPoint {
            let p = unsafe { *e.points.add(i) };
            [p.x / EM_SIZE, p.y / EM_SIZE]
        };
        match e.kind {
            K_CG_PATH_ELEMENT_MOVE_TO_POINT => {
                b.finish();
                let p = pt(0);
                b.cur_start = Some(p);
                b.cur_pt = p;
            }
            K_CG_PATH_ELEMENT_ADD_LINE_TO_POINT => {
                let to = pt(0);
                b.cur_edges.push(Edge::Line(to));
                b.cur_pt = to;
            }
            K_CG_PATH_ELEMENT_ADD_QUAD_CURVE_TO_POINT => {
                let control = pt(0);
                let to = pt(1);
                b.cur_edges.push(Edge::Curve { control, to });
                b.cur_pt = to;
            }
            K_CG_PATH_ELEMENT_ADD_CURVE_TO_POINT => {
                // Convert cubic Bézier (p0, c1, c2, p3) to 2 quadratic Bézier segments
                // via de Casteljau midpoint split.
                let p0 = b.cur_pt;
                let c1 = pt(0);
                let c2 = pt(1);
                let p3 = pt(2);
                let lerp = |a: EmPoint, b: EmPoint, t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let q1 = lerp(p0, c1, 0.75);
                let q2 = lerp(p3, c2, 0.75);
                let mid = lerp(q1, q2, 0.5);
                b.cur_edges.push(Edge::Curve { control: q1, to: mid });
                b.cur_edges.push(Edge::Curve { control: q2, to: p3 });
                b.cur_pt = p3;
            }
            K_CG_PATH_ELEMENT_CLOSE_SUBPATH => {
                b.finish();
            }
            _ => {}
        }
    }

    pub(in super::super) struct Fonts {
        letters: Option<Font>,
        signs: Option<Font>,
    }

    impl Fonts {
        pub(in super::super) fn open() -> Self {
            let letters = ["HelveticaNeue-Bold", "Helvetica-Bold", "Arial-BoldMT"]
                .into_iter()
                .find_map(Font::open);
            let signs = ["AppleSymbols", "LucidaGrande-Bold", "LucidaGrande"]
                .into_iter()
                .find_map(Font::open);
            Self { letters, signs }
        }

        pub(in super::super) fn glyph(&self, character: char) -> Option<Glyph> {
            if let Some(g) = self.letters.as_ref().and_then(|f| f.glyph(character)) {
                return Some(g);
            }
            if let Some(g) = self.signs.as_ref().and_then(|f| f.glyph(character)) {
                return Some(g);
            }
            self.letters
                .as_ref()
                .or(self.signs.as_ref())
                .and_then(|f| f.glyph_with_fallback(character))
        }
    }
}

pub(super) use imp::Fonts;

#[cfg(test)]
mod tests {
    use larp_core::pad::fallback_key;

    use super::super::{ICONS, key_label};
    #[cfg(windows)]
    use larp_formats::gfx::{Contour, Edge};

    use super::Fonts;
    #[cfg(windows)]
    use super::imp::{EM_PIXELS, contours};

    #[test]
    fn the_host_font_outlines_every_label_character_within_its_advance() {
        let fonts = Fonts::open();
        let characters: Vec<char> = ICONS
            .iter()
            .flat_map(|(_, controls)| controls.iter())
            .filter_map(|&control| key_label(fallback_key(control)))
            .flat_map(str::chars)
            .collect();

        for character in characters {
            let glyph = fonts
                .glyph(character)
                .unwrap_or_else(|| panic!("{character}"));
            let advance = glyph.advance_ems;
            assert!(advance > 0.1 && advance < 1.5, "{character} {advance}");
            assert!(!glyph.contours.is_empty(), "{character}");
            // Ems, not the font's design units: the outline stays within
            // the pen's advance and about an em of height.
            for contour in &glyph.contours {
                for [x, y] in contour.points() {
                    assert!((-0.1..=advance + 0.1).contains(&x), "{character} x {x}");
                    assert!((-0.4..=1.2).contains(&y), "{character} y {y}");
                }
            }
        }
    }

    #[cfg(windows)]
    fn fixed(pixels: i32) -> [u8; 4] {
        (pixels << 16).to_le_bytes()
    }

    #[cfg(windows)]
    fn point(x: i32, y: i32) -> Vec<u8> {
        [fixed(x), fixed(y)].concat()
    }

    #[cfg(windows)]
    #[test]
    fn a_polygon_of_a_line_and_a_spline_is_closed_back_to_its_start() {
        let em = EM_PIXELS;
        let mut bytes = Vec::new();
        // One polygon: 16 header bytes, a line record of one point and a
        // spline record of three points.
        bytes.extend(56u32.to_le_bytes());
        bytes.extend(24u32.to_le_bytes());
        bytes.extend(point(0, 0));
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(point(em, 0));
        bytes.extend([2, 0, 3, 0]);
        bytes.extend(point(em, em));
        bytes.extend(point(0, em));
        bytes.extend(point(0, em / 2));

        assert_eq!(
            contours(&bytes),
            Some(vec![Contour {
                start: [0.0, 0.0],
                edges: vec![
                    Edge::Line([1.0, 0.0]),
                    Edge::Curve {
                        control: [1.0, 1.0],
                        to: [0.5, 1.0]
                    },
                    Edge::Curve {
                        control: [0.0, 1.0],
                        to: [0.0, 0.5]
                    },
                    Edge::Line([0.0, 0.0]),
                ],
            }])
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_record_past_the_buffer_is_refused() {
        let mut bytes = Vec::new();
        bytes.extend(64u32.to_le_bytes());
        bytes.extend(24u32.to_le_bytes());
        bytes.extend(point(0, 0));

        assert_eq!(contours(&bytes), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_curve_count_past_its_polygon_is_refused() {
        // The first polygon's line names two points and holds one; the
        // second point would be the next polygon's header.
        let mut bytes = Vec::new();
        bytes.extend(28u32.to_le_bytes());
        bytes.extend(24u32.to_le_bytes());
        bytes.extend(point(0, 0));
        bytes.extend([1, 0, 2, 0]);
        bytes.extend(point(1, 1));
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(24u32.to_le_bytes());
        bytes.extend(point(0, 0));

        assert_eq!(contours(&bytes), None);
    }
}
