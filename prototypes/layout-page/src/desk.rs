#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Computer {
    pub name: &'static str,
    pub is_laptop: bool,
    pub monitors: Vec<Rect>,
    pub pixels: &'static str,
    pub x: f64,
    pub y: f64,
    pub online: bool,
    pub crosses: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Desk {
    pub computers: Vec<Computer>,
    pub main: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Crossing {
    pub a: usize,
    pub b: usize,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

const LEAST_TOUCH: f64 = 4.0;
const MAGNET: f64 = 2.5;

impl Rect {
    fn overlaps(&self, o: &Rect) -> bool {
        const E: f64 = 0.01;
        self.x + E < o.x + o.w && o.x + E < self.x + self.w && self.y + E < o.y + o.h && o.y + E < self.y + self.h
    }
}

impl Computer {
    pub fn placed(&self) -> Vec<Rect> {
        self.placed_at(self.x, self.y)
    }
    fn placed_at(&self, x: f64, y: f64) -> Vec<Rect> {
        self.monitors.iter().map(|m| Rect { x: m.x + x, y: m.y + y, ..*m }).collect()
    }
    pub fn size(&self) -> (f64, f64) {
        let right = self.monitors.iter().map(|m| m.x + m.w).fold(0.0, f64::max);
        let bottom = self.monitors.iter().map(|m| m.y + m.h).fold(0.0, f64::max);
        (right, bottom)
    }
}

impl Desk {
    pub fn example() -> Self {
        let screen = |x, w, h| Rect { x, y: 0.0, w, h };
        Self {
            main: 0,
            computers: vec![
                Computer { name: "DESKTOP", is_laptop: false, monitors: vec![screen(0.0, 70.0, 39.0), screen(70.0, 70.0, 39.0)], pixels: "2 monitors, 2560 x 1440 each", x: 0.0, y: 0.0, online: true, crosses: true },
                Computer { name: "LAPTOP", is_laptop: true, monitors: vec![screen(0.0, 34.5, 21.5)], pixels: "2560 x 1600 at 150%", x: 140.0, y: 17.5, online: true, crosses: true },
                Computer { name: "STUDIO", is_laptop: false, monitors: vec![screen(0.0, 53.0, 30.0)], pixels: "1920 x 1080, made up", x: -53.0, y: 6.0, online: false, crosses: true },
            ],
        }
    }

    pub fn bounds(&self) -> Rect {
        let all: Vec<Rect> = self.computers.iter().flat_map(Computer::placed).collect();
        let x = all.iter().map(|r| r.x).fold(f64::MAX, f64::min);
        let y = all.iter().map(|r| r.y).fold(f64::MAX, f64::min);
        let r = all.iter().map(|r| r.x + r.w).fold(f64::MIN, f64::max);
        let b = all.iter().map(|r| r.y + r.h).fold(f64::MIN, f64::max);
        Rect { x, y, w: r - x, h: b - y }
    }

    pub fn snapped(&self, moving: usize, x: f64, y: f64) -> (f64, f64) {
        let others: Vec<usize> = (0..self.computers.len()).filter(|i| *i != moving).collect();
        self.snapped_to(moving, x, y, &others)
    }

    fn snapped_to(&self, moving: usize, x: f64, y: f64, to: &[usize]) -> (f64, f64) {
        let own = &self.computers[moving];
        let free = |x, y| {
            let placed = own.placed_at(x, y);
            !self.computers.iter().enumerate().any(|(i, c)| i != moving && c.placed().iter().any(|o| placed.iter().any(|m| m.overlaps(o))))
        };
        let along = |at: f64, len: f64, other: f64, other_len: f64| {
            let close = [other, other + other_len - len, other + (other_len - len) / 2.0].into_iter().find(|to| (to - at).abs() < MAGNET);
            let least = LEAST_TOUCH.min(len).min(other_len);
            close.unwrap_or(at).clamp(other - len + least, other + other_len - least)
        };
        let mut best = (own.x, own.y);
        let mut least = f64::MAX;
        for o in to.iter().flat_map(|i| self.computers[*i].placed()) {
            for m in &own.monitors {
                let ny = along(y + m.y, m.h, o.y, o.h) - m.y;
                let nx = along(x + m.x, m.w, o.x, o.w) - m.x;
                for (cx, cy) in [(o.x - m.w - m.x, ny), (o.x + o.w - m.x, ny), (nx, o.y - m.h - m.y), (nx, o.y + o.h - m.y)] {
                    let far = (cx - x).hypot(cy - y);
                    if far < least && free(cx, cy) {
                        (least, best) = (far, (cx, cy));
                    }
                }
            }
        }
        best
    }

    pub fn drop_at(&mut self, moving: usize, x: f64, y: f64) {
        let (x, y) = self.snapped(moving, x, y);
        (self.computers[moving].x, self.computers[moving].y) = (x, y);
        loop {
            let joined = self.joined_to_main();
            let Some(loose) = (0..self.computers.len()).find(|i| !joined.contains(i)) else { return };
            let (x, y) = (self.computers[loose].x, self.computers[loose].y);
            let (x, y) = self.snapped_to(loose, x, y, &joined);
            if (x, y) == (self.computers[loose].x, self.computers[loose].y) { return }
            (self.computers[loose].x, self.computers[loose].y) = (x, y);
        }
    }

    fn joined_to_main(&self) -> Vec<usize> {
        let mut joined = vec![self.main];
        let mut next = 0;
        while next < joined.len() {
            for c in self.crossings() {
                for (from, to) in [(c.a, c.b), (c.b, c.a)] {
                    if from == joined[next] && !joined.contains(&to) { joined.push(to) }
                }
            }
            next += 1;
        }
        joined
    }

    pub fn crossings(&self) -> Vec<Crossing> {
        let mut found = Vec::new();
        let near = |a: f64, b: f64| (a - b).abs() < 0.05;
        for a in 0..self.computers.len() {
            for b in a + 1..self.computers.len() {
                for m in self.computers[a].placed() {
                    for o in self.computers[b].placed() {
                        let (top, bottom) = (m.y.max(o.y), (m.y + m.h).min(o.y + o.h));
                        let (left, right) = (m.x.max(o.x), (m.x + m.w).min(o.x + o.w));
                        if bottom - top > 0.1 {
                            for x in [m.x, m.x + m.w] {
                                if (near(x, m.x) && near(o.x + o.w, x)) || (near(x, m.x + m.w) && near(o.x, x)) {
                                    found.push(Crossing { a, b, x1: x, y1: top, x2: x, y2: bottom });
                                }
                            }
                        }
                        if right - left > 0.1 {
                            for y in [m.y, m.y + m.h] {
                                if (near(y, m.y) && near(o.y + o.h, y)) || (near(y, m.y + m.h) && near(o.y, y)) {
                                    found.push(Crossing { a, b, x1: left, y1: y, x2: right, y2: y });
                                }
                            }
                        }
                    }
                }
            }
        }
        found
    }

    pub fn is_open(&self, c: &Crossing) -> bool {
        [c.a, c.b].iter().all(|i| self.computers[*i].online && self.computers[*i].crosses)
    }
}
