//! Draws one [`portlight_chart::ChartModel`]. No rules live here.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use godot::classes::canvas_item::TextureFilter;
use godot::classes::{
    Camera2D, Font, INode2D, InputEvent, InputEventMouseButton, InputEventMouseMotion, Node2D,
    ResourceLoader, Texture2D, ThemeDb,
};
use godot::global::MouseButton;
use godot::prelude::*;
use portlight_chart::{
    asset, hover_at, ChartLane, ChartModel, ChartPort, Rgba, ShipMarker, SHIP_FOOTPRINT_CELLS,
};
use portlight_sim::LaneSuitability;

#[derive(GodotClass)]
#[class(base = Node2D)]
pub struct ChartCanvas {
    base: Base<Node2D>,
    model: Option<Arc<ChartModel>>,
    textures: Rc<HashMap<String, Gd<Texture2D>>>,
    drawables: Vec<Sortable>,
    /// In-chart names, badges, and lane captions. Separate so their filter
    /// can be linear while plates stay nearest.
    labels: Option<Gd<ChartLabels>>,
    camera: Option<Gd<Camera2D>>,
    hover: String,
    /// Presentation point while a day tween is in flight.
    shown_ship: Option<Vector2>,
    tween_from: Vector2,
    tween_to: Vector2,
    tween_left: f32,
}

#[godot_api]
impl INode2D for ChartCanvas {
    fn init(base: Base<Node2D>) -> Self {
        Self {
            base,
            model: None,
            textures: Rc::new(HashMap::new()),
            drawables: Vec::new(),
            labels: None,
            camera: None,
            hover: String::new(),
            shown_ship: None,
            tween_from: Vector2::ZERO,
            tween_to: Vector2::ZERO,
            tween_left: 0.0,
        }
    }

    fn ready(&mut self) {
        // Plates, water, and strokes. The viewport default is nearest too.
        self.base_mut().set_texture_filter(TextureFilter::NEAREST);
        let mut camera = Camera2D::new_alloc();
        camera.set_enabled(true);
        self.base_mut().add_child(&camera);
        camera.make_current();
        self.camera = Some(camera);
        let mut labels = ChartLabels::new_alloc();
        labels.set_name("ChartLabels");
        labels.set_texture_filter(TextureFilter::LINEAR);
        self.base_mut().add_child(&labels);
        self.labels = Some(labels);
    }

    fn process(&mut self, delta: f64) {
        if self.tween_left <= 0.0 {
            self.base_mut().set_process(false);
            return;
        }
        self.tween_left = (self.tween_left - delta as f32).max(0.0);
        let duration = portlight_chart::DAY_TWEEN_SECS;
        let t = 1.0 - (self.tween_left / duration).clamp(0.0, 1.0);
        self.shown_ship = Some(self.tween_from.lerp(self.tween_to, t));
        if self.tween_left <= 0.0 {
            self.base_mut().set_process(false);
        }
        self.base_mut().queue_redraw();
    }

    fn input(&mut self, event: Gd<InputEvent>) {
        if event.clone().try_cast::<InputEventMouseMotion>().is_ok() {
            self.update_hover();
            return;
        }
        let Ok(button) = event.try_cast::<InputEventMouseButton>() else {
            return;
        };
        if button.is_pressed() && button.get_button_index() == MouseButton::LEFT {
            self.click_port();
        }
    }

    fn draw(&mut self) {
        let Some(model) = self.model.clone() else {
            return;
        };
        let textures = Rc::clone(&self.textures);
        let hover = self.hover.clone();
        let ship_at = self
            .shown_ship
            .unwrap_or(Vector2::new(model.ship.at.0, model.ship.at.1));
        fill_sorted_drawables(&mut self.drawables, &model, ship_at.y);
        let drawables = std::mem::take(&mut self.drawables);
        let mut canvas = self.base_mut();
        let sea = Color::from_rgb(0.04, 0.07, 0.12);
        canvas.draw_rect(
            Rect2::new(
                Vector2::new(
                    model.focus.min_x as f32 - 4000.0,
                    model.focus.min_y as f32 - 4000.0,
                ),
                Vector2::new(8000.0, 8000.0),
            ),
            sea,
        );
        for tile in &model.tiles {
            draw_sprite(
                &mut canvas,
                &textures,
                tile.asset_id,
                Vector2::new(tile.origin.0, tile.origin.1),
                false,
            );
        }
        if let Some(leg) = &model.leg {
            draw_segment(&mut canvas, leg.from, leg.to, &leg.color, 2.0);
        }
        for lane in &model.lanes {
            let width = match lane.suitability {
                LaneSuitability::Blocked => 4.5,
                LaneSuitability::Warning => 3.0,
                LaneSuitability::Ok => 2.5,
            };
            draw_segment(&mut canvas, lane.from, lane.to, &lane.color, width);
        }
        for &item in &drawables {
            match item {
                Sortable::Port(index) => {
                    draw_port(&mut canvas, &textures, &model.ports[index], &hover)
                }
                Sortable::Ship => {
                    draw_ship(&mut canvas, &textures, &model.ship, ship_at);
                }
                Sortable::Gallery(index) => {
                    let ship = &model.gallery[index];
                    draw_ship(
                        &mut canvas,
                        &textures,
                        ship,
                        Vector2::new(ship.at.0, ship.at.1),
                    );
                }
            }
        }
        drop(canvas);
        self.drawables = drawables;
    }
}

