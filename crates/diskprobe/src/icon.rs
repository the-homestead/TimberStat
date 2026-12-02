//! The shell icon of a program's executable, as PNG bytes for display.
//!
//! `SHGetFileInfoW` returns the icon the shell shows in Explorer. Its colour bitmap is read as
//! 32-bit BGRA and re-encoded as PNG. Docs:
//! <https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shgetfileinfow> and
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-geticoninfo>.

use std::path::Path;

/// PNG bytes of the large shell icon for `path`, or `None` when the file has no icon or the
/// platform has none.
pub fn shell_icon_png(path: &Path) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        let (width, height, rgba) = imp::shell_icon_rgba(path)?;
        encode_png(width, height, rgba)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Encodes RGBA pixels as PNG.
#[cfg(windows)]
fn encode_png(width: u32, height: u32, rgba: Vec<u8>) -> Option<Vec<u8>> {
    let image = image::RgbaImage::from_raw(width, height, rgba)?;
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::iter::once;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
        GetDIBits, GetObjectW, ReleaseDC,
    };
    use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

    /// Reads the large shell icon of `path` as top-down RGBA. `None` when there is no colour
    /// bitmap (a monochrome icon) or any call fails.
    pub fn shell_icon_rgba(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
        let wide: Vec<u16> = path.as_os_str().encode_wide_nul();
        // SAFETY: all-zero is a valid SHFILEINFOW; the call fills it.
        let mut info: SHFILEINFOW = unsafe { zeroed() };
        // SAFETY: `wide` is NUL-terminated and lives for the call; `info` is writable and sized.
        let found = unsafe {
            SHGetFileInfoW(
                wide.as_ptr(),
                0,
                &mut info,
                u32::try_from(size_of::<SHFILEINFOW>()).ok()?,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if found == 0 || info.hIcon.is_null() {
            return None;
        }
        let icon = info.hIcon;
        let result = read_colour_bitmap(icon);
        // SAFETY: `icon` came from SHGetFileInfoW and is destroyed exactly once, here.
        unsafe { DestroyIcon(icon) };
        result
    }

    fn read_colour_bitmap(
        icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON,
    ) -> Option<(u32, u32, Vec<u8>)> {
        // SAFETY: all-zero is a valid ICONINFO; the call fills it.
        let mut meta: ICONINFO = unsafe { zeroed() };
        // SAFETY: `icon` is valid; `meta` is writable.
        if unsafe { GetIconInfo(icon, &mut meta) } == 0 {
            return None;
        }
        let colour = meta.hbmColor;
        let mask = meta.hbmMask;
        let pixels = if colour.is_null() {
            None
        } else {
            bitmap_pixels(colour)
        };
        // SAFETY: GetIconInfo returned owned bitmaps; each is deleted once.
        unsafe {
            if !colour.is_null() {
                DeleteObject(colour);
            }
            if !mask.is_null() {
                DeleteObject(mask);
            }
        }
        pixels
    }

    fn bitmap_pixels(
        bitmap: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    ) -> Option<(u32, u32, Vec<u8>)> {
        // SAFETY: all-zero is a valid BITMAP; the call fills it.
        let mut bm: BITMAP = unsafe { zeroed() };
        // SAFETY: `bitmap` is valid; `bm` is writable and sized.
        let got = unsafe {
            GetObjectW(
                bitmap,
                i32::try_from(size_of::<BITMAP>()).ok()?,
                (&mut bm as *mut BITMAP).cast(),
            )
        };
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            return None;
        }
        let width = u32::try_from(bm.bmWidth).ok()?;
        let height = u32::try_from(bm.bmHeight).ok()?;
        if width > 512 || height > 512 {
            return None;
        }

        // Top-down 32-bit BGRA: a negative height asks for rows from the top.
        let mut header: BITMAPINFOHEADER = unsafe { zeroed() };
        header.biSize = u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?;
        header.biWidth = bm.bmWidth;
        header.biHeight = -bm.bmHeight;
        header.biPlanes = 1;
        header.biBitCount = 32;
        header.biCompression = BI_RGB;
        let mut info = BITMAPINFO {
            bmiHeader: header,
            bmiColors: [unsafe { zeroed() }; 1],
        };
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        // SAFETY: a screen DC is valid for GetDIBits and is released below.
        let dc = unsafe { GetDC(std::ptr::null_mut()) };
        // SAFETY: `bgra` is large enough for the requested rows; `info` describes it.
        let rows = unsafe {
            GetDIBits(
                dc,
                bitmap,
                0,
                height,
                bgra.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            )
        };
        // SAFETY: `dc` came from GetDC above.
        unsafe { ReleaseDC(std::ptr::null_mut(), dc) };
        if rows == 0 {
            return None;
        }

        // Swap BGRA to RGBA. Icons without any alpha come back fully transparent; show them
        // opaque instead of invisible.
        let any_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
        let mut rgba = bgra;
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            if !any_alpha {
                px[3] = 255;
            }
        }
        Some((width, height, rgba))
    }

    /// NUL-terminated UTF-16, as the wide Win32 calls expect.
    trait EncodeWideNul {
        fn encode_wide_nul(&self) -> Vec<u16>;
    }

    impl EncodeWideNul for OsStr {
        fn encode_wide_nul(&self) -> Vec<u16> {
            self.encode_wide().chain(once(0)).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn encodes_a_small_image_as_png() {
        let rgba = vec![255u8; 2 * 2 * 4];
        let png = encode_png(2, 2, rgba).expect("png");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn missing_file_has_no_icon() {
        assert!(shell_icon_png(Path::new("Z:\\definitely\\not\\here.exe")).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_program_gives_a_square_png_icon() {
        let system = std::env::var_os("SYSTEMROOT").expect("SYSTEMROOT");
        let notepad = Path::new(&system).join("notepad.exe");
        let png = shell_icon_png(&notepad).expect("icon");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let image = image::load_from_memory(&png).expect("decodes");
        assert_eq!(image.width(), image.height());
        assert!(image.width() >= 16);
    }

    #[cfg(windows)]
    #[test]
    fn pixels_that_do_not_fit_the_size_are_refused() {
        assert!(encode_png(4, 4, vec![0u8; 3]).is_none());
    }
}
