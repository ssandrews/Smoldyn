//! Draws a simulation's molecules, surfaces and frame in 1, 2 or 3 dimensions,
//! and moves the camera.
//!
//! Drawing follows Smoldyn's OpenGL graphics (`smolgraphics.c`): molecules are
//! dots sized in pixels for "opengl" graphics and spheres sized in system
//! units for "opengl_good" and better. In 1D and 2D a surface is drawn as two
//! adjacent lines, its front color on the front side and its back color on the
//! back side. In 3D each panel is cut into flat facets, each drawn with the
//! style of the face that points toward the viewer, and everything is sorted
//! from back to front so translucent surfaces and the molecules inside them
//! show correctly.
//!
//! Filaments are drawn as `RenderFilaments` draws them: in 2D as lines and
//! points sized in pixels, and in 3D as tubes whose radius is the type's
//! thickness in system units (faces), or as lines and points. Smoldyn draws
//! no filaments in 1D.

use crate::scene::{FaceStyle, Molecules, Panel, Scene, Shape, draw};
use egui::{Color32, Mesh, Pos2, Rect, Sense, Shape as EguiShape, Vec2, pos2, vec2};
use std::f64::consts::PI;

/// The most molecules drawn; above this, an even sample is drawn.
pub const DRAW_LIMIT: usize = 300_000;

type V3 = [f64; 3];

/// Where the view looks from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Turn about the vertical axis, in radians (3D only).
    pub yaw: f64,
    /// Tilt toward the viewer, in radians (3D only).
    pub pitch: f64,
    /// The point at the middle of the view, in system coordinates.
    pub center: V3,
    /// Magnification relative to fitting the system in the view.
    pub zoom: f64,
}

impl Camera {
    /// The starting view: the whole system, seen at an angle in 3D.
    pub fn fit(scene: &Scene) -> Camera {
        let center = std::array::from_fn(|d| if d < scene.dim { (scene.low[d] + scene.high[d]) / 2.0 } else { 0.0 });
        let (yaw, pitch) = if scene.dim == 3 { (-0.5, 0.35) } else { (0.0, 0.0) };
        Camera { yaw, pitch, center, zoom: 1.0 }
    }
}

/// Maps system coordinates to screen positions.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    dim: usize,
    origin: Pos2,
    /// Screen points per system unit.
    pub scale: f64,
    center: V3,
    rotation: [V3; 3],
}

impl Projection {
    pub fn new(scene: &Scene, camera: &Camera, rect: Rect) -> Projection {
        let span: Vec<f64> = (0..scene.dim).map(|d| (scene.high[d] - scene.low[d]).abs().max(1e-12)).collect();
        let (w, h) = (rect.width() as f64 * 0.9, rect.height() as f64 * 0.9);
        let fit = match scene.dim {
            1 => w / span[0],
            2 => (w / span[0]).min(h / span[1]),
            _ => w.min(h) / span.iter().map(|s| s * s).sum::<f64>().sqrt(),
        };
        let (sy, cy, sp, cp) = (camera.yaw.sin(), camera.yaw.cos(), camera.pitch.sin(), camera.pitch.cos());
        let rotation = if scene.dim == 3 {
            // tilt (about x) after turn (about y)
            [[cy, 0.0, sy], [sp * sy, cp, -sp * cy], [-cp * sy, sp, cp * cy]]
        } else {
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        };
        Projection { dim: scene.dim, origin: rect.center(), scale: fit * camera.zoom, center: camera.center, rotation }
    }

    /// Rotates a direction into view coordinates: x right, y up, z toward the viewer.
    pub fn rotate(&self, v: V3) -> V3 { std::array::from_fn(|i| dot(self.rotation[i], v)) }

    /// Returns the screen position of a point and its depth, which is larger
    /// for points closer to the viewer.
    pub fn project(&self, p: V3) -> (Pos2, f64) {
        let mut q = sub(p, self.center);
        if self.dim == 1 {
            q[1] = 0.0;
        }
        let v = self.rotate(q);
        (pos2(self.origin.x + (v[0] * self.scale) as f32, self.origin.y - (v[1] * self.scale) as f32), v[2])
    }

    pub fn screen(&self, p: V3) -> Pos2 { self.project(p).0 }

    /// The system point (in the plane of the view center) at a screen position.
    pub fn unproject(&self, pos: Pos2) -> V3 {
        let v = [(pos.x - self.origin.x) as f64 / self.scale, (self.origin.y - pos.y) as f64 / self.scale, 0.0];
        // the rotation is orthonormal, so its inverse is its transpose
        let back = std::array::from_fn(|i| (0..3).map(|j| self.rotation[j][i] * v[j]).sum());
        add(back, self.center)
    }
}

/// The view of a simulation, with its camera.
pub struct Viewer {
    camera: Option<Camera>,
    /// Dimension and bounds the camera was fitted to.
    fitted_to: Option<(usize, V3, V3)>,
    rect: Rect,
}

impl Default for Viewer {
    fn default() -> Self { Viewer { camera: None, fitted_to: None, rect: Rect::NOTHING } }
}

impl Viewer {
    pub fn camera(&self) -> Option<Camera> { self.camera }

    /// Where the view was last drawn.
    pub fn rect(&self) -> Rect { self.rect }

    /// Returns to the starting view.
    pub fn reset(&mut self) { self.fitted_to = None; }

