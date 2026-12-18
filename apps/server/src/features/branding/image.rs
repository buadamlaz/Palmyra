//! Header-only inspection of uploaded branding images.
//!
//! Nothing here decodes pixels: the magic bytes name the format and the
//! format's own header gives the canvas size. SVG is never accepted, because
//! a script inside it would run on the instance's own origin.

pub const MAX_IMAGE_BYTES: usize = 1024 * 1024;
pub const MIN_DIMENSION: u32 = 16;
pub const MAX_DIMENSION: u32 = 2048;
/// The canvas of a link-card cover, the size every chat app shows uncropped.
pub const COVER_WIDTH: u32 = 1200;
pub const COVER_HEIGHT: u32 = 630;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG_SIGNATURE: &[u8] = &[0xff, 0xd8, 0xff];
const VP8_START_CODE: &[u8] = &[0x9d, 0x01, 0x2a];
const VP8L_SIGNATURE: u8 = 0x2f;
const FOURTEEN_BITS: u32 = 0x3fff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageType {
    Png,
    Jpeg,
    Webp,
}

impl ImageType {
    pub const ALL: [Self; 3] = [Self::Png, Self::Jpeg, Self::Webp];

    pub const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }

    pub fn from_content_type(value: &str) -> Option<Self> {
        let essence = value.split(';').next()?.trim();
        Self::ALL
            .into_iter()
            .find(|kind| kind.mime().eq_ignore_ascii_case(essence))
    }

    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(PNG_SIGNATURE) {
            Some(Self::Png)
        } else if bytes.starts_with(JPEG_SIGNATURE) {
            Some(Self::Jpeg)
        } else if bytes.get(..4) == Some(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some(Self::Webp)
        } else {
            None
        }
    }

    fn dimensions(self, bytes: &[u8]) -> Option<(u32, u32)> {
        match self {
            Self::Png => png_dimensions(bytes),
            Self::Jpeg => jpeg_dimensions(bytes),
            Self::Webp => webp_dimensions(bytes),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    pub kind: ImageType,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageRejection {
    /// The bytes are not a PNG, JPEG or WebP with a readable header.
    Unreadable,
    /// The bytes are a different format than the declared `Content-Type`.
    TypeMismatch { detected: ImageType },
    /// The canvas is outside `MIN_DIMENSION..=MAX_DIMENSION` on either side.
    Dimensions { width: u32, height: u32 },
}

impl ImageRejection {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::TypeMismatch { .. } => "type_mismatch",
            Self::Dimensions { .. } => "dimensions",
        }
    }
}

pub fn inspect(declared: ImageType, bytes: &[u8]) -> Result<ImageInfo, ImageRejection> {
    let detected = ImageType::sniff(bytes).ok_or(ImageRejection::Unreadable)?;
    if detected != declared {
        return Err(ImageRejection::TypeMismatch { detected });
    }
    let (width, height) = detected
        .dimensions(bytes)
        .ok_or(ImageRejection::Unreadable)?;
    let allowed = MIN_DIMENSION..=MAX_DIMENSION;
    if !allowed.contains(&width) || !allowed.contains(&height) {
        return Err(ImageRejection::Dimensions { width, height });
    }
    Ok(ImageInfo {
        kind: detected,
        width,
        height,
    })
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn le_u24(bytes: &[u8], at: usize) -> Option<u32> {
    let raw = bytes.get(at..at + 3)?;
    Some(u32::from(raw[0]) | (u32::from(raw[1]) << 8) | (u32::from(raw[2]) << 16))
}

// The IHDR chunk must come first: length 13, then width and height.
fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if be_u32(bytes, 8)? != 13 || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    Some((be_u32(bytes, 16)?, be_u32(bytes, 20)?))
}

// Walks the marker segments up to the first start-of-frame. Reaching the
// scan, the end of the image or the end of the bytes first means no size.
fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        while *bytes.get(at)? == 0xff {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            0x01 | 0xd0..=0xd7 => continue,
            0xd8..=0xda => return None,
            _ => {}
        }
        let length = usize::from(be_u16(bytes, at)?);
        if length < 2 {
            return None;
        }
        let start_of_frame = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if start_of_frame {
            let height = be_u16(bytes, at + 3)?;
            let width = be_u16(bytes, at + 5)?;
            return Some((u32::from(width), u32::from(height)));
        }
        at = at.checked_add(length)?;
    }
}