#[godot_api]
impl ChartCanvas {
    #[signal]
    fn port_pressed(port_id: GString);
}

/// The generated `port_pressed` accessor is private to this module.
pub fn connect_port_pressed(
    canvas: &mut Gd<ChartCanvas>,
    mut on_press: impl FnMut(GString) + 'static,
) {
    canvas
        .signals()
        .port_pressed()
        .connect(move |port_id: GString| on_press(port_id));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sortable {
    Port(usize),
    Ship,
    Gallery(usize),
}

fn fill_sorted_drawables(drawables: &mut Vec<Sortable>, model: &ChartModel, ship_y: f32) {
    drawables.clear();
    drawables.reserve(model.ports.len() + 1 + model.gallery.len());
    for index in 0..model.ports.len() {
        drawables.push(Sortable::Port(index));
    }
    drawables.push(Sortable::Ship);
    for index in 0..model.gallery.len() {
        drawables.push(Sortable::Gallery(index));
    }
    drawables.sort_by(|a, b| {
        let y = |item: &Sortable| match *item {
            Sortable::Port(index) => model.ports[index].at.1,
            // Sort by the drawn contact, which moves during the day tween.
            Sortable::Ship => ship_y,
            Sortable::Gallery(index) => model.gallery[index].at.1,
        };
        y(a).partial_cmp(&y(b)).unwrap_or(std::cmp::Ordering::Equal)
    });
}

impl ChartCanvas {
    pub fn show(&mut self, model: ChartModel, snap: bool) {
        if let Some(mut camera) = self.camera.clone() {
            // Integer camera pixels so a zoom of 1.0 lands plate texels on
            // framebuffer pixels.
            camera.set_position(Vector2::new(
                model.frame.center_x.round(),
                model.frame.center_y.round(),
            ));
            camera.set_zoom(Vector2::new(model.frame.zoom, model.frame.zoom));
        }
        debug_assert_eq!(model.ship.footprint, SHIP_FOOTPRINT_CELLS);
        let target = Vector2::new(model.ship.at.0, model.ship.at.1);
        if snap || self.shown_ship.is_none() {
            self.shown_ship = Some(target);
            self.tween_left = 0.0;
        } else if self
            .shown_ship
            .is_some_and(|shown| shown.distance_to(target) > 0.5)
        {
            self.tween_from = self.shown_ship.unwrap_or(target);
            self.tween_to = target;
            self.tween_left = portlight_chart::DAY_TWEEN_SECS;
        }
        self.ensure_textures(&model);
        self.model = Some(Arc::new(model));
        let animating = self.tween_left > 0.0;
        self.base_mut().set_process(animating);
        self.sync_labels();
        self.base_mut().queue_redraw();
    }

    fn update_hover(&mut self) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let at = self.base().get_global_mouse_position();
        let next = hover_at(model, at.x, at.y).unwrap_or_default();
        if next != self.hover {
            self.hover = next;
            self.sync_labels();
            self.base_mut().queue_redraw();
        }
    }

    /// Copy the chart text onto the linear label item. Font sizes stay in
    /// world pixels; the camera zoom scales that item and is not divided out.
    fn sync_labels(&mut self) {
        let Some(mut labels) = self.labels.clone() else {
            return;
        };
        let model = self.model.clone();
        let hover = self.hover.clone();
        let hover_at = self.base().get_local_mouse_position();
        labels.bind_mut().set_scene(model, hover, hover_at);
    }

    fn click_port(&mut self) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let at = self.base().get_global_mouse_position();
        let Some(port) = model
            .ports
            .iter()
            .find(|port| {
                let dx = port.at.0 - at.x;
                let dy = port.at.1 - at.y;
                dx * dx + dy * dy <= 36.0 * 36.0
            })
            .map(|port| port.id.clone())
        else {
            return;
        };
        self.signals()
            .port_pressed()
            .emit(&GString::from(port.as_str()));
    }

    fn ensure_textures(&mut self, model: &ChartModel) {
        let mut missing: Vec<&str> = Vec::new();
        let mut collect_missing = |id: &'static str| {
            if !self.textures.contains_key(id) && !missing.contains(&id) {
                missing.push(id);
            }
        };
        for tile in &model.tiles {
            collect_missing(tile.asset_id);
        }
        for port in &model.ports {
            collect_missing(port.marker_id);
        }
        collect_missing(model.ship.asset_id);
        collect_missing(model.ship.wake_id);
        for extra in &model.gallery {
            collect_missing(extra.asset_id);
            collect_missing(extra.wake_id);
        }
        if missing.is_empty() {
            return;
        }
        let textures = Rc::make_mut(&mut self.textures);
        for id in missing {
            let Some(asset) = asset(id) else {
                continue;
            };
            let path = asset.res_path();
            let Some(resource) = ResourceLoader::singleton().load(&GString::from(path.as_str()))
            else {
                godot_print!("missing texture {}", asset.res_path());
                continue;
            };
            if let Ok(texture) = resource.try_cast::<Texture2D>() {
                textures.insert(id.to_string(), texture);
            }
        }
    }
}