    /// Draws the scene and molecules in the space available, and handles
    /// dragging, scrolling and double-clicking.
    pub fn show(&mut self, ui: &mut egui::Ui, scene: &Scene, molecules: &Molecules, time: f64) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.rect = rect;
        let key = (scene.dim, scene.low, scene.high);
        if self.fitted_to != Some(key) || self.camera.is_none() || response.double_clicked() {
            self.camera = Some(Camera::fit(scene));
            self.fitted_to = Some(key);
        }
        let camera = self.camera.as_mut().unwrap();
        move_camera(ui, &response, scene, camera, rect);
        let projection = Projection::new(scene, camera, rect);

        let painter = ui.painter_at(rect);
        let background = color(scene.background);
        painter.rect_filled(rect, 0.0, background);
        let (mesh, drawn) = paint(scene, molecules, &projection, rect);
        painter.add(EguiShape::mesh(mesh));

        // labels in a color that shows on the background
        let ink = if luminance(background) > 0.5 { Color32::from_black_alpha(170) } else { Color32::from_white_alpha(190) };
        let faint = ink.gamma_multiply(0.6);
        let font = egui::FontId::proportional(13.0);
        painter.text(rect.left_top() + vec2(10.0, 8.0), egui::Align2::LEFT_TOP, format!("t = {}", crate::app::number(time)), font.clone(), ink);
        if drawn < molecules.len() {
            let note = format!("Showing {drawn} of {} molecules", molecules.len());
            painter.text(rect.left_top() + vec2(10.0, 26.0), egui::Align2::LEFT_TOP, note, font.clone(), faint);
        }
        let hint = if scene.dim == 3 {
            "Drag to turn · right-drag to move · scroll to zoom · double-click to reset"
        } else {
            "Drag to move · scroll to zoom · double-click to reset"
        };
        painter.text(rect.center_bottom() - vec2(0.0, 8.0), egui::Align2::CENTER_BOTTOM, hint, egui::FontId::proportional(12.0), faint);
        response
    }
}

fn move_camera(ui: &egui::Ui, response: &egui::Response, scene: &Scene, camera: &mut Camera, rect: Rect) {
    let projection = Projection::new(scene, camera, rect);
    let pan = |camera: &mut Camera, delta: Vec2| {
        let from = projection.unproject(rect.center());
        let to = projection.unproject(rect.center() + delta);
        camera.center = add(camera.center, sub(from, to));
    };
    if scene.dim == 3 && response.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
        let d = response.drag_delta();
        camera.yaw += d.x as f64 * 0.008;
        camera.pitch = (camera.pitch + d.y as f64 * 0.008).clamp(-PI / 2.0, PI / 2.0);
    } else if response.dragged() {
        pan(camera, response.drag_delta());
    }

    if response.hovered() {
        let (scroll, pinch, pointer) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta(), i.pointer.hover_pos()));
        let factor = (scroll as f64 * 0.002).exp() * pinch as f64;
        if (factor - 1.0).abs() > 1e-6 {
            let new_zoom = (camera.zoom * factor).clamp(0.05, 500.0);
            // in 1D and 2D, keep the point under the pointer still
            if scene.dim < 3
                && let Some(pointer) = pointer
            {
                let under = projection.unproject(pointer);
                let ratio = camera.zoom / new_zoom;
                for d in 0..2 {
                    camera.center[d] = under[d] + (camera.center[d] - under[d]) * ratio;
                }
            }
            camera.zoom = new_zoom;
        }
    }
}

/// Builds the mesh for the scene and molecules, and returns it with the number
/// of molecules drawn.
pub fn paint(scene: &Scene, molecules: &Molecules, projection: &Projection, rect: Rect) -> (Mesh, usize) {
    let mut canvas = Canvas::default();
    let drawn;
    if scene.dim == 3 {
        let mut items = Vec::new();
        frame_3d(scene, projection, &mut items);
        for surface in &scene.surfaces {
            for panel in &surface.panels {
                for facet in facets(panel) {
                    facet_items(&facet, surface.front, surface.back, surface.thickness, scene, projection, &mut items);
                }
            }
        }
        drawn = molecule_items(scene, molecules, projection, &mut items);
        filament_items(scene, molecules, projection, &mut items);
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, item) in items {
            canvas.item(item);
        }
    } else {
        frame_flat(scene, projection, rect, &mut canvas);
        for surface in &scene.surfaces {
            if surface.front.mode == 0 {
                continue; // as in Smoldyn, a surface whose front isn't drawn isn't drawn at all
            }
            for panel in &surface.panels {
                if scene.dim == 1 {
                    surface_1d(panel, surface.front, surface.back, surface.thickness, projection, rect, &mut canvas);
                } else {
                    surface_2d(panel, surface.front, surface.back, surface.thickness, projection, &mut canvas);
                }
            }
        }
        let mut items = Vec::new();
        drawn = molecule_items(scene, molecules, projection, &mut items);
        if scene.dim == 2 {
            filament_items(scene, molecules, projection, &mut items); // over the molecules, as in Smoldyn
        }
        for (_, item) in items {
            canvas.item(item);
        }
    }
    (canvas.mesh, drawn)
}

/// Something to draw, for sorting by depth.
#[derive(Clone, Copy, Debug)]
enum Item {
    Triangle([Pos2; 3], Color32),
    Line(Pos2, Pos2, f32, Color32),
    /// A filled circle; shaded ones are lighter in the middle, like a sphere.
    Disc(Pos2, f32, Color32, bool),
    /// A line shaded across its width, like a cylinder seen from the side.
    Tube(Pos2, Pos2, f32, Color32),
}

#[derive(Default)]
struct Canvas {
    mesh: Mesh,
}

