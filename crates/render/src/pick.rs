//! What lies under the cursor, read back from the id buffer without stalling
//! the GPU: a small window around the cursor is copied after a frame and the
//! answer arrives a frame or two later.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::target::ViewportTarget;

/// Bonds' ids carry this bit, mesh objects' ids the next one, arrows' ids
/// both; atoms' ids are their index plus one.
const BOND_ID: u32 = 1 << 31;
const MESH_ID: u32 = 1 << 30;
const ARROW_ID: u32 = BOND_ID | MESH_ID;
/// Pixels searched around the cursor, so thin lines are easy to hit.
const RADIUS: u32 = 3;
const WINDOW: u32 = 2 * RADIUS + 1;
/// Readbacks in flight at most.
const SLOTS: usize = 3;

/// An object of the scene as the id buffer names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Picked {
    #[default]
    Nothing,
    /// Index into the scene's spheres.
    Sphere(u32),
    /// Index into the scene's bonds.
    Bond(u32),
    /// Object number of mesh triangles (`TriangleInstance::object`).
    Mesh(u32),
    /// Index into the scene's arrows.
    Arrow(u32),
}

impl Picked {
    /// Decodes an id buffer value.
    pub fn from_id(id: u32) -> Self {
        match id {
            0 => Self::Nothing,
            id if id & ARROW_ID == ARROW_ID => Self::Arrow(id & !ARROW_ID),
            id if id & BOND_ID != 0 => Self::Bond(id & !BOND_ID),
            id if id & MESH_ID != 0 => Self::Mesh(id & !MESH_ID),
            id => Self::Sphere(id - 1),
        }
    }

    /// The id buffer value of this object.
    pub fn id(self) -> u32 {
        match self {
            Self::Nothing => 0,
            Self::Sphere(index) => index + 1,
            Self::Bond(index) => BOND_ID | index,
            Self::Mesh(object) => MESH_ID | object,
            Self::Arrow(index) => ARROW_ID | index,
        }
    }
}

/// The answer to one [`Picker::copy`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    /// The request number [`Picker::copy`] returned.
    pub request: u64,
    /// The pixel asked about.
    pub pixel: [u32; 2],
    /// The object there, or the nearest one within a few pixels.
    pub picked: Picked,
}

#[derive(Clone, Copy, Debug)]
struct Request {
    number: u64,
    pixel: [u32; 2],
    origin: [u32; 2],
    size: [u32; 2],
}

#[derive(Debug)]
enum State {
    Free,
    /// Copy recorded; mapped once the frame is submitted.
    Copied(Request),
    Mapping(Request),
}

#[derive(Debug)]
struct Slot {
    buffer: wgpu::Buffer,
    state: State,
    mapped: Arc<AtomicBool>,
}

/// Reads ids back from [`ViewportTarget`]s. Per frame: [`copy`](Self::copy)
/// after rendering (as often as readbacks are free), [`submitted`](Self::submitted)
/// after the queue submit, then [`poll`](Self::poll) until nothing is
/// [`pending`](Self::pending).
#[derive(Debug)]
pub struct Picker {
    slots: Vec<Slot>,
    next: u64,
}

