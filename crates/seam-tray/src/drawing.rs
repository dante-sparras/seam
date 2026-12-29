const SAMPLES: i32 = 4;
const LEFT_BLUE: [u8; 3] = [0x2F, 0x7C, 0xF6];
const RIGHT_BLUE: [u8; 3] = [0x7F, 0xB4, 0xFF];
const LEFT_RED: [u8; 3] = [0xD1, 0x34, 0x38];
const RIGHT_RED: [u8; 3] = [0xF0, 0x8A, 0x8D];

struct Panel {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    color: [u8; 3],
}

pub fn icon(size: i32, agents_are_stopped: bool) -> Vec<u8> {
    let (left, right) = if agents_are_stopped {
        (LEFT_RED, RIGHT_RED)
    } else {
        (LEFT_BLUE, RIGHT_BLUE)
    };
    let panels = [
        Panel {
            left: 0.03,
            top: 0.14,
            right: 0.55,
            bottom: 0.86,
            color: left,
        },
        Panel {
            left: 0.62,
            top: 0.30,
            right: 0.97,
            bottom: 0.86,
            color: right,
        },
    ];
    let pixels = (0..size).flat_map(|y| (0..size).map(move |x| (x, y)));
    pixels
        .flat_map(|(x, y)| pixel(&panels, size, x, y))
        .collect()
}

fn pixel(panels: &[Panel], size: i32, x: i32, y: i32) -> [u8; 4] {
    let samples = (0..SAMPLES * SAMPLES).map(|sample| {
        let part = |step: i32| (step as f32 + 0.5) / SAMPLES as f32;
        let across = (x as f32 + part(sample % SAMPLES)) / size as f32;
        let down = (y as f32 + part(sample / SAMPLES)) / size as f32;
        panels.iter().position(|panel| panel.covers(across, down))
    });
    let mut covered = [0_i32; 2];
    samples
        .flatten()
        .for_each(|panel| covered[panel.min(1)] += 1);
    let all = covered[0] + covered[1];
    if all == 0 {
        return [0; 4];
    }
    let mixed = |channel: usize| {
        let color = |panel: usize| i32::from(panels[panel].color[channel]) * covered[panel];
        ((color(0) + color(1)) / all) as u8
    };
    let alpha = (all * 255 / (SAMPLES * SAMPLES)) as u8;
    [mixed(2), mixed(1), mixed(0), alpha]
}

impl Panel {
    fn covers(&self, x: f32, y: f32) -> bool {
        const ROUNDING: f32 = 0.09;
        let beside = (self.left + ROUNDING - x)
            .max(x - self.right + ROUNDING)
            .max(0.0);
        let above = (self.top + ROUNDING - y)
            .max(y - self.bottom + ROUNDING)
            .max(0.0);
        beside.hypot(above) <= ROUNDING
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel_at(icon: &[u8], size: usize, x: usize, y: usize) -> &[u8] {
        &icon[(y * size + x) * 4..][..4]
    }

    #[test]
    fn the_icon_has_two_computers_with_a_seam_between_them() {
        let size = 32;
        let icon = icon(32, false);

        assert_eq!(icon.len(), size * size * 4);
        assert_eq!(pixel_at(&icon, size, 9, 16), [0xF6, 0x7C, 0x2F, 255]);
        assert_eq!(pixel_at(&icon, size, 26, 20), [0xFF, 0xB4, 0x7F, 255]);
        assert_eq!(pixel_at(&icon, size, 18, 20)[3], 0);
        assert_eq!(pixel_at(&icon, size, 0, 0)[3], 0);
    }

    #[test]
    fn stopped_agents_change_the_icon() {
        assert_ne!(icon(16, true), icon(16, false));
    }
}