impl Canvas {
    fn item(&mut self, item: Item) {
        match item {
            Item::Triangle(p, c) => self.triangle(p[0], p[1], p[2], c),
            Item::Line(a, b, w, c) => self.line(a, b, w, c),
            Item::Disc(p, r, c, shaded) => self.disc(p, r, c, shaded),
            Item::Tube(a, b, w, c) => self.tube(a, b, w, c),
        }
    }

    /// A line lighter along its middle and darker at its sides, with smooth edges.
    fn tube(&mut self, a: Pos2, b: Pos2, width: f32, color: Color32) {
        let d = b - a;
        let len = d.length();
        if len < 1e-3 || !len.is_finite() || width < 2.0 {
            return self.line(a, b, width, color);
        }
        let unit = vec2(-d.y, d.x) / len;
        let (rim, middle) = (scale_rgb(color, 0.7), lighten(color, 0.45));
        // across the tube: fringe, rim, middle, rim, fringe
        let across = [(width + FEATHER) / 2.0, (width - FEATHER) / 2.0, 0.0, -(width - FEATHER) / 2.0, -(width + FEATHER) / 2.0];
        let colors = [Color32::TRANSPARENT, rim, middle, rim, Color32::TRANSPARENT];
        let i = self.mesh.vertices.len() as u32;
        for p in [a, b] {
            for (offset, c) in across.iter().zip(colors) {
                self.mesh.colored_vertex(p + unit * *offset, c);
            }
        }
        for k in 0..4 {
            self.mesh.add_triangle(i + k, i + k + 1, i + 5 + k + 1);
            self.mesh.add_triangle(i + k, i + 5 + k + 1, i + 5 + k);
        }
    }

    fn triangle(&mut self, a: Pos2, b: Pos2, c: Pos2, color: Color32) {
        let i = self.mesh.vertices.len() as u32;
        for p in [a, b, c] {
            self.mesh.colored_vertex(p, color);
        }
        self.mesh.add_triangle(i, i + 1, i + 2);
    }

    fn polygon(&mut self, points: &[Pos2], color: Color32) {
        for w in 1..points.len().saturating_sub(1) {
            self.triangle(points[0], points[w], points[w + 1], color);
        }
    }

    /// A line with a one-point transparent fringe on each side, so it is
    /// smooth rather than jagged. Lines thinner than a point are fainter.
    fn line(&mut self, a: Pos2, b: Pos2, width: f32, color: Color32) {
        let d = b - a;
        let len = d.length();
        if len < 1e-3 || !len.is_finite() {
            return;
        }
        let color = if width < 1.0 { color.gamma_multiply(width.max(0.0)) } else { color };
        let unit = vec2(-d.y, d.x) / len;
        let core = unit * ((width.max(1.0) - FEATHER) / 2.0);
        let edge = unit * ((width.max(1.0) + FEATHER) / 2.0);
        let i = self.mesh.vertices.len() as u32;
        // vertices across the line: fringe, core, core, fringe; at a, then at b
        for p in [a, b] {
            self.mesh.colored_vertex(p + edge, Color32::TRANSPARENT);
            self.mesh.colored_vertex(p + core, color);
            self.mesh.colored_vertex(p - core, color);
            self.mesh.colored_vertex(p - edge, Color32::TRANSPARENT);
        }
        for k in 0..3 {
            self.mesh.add_triangle(i + k, i + k + 1, i + 4 + k + 1);
            self.mesh.add_triangle(i + k, i + 4 + k + 1, i + 4 + k);
        }
    }

    fn polyline(&mut self, points: &[Pos2], width: f32, color: Color32) {
        for w in points.windows(2) {
            self.line(w[0], w[1], width, color);
        }
    }

    fn disc(&mut self, center: Pos2, radius: f32, color: Color32, shaded: bool) {
        if !center.x.is_finite() || !center.y.is_finite() {
            return;
        }
        let segments = (radius * 2.0).clamp(8.0, 64.0) as u32;
        let i = self.mesh.vertices.len() as u32;
        let middle = if shaded { lighten(color, 0.45) } else { color };
        let rim = if shaded { scale_rgb(color, 0.7) } else { color };
        // a disc smaller than the fringe is a faint dot
        let (inner, rim, middle) = if radius > FEATHER / 2.0 {
            (radius - FEATHER / 2.0, rim, middle)
        } else {
            let fade = radius / (FEATHER / 2.0);
            (0.0, rim.gamma_multiply(fade), middle.gamma_multiply(fade))
        };
        let outer = radius + FEATHER / 2.0;
        // the center, then a ring of rim vertices and a ring of transparent fringe vertices
        self.mesh.colored_vertex(center, middle);
        for s in 0..segments {
            let a = s as f32 / segments as f32 * std::f32::consts::TAU;
            let dir = vec2(a.cos(), a.sin());
            self.mesh.colored_vertex(center + inner * dir, rim);
            self.mesh.colored_vertex(center + outer * dir, Color32::TRANSPARENT);
        }
        for s in 0..segments {
            let (r0, f0) = (i + 1 + 2 * s, i + 2 + 2 * s);
            let next = (s + 1) % segments;
            let (r1, f1) = (i + 1 + 2 * next, i + 2 + 2 * next);
            self.mesh.add_triangle(i, r0, r1);
            self.mesh.add_triangle(r0, f0, f1);
            self.mesh.add_triangle(r0, f1, r1);
        }
    }
}

/// Width of the transparent fringe that smooths edges, in points.
const FEATHER: f32 = 1.0;

