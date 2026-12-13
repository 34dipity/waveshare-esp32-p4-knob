use device_preview::{
    board::FRAME_BYTES,
    image::{FrameSize, ImageFault, png, rgb, window_pixels},
};
use device_ui::canvas::{SIDE, panel_pixel};
use std::io;

fn frame(pixels: &[u16]) -> Vec<u8> {
    let mut frame = vec![0; FRAME_BYTES];
    for (bytes, pixel) in frame.as_chunks_mut::<2>().0.iter_mut().zip(pixels) {
        *bytes = pixel.to_le_bytes();
    }
    frame
}

const CHANNELS: [u16; 5] = [0x0000, 0xFFFF, 0xF800, 0x07E0, 0x001F];

#[test]
fn each_channel_of_a_panel_pixel_expands_to_its_whole_range() -> io::Result<()> {
    let bytes = rgb(&frame(&CHANNELS)).map_err(io::Error::other)?;
    assert_eq!(bytes.len(), 3 * FRAME_BYTES / 2);
    assert_eq!(
        bytes.get(..15),
        Some([0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255].as_slice())
    );
    assert!(bytes.iter().skip(15).all(|byte| *byte == 0));
    Ok(())
}

#[test]
fn a_window_pixel_holds_red_green_and_blue_in_its_low_bytes() -> io::Result<()> {
    let pixels = window_pixels(&frame(&CHANNELS)).map_err(io::Error::other)?;
    assert_eq!(pixels.len(), FRAME_BYTES / 2);
    assert_eq!(
        pixels.get(..5),
        Some(
            [
                0x0000_0000,
                0x00FF_FFFF,
                0x00FF_0000,
                0x0000_FF00,
                0x0000_00FF
            ]
            .as_slice()
        )
    );
    Ok(())
}

#[test]
fn every_gray_of_the_canvas_keeps_its_order_in_the_window() -> io::Result<()> {
    let grays: Vec<u16> = (0..=u8::MAX).map(panel_pixel).collect();
    let pixels = window_pixels(&frame(&grays)).map_err(io::Error::other)?;
    let shown = pixels
        .get(..grays.len())
        .ok_or_else(|| io::Error::other("the window lacks pixels"))?;
    assert_eq!(shown.first(), Some(&0x0000_0000));
    assert_eq!(shown.last(), Some(&0x00FF_FFFF));
    assert!(shown.is_sorted());
    Ok(())
}

#[test]
fn a_frame_of_another_size_gives_no_pixels() {
    for bytes in [0, 3, FRAME_BYTES - 2, FRAME_BYTES + 2] {
        let short = vec![0; bytes];
        assert_eq!(rgb(&short), Err(FrameSize { bytes }));
        assert_eq!(window_pixels(&short), Err(FrameSize { bytes }));
        assert_eq!(png(&short), Err(ImageFault::Size(FrameSize { bytes })));
    }
}

#[test]
fn an_image_file_decodes_to_the_pixels_of_its_frame() -> io::Result<()> {
    let frame = frame(&CHANNELS);
    let file = png(&frame).map_err(io::Error::other)?;
    let mut reader = png::Decoder::new(io::Cursor::new(file))
        .read_info()
        .map_err(io::Error::other)?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| io::Error::other("the image states no size"))?;
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels).map_err(io::Error::other)?;
    assert_eq!(
        (info.width, info.height),
        (u32::from(SIDE), u32::from(SIDE))
    );
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    assert!(pixels == rgb(&frame).map_err(io::Error::other)?);
    Ok(())
}

#[test]
fn a_frame_fault_names_its_size_for_a_person() {
    assert_eq!(
        FrameSize { bytes: 3 }.to_string(),
        "3 bytes don't hold one frame of the panel"
    );
}