fn draw_port(
    canvas: &mut Node2D,
    textures: &HashMap<String, Gd<Texture2D>>,
    port: &ChartPort,
    hover: &str,
) {
    draw_ring(
        canvas,
        port.at,
        &port.region_color,
        hover.contains(&port.name) || port.is_here,
    );
    draw_sprite(
        canvas,
        textures,
        port.marker_id,
        Vector2::new(port.sprite_origin.0, port.sprite_origin.1),
        true,
    );
}

fn draw_ship(
    canvas: &mut Node2D,
    textures: &HashMap<String, Gd<Texture2D>>,
    ship: &ShipMarker,
    at: Vector2,
) {
    let delta = at - Vector2::new(ship.at.0, ship.at.1);
    if !ship.docked {
        draw_sprite(
            canvas,
            textures,
            ship.wake_id,
            Vector2::new(ship.wake_origin.0, ship.wake_origin.1) + delta,
            true,
        );
    }
    draw_sprite(
        canvas,
        textures,
        ship.asset_id,
        Vector2::new(ship.sprite_origin.0, ship.sprite_origin.1) + delta,
        true,
    );
}

fn draw_ring(canvas: &mut Node2D, at: (f32, f32), color: &Rgba, hot: bool) {
    let color = Color::from_rgba8(color.r, color.g, color.b, if hot { 255 } else { 180 });
    let steps = 24;
    let point = |step: i32| {
        let t = step as f32 / steps as f32 * std::f32::consts::TAU;
        Vector2::new(at.0 + t.cos() * 34.0, at.1 + t.sin() * 17.0)
    };
    for step in 0..steps {
        canvas
            .draw_line_ex(point(step), point(step + 1), color)
            .width(2.0)
            .antialiased(true)
            .done();
    }
}

fn draw_segment(canvas: &mut Node2D, from: (f32, f32), to: (f32, f32), color: &Rgba, width: f32) {
    canvas
        .draw_line_ex(
            Vector2::new(from.0, from.1),
            Vector2::new(to.0, to.1),
            Color::from_rgba8(color.r, color.g, color.b, color.a),
        )
        .width(width)
        .antialiased(true)
        .done();
}

fn draw_sprite(
    canvas: &mut Node2D,
    textures: &HashMap<String, Gd<Texture2D>>,
    id: &str,
    at: Vector2,
    snap: bool,
) {
    let Some(texture) = textures.get(id) else {
        return;
    };
    let at = if snap {
        Vector2::new(at.x.round(), at.y.round())
    } else {
        at
    };
    canvas.draw_texture(texture, at);
}

/// World-pixel sizes. [`ChartLabels`] is scaled by the camera; these are not
/// divided by zoom. Linear filtering on that item evens the 0.72 scale.
const PORT_NAME_PX: i32 = 18;
const BADGE_PX: i32 = 16;
const LANE_PX: i32 = 14;
const HOVER_PX: i32 = 15;

/// In-chart text only. Plates stay on [`ChartCanvas`] at nearest.
#[derive(GodotClass)]
#[class(base = Node2D)]
struct ChartLabels {
    base: Base<Node2D>,
    model: Option<Arc<ChartModel>>,
    hover: String,
    hover_at: Vector2,
    font: Option<Gd<Font>>,
}

#[godot_api]
impl INode2D for ChartLabels {
    fn init(base: Base<Node2D>) -> Self {
        Self {
            base,
            model: None,
            hover: String::new(),
            hover_at: Vector2::ZERO,
            font: None,
        }
    }