/// Adds the molecules as discs, sampling evenly if there are more than
/// [`DRAW_LIMIT`]. Returns the number drawn.
fn molecule_items(scene: &Scene, molecules: &Molecules, projection: &Projection, items: &mut Vec<(f64, Item)>) -> usize {
    let n = molecules.len();
    let stride = n.div_ceil(DRAW_LIMIT).max(1);
    let spheres = scene.method.spheres();
    let mut drawn = 0;
    items.reserve(n / stride);
    for m in (0..n).step_by(stride) {
        let Some(style) = scene.style(molecules.species[m], molecules.states[m]) else { continue };
        if style.size <= 0.0 {
            continue;
        }
        let p = molecules.position(m).map(|x| x as f64);
        let (screen, depth) = projection.project(p);
        // glPointSize is a diameter in pixels; spheres have a radius in system units
        let radius = if spheres { style.size as f64 * projection.scale } else { style.size as f64 / 2.0 };
        let [r, g, b] = style.color;
        let c = color([r, g, b, 1.0]);
        items.push((depth, Item::Disc(screen, (radius as f32).max(0.75), c, spheres)));
        drawn += 1;
    }
    drawn
}

/// Adds the filaments, in 2D or 3D. Each filament type is drawn in the
/// modes its `polygon` statement names: faces as tubes in 3D (and as lines in
/// 2D, where Smoldyn treats faces as edges), edges as lines, and vertices as
/// points, with point sizes, as for OpenGL, twice the thickness.
fn filament_items(scene: &Scene, molecules: &Molecules, projection: &Projection, items: &mut Vec<(f64, Item)>) {
    for filament in &molecules.filaments {
        let Some(style) = scene.filament_types.get(filament.kind) else { continue };
        if style.mode == 0 || filament.nodes.len() < 2 {
            continue;
        }
        let c = color(style.color);
        let nodes: Vec<V3> = filament.nodes.iter().map(|p| p.map(|x| x as f64)).collect();
        let faces = style.mode & draw::FACES != 0;
        let edges = style.mode & draw::EDGES != 0 || faces && scene.dim == 2;
        if faces && scene.dim == 3 {
            let width = (2.0 * style.thickness as f64 * projection.scale) as f32;
            for w in nodes.windows(2) {
                let ((pa, da), (pb, db)) = (projection.project(w[0]), projection.project(w[1]));
                items.push(((da + db) / 2.0, Item::Tube(pa, pb, width, c)));
            }
            for &node in &nodes {
                // round joints just behind the tubes, filling the gaps on the outside of bends
                let (p, depth) = projection.project(node);
                items.push((depth - 1e-6, Item::Disc(p, width / 2.0, c, false)));
            }
        } else if edges {
            for w in nodes.windows(2) {
                line_item(w[0], w[1], style.thickness, c, 0.0, projection, items);
            }
        }
        if style.mode & draw::VERTICES != 0 {
            for &node in &nodes {
                let (p, depth) = projection.project(node);
                // in front of the lines and tubes through the node
                items.push((depth + 1e-6, Item::Disc(p, style.thickness.max(0.75), c, false)));
            }
        }
    }
}

fn frame_flat(scene: &Scene, projection: &Projection, rect: Rect, canvas: &mut Canvas) {
    if scene.frame_thickness <= 0.0 {
        return;
    }
    let c = color(scene.frame_color);
    let w = scene.frame_thickness;
    let (lo, hi) = (scene.low, scene.high);
    if scene.dim == 1 {
        let (a, b) = (projection.screen(lo), projection.screen(hi));
        let tick = rect.height() * 0.05;
        canvas.line(a, b, w, c);
        canvas.line(a - vec2(0.0, tick), a + vec2(0.0, tick), w, c);
        canvas.line(b - vec2(0.0, tick), b + vec2(0.0, tick), w, c);
    } else {
        let corners = [[lo[0], lo[1], 0.0], [hi[0], lo[1], 0.0], [hi[0], hi[1], 0.0], [lo[0], hi[1], 0.0], [lo[0], lo[1], 0.0]];
        let points: Vec<Pos2> = corners.iter().map(|&p| projection.screen(p)).collect();
        canvas.polyline(&points, w, c);
    }
}

fn frame_3d(scene: &Scene, projection: &Projection, items: &mut Vec<(f64, Item)>) {
    if scene.frame_thickness <= 0.0 {
        return;
    }
    let c = color(scene.frame_color);
    let corner = |i: usize| -> V3 { std::array::from_fn(|d| if i >> d & 1 == 1 { scene.high[d] } else { scene.low[d] }) };
    for i in 0..8 {
        for d in 0..3 {
            let j = i | 1 << d;
            if j != i {
                line_item(corner(i), corner(j), scene.frame_thickness, c, 0.0, projection, items);
            }
        }
    }
}

fn line_item(a: V3, b: V3, width: f32, c: Color32, bias: f64, projection: &Projection, items: &mut Vec<(f64, Item)>) {
    let (pa, da) = projection.project(a);
    let (pb, db) = projection.project(b);
    items.push(((da + db) / 2.0 + bias, Item::Line(pa, pb, width, c)));
}

/// A 2D polyline of a panel, with the direction of the panel's front at each point.
struct Outline {
    points: Vec<[f64; 2]>,
    normals: Vec<[f64; 2]>,
    /// Filled when the face is drawn: spheres and hemispheres.
    fill: bool,
}

