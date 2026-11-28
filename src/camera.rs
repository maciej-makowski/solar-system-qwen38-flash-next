//! Orbit camera: spherical yaw/pitch/distance around a target point, with
//! perspective projection. Produces column-major 4x4 matrices for WebGL.

use crate::physics::Vec3;

#[derive(Clone, Debug)]
pub struct OrbitCamera {
    pub yaw: f64, // rad, azimuth around z
    pub pitch: f64, // rad, elevation above xy-plane (ecliptic)
    pub dist: f64, // AU
    pub target: Vec3, // AU
    pub fov_deg: f64,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self { yaw: -0.7, pitch: 0.55, dist: 12.0, target: Vec3::ZERO, fov_deg: 50.0 }
    }
}

pub trait NormalizeSafe {
    fn normalize_safe(&self) -> Vec3;
}
impl NormalizeSafe for Vec3 {
    fn normalize_safe(&self) -> Vec3 {
        let n = self.norm();
        if n < 1e-12 {
            Vec3::ZERO
        } else {
            *self * (1.0 / n)
        }
    }
}

impl OrbitCamera {
    pub fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + Vec3::new(cp * cy, cp * sy, sp) * self.dist
    }

    /// Orthonormal camera basis: right, up, z_view (camera looks along -z_view).
    fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let eye = self.eye();
        let z = (eye - self.target).normalize_safe(); // view-space +z points back at camera
        let mut r = Vec3::new(0.0, 0.0, 1.0).cross(z);
        if r.norm2() < 1e-9 {
            r = Vec3::new(1.0, 0.0, 0.0); // pole-on view: pick an arbitrary right
        }
        r = r.normalize_safe();
        let u = z.cross(r).normalize_safe();
        (r, u, z)
    }

    /// View matrix (world -> view), column-major [f32;16].
    pub fn view(&self) -> [f32; 16] {
        let eye = self.eye();
        let (r, u, z) = self.basis();
        let rows = [[r.x, r.y, r.z], [u.x, u.y, u.z], [z.x, z.y, z.z]];
        let t = [
            -(rows[0][0] * eye.x + rows[0][1] * eye.y + rows[0][2] * eye.z),
            -(rows[1][0] * eye.x + rows[1][1] * eye.y + rows[1][2] * eye.z),
            -(rows[2][0] * eye.x + rows[2][1] * eye.y + rows[2][2] * eye.z),
        ];
        let mut m = [0f32; 16];
        for c in 0..3 {
            for rw in 0..3 {
                m[c * 4 + rw] = rows[rw][c] as f32;
            }
        }
        m[12] = t[0] as f32;
        m[13] = t[1] as f32;
        m[14] = t[2] as f32;
        m[15] = 1.0;
        m
    }

    /// Perspective projection, column-major [f32;16].
    pub fn proj(&self, aspect: f64) -> [f32; 16] {
        let near = (self.dist * 0.005).max(1e-4);
        let far = self.dist * 60.0 + 100.0;
        let f = 1.0 / (self.fov_deg.to_radians() / 2.0).tan();
        let mut m = [0f32; 16];
        m[0] = (f / aspect) as f32;
        m[5] = f as f32;
        m[10] = ((far + near) / (near - far)) as f32;
        m[11] = -1.0;
        m[14] = (2.0 * far * near / (near - far)) as f32;
        m
    }

    /// Multiply proj * view, column-major.
    pub fn vp(&self, aspect: f64) -> [f32; 16] {
        mul_m4(&self.proj(aspect), &self.view())
    }

    /// Project a world point to normalized screen coords (x right, y down, 0..1).
    /// Returns None when behind the camera.
    pub fn project(&self, vp: &[f32; 16], p: Vec3) -> Option<(f32, f32)> {
        let (x, y, z) = (p.x as f32, p.y as f32, p.z as f32);
        let cx = vp[0] * x + vp[4] * y + vp[8] * z + vp[12];
        let cy = vp[1] * x + vp[5] * y + vp[9] * z + vp[13];
        let w = vp[3] * x + vp[7] * y + vp[11] * z + vp[15];
        if w <= 1e-6 {
            return None;
        }
        let nx = cx / w;
        let ny = cy / w;
        Some(((nx + 1.0) * 0.5, (1.0 - ny) * 0.5))
    }

    /// Ray from the camera through normalized screen coords (sx in 0..1, sy in 0..1).
    /// Returns (origin, direction). Used for click-to-place on a plane.
    pub fn ray(&self, aspect: f64, sx: f64, sy: f64) -> (Vec3, Vec3) {
        let eye = self.eye();
        let (r, u, z) = self.basis();
        let tan = (self.fov_deg.to_radians() / 2.0).tan();
        let ndcx = sx * 2.0 - 1.0;
        let ndcy = 1.0 - sy * 2.0;
        let d = ((z * -1.0) + r * (ndcx * tan * aspect) + u * (ndcy * tan)).normalize_safe();
        (eye, d)
    }

    /// Frame a scene of the given radius.
    pub fn fit(&mut self, radius: f64) {
        let fov = self.fov_deg.to_radians();
        self.dist = (radius / (fov / 2.0).tan() * 0.75).clamp(0.05, 5000.0);
    }

    pub fn rotate(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * 0.005;
        self.pitch = (self.pitch + dy * 0.005).clamp(-1.53, 1.53);
    }

    pub fn zoom(&mut self, factor: f64) {
        self.dist = (self.dist * factor).clamp(0.001, 5000.0);
    }

    /// Pan the target in the camera's right/up plane (screen-space dx,dy in px).
    pub fn pan(&mut self, dx: f64, dy: f64) {
        let (r, u, _) = self.basis();
        let scale = self.dist * (self.fov_deg.to_radians() / 2.0).tan() / 300.0;
        self.target = self.target + r * (-dx * scale) + u * (dy * scale);
    }
}

