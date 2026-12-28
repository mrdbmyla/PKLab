use super::Memory;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub near: f32,
    pub far: f32,
    pub fov: f32,
    pub aspect: f32,
}

impl View {
    pub fn read(memory: &mut dyn Memory, game: &str) -> Option<Self> {
        let global = match game {
            "POKEMON S" => 0x0067_206C,
            "POKEMON US" => 0x006A_3984,
            _ => return None,
        };
        let manager = pointer(memory, global)?;
        let field = pointer(memory, manager.checked_add(0x2C)?)?;
        let cameras = pointer(memory, field.checked_add(0xC0)?)?;
        let active = signed(memory, cameras.checked_add(8)?)?;
        let active = if active == -1 {
            signed(memory, cameras.checked_add(4)?)?
        } else {
            active
        };
        if !(0..3).contains(&active) {
            return None;
        }
        let slot = pointer(memory, cameras.checked_add(0x0C + active as u32 * 4)?)?;
        let base = pointer(memory, slot.checked_add(8)?)?;
        let at = base.checked_add(0x68)?;
        let bytes = memory.read(&[(at, 0x50)]).pop().flatten()?;
        if bytes.len() != 0x50 || bytes.first() != Some(&0) || bytes.get(1) != Some(&0) {
            return None;
        }
        let float = |offset| {
            Some(f32::from_le_bytes(
                bytes.get(offset..offset + 4)?.try_into().ok()?,
            ))
        };
        Some(Self {
            position: [float(8)?, float(12)?, float(16)?],
            rotation: [float(44)?, float(48)?, float(52)?, float(56)?],
            near: float(60)?,
            far: float(64)?,
            fov: float(68)?,
            aspect: float(72)?,
        })
    }

    pub fn project(&self, point: [f32; 3], (width, height): (usize, usize)) -> Option<(f32, f32)> {
        let valid = self
            .position
            .iter()
            .chain(self.rotation.iter())
            .chain(point.iter())
            .chain([self.near, self.far, self.fov, self.aspect].iter())
            .all(|value| value.is_finite());
        if !valid
            || width == 0
            || height == 0
            || self.near <= 0.0
            || self.far <= self.near
            || !(0.0..std::f32::consts::PI).contains(&self.fov)
            || self.aspect <= 0.0
        {
            return None;
        }
        let [x, y, z, w] = self.rotation;
        let norm = (x * x + y * y + z * z + w * w).sqrt();
        if !norm.is_finite() || norm <= f32::EPSILON {
            return None;
        }
        let (x, y, z, w) = (-x / norm, -y / norm, -z / norm, w / norm);
        let [point_x, point_y, point_z] = point;
        let [camera_x, camera_y, camera_z] = self.position;
        let delta = [point_x - camera_x, point_y - camera_y, point_z - camera_z];
        let [dx, dy, dz] = delta;
        let cross = [y * dz - z * dy, z * dx - x * dz, x * dy - y * dx];
        let twice_cross = cross.map(|value| value * 2.0 * w);
        let [cross_x, cross_y, cross_z] = cross;
        let second = [
            y * cross_z - z * cross_y,
            z * cross_x - x * cross_z,
            x * cross_y - y * cross_x,
        ];
        let [turn_x, turn_y, turn_z] = twice_cross;
        let [bend_x, bend_y, bend_z] = second;
        let [view_x, view_y, view_z] = [
            dx + turn_x + 2.0 * bend_x,
            dy + turn_y + 2.0 * bend_y,
            dz + turn_z + 2.0 * bend_z,
        ];
        let depth = -view_z;
        if depth <= self.near || depth >= self.far {
            return None;
        }
        let focal = 0.5 / (self.fov * 0.5).tan();
        let screen = (
            width as f32 * 0.5 + focal * width as f32 * view_x / (depth * self.aspect),
            height as f32 * 0.5 - focal * height as f32 * view_y / depth,
        );
        screen
            .0
            .is_finite()
            .then_some(screen)
            .filter(|screen| screen.1.is_finite())
    }
}

fn pointer(memory: &mut dyn Memory, at: u32) -> Option<u32> {
    let bytes = memory.read(&[(at, 4)]).pop().flatten()?;
    let value = u32::from_le_bytes(bytes.try_into().ok()?);
    (value != 0 && value.is_multiple_of(4)).then_some(value)
}