/// The lines Smoldyn draws for a panel in 2D (`RenderSurfaces`).
fn outlines_2d(panel: &Panel) -> Vec<Outline> {
    let p = &panel.points;
    let f = panel.front;
    let pt = |i: usize| [p[i][0], p[i][1]];
    let line = |a: [f64; 2], b: [f64; 2], n: [f64; 2]| Outline { points: vec![a, b], normals: vec![n, n], fill: false };
    let arc = |center: [f64; 2], radius: f64, from: f64, to: f64, outward: f64, segments: usize| {
        let (mut points, mut normals) = (Vec::new(), Vec::new());
        for s in 0..=segments {
            let a = from + (to - from) * s as f64 / segments as f64;
            let (sin, cos) = a.sin_cos();
            points.push([center[0] + radius * cos, center[1] + radius * sin]);
            normals.push([outward * cos, outward * sin]);
        }
        Outline { points, normals, fill: true }
    };
    match panel.shape {
        Shape::Rect if p.len() >= 2 => {
            let n = if f[1] == 0.0 { [f[0], 0.0] } else { [0.0, f[0]] };
            vec![line(pt(0), pt(1), n)]
        }
        Shape::Tri if p.len() >= 2 => vec![line(pt(0), pt(1), [f[0], f[1]])],
        Shape::Cylinder if p.len() >= 3 => {
            let (r, side) = (p[2][0], [f[0], f[1]]);
            let shift = |a: [f64; 2], s: f64| [a[0] + s * side[0] * r, a[1] + s * side[1] * r];
            vec![
                line(shift(pt(0), 1.0), shift(pt(1), 1.0), [side[0] * f[2], side[1] * f[2]]),
                line(shift(pt(0), -1.0), shift(pt(1), -1.0), [-side[0] * f[2], -side[1] * f[2]]),
            ]
        }
        Shape::Disk if p.len() >= 2 => {
            let (c, r) = (pt(0), p[1][0]);
            vec![line([c[0] + r * f[1], c[1] - r * f[0]], [c[0] - r * f[1], c[1] + r * f[0]], [f[0], f[1]])]
        }
        Shape::Sphere if p.len() >= 2 => vec![arc(pt(0), p[1][0], 0.0, 2.0 * PI, f[0], 72)],
        Shape::Hemisphere if p.len() >= 3 => {
            let start = p[2][1].atan2(p[2][0]) + PI / 2.0;
            vec![arc(pt(0), p[1][0], start, start + PI, f[0], 36)]
        }
        _ => Vec::new(),
    }
}

/// Draws a panel in 2D as Smoldyn does: the front color offset to the front
/// side and the back color to the back side, or points if only vertices are
/// drawn; spheres and hemispheres are also filled if faces are drawn.
fn surface_2d(panel: &Panel, front: FaceStyle, back: FaceStyle, thickness: f32, projection: &Projection, canvas: &mut Canvas) {
    let offset = thickness as f64 * 0.4 / projection.scale; // half a line, in system units
    let to_screen = |o: &Outline, sign: f64| -> Vec<Pos2> {
        o.points.iter().zip(&o.normals).map(|(p, n)| projection.screen([p[0] + sign * offset * n[0], p[1] + sign * offset * n[1], 0.0])).collect()
    };
    for outline in outlines_2d(panel) {
        if outline.fill && front.mode & draw::FACES != 0 {
            canvas.polygon(&to_screen(&outline, 0.0), color(front.color));
        }
        if front.mode & (draw::EDGES | draw::FACES) != 0 {
            canvas.polyline(&to_screen(&outline, 1.0), thickness, color(front.color));
            canvas.polyline(&to_screen(&outline, -1.0), thickness, color(back.color));
        } else if front.mode & draw::VERTICES != 0 {
            for p in to_screen(&outline, 0.0) {
                canvas.disc(p, thickness.max(1.0) / 2.0, color(front.color), false);
            }
        }
    }
}

/// Draws a panel in 1D as Smoldyn does: short vertical marks at its position,
/// front color on the front side.
fn surface_1d(panel: &Panel, front: FaceStyle, back: FaceStyle, thickness: f32, projection: &Projection, rect: Rect, canvas: &mut Canvas) {
    let p = &panel.points;
    let f = panel.front[0];
    let marks: Vec<(f64, f64)> = match panel.shape {
        Shape::Rect | Shape::Tri if !p.is_empty() => vec![(p[0][0], f)],
        Shape::Sphere if p.len() >= 2 => vec![(p[0][0] + p[1][0], f), (p[0][0] - p[1][0], -f)],
        _ => Vec::new(),
    };
    let offset = thickness * 0.5;
    let half = rect.height() * 0.05;
    for (x, side) in marks {
        let at = projection.screen([x, 0.0, 0.0]);
        for (sign, style) in [(1.0, front), (-1.0, back)] {
            let dx = vec2(sign * side as f32 * offset, 0.0);
            canvas.line(at + dx - vec2(0.0, half), at + dx + vec2(0.0, half), thickness, color(style.color));
        }
    }
}

/// A flat piece of a panel in 3D, with the direction its front faces.
#[derive(Clone, Debug)]
pub struct Facet {
    pub points: Vec<V3>,
    pub normal: V3,
}

fn count(x: f64, low: usize, high: usize) -> usize { (x.round().max(0.0) as usize).clamp(low, high) }

