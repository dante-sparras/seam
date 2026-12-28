use std::{collections::VecDeque, io::Cursor};

use anyhow::{Context, bail};
use image::{DynamicImage, ImageFormat, imageops::FilterType};
use rmcp::schemars::{self, JsonSchema};
use seam_core::{ComputerId, Monitor, Position};
use serde::Deserialize;

const LONGEST_SIDE_A_MODEL_SEES_WHOLE: u32 = 1568;
const MOST_PATCHES_A_MODEL_SEES_WHOLE: u32 = 1568;
const PATCH: u32 = 28;
const MOST_REMEMBERED: usize = 200;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Point {
    #[schemars(description = "The number of the picture, from `screenshot`")]
    pub picture: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    #[schemars(description = "The number of an earlier picture, from `screenshot`")]
    pub picture: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

pub struct View {
    pub computer: ComputerId,
    pub monitor: Monitor,
    pub area: Area,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
pub struct Pictures {
    taken: u32,
    remembered: VecDeque<(u32, View)>,
}

pub struct Prepared {
    pub png: Vec<u8>,
    pub area: Area,
    pub width: u32,
    pub height: u32,
}

impl Pictures {
    pub fn remember(&mut self, view: View) -> u32 {
        self.taken += 1;
        self.remembered.push_back((self.taken, view));
        if self.remembered.len() > MOST_REMEMBERED {
            self.remembered.pop_front();
        }
        self.taken
    }

    pub fn position(&self, on: ComputerId, at: &Point) -> anyhow::Result<Position> {
        self.view(on, at.picture)?.position(at)
    }

    pub fn area(&self, on: ComputerId, part: &Part) -> anyhow::Result<(Monitor, Area)> {
        let view = self.view(on, part.picture)?;
        Ok((view.monitor, view.area(part)?))
    }

    fn view(&self, on: ComputerId, picture: u32) -> anyhow::Result<&View> {
        let found = self
            .remembered
            .iter()
            .find(|(number, _)| *number == picture);
        let Some((_, view)) = found else {
            bail!("there is no picture {picture}. Take a new screenshot");
        };
        if view.computer != on {
            bail!("picture {picture} shows another computer");
        }
        Ok(view)
    }
}

impl View {
    fn position(&self, &Point { picture, x, y }: &Point) -> anyhow::Result<Position> {
        self.expect_inside(picture, x < self.width && y < self.height)?;
        let middle = |at: u32, of: u32, real: u32| scaled(2 * u64::from(at) + 1, of, real) / 2;
        Ok(Position {
            monitor: self.monitor.number,
            x: self.area.left + u32::try_from(middle(x, self.width, self.area.width))?,
            y: self.area.top + u32::try_from(middle(y, self.height, self.area.height))?,
            seen_on: Some(self.monitor),
        })
    }

    fn area(&self, part: &Part) -> anyhow::Result<Area> {
        let right = part.x.saturating_add(part.width);
        let bottom = part.y.saturating_add(part.height);
        self.expect_inside(part.picture, right <= self.width && bottom <= self.height)?;
        if part.width == 0 || part.height == 0 {
            bail!("the part needs a width and a height");
        }
        let left = u32::try_from(scaled(part.x.into(), self.width, self.area.width))?;
        let top = u32::try_from(scaled(part.y.into(), self.height, self.area.height))?;
        let right = u32::try_from(scaled(right.into(), self.width, self.area.width))?;
        let bottom = u32::try_from(scaled(bottom.into(), self.height, self.area.height))?;
        Ok(Area {
            left: self.area.left + left,
            top: self.area.top + top,
            width: (right - left).max(1),
            height: (bottom - top).max(1),
        })
    }

    fn expect_inside(&self, picture: u32, is_inside: bool) -> anyhow::Result<()> {
        if !is_inside {
            bail!(
                "picture {picture} is only {}x{} pixels",
                self.width,
                self.height
            );
        }
        Ok(())
    }
}

fn scaled(length: u64, of: u32, real: u32) -> u64 {
    length * u64::from(real) / u64::from(of.max(1))
}

pub fn prepare(png: Vec<u8>, part: Option<Area>) -> anyhow::Result<Prepared> {
    let picture = image::load_from_memory_with_format(&png, ImageFormat::Png)
        .context("cannot read the picture")?;
    let whole = Area {
        left: 0,
        top: 0,
        width: picture.width(),
        height: picture.height(),
    };
    let area = part.unwrap_or(whole);
    let (width, height) = size_a_model_sees_whole(area.width, area.height);
    let is_ready = area == whole && (width, height) == (whole.width, whole.height);
    let png = if is_ready {
        png
    } else {
        let part = picture.crop_imm(area.left, area.top, area.width, area.height);
        written_as_png(&part.resize_exact(width, height, FilterType::Triangle))?
    };
    Ok(Prepared {
        png,
        area,
        width,
        height,
    })
}

fn written_as_png(picture: &DynamicImage) -> anyhow::Result<Vec<u8>> {
    let mut png = Cursor::new(Vec::new());
    picture
        .write_to(&mut png, ImageFormat::Png)
        .context("cannot write the picture")?;
    Ok(png.into_inner())
}

fn size_a_model_sees_whole(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height).max(1);
    let shrunk = |side: u32, to: u32| {
        let rounded =
            (2 * u64::from(side) * u64::from(to) + u64::from(longest)) / (2 * u64::from(longest));
        u32::try_from(rounded).unwrap_or(to).max(1)
    };
    (1..=longest.min(LONGEST_SIDE_A_MODEL_SEES_WHOLE))
        .rev()
        .map(|to| (shrunk(width, to), shrunk(height, to)))
        .find(|(width, height)| {
            width.div_ceil(PATCH) * height.div_ceil(PATCH) <= MOST_PATCHES_A_MODEL_SEES_WHOLE
        })
        .unwrap_or((1, 1))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    const LAPTOP: ComputerId = ComputerId::from_bytes([2; 32]);
    const TABLET: ComputerId = ComputerId::from_bytes([3; 32]);

    fn monitor() -> Monitor {
        Monitor {
            number: 2,
            left: -3840,
            top: 0,
            width: 3840,
            height: 2160,
            is_primary: false,
        }
    }

    fn view_of(area: Area) -> View {
        let (width, height) = size_a_model_sees_whole(area.width, area.height);
        View {
            computer: LAPTOP,
            monitor: monitor(),
            area,
            width,
            height,
        }
    }

    fn screen(width: u32, height: u32) -> Area {
        Area {
            left: 0,
            top: 0,
            width,
            height,
        }
    }

    #[test]
    fn a_picture_is_as_large_as_a_model_sees_without_shrinking_it() {
        assert_eq!(size_a_model_sees_whole(1092, 1092), (1092, 1092));
        assert_eq!(size_a_model_sees_whole(1920, 1080), (1456, 819));
        assert_eq!(size_a_model_sees_whole(2000, 1500), (1269, 952));
        assert_eq!(size_a_model_sees_whole(3840, 2160), (1456, 819));
        assert_eq!(size_a_model_sees_whole(100_000, 1), (1568, 1));
    }

    #[test]
    fn a_click_lands_on_what_the_picture_shows() {
        let mut pictures = Pictures::default();
        let picture = pictures.remember(view_of(screen(3840, 2160)));
        let clicked = |x, y| pictures.position(LAPTOP, &Point { picture, x, y });

        let at = |x, y| Position {
            monitor: 2,
            x,
            y,
            seen_on: Some(self::monitor()),
        };
        assert_eq!(clicked(0, 0).unwrap(), at(1, 1));
        assert_eq!(clicked(728, 409).unwrap(), at(1921, 1080));
        assert_eq!(clicked(1455, 818).unwrap(), at(3838, 2158));
        assert!(clicked(1456, 0).is_err());
        assert!(clicked(0, 819).is_err());
    }

    #[test]
    fn a_click_in_a_part_lands_on_the_monitor() {
        let mut pictures = Pictures::default();
        let picture = pictures.remember(view_of(screen(3840, 2160)));
        let part = Part {
            picture,
            x: 364,
            y: 273,
            width: 182,
            height: 91,
        };

        let (seen_on, area) = pictures.area(LAPTOP, &part).unwrap();
        assert_eq!(seen_on, monitor());
        assert_eq!(
            (area.left, area.top, area.width, area.height),
            (960, 720, 480, 240)
        );

        let zoomed = pictures.remember(view_of(area));
        let corner = Point {
            picture: zoomed,
            x: 0,
            y: 0,
        };
        let position = pictures.position(LAPTOP, &corner).unwrap();
        assert_eq!((position.x, position.y), (960, 720));
    }

    #[test]
    fn a_picture_of_another_computer_or_an_unknown_one_is_refused() {
        let mut pictures = Pictures::default();
        let picture = pictures.remember(view_of(screen(800, 600)));
        let at = |picture| Point {
            picture,
            x: 1,
            y: 1,
        };

        assert!(pictures.position(LAPTOP, &at(picture)).is_ok());
        assert!(pictures.position(TABLET, &at(picture)).is_err());
        assert!(pictures.position(LAPTOP, &at(picture + 1)).is_err());
    }

    #[test]
    fn a_part_keeps_every_pixel_of_the_monitor() {
        let dark = RgbImage::from_fn(2000, 1000, |x, y| {
            Rgb([(x % 251) as u8, (y % 241) as u8, 9])
        });
        let png = written_as_png(&dark.clone().into()).unwrap();
        let area = Area {
            left: 700,
            top: 300,
            width: 400,
            height: 200,
        };

        let part = prepare(png.clone(), Some(area)).unwrap();
        let shown = image::load_from_memory(&part.png).unwrap().to_rgb8();
        assert_eq!(shown.dimensions(), (400, 200));
        assert_eq!(shown.get_pixel(17, 5), dark.get_pixel(717, 305));

        let whole = prepare(png, None).unwrap();
        let shown = image::load_from_memory(&whole.png).unwrap();
        assert_eq!((shown.width(), shown.height()), (whole.width, whole.height));
        assert!(whole.width < 2000);
    }
}