pub fn mul_m4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut m = [0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            m[c * 4 + r] = a[r] * b[c * 4]
                + a[4 + r] * b[c * 4 + 1]
                + a[8 + r] * b[c * 4 + 2]
                + a[12 + r] * b[c * 4 + 3];
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_projects_to_screen_center() {
        let cam = OrbitCamera::default();
        let vp = cam.vp(1.6);
        let (sx, sy) = cam.project(&vp, Vec3::ZERO).unwrap();
        assert!((sx - 0.5).abs() < 1e-3 && (sy - 0.5).abs() < 1e-3);
    }

    #[test]
    fn point_behind_camera_is_none() {
        let cam = OrbitCamera { yaw: 0.0, pitch: 0.0, dist: 10.0, target: Vec3::ZERO, fov_deg: 50.0 };
        let vp = cam.vp(1.6);
        // eye is at (10,0,0) looking toward origin; a point at (20,0,0) is behind
        assert!(cam.project(&vp, Vec3::new(20.0, 0.0, 0.0)).is_none());
    }

    #[test]
    fn ray_through_center_points_at_target() {
        let cam = OrbitCamera::default();
        let (o, d) = cam.ray(1.6, 0.5, 0.5);
        let to_target = cam.target - o;
        let n = to_target.norm();
        assert!(d.dot(to_target * (1.0 / n)) > 0.9999);
    }

    #[test]
    fn ray_hits_z_plane_at_expected_point() {
        // near top-down camera looking at origin from +z
        let cam = OrbitCamera {
            yaw: 0.0,
            pitch: std::f64::consts::PI / 2.0 - 0.01,
            dist: 10.0,
            target: Vec3::ZERO,
            fov_deg: 50.0,
        };
        let (o, d) = cam.ray(1.0, 0.5, 0.5);
        let t = -o.z / d.z;
        let hit = o + d * t;
        assert!(hit.norm() < 0.05);
    }

    #[test]
    fn point_at_eye_sides_maps_left_right_consistently() {
        // camera on +x looking at origin: a point on +y should project to one side;
        // flipping it to -y must flip the screen x coordinate.
        let cam = OrbitCamera { yaw: 0.0, pitch: 0.0, dist: 10.0, target: Vec3::ZERO, fov_deg: 50.0 };
        let vp = cam.vp(1.6);
        let a = cam.project(&vp, Vec3::new(0.0, 1.0, 0.0)).unwrap();
        let b = cam.project(&vp, Vec3::new(0.0, -1.0, 0.0)).unwrap();
        assert!((a.0 - 0.5).abs() > 0.01);
        assert!((a.0 - 0.5).signum() != (b.0 - 0.5).signum());
    }
}