/// Cuts a 3D panel into facets, using the panel's own drawing slices and stacks.
pub fn facets(panel: &Panel) -> Vec<Facet> {
    let p = &panel.points;
    let f = panel.front;
    match panel.shape {
        Shape::Rect if p.len() >= 4 => {
            let mut normal = [0.0; 3];
            normal[(f[1] as usize).min(2)] = f[0];
            vec![Facet { points: p[..4].to_vec(), normal }]
        }
        Shape::Tri if p.len() >= 3 => vec![Facet { points: p[..3].to_vec(), normal: normalize(f) }],
        Shape::Sphere if p.len() >= 2 => {
            let (c, r) = (p[0], p[1][0]);
            let (slices, stacks) = (count(p[1][1], 8, 64), count(p[1][2], 6, 48));
            let at = |stack: usize, slice: usize| {
                let (theta, phi) = (PI * stack as f64 / stacks as f64, 2.0 * PI * slice as f64 / slices as f64);
                [c[0] + r * theta.sin() * phi.cos(), c[1] + r * theta.sin() * phi.sin(), c[2] + r * theta.cos()]
            };
            grid(stacks, slices, at, |q| scale(normalize(sub(q, c)), f[0]))
        }
        Shape::Hemisphere if p.len() >= 3 => {
            // the opening faces along point 2, so the dome is on the other side
            let (c, r, axis) = (p[0], p[1][0], scale(normalize(p[2]), -1.0));
            let (u, v) = perpendiculars(axis);
            let (slices, stacks) = (count(p[1][1], 8, 64), count(p[1][2] / 2.0, 3, 24));
            let at = |stack: usize, slice: usize| {
                let (theta, phi) = (PI / 2.0 * stack as f64 / stacks as f64, 2.0 * PI * slice as f64 / slices as f64);
                let dir = add(scale(axis, theta.cos()), add(scale(u, theta.sin() * phi.cos()), scale(v, theta.sin() * phi.sin())));
                add(c, scale(dir, r))
            };
            grid(stacks, slices, at, |q| scale(normalize(sub(q, c)), f[0]))
        }
        Shape::Cylinder if p.len() >= 3 => {
            let (a, b, r) = (p[0], p[1], p[2][0]);
            let axis = normalize(sub(b, a));
            let (u, v) = perpendiculars(axis);
            let (slices, stacks) = (count(p[2][1], 8, 64), count(p[2][2], 1, 32));
            let at = |stack: usize, slice: usize| {
                let phi = 2.0 * PI * slice as f64 / slices as f64;
                let along = add(a, scale(sub(b, a), stack as f64 / stacks as f64));
                add(along, scale(add(scale(u, phi.cos()), scale(v, phi.sin())), r))
            };
            // the front is outside if front[2] is +1
            grid(stacks, slices, at, |q| {
                let t = dot(sub(q, a), axis);
                scale(normalize(sub(q, add(a, scale(axis, t)))), f[2])
            })
        }
        Shape::Disk if p.len() >= 2 => {
            let (c, r, normal) = (p[0], p[1][0], normalize(f));
            let (u, v) = perpendiculars(normal);
            let slices = count(p[1][1], 8, 64);
            let points = (0..slices)
                .map(|s| {
                    let phi = 2.0 * PI * s as f64 / slices as f64;
                    add(c, scale(add(scale(u, phi.cos()), scale(v, phi.sin())), r))
                })
                .collect();
            vec![Facet { points, normal }]
        }
        _ => Vec::new(),
    }
}

/// Facets between rows `0..=stacks` and columns `0..slices` (wrapping) of a
/// surface given by `at`, each facing along `normal` at its middle.
fn grid(stacks: usize, slices: usize, at: impl Fn(usize, usize) -> V3, normal: impl Fn(V3) -> V3) -> Vec<Facet> {
    let mut out = Vec::with_capacity(stacks * slices);
    for i in 0..stacks {
        for j in 0..slices {
            let points = vec![at(i, j), at(i, (j + 1) % slices), at(i + 1, (j + 1) % slices), at(i + 1, j)];
            let middle = scale(points.iter().fold([0.0; 3], |s, &q| add(s, q)), 0.25);
            out.push(Facet { normal: normal(middle), points });
        }
    }
    out
}

fn facet_items(facet: &Facet, front: FaceStyle, back: FaceStyle, thickness: f32, scene: &Scene, projection: &Projection, items: &mut Vec<(f64, Item)>) {
    let n = projection.rotate(facet.normal);
    let style = if n[2] >= 0.0 { front } else { back };
    if style.mode == 0 {
        return;
    }
    let projected: Vec<(Pos2, f64)> = facet.points.iter().map(|&p| projection.project(p)).collect();
    // edges and vertices go just in front of their face
    let size: f64 = (0..3).map(|d| scene.high[d] - scene.low[d]).map(|s| s * s).sum::<f64>().sqrt();
    let bias = size * 1e-4;
    if style.mode & draw::FACES != 0 {
        let light = 0.55 + 0.45 * (n[2].abs() / (dot(n, n).sqrt().max(1e-12))) as f32;
        let c = color(style.color);
        let c = Color32::from_rgba_unmultiplied((c.r() as f32 * light) as u8, (c.g() as f32 * light) as u8, (c.b() as f32 * light) as u8, (style.color[3].clamp(0.0, 1.0) * 255.0) as u8);
        for w in 1..projected.len().saturating_sub(1) {
            let (a, b, d) = (projected[0], projected[w], projected[w + 1]);
            items.push(((a.1 + b.1 + d.1) / 3.0, Item::Triangle([a.0, b.0, d.0], c)));
        }
    }
    if style.mode & draw::EDGES != 0 {
        for i in 0..facet.points.len() {
            let j = (i + 1) % facet.points.len();
            line_item(facet.points[i], facet.points[j], thickness, color(style.color), bias, projection, items);
        }
    }
    if style.mode & draw::VERTICES != 0 {
        for &(p, d) in &projected {
            items.push((d + bias, Item::Disc(p, thickness.max(1.0) / 2.0, color(style.color), false)));
        }
    }
}

