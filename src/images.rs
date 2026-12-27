//! Loads pictures with the decoders that come with Windows.

use std::path::Path;

use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

pub struct Image {
    pub w: usize,
    pub h: usize,
    /// 0RGB, with transparent parts on black.
    pub px: Vec<u32>,
}

/// Decodes `path`, scaled to fit in `max` pixels but enlarged at most
/// `grow` times.
pub fn load(path: &Path, max: [usize; 2], grow: f64) -> Result<Image> {
    decode(max, grow, |factory| unsafe {
        factory.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
    })
}

/// Same for a file in memory.
pub fn from_bytes(bytes: &[u8], max: [usize; 2]) -> Result<Image> {
    decode(max, f64::MAX, |factory| unsafe {
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
    })
}

fn decode(
    max: [usize; 2],
    grow: f64,
    open: impl Fn(&IWICImagingFactory) -> Result<IWICBitmapDecoder>,
) -> Result<Image> {
    unsafe {
        // Harmless when already done.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = open(&factory)?.GetFrame(0)?;
        let turn = orientation(&frame).unwrap_or(1);
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let max = if turn >= 5 { [max[1], max[0]] } else { max };
        let k = (max[0] as f64 / w as f64).min(max[1] as f64 / h as f64).min(grow);
        let fit = |v: u32| ((v as f64 * k).round() as u32).max(1);
        let (w, h) = (fit(w), fit(h));

        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom,
        )?;
        let (w, h) = (w as usize, h as usize);
        let mut px = vec![0u32; w * h];
        let bytes = std::slice::from_raw_parts_mut(px.as_mut_ptr() as *mut u8, w * h * 4);
        converter.CopyPixels(std::ptr::null(), w as u32 * 4, bytes)?;
        show_dark(&mut px);
        Ok(turned(Image { w, h, px }, turn))
    }
}

/// How the camera was held (EXIF tag 274).
fn orientation(frame: &IWICBitmapFrameDecode) -> Option<u16> {
    unsafe {
        let reader: IWICMetadataQueryReader = frame.GetMetadataQueryReader().ok()?.cast().ok()?;
        let mut value = windows::core::PROPVARIANT::default();
        // The place in a JPEG and in a TIFF file.
        let read = |path: &str, value: &mut _| reader.GetMetadataByName(&HSTRING::from(path), value);
        if reader.GetContainerFormat().ok()? == GUID_ContainerFormatTiff {
            read("/ifd/{ushort=274}", &mut value).ok()?;
        } else {
            read("/app1/ifd/{ushort=274}", &mut value).ok()?;
        }
        u16::try_from(&value).ok()
    }
}

/// Turns premultiplied ARGB into 0RGB on black, or on white when a dark
/// drawing on a transparent ground would be invisible.
fn show_dark(px: &mut [u32]) {
    let bright = |p: u32| [16, 8, 0].iter().any(|s| p >> s & 255 > 40);
    let clear = px.iter().filter(|&&p| p >> 24 < 128).count();
    let white = clear * 20 > px.len() && clear < px.len() && px.iter().filter(|&&p| bright(p)).count() * 100 < px.len();
    for p in px {
        *p = (*p & 0xFFFFFF) + if white { (255 - (*p >> 24)) * 0x010101 } else { 0 };
    }
}

fn turned(i: Image, turn: u16) -> Image {
    let (w, h) = if turn >= 5 { (i.h, i.w) } else { (i.w, i.h) };
    let from = |x: usize, y: usize| match turn {
        3 => (i.w - 1 - x, i.h - 1 - y),
        6 => (y, i.h - 1 - x),
        8 => (i.w - 1 - y, x),
        2 => (i.w - 1 - x, y),
        4 => (x, i.h - 1 - y),
        5 => (y, x),
        7 => (i.w - 1 - y, i.h - 1 - x),
        _ => (x, y),
    };
    if !(2..=8).contains(&turn) {
        return i;
    }
    let px = (0..w * h).map(|n| from(n % w, n / w)).map(|(x, y)| i.px[y * i.w + x]).collect();
    Image { w, h, px }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_drawings_get_a_white_ground() {
        let mut dark = [0xFF101010, 0x80000000, 0, 0];
        show_dark(&mut dark);
        assert_eq!(dark, [0x101010, 0x7F7F7F, 0xFFFFFF, 0xFFFFFF]);
        let mut light = [0xFFFFFFFF, 0, 0, 0];
        show_dark(&mut light);
        assert_eq!(light, [0xFFFFFF, 0, 0, 0]);
    }

    #[test]
    fn decodes_and_turns() {
        let logo = from_bytes(include_bytes!("../assets/logo.png"), [64, 100]).unwrap();
        assert_eq!((logo.w, logo.h), (64, 64));
        assert!(logo.px.iter().any(|&p| p != 0));
        // Stored lying on its side: the first column becomes the first row.
        let t = turned(Image { w: 2, h: 3, px: vec![1, 2, 3, 4, 5, 6] }, 6);
        assert_eq!((t.w, t.h, t.px), (3, 2, vec![5, 3, 1, 6, 4, 2]));
    }
}