impl Picker {
    pub fn new(device: &wgpu::Device) -> Self {
        let slots = (0..SLOTS)
            .map(|_| Slot {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("pick readback"),
                    size: u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT * WINDOW),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                state: State::Free,
                mapped: Arc::new(AtomicBool::new(false)),
            })
            .collect();
        Self { slots, next: 0 }
    }

    /// Records a copy of the ids around `pixel` (physical pixels from the
    /// top left of the target) into `encoder`, after the frame's passes.
    /// Returns the request number, or `None` if all readbacks are busy or
    /// the pixel lies outside the target.
    pub fn copy(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
        pixel: [u32; 2],
    ) -> Option<u64> {
        let (width, height) = target.size();
        if pixel[0] >= width || pixel[1] >= height {
            return None;
        }
        let slot = self.slots.iter_mut().find(|s| matches!(s.state, State::Free))?;
        let size = [WINDOW.min(width), WINDOW.min(height)];
        let origin = [
            pixel[0].saturating_sub(RADIUS).min(width - size[0]),
            pixel[1].saturating_sub(RADIUS).min(height - size[1]),
        ];
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.id.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: origin[0], y: origin[1], z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &slot.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
                    rows_per_image: Some(size[1]),
                },
            },
            wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        );
        let number = self.next;
        self.next += 1;
        slot.state = State::Copied(Request { number, pixel, origin, size });
        Some(number)
    }

    /// Starts reading back the copies of the frame just submitted.
    pub fn submitted(&mut self) {
        for slot in &mut self.slots {
            if let State::Copied(request) = slot.state {
                slot.mapped.store(false, Ordering::Release);
                let mapped = slot.mapped.clone();
                slot.buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                    if let Err(error) = result {
                        tracing::warn!("pick readback failed: {error}");
                    }
                    mapped.store(true, Ordering::Release);
                });
                slot.state = State::Mapping(request);
            }
        }
    }

    /// True while readbacks are on their way.
    pub fn pending(&self) -> bool {
        self.slots.iter().any(|s| !matches!(s.state, State::Free))
    }

    /// Collects the readbacks that finished, oldest first, without waiting.
    pub fn poll(&mut self, device: &wgpu::Device) -> Vec<Pick> {
        let mut done = Vec::new();
        if !self.slots.iter().any(|s| matches!(s.state, State::Mapping(_))) {
            return done;
        }
        if let Err(error) = device.poll(wgpu::PollType::Poll) {
            tracing::warn!("GPU poll failed: {error}");
        }
        for slot in &mut self.slots {
            let State::Mapping(request) = slot.state else { continue };
            if !slot.mapped.load(Ordering::Acquire) {
                continue;
            }
            let picked = match slot.buffer.slice(..).get_mapped_range() {
                Ok(bytes) => nearest(&bytes, &request),
                Err(_) => Picked::Nothing,
            };
            slot.buffer.unmap();
            slot.state = State::Free;
            done.push(Pick { request: request.number, pixel: request.pixel, picked });
        }
        done.sort_by_key(|p| p.request);
        done
    }
}

/// The object at the requested pixel, else the one nearest to it.
fn nearest(bytes: &[u8], request: &Request) -> Picked {
    let row_bytes = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
    let mut best: Option<(u32, u32)> = None;
    for y in 0..request.size[1] {
        let row = &bytes[y as usize * row_bytes..];
        for x in 0..request.size[0] {
            let at = 4 * x as usize;
            let id = u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
            if id == 0 {
                continue;
            }
            let dx = (request.origin[0] + x).abs_diff(request.pixel[0]);
            let dy = (request.origin[1] + y).abs_diff(request.pixel[1]);
            let distance = dx * dx + dy * dy;
            if distance <= RADIUS * RADIUS && best.is_none_or(|(d, _)| distance < d) {
                best = Some((distance, id));
            }
        }
    }
    best.map_or(Picked::Nothing, |(_, id)| Picked::from_id(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for picked in [
            Picked::Nothing,
            Picked::Sphere(0),
            Picked::Sphere(41),
            Picked::Bond(7),
            Picked::Mesh(0),
            Picked::Mesh(99),
            Picked::Arrow(0),
            Picked::Arrow(12),
        ] {
            assert_eq!(Picked::from_id(picked.id()), picked);
        }
        assert_eq!(Picked::from_id(1), Picked::Sphere(0));
        assert_eq!(Picked::from_id(BOND_ID), Picked::Bond(0));
    }

    #[test]
    fn the_nearest_object_wins() {
        let row = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
        let mut bytes = vec![0u8; row * WINDOW as usize];
        let mut put = |x: usize, y: usize, id: u32| {
            bytes[y * row + 4 * x..y * row + 4 * x + 4].copy_from_slice(&id.to_le_bytes());
        };
        put(0, 0, 9);
        put(5, 3, 4);
        put(3, 3 + 2, Picked::Bond(2).id());
        let request = Request { number: 0, pixel: [13, 23], origin: [10, 20], size: [7, 7] };
        // (5, 3) is 2 px right of the center, the bond 2 px below: the first
        // found at that distance stays; the corner is beyond the radius.
        assert_eq!(nearest(&bytes, &request), Picked::Sphere(3));
        let mut put = |x: usize, y: usize, id: u32| {
            bytes[y * row + 4 * x..y * row + 4 * x + 4].copy_from_slice(&id.to_le_bytes());
        };
        put(3, 3, 1);
        assert_eq!(nearest(&bytes, &request), Picked::Sphere(0));
    }
}