/// Converts a color with components from 0 to 1, including alpha.
pub fn color(c: [f32; 4]) -> Color32 {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(b(c[0]), b(c[1]), b(c[2]), b(c[3]))
}

fn luminance(c: Color32) -> f32 { (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0 }

fn lighten(c: Color32, t: f32) -> Color32 {
    let l = |x: u8| (x as f32 + (255.0 - x as f32) * t) as u8;
    Color32::from_rgba_premultiplied(l(c.r()), l(c.g()), l(c.b()), c.a())
}

fn scale_rgb(c: Color32, t: f32) -> Color32 {
    let s = |x: u8| (x as f32 * t) as u8;
    Color32::from_rgba_premultiplied(s(c.r()), s(c.g()), s(c.b()), c.a())
}

fn add(a: V3, b: V3) -> V3 { std::array::from_fn(|i| a[i] + b[i]) }
fn sub(a: V3, b: V3) -> V3 { std::array::from_fn(|i| a[i] - b[i]) }
fn scale(a: V3, s: f64) -> V3 { a.map(|x| x * s) }
fn dot(a: V3, b: V3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V3, b: V3) -> V3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }

fn normalize(a: V3) -> V3 {
    let n = dot(a, a).sqrt();
    if n > 0.0 { scale(a, 1.0 / n) } else { [0.0, 0.0, 1.0] }
}

