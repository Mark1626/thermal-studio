//! The Image tab's crop editor: the photo, turned the way it will print, with a box to drag.
//!
//! The box is kept in "view" coordinates (0–1 across the photo as shown, after rotation) and
//! stored as a [`Crop`] in source pixels (before rotation), so rotating keeps the same part.

use eframe::egui::{
    self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Vec2, emath::RectTransform, pos2, vec2,
};
use thermal_raster::{Crop, DynamicImage, Rotation};

/// Longest side of the on-screen copy of the photo, in pixels.
const DISPLAY_MAX: u32 = 1600;
/// How close to an edge or corner (in points) the pointer grabs it.
const GRAB: f32 = 10.0;
/// Smallest box, in points on screen.
const MIN_SIZE: f32 = 16.0;
/// Shade over the parts that are cropped away.
const SHADE: Color32 = Color32::from_black_alpha(150);

/// What a drag does to the box.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    Move,
    /// Move these edges (two of them at a corner).
    Resize {
        left: bool,
        right: bool,
        top: bool,
        bottom: bool,
    },
    /// Draw a new box from this point (view coordinates).
    New(Pos2),
}

struct Drag {
    grab: Grab,
    /// The box when the drag started, in view coordinates.
    start: Rect,
    /// The box so far. Only written back when the drag ends, since re-rendering is slow
    /// for big photos.
    current: Rect,
}

#[derive(Default)]
pub struct CropEditor {
    /// The photo flattened onto white and scaled down for display, upright.
    thumb: Option<image::RgbaImage>,
    /// `thumb` turned to the current rotation, on the GPU.
    texture: Option<(Rotation, TextureHandle)>,
    drag: Option<Drag>,
}

impl CropEditor {
    /// Show `source` with the crop box filling `ui`. Returns `true` when `crop` changed.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        source: &DynamicImage,
        rotation: Rotation,
        crop: &mut Option<Crop>,
    ) -> bool {
        let (w, h) = (source.width(), source.height());
        let texture = self.texture(ui.ctx(), source, rotation).clone();

        // Fit the photo in the available space.
        let area = ui.available_rect_before_wrap().shrink(12.0);
        let tex_size = texture.size_vec2();
        let scale = (area.width() / tex_size.x).min(area.height() / tex_size.y);
        let photo = Rect::from_center_size(area.center(), tex_size * scale);
        let to_screen =
            RectTransform::from_to(Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), photo);
        let min = vec2(MIN_SIZE / photo.width(), MIN_SIZE / photo.height());

        // The whole area reacts, so a box can be started just outside the photo.
        let response = ui.allocate_rect(ui.available_rect_before_wrap(), Sense::drag());
        let saved = crop_to_view(*crop, rotation, w, h);
        let mut changed = false;

        if response.drag_started()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let grab = grab_at(to_screen.transform_rect(saved), origin).unwrap_or_else(|| {
                let p = to_screen.inverse().transform_pos(origin);
                Grab::New(p.clamp(Pos2::ZERO, pos2(1.0, 1.0)))
            });
            self.drag = Some(Drag {
                grab,
                start: saved,
                current: saved,
            });
        }
        if let Some(drag) = &mut self.drag {
            if let (Some(origin), Some(now)) = (
                ui.input(|i| i.pointer.press_origin()),
                response.interact_pointer_pos(),
            ) {
                let delta = (now - origin) / photo.size();
                drag.current = apply(drag.grab, drag.start, delta, min);
            }
            if response.drag_stopped() || !response.dragged() {
                let done = self.drag.take().expect("dragging");
                // A click (or a tiny box) outside the current one leaves it alone.
                let too_small = done.current.width() < min.x || done.current.height() < min.y;
                if done.current != done.start && !too_small {
                    let new = view_to_crop(done.current, rotation, w, h);
                    changed = new != *crop;
                    *crop = new;
                }
            }
        }

        // Cursor: what a drag would do from here, or is doing.
        let shown = self.drag.as_ref().map_or(saved, |d| d.current);
        let screen_box = to_screen.transform_rect(shown);
        let grab = match &self.drag {
            Some(d) => Some(d.grab),
            None => response
                .hover_pos()
                .map(|p| grab_at(screen_box, p).unwrap_or(Grab::New(p))),
        };
        if let Some(g) = grab {
            ui.ctx().set_cursor_icon(cursor(g, self.drag.is_some()));
        }

        paint(
            ui.painter(),
            &texture,
            photo,
            screen_box,
            self.drag.is_some(),
        );
        changed
    }

    /// The display texture for `rotation`, made on first use.
    fn texture(
        &mut self,
        ctx: &egui::Context,
        source: &DynamicImage,
        rotation: Rotation,
    ) -> &TextureHandle {
        if self.texture.as_ref().is_none_or(|(r, _)| *r != rotation) {
            let thumb = self.thumb.get_or_insert_with(|| display_copy(source));
            let turned = match rotation {
                Rotation::None => thumb.clone(),
                Rotation::Cw90 => image::imageops::rotate90(thumb),
                Rotation::Rot180 => image::imageops::rotate180(thumb),
                Rotation::Ccw90 => image::imageops::rotate270(thumb),
            };
            let size = [turned.width() as usize, turned.height() as usize];
            let img = egui::ColorImage::from_rgba_unmultiplied(size, turned.as_raw());
            let tex = ctx.load_texture("crop-photo", img, TextureOptions::LINEAR);
            self.texture = Some((rotation, tex));
        }
        &self.texture.as_ref().expect("just made").1
    }
}