fn signed(memory: &mut dyn Memory, at: u32) -> Option<i32> {
    let bytes = memory.read(&[(at, 4)]).pop().flatten()?;
    Some(i32::from_le_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::View;
    use crate::ctr::{Memory, Span};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Ram(BTreeMap<u32, u8>);

    impl Ram {
        fn put(&mut self, at: u32, bytes: &[u8]) {
            for (offset, byte) in bytes.iter().enumerate() {
                self.0.insert(at + offset as u32, *byte);
            }
        }
    }

    impl Memory for Ram {
        fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
            spans
                .iter()
                .map(|(at, size)| {
                    (0..*size)
                        .map(|offset| self.0.get(&at.checked_add(offset as u32)?).copied())
                        .collect()
                })
                .collect()
        }

        fn write(&mut self, _: u32, _: &[u8]) -> bool {
            false
        }
    }

    fn camera_ram(game: &str) -> Ram {
        let global = match game {
            "POKEMON S" => 0x0067_206C,
            "POKEMON US" => 0x006A_3984,
            _ => unreachable!(),
        };
        let (manager, field, cameras, slot, base): (u32, u32, u32, u32, u32) = (
            0x3417_E560,
            0x3038_2440,
            0x3000_6128,
            0x3000_78A8,
            0x3000_78EC,
        );
        let mut ram = Ram::default();
        ram.put(global, &manager.to_le_bytes());
        ram.put(manager + 0x2C, &field.to_le_bytes());
        ram.put(field + 0xC0, &cameras.to_le_bytes());
        ram.put(cameras + 8, &0i32.to_le_bytes());
        ram.put(cameras + 0x0C, &slot.to_le_bytes());
        ram.put(slot + 8, &base.to_le_bytes());
        let mut data = [0; 0x50];
        for (offset, value) in [
            (8, 15253.0),
            (12, 722.10144),
            (16, 31143.775),
            (44, -0.30153793),
            (56, 0.9534542),
            (60, 30.0),
            (64, 30000.0),
            (68, 0.6108653),
            (72, 1.6666666),
        ] as [(usize, f32); 9]
        {
            data.get_mut(offset..offset + 4)
                .unwrap()
                .copy_from_slice(&value.to_le_bytes());
        }
        ram.put(base + 0x68, &data);
        ram
    }

    fn sun() -> View {
        View {
            position: [15253.0, 722.10144, 31143.775],
            rotation: [-0.30153793, 0.0, 0.0, 0.9534542],
            near: 30.0,
            far: 30000.0,
            fov: 0.6108653,
            aspect: 1.6666666,
        }
    }

    #[test]
    fn sun_camera_projects_player_and_sideways_partner() {
        let camera = sun();
        let player = camera
            .project([15253.0, 213.9375, 30524.6], (400, 240))
            .unwrap();
        assert!((player.0 - 200.0).abs() < 0.1);
        assert!((player.1 - 148.46).abs() < 0.1);
        let partner = camera
            .project([15353.0, 213.9375, 30524.6], (400, 240))
            .unwrap();
        assert!((partner.0 - 247.8).abs() < 0.5);
    }

    #[test]
    fn projection_rejects_invalid_or_clipped_points() {
        let camera = sun();
        assert_eq!(camera.project([f32::NAN, 0.0, 0.0], (400, 240)), None);
        assert_eq!(camera.project([15253.0, 0.0, 32000.0], (400, 240)), None);
        assert_eq!(camera.project([0.0, 0.0, 0.0], (0, 240)), None);
        assert_eq!(
            View {
                rotation: [0.0; 4],
                ..camera
            }
            .project([15253.0, 213.9375, 30524.6], (400, 240)),
            None
        );
    }

    #[test]
    fn reader_follows_sun_camera_chain() {
        let mut ram = camera_ram("POKEMON S");
        let camera = View::read(&mut ram, "POKEMON S").unwrap();
        let point = camera
            .project([15253.0, 213.9375, 30524.6], (400, 240))
            .unwrap();
        assert!((point.1 - 148.46).abs() < 0.1);
        assert_eq!(View::read(&mut ram, "POKEMON UM"), None);
    }

    #[test]
    fn reader_rejects_unmapped_and_unsupported_camera_data() {
        let mut ram = Ram::default();
        assert_eq!(View::read(&mut ram, "POKEMON S"), None);
        let mut ram = camera_ram("POKEMON S");
        ram.put(0x3000_6128 + 8, &(-2i32).to_le_bytes());
        assert_eq!(View::read(&mut ram, "POKEMON S"), None);
        assert_eq!(View::read(&mut ram, "POKEMON Y"), None);
    }
}