/// Two unit vectors perpendicular to `axis` and to each other.
fn perpendiculars(axis: V3) -> (V3, V3) {
    let axis = normalize(axis);
    let other = if axis[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = normalize(cross(axis, other));
    (u, cross(axis, u))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Method, MoleculeStyle, Surface};

    fn scene(dim: usize) -> Scene {
        Scene {
            dim,
            low: [0.0; 3],
            high: [10.0, if dim > 1 { 10.0 } else { 0.0 }, if dim > 2 { 10.0 } else { 0.0 }],
            method: Method::OpenGl,
            background: [1.0; 4],
            frame_thickness: 2.0,
            frame_color: [0.0, 0.0, 0.0, 1.0],
            species: vec!["A".into()],
            styles: vec![[MoleculeStyle { size: 3.0, color: [1.0, 0.0, 0.0] }; 6]],
            surfaces: Vec::<Surface>::new(),
            filament_types: Vec::new(),
        }
    }

    fn rect() -> Rect { Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0)) }

    fn close(a: Pos2, b: Pos2) -> bool { (a - b).length() < 1e-3 }

    #[test]
    fn two_dimensions_fit_with_y_up() {
        let s = scene(2);
        let p = Projection::new(&s, &Camera::fit(&s), rect());
        assert!(close(p.screen([5.0, 5.0, 0.0]), pos2(200.0, 150.0)));
        // 300 * 0.9 / 10 = 27 points per unit, set by the height
        assert!((p.scale - 27.0).abs() < 1e-9);
        assert!(close(p.screen([10.0, 10.0, 0.0]), pos2(200.0 + 135.0, 150.0 - 135.0)));
        let back = p.unproject(pos2(335.0, 15.0));
        assert!((back[0] - 10.0).abs() < 1e-9 && (back[1] - 10.0).abs() < 1e-9);
    }

    #[test]
    fn one_dimension_draws_on_the_middle_line() {
        let s = scene(1);
        let p = Projection::new(&s, &Camera::fit(&s), rect());
        assert!(close(p.screen([0.0, 0.0, 0.0]), pos2(20.0, 150.0)));
        assert!(close(p.screen([10.0, 0.0, 0.0]), pos2(380.0, 150.0)));
    }

    #[test]
    fn rotation_keeps_lengths_and_depth_faces_the_viewer() {
        let s = scene(3);
        let camera = Camera { yaw: 0.0, pitch: 0.0, ..Camera::fit(&s) };
        let p = Projection::new(&s, &camera, rect());
        // unrotated: x right, y up, z toward the viewer
        let (front, d1) = p.project([5.0, 5.0, 9.0]);
        let (_, d2) = p.project([5.0, 5.0, 1.0]);
        assert!(close(front, pos2(200.0, 150.0)) && d1 > d2);
        let turned = Projection::new(&s, &Camera { yaw: 0.7, pitch: -0.4, ..camera }, rect());
        for v in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.3, -0.5, 0.8]] {
            let r = turned.rotate(v);
            assert!((dot(r, r) - dot(v, v)).abs() < 1e-12);
        }
        let back = turned.unproject(turned.screen([5.0, 5.0, 5.0]));
        assert!(sub(back, [5.0, 5.0, 5.0]).iter().all(|x| x.abs() < 1e-9));
    }

    #[test]
    fn sphere_facets_face_out_when_the_front_is_outside() {
        let panel = |sign| Panel { shape: Shape::Sphere, points: vec![[1.0, 2.0, 3.0], [2.0, 10.0, 6.0]], front: [sign, 0.0, 0.0] };
        let out = facets(&panel(1.0));
        assert_eq!(out.len(), 60);
        for f in &out {
            for q in &f.points {
                assert!((dot(sub(*q, [1.0, 2.0, 3.0]), sub(*q, [1.0, 2.0, 3.0])).sqrt() - 2.0).abs() < 1e-9);
            }
            let middle = scale(f.points.iter().fold([0.0; 3], |s, &q| add(s, q)), 0.25);
            assert!(dot(f.normal, sub(middle, [1.0, 2.0, 3.0])) > 0.0);
        }
        assert!(facets(&panel(-1.0)).iter().all(|f| {
            let middle = scale(f.points.iter().fold([0.0; 3], |s, &q| add(s, q)), 0.25);
            dot(f.normal, sub(middle, [1.0, 2.0, 3.0])) < 0.0
        }));
    }

    #[test]
    fn hemisphere_dome_is_opposite_its_opening() {
        let panel = Panel { shape: Shape::Hemisphere, points: vec![[0.0; 3], [1.0, 12.0, 12.0], [0.0, 0.0, 1.0]], front: [1.0, 0.0, 0.0] };
        let out = facets(&panel);
        assert!(!out.is_empty());
        // the opening faces +z, so every point is at or below the center
        assert!(out.iter().flat_map(|f| &f.points).all(|q| q[2] <= 1e-9));
    }

    #[test]
    fn cylinder_and_disk_geometry() {
        let cyl = Panel { shape: Shape::Cylinder, points: vec![[0.0; 3], [0.0, 0.0, 4.0], [1.5, 16.0, 2.0], [0.0; 3], [0.0; 3]], front: [0.0, 0.0, 1.0] };
        let out = facets(&cyl);
        assert_eq!(out.len(), 32);
        for f in &out {
            for q in &f.points {
                assert!(((q[0] * q[0] + q[1] * q[1]).sqrt() - 1.5).abs() < 1e-9 && q[2] >= -1e-9 && q[2] <= 4.0 + 1e-9);
            }
            assert!(f.normal[2].abs() < 1e-9 && f.normal[0] * f.points[0][0] + f.normal[1] * f.points[0][1] > -1e-9);
        }
        let disk = Panel { shape: Shape::Disk, points: vec![[1.0, 1.0, 1.0], [2.0, 20.0, 0.0]], front: [0.0, 1.0, 0.0] };
        let out = facets(&disk);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].points.len(), 20);
        assert!(out[0].points.iter().all(|q| (q[1] - 1.0).abs() < 1e-9));
    }

    #[test]
    fn outlines_follow_smoldyn_in_2d() {
        // a rectangle panel perpendicular to y, facing +y
        let rect_panel = Panel { shape: Shape::Rect, points: vec![[0.0, 5.0, 0.0], [10.0, 5.0, 0.0], [0.0; 3], [0.0; 3]], front: [1.0, 1.0, 0.0] };
        let o = &outlines_2d(&rect_panel)[0];
        assert_eq!(o.normals[0], [0.0, 1.0]);
        // a cylinder's two sides face away from each other when the front is outside
        let cyl = Panel { shape: Shape::Cylinder, points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0; 3], [0.0; 3]], front: [0.0, 1.0, 1.0] };
        let sides = outlines_2d(&cyl);
        assert_eq!(sides[0].points[0], [0.0, 2.0]);
        assert_eq!(sides[0].normals[0], [0.0, 1.0]);
        assert_eq!(sides[1].points[0], [0.0, -2.0]);
        assert_eq!(sides[1].normals[0], [0.0, -1.0]);
        // a hemisphere opening toward +x is the left half of a circle
        let hemi = Panel { shape: Shape::Hemisphere, points: vec![[0.0; 3], [1.0, 20.0, 0.0], [1.0, 0.0, 0.0]], front: [1.0, 0.0, 0.0] };
        assert!(outlines_2d(&hemi)[0].points.iter().all(|q| q[0] <= 1e-9));
    }

    #[test]
    fn large_counts_are_sampled() {
        let s = scene(2);
        let n = DRAW_LIMIT * 2 + 1;
        let molecules = Molecules { dim: 2, species: vec![1; n], states: vec![0; n], positions: vec![5.0; 2 * n], filaments: Vec::new() };
        let p = Projection::new(&s, &Camera::fit(&s), rect());
        let (_, drawn) = paint(&s, &molecules, &p, rect());
        assert!(drawn <= DRAW_LIMIT && drawn > DRAW_LIMIT / 2);
    }
}

#[cfg(test)]
mod timing {
    use super::*;
    use crate::scene::{Method, MoleculeStyle};

    /// Times building a 3D frame. Run with:
    /// `cargo test --release --lib timing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn frame_time_for_many_molecules() {
        let scene = Scene {
            dim: 3,
            low: [0.0; 3],
            high: [100.0; 3],
            method: Method::Good,
            background: [0.0, 0.0, 0.0, 1.0],
            frame_thickness: 1.0,
            frame_color: [1.0; 4],
            species: vec!["A".into()],
            styles: vec![[MoleculeStyle { size: 0.3, color: [1.0, 0.0, 0.0] }; 6]],
            surfaces: Vec::new(),
            filament_types: Vec::new(),
        };
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        let projection = Projection::new(&scene, &Camera::fit(&scene), rect);
        for n in [10_000usize, 100_000, 300_000] {
            let positions = (0..3 * n).map(|i| ((i * 7919) % 10007) as f32 / 100.07).collect();
            let molecules = Molecules { dim: 3, species: vec![1; n], states: vec![0; n], positions, filaments: Vec::new() };
            let start = std::time::Instant::now();
            let (mesh, drawn) = paint(&scene, &molecules, &projection, rect);
            println!("{n} molecules: {:.1} ms, {} vertices, {drawn} drawn", start.elapsed().as_secs_f64() * 1e3, mesh.vertices.len());
        }
    }
}