fn webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8 " => {
            if bytes.get(23..26)? != VP8_START_CODE {
                return None;
            }
            let width = u32::from(le_u16(bytes, 26)?) & FOURTEEN_BITS;
            let height = u32::from(le_u16(bytes, 28)?) & FOURTEEN_BITS;
            Some((width, height))
        }
        b"VP8L" => {
            if *bytes.get(20)? != VP8L_SIGNATURE {
                return None;
            }
            let bits = u32::from_le_bytes(bytes.get(21..25)?.try_into().ok()?);
            Some((
                (bits & FOURTEEN_BITS) + 1,
                ((bits >> 14) & FOURTEEN_BITS) + 1,
            ))
        }
        b"VP8X" => Some((le_u24(bytes, 24)? + 1, le_u24(bytes, 27)? + 1)),
        _ => None,
    }
}

#[cfg(test)]
pub mod fixtures {
    //! Minimal headers that carry a format's magic bytes and canvas size.

    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13_u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        bytes.extend_from_slice(b"\x00\x00\x00\x00IEND\xaeB`\x82");
        bytes
    }

    pub fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8];
        bytes.extend_from_slice(&[0xff, 0xe0, 0x00, 0x10]);
        bytes.extend_from_slice(b"JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00");
        bytes.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08]);
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        bytes.extend_from_slice(&[0xff, 0xd9]);
        bytes
    }

    pub fn webp_lossless(width: u32, height: u32) -> Vec<u8> {
        let bits = (width - 1) | ((height - 1) << 14);
        let mut chunk = vec![0x2f];
        chunk.extend_from_slice(&bits.to_le_bytes());
        riff(b"VP8L", &chunk)
    }

    pub fn webp_lossy(width: u16, height: u16) -> Vec<u8> {
        let mut chunk = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a];
        chunk.extend_from_slice(&width.to_le_bytes());
        chunk.extend_from_slice(&height.to_le_bytes());
        riff(b"VP8 ", &chunk)
    }

    pub fn webp_extended(width: u32, height: u32) -> Vec<u8> {
        let mut chunk = vec![0, 0, 0, 0];
        chunk.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
        chunk.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
        riff(b"VP8X", &chunk)
    }

    fn riff(fourcc: &[u8; 4], chunk: &[u8]) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        body.extend_from_slice(fourcc);
        body.extend_from_slice(&u32::try_from(chunk.len()).unwrap().to_le_bytes());
        body.extend_from_slice(chunk);
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(&body);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rstest::rstest;

    use super::fixtures::{jpeg, png, webp_extended, webp_lossless, webp_lossy};
    use super::{
        inspect, ImageInfo, ImageRejection, ImageType, MAX_DIMENSION, MAX_IMAGE_BYTES,
        MIN_DIMENSION,
    };

    const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";

    #[rstest]
    #[case::png(ImageType::Png, png(512, 128), 512, 128)]
    #[case::jpeg(ImageType::Jpeg, jpeg(640, 480), 640, 480)]
    #[case::webp_lossless(ImageType::Webp, webp_lossless(300, 200), 300, 200)]
    #[case::webp_lossy(ImageType::Webp, webp_lossy(64, 48), 64, 48)]
    #[case::webp_extended(ImageType::Webp, webp_extended(2048, 16), 2048, 16)]
    fn unit_branding_image_header_dimensions(
        #[case] kind: ImageType,
        #[case] bytes: Vec<u8>,
        #[case] width: u32,
        #[case] height: u32,
    ) {
        assert_eq!(ImageType::sniff(&bytes), Some(kind));
        assert_eq!(
            inspect(kind, &bytes),
            Ok(ImageInfo {
                kind,
                width,
                height
            })
        );
    }

    #[rstest]
    #[case::too_small(png(MIN_DIMENSION - 1, 64), MIN_DIMENSION - 1, 64)]
    #[case::too_wide(png(MAX_DIMENSION + 1, 64), MAX_DIMENSION + 1, 64)]
    #[case::too_tall(png(64, MAX_DIMENSION + 1), 64, MAX_DIMENSION + 1)]
    #[case::zero(png(0, 0), 0, 0)]
    fn unit_branding_image_dimensions_are_bounded(
        #[case] bytes: Vec<u8>,
        #[case] width: u32,
        #[case] height: u32,
    ) {
        assert_eq!(
            inspect(ImageType::Png, &bytes),
            Err(ImageRejection::Dimensions { width, height })
        );
    }

    #[test]
    fn unit_branding_image_bounds_are_inclusive() {
        for side in [MIN_DIMENSION, MAX_DIMENSION] {
            assert!(inspect(ImageType::Png, &png(side, side)).is_ok());
        }
    }

    #[test]
    fn unit_branding_image_declared_type_must_match_the_bytes() {
        assert_eq!(
            inspect(ImageType::Png, &jpeg(64, 64)),
            Err(ImageRejection::TypeMismatch {
                detected: ImageType::Jpeg
            })
        );
        assert_eq!(
            inspect(ImageType::Webp, &png(64, 64)),
            Err(ImageRejection::TypeMismatch {
                detected: ImageType::Png
            })
        );
    }

    #[rstest]
    #[case::svg(SVG)]
    #[case::empty(b"")]
    #[case::html(b"<!doctype html><script>alert(1)</script>")]
    #[case::gif(b"GIF89a\x10\x00\x10\x00")]
    #[case::truncated_png(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00")]
    #[case::png_without_ihdr(
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIDAT\x00\x00\x00\x10\x00\x00\x00\x10"
    )]
    #[case::jpeg_without_frame(b"\xff\xd8\xff\xda\x00\x08")]
    #[case::jpeg_truncated(b"\xff\xd8\xff\xe0\x00\x10JFIF")]
    #[case::webp_unknown_chunk(b"RIFF\x0c\x00\x00\x00WEBPXXXX\x00\x00\x00\x00")]
    fn unit_branding_image_unreadable_bytes_are_refused(#[case] bytes: &[u8]) {
        for kind in ImageType::ALL {
            let result = inspect(kind, bytes);
            assert!(
                matches!(
                    result,
                    Err(ImageRejection::Unreadable | ImageRejection::TypeMismatch { .. })
                ),
                "{kind:?} {result:?}"
            );
        }
        if ImageType::sniff(bytes).is_none() {
            for kind in ImageType::ALL {
                assert_eq!(inspect(kind, bytes), Err(ImageRejection::Unreadable));
            }
        }
    }

    #[rstest]
    #[case("image/png", Some(ImageType::Png))]
    #[case("IMAGE/PNG", Some(ImageType::Png))]
    #[case("image/jpeg", Some(ImageType::Jpeg))]
    #[case("image/webp; q=1", Some(ImageType::Webp))]
    #[case("image/svg+xml", None)]
    #[case("image/jpg", None)]
    #[case("image/gif", None)]
    #[case("application/octet-stream", None)]
    #[case("", None)]
    fn unit_branding_image_content_types(#[case] value: &str, #[case] expected: Option<ImageType>) {
        assert_eq!(ImageType::from_content_type(value), expected);
    }

    #[test]
    fn unit_branding_image_jpeg_marker_walk_never_loops() {
        let mut bytes = vec![0xff, 0xd8];
        for _ in 0..1000 {
            bytes.extend_from_slice(&[0xff, 0xfe, 0x00, 0x02]);
        }
        assert_eq!(
            inspect(ImageType::Jpeg, &bytes),
            Err(ImageRejection::Unreadable)
        );
        let zero_length = [0xff, 0xd8, 0xff, 0xe0, 0x00, 0x00, 0xff, 0xc0];
        assert_eq!(
            inspect(ImageType::Jpeg, &zero_length),
            Err(ImageRejection::Unreadable)
        );
    }

    // The longest walks an upload can ask for: a full-size body of fill bytes
    // or of standalone markers. Both are linear and end in a refusal.
    #[test]
    fn unit_branding_image_jpeg_worst_case_uploads_are_refused() {
        let mut fill = vec![0xff, 0xd8];
        fill.resize(MAX_IMAGE_BYTES, 0xff);
        assert_eq!(
            inspect(ImageType::Jpeg, &fill),
            Err(ImageRejection::Unreadable)
        );
        let mut standalone = vec![0xff, 0xd8];
        while standalone.len() + 2 <= MAX_IMAGE_BYTES {
            standalone.extend_from_slice(&[0xff, 0x01]);
        }
        assert_eq!(
            inspect(ImageType::Jpeg, &standalone),
            Err(ImageRejection::Unreadable)
        );
    }

    /// A valid header of each format and size the generators can build.
    fn header() -> impl Strategy<Value = (ImageType, Vec<u8>, u32, u32)> {
        let side = 1_u32..=4096;
        let short_side = 1_u16..=4096;
        prop_oneof![
            (side.clone(), side.clone()).prop_map(|(w, h)| (ImageType::Png, png(w, h), w, h)),
            (short_side.clone(), short_side.clone()).prop_map(|(w, h)| (
                ImageType::Jpeg,
                jpeg(w, h),
                u32::from(w),
                u32::from(h)
            )),
            (side.clone(), side.clone()).prop_map(|(w, h)| (
                ImageType::Webp,
                webp_lossless(w, h),
                w,
                h
            )),
            (short_side.clone(), short_side).prop_map(|(w, h)| (
                ImageType::Webp,
                webp_lossy(w, h),
                u32::from(w),
                u32::from(h)
            )),
            (side.clone(), side).prop_map(|(w, h)| (ImageType::Webp, webp_extended(w, h), w, h)),
        ]
    }

    #[derive(Debug, Clone)]
    enum Edit {
        Overwrite(usize, u8),
        Insert(usize, Vec<u8>),
        Remove(usize, usize),
        Truncate(usize),
    }

    fn edit() -> impl Strategy<Value = Edit> {
        prop_oneof![
            (any::<usize>(), any::<u8>()).prop_map(|(at, byte)| Edit::Overwrite(at, byte)),
            (any::<usize>(), prop::collection::vec(any::<u8>(), 1..16))
                .prop_map(|(at, bytes)| Edit::Insert(at, bytes)),
            (any::<usize>(), 1_usize..8).prop_map(|(at, len)| Edit::Remove(at, len)),
            any::<usize>().prop_map(Edit::Truncate),
        ]
    }

    fn apply(mut bytes: Vec<u8>, edits: &[Edit]) -> Vec<u8> {
        for edit in edits {
            let len = bytes.len();
            match edit {
                Edit::Overwrite(at, byte) if len > 0 => bytes[at % len] = *byte,
                Edit::Insert(at, extra) => {
                    let at = at % (len + 1);
                    bytes.splice(at..at, extra.iter().copied());
                }
                Edit::Remove(at, count) if len > 0 => {
                    let at = at % len;
                    bytes.drain(at..(at + count).min(len));
                }
                Edit::Truncate(at) => bytes.truncate(at % (len + 1)),
                _ => {}
            }
        }
        bytes
    }

    /// What must hold for any bytes and any declared type.
    fn assert_contract(bytes: &[u8]) -> Result<(), TestCaseError> {
        let sniffed = ImageType::sniff(bytes);
        for declared in ImageType::ALL {
            let result = inspect(declared, bytes);
            prop_assert_eq!(&result, &inspect(declared, bytes));
            match result {
                Ok(info) => {
                    prop_assert_eq!(info.kind, declared);
                    prop_assert_eq!(sniffed, Some(declared));
                    prop_assert!((MIN_DIMENSION..=MAX_DIMENSION).contains(&info.width));
                    prop_assert!((MIN_DIMENSION..=MAX_DIMENSION).contains(&info.height));
                }
                Err(ImageRejection::TypeMismatch { detected }) => {
                    prop_assert_ne!(detected, declared);
                    prop_assert_eq!(sniffed, Some(detected));
                }
                Err(ImageRejection::Dimensions { width, height }) => {
                    prop_assert_eq!(sniffed, Some(declared));
                    let allowed = MIN_DIMENSION..=MAX_DIMENSION;
                    prop_assert!(!allowed.contains(&width) || !allowed.contains(&height));
                }
                Err(ImageRejection::Unreadable) => {}
            }
            if sniffed.is_none() {
                prop_assert_eq!(inspect(declared, bytes), Err(ImageRejection::Unreadable));
            }
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        #[test]
        fn prop_branding_image_arbitrary_bytes_keep_the_contract(
            bytes in prop::collection::vec(any::<u8>(), 0..512),
        ) {
            assert_contract(&bytes)?;
        }

        #[test]
        fn prop_branding_image_signature_then_noise_keeps_the_contract(
            prefix in prop_oneof![
                Just(&b"\x89PNG\r\n\x1a\n"[..]),
                Just(&[0xff_u8, 0xd8, 0xff][..]),
                Just(&b"RIFF\x00\x00\x00\x00WEBP"[..]),
            ],
            noise in prop::collection::vec(any::<u8>(), 0..256),
        ) {
            let mut bytes = prefix.to_vec();
            bytes.extend_from_slice(&noise);
            assert_contract(&bytes)?;
        }

        #[test]
        fn prop_branding_image_valid_headers_report_their_size(
            (kind, bytes, width, height) in header(),
        ) {
            let allowed = MIN_DIMENSION..=MAX_DIMENSION;
            let expected = if allowed.contains(&width) && allowed.contains(&height) {
                Ok(ImageInfo { kind, width, height })
            } else {
                Err(ImageRejection::Dimensions { width, height })
            };
            prop_assert_eq!(inspect(kind, &bytes), expected);
            assert_contract(&bytes)?;
        }

        #[test]
        fn prop_branding_image_damaged_headers_keep_the_contract(
            (_, bytes, _, _) in header(),
            edits in prop::collection::vec(edit(), 1..8),
        ) {
            assert_contract(&apply(bytes, &edits))?;
        }
    }
}