    fn ready(&mut self) {
        self.base_mut().set_texture_filter(TextureFilter::LINEAR);
        self.font = ThemeDb::singleton().get_fallback_font();
    }

    fn draw(&mut self) {
        if self.font.is_none() {
            self.font = ThemeDb::singleton().get_fallback_font();
        }
        let Some(model) = self.model.clone() else {
            return;
        };
        let Some(font) = self.font.clone() else {
            return;
        };
        let hover = self.hover.clone();
        let hover_at = self.hover_at;
        let mut canvas = self.base_mut();
        draw_chart_text(&mut canvas, &font, &model, &hover, hover_at);
    }
}

impl ChartLabels {
    fn set_scene(&mut self, model: Option<Arc<ChartModel>>, hover: String, hover_at: Vector2) {
        self.model = model;
        self.hover = hover;
        self.hover_at = hover_at;
        self.base_mut().queue_redraw();
    }
}

fn draw_chart_text(
    canvas: &mut Node2D,
    font: &Gd<Font>,
    model: &ChartModel,
    hover: &str,
    hover_at: Vector2,
) {
    for port in &model.ports {
        let color = if port.is_here || hover.contains(&port.name) {
            Color::from_rgb(0.96, 0.84, 0.45)
        } else {
            Color::from_rgb(0.93, 0.9, 0.84)
        };
        canvas
            .draw_string_ex(
                font,
                Vector2::new(port.at.0 - 48.0, port.at.1 - 78.0),
                &GString::from(&port.name),
            )
            .font_size(PORT_NAME_PX)
            .modulate(color)
            .done();
        if let Some(badge) = port.badge {
            canvas
                .draw_string_ex(
                    font,
                    Vector2::new(port.at.0 + 28.0, port.at.1 - 36.0),
                    &GString::from(badge.to_string().as_str()),
                )
                .font_size(BADGE_PX)
                .modulate(Color::from_rgba8(
                    port.region_color.r,
                    port.region_color.g,
                    port.region_color.b,
                    255,
                ))
                .done();
        }
    }
    for lane in &model.lanes {
        let caption = lane_caption(lane);
        canvas
            .draw_string_ex(
                font,
                Vector2::new(
                    (lane.from.0 + lane.to.0) / 2.0 - 36.0,
                    (lane.from.1 + lane.to.1) / 2.0 - 18.0,
                ),
                &GString::from(caption.as_str()),
            )
            .font_size(LANE_PX)
            .modulate(Color::from_rgba8(
                lane.color.r,
                lane.color.g,
                lane.color.b,
                255,
            ))
            .done();
    }
    if !hover.is_empty() {
        canvas
            .draw_string_ex(
                font,
                hover_at + Vector2::new(14.0, -14.0),
                &GString::from(hover),
            )
            .font_size(HOVER_PX)
            .modulate(Color::from_rgb(0.96, 0.93, 0.86))
            .done();
    }
}

fn lane_caption(lane: &ChartLane) -> String {
    let tag = match lane.suitability {
        LaneSuitability::Ok => "",
        LaneSuitability::Warning => " WARNING",
        LaneSuitability::Blocked => " BLOCKED",
    };
    if lane.destination_on_chart {
        format!("{}d{tag}", lane.estimated_days)
    } else {
        format!("{} {}d{tag}", lane.destination_name, lane.estimated_days)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portlight_chart::{docked_sloop_marker, project_chart};
    use portlight_sim::Session;

    #[test]
    fn fill_sorted_drawables_orders_by_contact_y_and_reuses_buffer() {
        let session = Session::new("Captain", "merchant", 42, None).expect("game");
        let mut model = project_chart(&session);
        model.gallery.push(docked_sloop_marker(0, -50));
        let mut buf = Vec::new();
        let ship_y = model.ship.at.1 + 25.0;
        fill_sorted_drawables(&mut buf, &model, ship_y);
        assert_eq!(buf.len(), model.ports.len() + 1 + model.gallery.len());
        let ys: Vec<f32> = buf
            .iter()
            .map(|&item| match item {
                Sortable::Port(index) => model.ports[index].at.1,
                Sortable::Ship => ship_y,
                Sortable::Gallery(index) => model.gallery[index].at.1,
            })
            .collect();
        for pair in ys.windows(2) {
            assert!(pair[0] <= pair[1], "drawables not Y-sorted: {ys:?}");
        }
        let cap = buf.capacity();
        fill_sorted_drawables(&mut buf, &model, ship_y - 10.0);
        assert_eq!(buf.capacity(), cap);
        assert_eq!(buf.len(), model.ports.len() + 1 + model.gallery.len());
    }
}