/// `source` scaled to fit [`DISPLAY_MAX`], with transparency flattened onto white like the print.
fn display_copy(source: &DynamicImage) -> image::RgbaImage {
    let small = match source.width().max(source.height()) > DISPLAY_MAX {
        true => source.thumbnail(DISPLAY_MAX, DISPLAY_MAX),
        false => source.clone(),
    };
    let mut rgba = small.to_rgba8();
    for p in rgba.pixels_mut() {
        let a = p[3] as u32;
        for c in &mut p.0[..3] {
            *c = ((*c as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    rgba
}

/// Which handle of `screen_box` is at `p`, if any: an edge or corner, else the inside.
fn grab_at(screen_box: Rect, p: Pos2) -> Option<Grab> {
    let reach = screen_box.expand(GRAB);
    if !reach.contains(p) {
        return None;
    }
    // Edges reach in at most a quarter of the way, so even a small box can be moved.
    let inner = vec2(screen_box.width() / 4.0, screen_box.height() / 4.0).min(Vec2::splat(GRAB));
    let left = p.x <= screen_box.left() + inner.x;
    let right = !left && p.x >= screen_box.right() - inner.x;
    let top = p.y <= screen_box.top() + inner.y;
    let bottom = !top && p.y >= screen_box.bottom() - inner.y;
    if left || right || top || bottom {
        Some(Grab::Resize {
            left,
            right,
            top,
            bottom,
        })
    } else {
        screen_box.contains(p).then_some(Grab::Move)
    }
}

/// The box after dragging by `delta` (view coordinates), kept inside the photo and at least `min`.
fn apply(grab: Grab, start: Rect, delta: Vec2, min: Vec2) -> Rect {
    match grab {
        Grab::Move => {
            let dx = delta.x.max(-start.min.x).min(1.0 - start.max.x);
            let dy = delta.y.max(-start.min.y).min(1.0 - start.max.y);
            start.translate(vec2(dx, dy))
        }
        Grab::Resize {
            left,
            right,
            top,
            bottom,
        } => {
            // `max` then `min` rather than `clamp`, which panics if a saved box is already tiny.
            let mut r = start;
            if left {
                r.min.x = (start.min.x + delta.x).min(start.max.x - min.x).max(0.0);
            }
            if right {
                r.max.x = (start.max.x + delta.x).max(start.min.x + min.x).min(1.0);
            }
            if top {
                r.min.y = (start.min.y + delta.y).min(start.max.y - min.y).max(0.0);
            }
            if bottom {
                r.max.y = (start.max.y + delta.y).max(start.min.y + min.y).min(1.0);
            }
            r
        }
        Grab::New(anchor) => {
            Rect::from_two_pos(anchor, (anchor + delta).clamp(Pos2::ZERO, pos2(1.0, 1.0)))
        }
    }
}

fn cursor(grab: Grab, dragging: bool) -> CursorIcon {
    match grab {
        Grab::Move if dragging => CursorIcon::Grabbing,
        Grab::Move => CursorIcon::Grab,
        Grab::New(_) => CursorIcon::Crosshair,
        Grab::Resize {
            left,
            right,
            top,
            bottom,
        } => match (left || right, top || bottom) {
            (true, false) => CursorIcon::ResizeHorizontal,
            (false, true) => CursorIcon::ResizeVertical,
            _ if (left && top) || (right && bottom) => CursorIcon::ResizeNwSe,
            _ => CursorIcon::ResizeNeSw,
        },
    }
}

fn paint(painter: &egui::Painter, texture: &TextureHandle, photo: Rect, b: Rect, dragging: bool) {
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    painter.image(texture.id(), photo, uv, Color32::WHITE);
    // Shade the four strips around the box.
    for strip in [
        Rect::from_min_max(photo.min, pos2(photo.max.x, b.min.y)),
        Rect::from_min_max(pos2(photo.min.x, b.max.y), photo.max),
        Rect::from_min_max(pos2(photo.min.x, b.min.y), pos2(b.min.x, b.max.y)),
        Rect::from_min_max(pos2(b.max.x, b.min.y), pos2(photo.max.x, b.max.y)),
    ] {
        if strip.is_positive() {
            painter.rect_filled(strip, 0.0, SHADE);
        }
    }
    // Rule-of-thirds guides while dragging.
    if dragging {
        let guide = Stroke::new(1.0, Color32::from_white_alpha(110));
        for t in [1.0 / 3.0, 2.0 / 3.0] {
            let Pos2 { x, y } = b.lerp_inside(Vec2::splat(t));
            painter.line_segment([pos2(x, b.top()), pos2(x, b.bottom())], guide);
            painter.line_segment([pos2(b.left(), y), pos2(b.right(), y)], guide);
        }
    }
    // A dark outline under a white one, so the box shows on light and dark photos.
    painter.rect_stroke(
        b,
        0.0,
        Stroke::new(3.0, Color32::from_black_alpha(120)),
        StrokeKind::Middle,
    );
    painter.rect_stroke(b, 0.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Middle);
    for x in [b.left(), b.center().x, b.right()] {
        for y in [b.top(), b.center().y, b.bottom()] {
            if (x, y) != (b.center().x, b.center().y) {
                let handle = Rect::from_center_size(pos2(x, y), Vec2::splat(8.0));
                painter.rect_filled(handle, 1.0, Color32::WHITE);
                painter.rect_stroke(
                    handle,
                    1.0,
                    Stroke::new(1.0, Color32::from_black_alpha(160)),
                    StrokeKind::Outside,
                );
            }
        }
    }
}

// --- view ↔ source ----------------------------------------------------------------

/// Where a point of the upright photo (0–1 on each side) appears after `rotation`.
fn turn(p: Pos2, rotation: Rotation) -> Pos2 {
    match rotation {
        Rotation::None => p,
        Rotation::Cw90 => pos2(1.0 - p.y, p.x),
        Rotation::Rot180 => pos2(1.0 - p.x, 1.0 - p.y),
        Rotation::Ccw90 => pos2(p.y, 1.0 - p.x),
    }
}

/// The inverse of [`turn`].
fn unturn(p: Pos2, rotation: Rotation) -> Pos2 {
    match rotation {
        Rotation::Cw90 => turn(p, Rotation::Ccw90),
        Rotation::Ccw90 => turn(p, Rotation::Cw90),
        r => turn(p, r),
    }
}

/// `crop` of a `w` × `h` photo as a box on the photo as shown (the whole photo if `None`).
pub fn crop_to_view(crop: Option<Crop>, rotation: Rotation, w: u32, h: u32) -> Rect {
    let (wf, hf) = (w.max(1) as f32, h.max(1) as f32);
    let upright = match crop.and_then(|c| c.within(w, h)) {
        Some(c) => Rect::from_min_max(
            pos2(c.x as f32 / wf, c.y as f32 / hf),
            pos2((c.x + c.width) as f32 / wf, (c.y + c.height) as f32 / hf),
        ),
        None => Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
    };
    Rect::from_two_pos(turn(upright.min, rotation), turn(upright.max, rotation))
}

/// A box on the photo as shown, as a crop of the `w` × `h` photo (`None` if it keeps it all).
pub fn view_to_crop(view: Rect, rotation: Rotation, w: u32, h: u32) -> Option<Crop> {
    let upright = Rect::from_two_pos(unturn(view.min, rotation), unturn(view.max, rotation));
    let px = |v: f32, size: u32| (v.clamp(0.0, 1.0) * size as f32).round() as u32;
    let (x0, x1) = (px(upright.min.x, w), px(upright.max.x, w));
    let (y0, y1) = (px(upright.min.y, h), px(upright.max.y, h));
    Crop {
        x: x0,
        y: y0,
        width: x1.saturating_sub(x0).max(1),
        height: y1.saturating_sub(y0).max(1),
    }
    .within(w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use thermal_raster::{Geometry, GrayF32};

    /// A 6 × 4 photo where every pixel has its own shade.
    fn photo() -> DynamicImage {
        DynamicImage::ImageLuma8(image::GrayImage::from_fn(6, 4, |x, y| {
            image::Luma([(10 * (x + 6 * y)) as u8])
        }))
    }

    fn gray(img: &DynamicImage, rotation: Rotation, crop: Option<Crop>) -> GrayF32 {
        let geo = Geometry {
            upscale: false,
            rotation,
            crop,
            ..Default::default()
        };
        thermal_raster::to_gray(img, &geo)
    }

    /// A box drawn on the rotated photo prints exactly the pixels inside it.
    #[test]
    fn a_box_on_the_turned_photo_prints_what_it_covers() {
        let img = photo();
        for rotation in Rotation::ALL {
            let full = gray(&img, rotation, None);
            let (vw, vh) = (full.width as f32, full.height as f32);
            // Columns 1..3 and rows 1..4 of the photo as shown.
            let view = Rect::from_min_max(pos2(1.0 / vw, 1.0 / vh), pos2(3.0 / vw, 4.0 / vh));
            let crop = view_to_crop(view, rotation, 6, 4);
            let cropped = gray(&img, rotation, crop);
            assert_eq!((cropped.width, cropped.height), (2, 3), "{rotation:?}");
            for y in 0..3 {
                for x in 0..2 {
                    assert_eq!(cropped.get(x, y), full.get(x + 1, y + 1), "{rotation:?}");
                }
            }
            // And the box comes back the same.
            assert_close(crop_to_view(crop, rotation, 6, 4), view);
        }
    }

    #[test]
    fn the_whole_photo_is_no_crop() {
        let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        for rotation in Rotation::ALL {
            assert_eq!(view_to_crop(all, rotation, 6, 4), None);
            assert_eq!(crop_to_view(None, rotation, 6, 4), all);
        }
    }

    fn assert_close(a: Rect, b: Rect) {
        assert!(
            (a.min - b.min).length() < 1e-5 && (a.max - b.max).length() < 1e-5,
            "{a:?} != {b:?}"
        );
    }

    #[test]
    fn drags_stay_inside_the_photo() {
        let start = Rect::from_min_max(pos2(0.2, 0.2), pos2(0.6, 0.6));
        let min = vec2(0.1, 0.1);
        let moved = apply(Grab::Move, start, vec2(0.9, -0.9), min);
        assert_close(moved, Rect::from_min_max(pos2(0.6, 0.0), pos2(1.0, 0.4)));

        let corner = Grab::Resize {
            left: true,
            right: false,
            top: true,
            bottom: false,
        };
        // Dragging the top-left corner past the bottom-right stops at the smallest size.
        let r = apply(corner, start, vec2(1.0, 1.0), min);
        assert_close(r, Rect::from_min_max(pos2(0.5, 0.5), pos2(0.6, 0.6)));

        let new = apply(Grab::New(pos2(0.5, 0.5)), start, vec2(-0.8, 0.2), min);
        assert_close(new, Rect::from_min_max(pos2(0.0, 0.5), pos2(0.5, 0.7)));
    }

    #[test]
    fn handles_are_found_by_position() {
        let b = Rect::from_min_max(pos2(100.0, 100.0), pos2(300.0, 200.0));
        assert_eq!(
            grab_at(b, pos2(102.0, 198.0)),
            Some(Grab::Resize {
                left: true,
                right: false,
                top: false,
                bottom: true
            })
        );
        assert_eq!(grab_at(b, pos2(200.0, 150.0)), Some(Grab::Move));
        assert_eq!(grab_at(b, pos2(50.0, 150.0)), None);
        // The middle of a box smaller than two grab distances still moves it.
        let small = Rect::from_center_size(pos2(100.0, 100.0), Vec2::splat(16.0));
        assert_eq!(grab_at(small, pos2(100.0, 100.0)), Some(Grab::Move));
        assert!(matches!(
            grab_at(small, pos2(107.0, 100.0)),
            Some(Grab::Resize { right: true, .. })
        ));
    }

    /// Drives the editor through egui with real mouse events.
    #[test]
    fn mouse_drags_crop_the_photo() {
        let ctx = egui::Context::default();
        let img = DynamicImage::ImageRgba8(image::RgbaImage::new(200, 100));
        let mut editor = CropEditor::default();
        let mut crop = None;
        // After the 12-point margin the 200 × 100 photo is shown at (12, 12)–(412, 212), 2 points a pixel.
        let mut drag = |path: &[Pos2]| {
            let (first, last) = (path[0], *path.last().unwrap());
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let mut frames = vec![
                vec![egui::Event::PointerMoved(first)],
                vec![button(first, true)],
            ];
            frames.extend(
                path[1..]
                    .iter()
                    .map(|p| vec![egui::Event::PointerMoved(*p)]),
            );
            frames.extend([vec![button(last, false)], vec![]]);
            let mut changed = false;
            for events in frames {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(424.0, 224.0))),
                    events,
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| {
                    changed |= editor.show(ui, &img, Rotation::None, &mut crop)
                })
                .drop_without_applying_deltas();
            }
            (changed, crop)
        };
        let c = |x, y, width, height| {
            Some(Crop {
                x,
                y,
                width,
                height,
            })
        };

        // The bottom-right corner, dragged to the middle.
        let corner = [pos2(412.0, 212.0), pos2(300.0, 150.0), pos2(212.0, 112.0)];
        assert_eq!(drag(&corner), (true, c(0, 0, 100, 50)));
        // Inside the box, dragged 40 points right and down: 20 pixels.
        let inside = [pos2(100.0, 50.0), pos2(120.0, 70.0), pos2(140.0, 90.0)];
        assert_eq!(drag(&inside), (true, c(20, 20, 100, 50)));
        // A click outside the box leaves it alone.
        assert_eq!(drag(&[pos2(400.0, 200.0)]), (false, c(20, 20, 100, 50)));
    }
}
