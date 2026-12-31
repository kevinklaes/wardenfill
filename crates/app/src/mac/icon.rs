//! Menu bar icons drawn in code (template images, so macOS tints them).

const N: usize = 18;

fn put(buf: &mut [u8], x: usize, y: usize) {
    if x < N && y < N {
        let i = (y * N + x) * 4;
        buf[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
    }
}

/// A padlock; `open` lifts the shackle off one side.
pub fn lock(open: bool) -> tray_icon::Icon {
    let mut buf = vec![0u8; N * N * 4];
    // Body.
    for y in 8..16 {
        for x in 3..15 {
            put(&mut buf, x, y);
        }
    }
    // Shackle: two posts and a top bar, 2 px thick.
    let lift: usize = if open { 2 } else { 0 };
    for y in 2usize..8 {
        for x in [5, 6] {
            if !(open && y >= 6) {
                put(&mut buf, x, y.saturating_sub(lift));
            }
        }
        for x in [11, 12] {
            put(&mut buf, x, y);
        }
    }
    for x in 5..13 {
        for y in [2usize, 3] {
            put(&mut buf, x, y.saturating_sub(lift));
        }
    }
    // Keyhole.
    for (x, y) in [(8, 11), (9, 11), (8, 12), (9, 12), (8, 13), (9, 13)] {
        let i = (y * N + x) * 4;
        buf[i + 3] = 0;
    }
    tray_icon::Icon::from_rgba(buf, N as u32, N as u32).expect("icon")
}
